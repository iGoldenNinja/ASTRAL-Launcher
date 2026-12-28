//! Developer-only port of LARP v1.4.0 #1148 / #1252. See docs/benchmark-route.md.
//! ASTRAL's verified trainer already owns the player tick. Use the supported
//! ViceHook SDK script fiber instead of installing a second title hook.
//! No new executable pages, game offsets, title-memory access or injection.
//! The clock, geometry, native arguments, gap rule and scores come from LARP.
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

const RETAIL_BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const TITLE_STAMP: u32 = 0x6AF783D4;
const CAR_MODEL: u64 = 0x2C2A_ED8C_DC20_8C27;
pub(crate) fn knows_build(hash: &str) -> bool { hash == RETAIL_BUILD }
type Step<T> = Result<T, String>;

macro_rules! natives {
    ($($name:ident = $id:literal;)*) => {
        $(const $name: u64 = $id;)*
        const REQUIRED: &[(u64, &str)] = &[$(($name, stringify!($name))),*];
    };
}
natives! {
    PLAYER_PED_ID = 0x6471_F11F_F69D_8A77;
    SET_ENTITY_COORDS_NO_OFFSET = 0x53E2_5C7A_DC65_CCAE;
    SET_ENTITY_HEADING = 0xBA3B_9AE4_30D4_63F9;
    SET_ENTITY_INVINCIBLE = 0x3BD9_0347_5A3C_78C9;
    SET_ENTITY_COLLISION = 0xF6BA_C473_0990_7DF6;
    FREEZE_ENTITY_POSITION = 0x294E_68AB_8261_0485;
    GET_GROUND_Z = 0x9CE6_1954_D5D6_3565;
    SET_CAM_RELATIVE = 0x19A2_2EB7_9460_2C16;
    SET_PED_INTO_VEHICLE = 0x61E3_F9C2_08A4_F29D;
    SET_CLOCK_TIME = 0x04D2_1127_C5AD_3A60;
    PAUSE_CLOCK = 0x6D40_C881_B2E5_A6F3;
    SET_WEATHER_TYPE = 0x01F6_A4A5_A6E8_B0E5;
    REQUEST_COLLISION_AT_COORD = 0x9D5F_CC36_F5C8_DF0E;
    SET_MAX_WANTED_LEVEL = 0x11DC_91E6_D75B_42D3;
    CAM_POS = 0x13D4BE90ACAD1FDA;
    CAM_ROT = 0x7A22D9359FD97A42;
    IN_CAR = 0x86DCF03D57F755E2;
    DRIVER = 0x8F49AC9944BF22DD;
    VISIBLE = 0x0430B50DC8065BD9;
    SWITCHING = 0xAD6886E212DF34E0;
    CLOCK_HOUR = 0x3D4E6E6637D30DF7;
    CAR_POS = 0x6C660BB25792A0F9;
}
/// How high the player is held over the start while its ground streams in.
const HOLD_Z: f32 = 300.0;
/// The time constant of the flight's ground-follow smoothing, in seconds.
const GROUND_SMOOTH: f32 = 0.33;
/// From the player's first appearance to the route's setup.
const SETTLE: Duration = Duration::from_secs(15);
/// The longest the start waits for the ground to stream in (under Proton
/// the corner's collision took 43 s in one run and more than 60 s in
/// another).
const GROUND_WAIT: Duration = Duration::from_secs(180);

/// The square's corner (x, y), the ground height the flight is measured
/// from where the ground has not streamed in yet, the side in metres, the
/// speed in m/s and the height above the ground.
const CORNER: (f32, f32) = (-2600.0, -1000.0);
const REFERENCE_GROUND: f32 = 5.0;
const SIDE: f32 = 2400.0;
const SPEED: f32 = 30.0;
const UP: f32 = 40.0;

/// The title's heading (degrees, 0 north, counter-clockwise) of travel from
/// `from` to `to`.
fn heading(from: (f32, f32), to: (f32, f32)) -> f32 {
    (-(to.0 - from.0)).atan2(to.1 - from.1).to_degrees()
}

/// Where the flight is `seconds` after it started: (x, y), the heading, and
/// the laps completed. Corner, then +x, +y, back -x, -y.
fn flight_at(seconds: f32) -> ((f32, f32), f32, u32) {
    let corners = [
        (0.0, 0.0),
        (SIDE, 0.0),
        (SIDE, SIDE),
        (0.0, SIDE),
        (0.0, 0.0),
    ];
    let travelled = seconds.max(0.0) * SPEED;
    let d = travelled % (4.0 * SIDE);
    let leg = ((d / SIDE) as usize).min(3);
    let f = (d - leg as f32 * SIDE) / SIDE;
    let (a, b) = (corners[leg], corners[leg + 1]);
    let (x0, y0) = CORNER;
    let at = (x0 + a.0 + (b.0 - a.0) * f, y0 + a.1 + (b.1 - a.1) * f);
    (at, heading(a, b), (travelled / (4.0 * SIDE)) as u32)
}

/// The camera's sweep (radians, relative to the heading) `seconds` into the
/// flight: +-60 degrees over a 6 s period.
fn sweep(seconds: f32) -> f32 {
    (seconds * std::f32::consts::TAU / 6.0).sin() * 60f32.to_radians()
}

/// The flight's height over the smoothed ground (none yet: the reference
/// height).
fn height(ground: Option<f32>) -> f32 {
    let floor = REFERENCE_GROUND + UP;
    ground.map_or(floor, |g| floor.max(g + UP))
}



#[repr(C, packed)]
struct Position([f32; 4]);
#[repr(C, packed)]
struct Vehicle([u64; 2]);
const _: () = assert!(size_of::<Position>() == 16 && size_of::<Vehicle>() == 16);

// These signatures match the pinned header in trainer/SDK/inc/main.h.
// The DLL is already loaded by ASTRAL's normal trainer setup. Never search
// for alternative plugins, and never resolve an unrecognized runtime.
struct Sdk {
    wait: unsafe extern "C" fn(u32),
    game: unsafe extern "C" fn() -> u32,
    version: unsafe extern "C" fn() -> u32,
    feature: unsafe extern "C" fn(*const i8) -> i32,
    exists: unsafe extern "C" fn(u64) -> i32,
    init: unsafe extern "C" fn(u64),
    push: unsafe extern "C" fn(u64),
    invoke: unsafe extern "C" fn() -> *const u64,
    spawn: unsafe extern "C" fn(u64, Position, f32, *mut Vehicle) -> i32,
}
static SDK: OnceLock<Sdk> = OnceLock::new();
static SAVE: OnceLock<String> = OnceLock::new();

pub fn install(hash: &str, save: &str) -> Step<()> {
    if !knows_build(hash) || crate::benchprofile::save() != Some(save) {
        return Err("downtown requires a verified copy and game build 1.0.2.1".into());
    }
    let dll = crate::benchprofile::plugin().ok_or("private trainer missing")?;
    let dll: Vec<u16> = OsStr::new(dll).encode_wide().chain(Some(0)).collect();
    // SAFETY: the absolute path is a validated private copy. Only query a module the
    // normal plugin loader has already mapped. Both modules stay loaded for the run.
    let module = unsafe { GetModuleHandleW(dll.as_ptr()) };
    let owner = unsafe { GetModuleHandleW(std::ptr::null()) };
    if module.is_null() || owner.is_null() { return Err("verified local ViceHook was not loaded".into()) }
    macro_rules! resolve {
        ($n:literal, $ty:ty) => {{
            // SAFETY: all required symbols are C ABI functions in this pinned SDK.
            let ptr = unsafe { GetProcAddress(module, concat!($n, "\0").as_ptr()) }
                .ok_or(concat!("ViceHook missing ", $n))?;
            // SAFETY: the declared function signature is the SDK declaration for this export.
            unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(ptr) }
        }};
    }
    let api = Sdk {
        wait: resolve!("scriptWait", unsafe extern "C" fn(u32)),
        game: resolve!("getGameVersion", unsafe extern "C" fn()->u32),
        version: resolve!("getHookVersion", unsafe extern "C" fn()->u32),
        feature: resolve!("getHookFeature", unsafe extern "C" fn(*const i8)->i32),
        exists: resolve!("nativeExists", unsafe extern "C" fn(u64)->i32),
        init: resolve!("nativeInit", unsafe extern "C" fn(u64)),
        push: resolve!("nativePush64", unsafe extern "C" fn(u64)),
        invoke: resolve!("nativeCall", unsafe extern "C" fn()->*const u64),
        spawn: resolve!("spawnVehicle", unsafe extern "C" fn(u64, Position, f32, *mut Vehicle)->i32),
    };
    type Register = unsafe extern "C" fn(HMODULE, extern "C" fn());
    let register = resolve!("scriptRegister", Register);
    SAVE.set(save.to_owned()).map_err(|_| "duplicate benchmark")?;
    SDK.set(api).map_err(|_| "duplicate SDK")?;
    // SAFETY: the SDK permits registration from any thread. The owner is
    // this process's executable, not the trainer. Both outlive the fiber.
    unsafe { register(owner, run) };
    tracing::info!("bench route: private script registered, SDK capability check pending");
    Ok(())
}

fn call(id: u64, args: &[u64]) -> Step<[u64; 2]> {
    let sdk = SDK.get().ok_or("SDK unavailable")?;
    let mut result = [0u64;2];
    let bytes = match id {
        PLAYER_PED_ID | DRIVER => 16,
        CAM_POS | CAM_ROT | CAR_POS => 12,
        CLOCK_HOUR => 4,
        IN_CAR | GET_GROUND_Z | VISIBLE | SWITCHING => 1,
        _ => 0,
    };
    // SAFETY: this private module calls only the verified IDs on the single
    // SDK script fiber. Arguments are live through nativeCall; copy exactly
    // the required result bytes before a subsequent invocation.
    unsafe {
        (sdk.init)(id);
        for &v in args { (sdk.push)(v); }
        let ret=(sdk.invoke)();
        if bytes != 0 {
            if ret.is_null() { return Err(format!("missing native result {id:x}")) }
            std::ptr::copy_nonoverlapping(ret.cast::<u8>(),result.as_mut_ptr().cast::<u8>(),bytes);
        }
    }
    Ok(result)
}
/// A script entity reference (two cells); all zero is none.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
struct Entity([u64; 2]);

impl Entity {
    fn valid(self) -> bool {
        self.0 != [0, 0]
    }
}

fn f(v: f32) -> u64 {
    u64::from(v.to_bits())
}

fn int(v: i32) -> u64 {
    u64::from(v as u32)
}

fn flag(v: bool) -> u64 {
    u64::from(v)
}

/// A vector: x and y in the first cell, z in the second.
fn vector(x: f32, y: f32, z: f32) -> [u64; 2] {
    [f(x) | f(y) << 32, f(z)]
}

fn player() -> Step<Entity> {
    let r = call(PLAYER_PED_ID, &[])?;
    Ok(Entity([r[0], r[1]]))
}

/// The ground's height under (x, y), once it has streamed in.
fn ground_z(x: f32, y: f32) -> Step<Option<f32>> {
    let mut z = 0f32;
    let mut normal = [0f32; 4];
    let v = vector(x, y, 1000.0);
    // The native writes through plain pointers (float*, vector*).
    let r = call(
        GET_GROUND_Z,
        &[
            v[0],
            v[1],
            &mut z as *mut f32 as u64,
            normal.as_mut_ptr() as u64,
        ],
    )?;
    Ok((r[0] & 0xff != 0).then_some(z))
}

fn set_invincible(e: Entity, on: bool) -> Step<()> {
    call(SET_ENTITY_INVINCIBLE, &[e.0[0], e.0[1], flag(on)]).map(drop)
}

fn set_collision(e: Entity, on: bool) -> Step<()> {
    call(
        SET_ENTITY_COLLISION,
        &[e.0[0], e.0[1], flag(on), flag(on), flag(on)],
    )
    .map(drop)
}

fn freeze(e: Entity, on: bool) -> Step<()> {
    call(FREEZE_ENTITY_POSITION, &[e.0[0], e.0[1], flag(on)]).map(drop)
}

fn teleport(e: Entity, x: f32, y: f32, z: f32) -> Step<()> {
    let v = vector(x, y, z);
    call(
        SET_ENTITY_COORDS_NO_OFFSET,
        &[e.0[0], e.0[1], v[0], v[1], 0, 0, 0, f(0.0)],
    )
    .map(drop)
}

/// Noon, the clock stopped, clear weather held and no wanted level, for
/// the same light and the same streets on every run.
fn fix_time_and_weather() -> Step<()> {
    call(SET_CLOCK_TIME, &[int(12), int(0), int(0), flag(false)])?;
    call(PAUSE_CLOCK, &[flag(true), flag(false)])?;
    // instant, and held until cleared
    call(
        SET_WEATHER_TYPE,
        &[
            u64::from(crate::native_actions::joaat("sunny")),
            flag(true),
            flag(true),
            flag(false),
            f(0.0),
            flag(false),
            flag(false),
        ],
    )?;
    call(SET_MAX_WANTED_LEVEL, &[int(0)])?;
    tracing::info!("bench route: time 12:00 (clock paused), weather clear (held), no wanted level");
    Ok(())
}

struct Flight {
    mover: Entity,
    driver: Entity,
    start: Instant,
    /// The last frame's time, for time-based ground smoothing.
    last: Instant,
    next_sample: Instant,
    /// The smoothed ground height (none until first found).
    ground: Option<f32>,
    laps: u32,
    /// Route update gaps >3 s in this lap, with the same monotonic clock as presents.
    gaps: Vec<RouteGap>,
    score: Score,
    export: Vec<(u32, Vec<u32>)>,
}

/// Laps left out of the result: they fill the shader and texture caches.
const WARM_UP: u32 = 1;
/// Laps the result is made of.
const COUNTED: u32 = 2;
/// A route update gap worth reporting, in seconds. By itself it does not say
/// whether the title hung or was paused; the presents do ([`interrupted`]).
const REPORT_ROUTE_GAP: f32 = 3.0;

/// A route update gap, tied to the monotonic present clock.
#[derive(Clone, Copy)]
struct RouteGap {
    start: Instant,
    end: Instant,
}
impl RouteGap {
    fn seconds(self) -> f32 {
        self.end.duration_since(self.start).as_secs_f32()
    }
}

/// A gap not accounted for by sufficiently long presents overlapping it.
/// This remains a conservative heuristic, not a proof of why updates stopped.
/// A hitch elsewhere in the lap must never excuse frames presented during this gap.
fn interrupted(gap: RouteGap, lap: &larp_gpu::laps::Lap) -> bool {
    let still = gap.seconds();
    still > REPORT_ROUTE_GAP && lap.longest_overlap_s(gap.start, gap.end) * 3.0 < still
}

/// What the laps come to.
#[derive(Default)]
struct Score {
    kept: Vec<larp_gpu::laps::Lap>,
    last_lap: u32,
    missing_lap: bool,
    missing_frames: bool,
    interrupted: bool,
    longest_gap: f32,
    reported: bool,
}

impl Score {
    /// Lap boundary and the presentation intervals since the last boundary.
    /// A frame that hangs counts; a lap the title was paused in does not.
    fn lap(&mut self, n: u32, gaps: &[RouteGap], lap: larp_gpu::laps::Lap, save: &str) -> Vec<String> {
        let still = gaps.iter().map(|g| g.seconds()).fold(0.0, f32::max);
        let figures = larp_gpu::laps::figures(std::slice::from_ref(&lap));
        let gap = if still > REPORT_ROUTE_GAP {
            format!(" route_update_gap_s={still:.1}")
        } else {
            String::new()
        };
        let warm_up = if n <= WARM_UP { " (warm-up, does not count)" } else { "" };
        let n_before = std::mem::replace(&mut self.last_lap, n);
        let skipped = n > n_before.saturating_add(1);
        let sample = figures.as_deref().unwrap_or("no frames");
        let mut lines = vec![if skipped {
            format!("bench route: downtown: crossed lap boundaries {n_before} to {n}: {sample} save={save}{gap} (not a single lap)")
        } else {
            format!("bench route: downtown: lap {n}: {sample} save={save}{gap}{warm_up}")
        }];
        if self.reported {
            return lines;
        }

        let end = WARM_UP + COUNTED;
        self.missing_lap |= skipped;
        if n > WARM_UP && n <= end {
            self.missing_frames |= figures.is_none();
            self.interrupted |= gaps.iter().copied().any(|g| interrupted(g, &lap));
            self.longest_gap = self.longest_gap.max(still);
            self.kept.push(lap);
        }
        if n >= end {
            self.reported = true;
            let kept = std::mem::take(&mut self.kept);
            let reason = if self.missing_lap || kept.len() != COUNTED as usize {
                Some("a lap boundary was skipped")
            } else if self.missing_frames {
                Some("a scored lap had no presented frames")
            } else if self.interrupted {
                Some("a scored route gap lacks matching long presents (pause/menu or unobserved timing)")
            } else {
                None
            };
            if let Some(reason) = reason {
                lines.push(format!("bench route: downtown: no result: {reason}. Start the game again"));
            } else if let Some(all) = larp_gpu::laps::figures(&kept) {
                let first = WARM_UP + 1;
                let note = if self.longest_gap > REPORT_ROUTE_GAP {
                    format!(" route_update_gap_s={:.1}", self.longest_gap)
                } else {
                    String::new()
                };
                lines.push(format!("bench route: downtown: result of laps {first} to {end}: {all} save={save}{note}"));
            }
        }
        lines
    }
}


impl Flight {
    /// One frame of the flight.
    fn step(&mut self) -> Step<()> {
        let now = Instant::now();
        let t = now.duration_since(self.start).as_secs_f32();
        let dt = now.duration_since(self.last).as_secs_f32();
        if dt > REPORT_ROUTE_GAP {
            self.gaps.push(RouteGap { start: self.last, end: now });
        }
        self.last = now;
        let ((x, y), heading, laps) = flight_at(t);
        // Follow the ground, smoothed over time; the last height where it
        // has not streamed in yet.
        if let Some(g) = ground_z(x, y)? {
            if !g.is_finite() { return Err("nonfinite ground height".into()); }
            let alpha = 1.0 - (-dt / GROUND_SMOOTH).exp();
            self.ground = Some(self.ground.map_or(g, |h| h + (g - h) * alpha));
        }
        let z = height(self.ground);
        let p = vector(x, y, z);
        let e = self.mover;
        call(
            SET_ENTITY_COORDS_NO_OFFSET,
            &[e.0[0], e.0[1], p[0], p[1], 0, 0, 0, f(0.0)],
        )?;
        call(SET_ENTITY_HEADING, &[e.0[0], e.0[1], f(heading)])?;
        call(SET_CAM_RELATIVE, &[f(sweep(t)), f(-0.15)])?;
        if now >= self.next_sample {
            sample(now.duration_since(self.start), self.driver, e, x, y, z)?;
            self.next_sample = now + Duration::from_millis(125);
        }
        if laps != self.laps {
            self.laps = laps;
            let gaps = std::mem::take(&mut self.gaps);
            let save = SAVE.get().map_or("", String::as_str);
            let measured = larp_gpu::laps::take();
            let tick = now.duration_since(self.start).as_micros() as u64;
            tracing::info!(lap = laps, usec = tick, count = measured.raw().len(), "ASTRAL_DOWNTOWN_BOUNDARY");
            if !crate::benchprofile::story_read() {
                return Err("story provenance lost during flight".into());
            }
            if laps <= WARM_UP + COUNTED {
                self.export.push((laps, measured.raw().to_vec()));
            }
            // The last scored endpoint has already been detached before we format any raw
            // samples. The next interval, including all export work, is outside the score.
            if laps >= WARM_UP + COUNTED && !self.export.is_empty() {
                for (lap, times) in self.export.drain(..) {
                    for (i, chunk) in times.chunks(128).enumerate() {
                        let raw = chunk.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
                        tracing::info!(lap, offset = i * 128, intervals = %raw, "ASTRAL_DOWNTOWN_US");
                    }
                }
            }
            if laps == 1 && (measured.raw().is_empty() || gaps.iter().any(|g| interrupted(*g, &measured))) {
                return Err("interrupted or empty warm-up".into());
            }
            for line in self.score.lap(laps, &gaps, measured, save) {
                tracing::info!("{line}");
            }
        }
        Ok(())
    }
}



fn unpack(v:[u64;2]) -> [f32;3] {
    [f32::from_bits(v[0] as u32),f32::from_bits((v[0]>>32) as u32),f32::from_bits(v[1] as u32)]
}

fn in_driver_seat(me: Entity, vehicle: Entity) -> Step<bool> {
    let [a,b]=vehicle.0;
    Ok(call(IN_CAR,&[me.0[0],me.0[1],a,b])?[0]!=0 && Entity(call(DRIVER,&[a,b,int(-1)])?) == me)
}

fn sample(age: Duration, driver: Entity, vehicle: Entity, x:f32, y:f32, z:f32) -> Step<()> {
    let me=player()?;
    let seated=me==driver && in_driver_seat(me,vehicle)?;
    let [cx,cy,cz]=unpack(call(CAM_POS,&[])?);
    let [pitch,roll,yaw]=unpack(call(CAM_ROT,&[int(2)])?);
    let [vx,vy,vz]=unpack(call(CAR_POS,&[vehicle.0[0],vehicle.0[1],flag(false)])?);
    let hour=call(CLOCK_HOUR,&[])?[0];
    let visible=call(VISIBLE,&[])?[0]!=0;
    if ![cx,cy,cz,pitch,roll,yaw,vx,vy,vz,x,y,z].iter().all(|q|q.is_finite()) {
        return Err("invalid camera or vehicle sample".into());
    }
    tracing::info!(usec=age.as_micros() as u64, cx, cy, cz, pitch, roll, yaw, vx, vy, vz,
        x, y, z, seated, visible, hour, "ASTRAL_DOWNTOWN_VIEW");
    if !visible || !seated || hour != 12 || call(SWITCHING,&[])?[0]!=0 ||
        crate::modules::gameinput::f10_open() {
        return Err("driver, visibility, clock or focus changed".into());
    }
    Ok(())
}

#[derive(Default)]
struct Session {
    me: Entity,
    car: Entity,
}

fn run_flight(s:&mut Session, sdk:&Sdk) -> Step<()> {
    // SAFETY: scriptRegister runs this code only in a ViceHook fiber, after native discovery.
    let (game,version,spawn) = unsafe {
        ((sdk.game)(),(sdk.version)(),(sdk.feature)(c"spawnVehicle".as_ptr()))
    };
    if game!=TITLE_STAMP || spawn!=1 {
        return Err(format!("unexpected title or SDK capabilities {game:08x} {version:06x} {spawn}"));
    }
    for &(id,name) in REQUIRED {
        // SAFETY: a non-mutating SDK lookup on the script fiber.
        if unsafe { (sdk.exists)(id) }==0 { return Err(format!("unsupported native {name}")) }
    }
    tracing::info!(game,version,natives=REQUIRED.len(),"bench route: downtown: SDK and native IDs checked");
    let wait = || {
        // SAFETY: only this fiber calls the SDK's yield primitive.
        unsafe { (sdk.wait)(0) };
    };
    loop {
        if crate::benchprofile::story_read() && player()?.valid()
            && call(VISIBLE,&[])?[0]!=0 && call(SWITCHING,&[])?[0]==0 {break}
        wait();
    }
    tracing::info!("bench route: downtown: player visible, settling for 15 s");
    let started=Instant::now();
    while started.elapsed()<SETTLE {wait()}
    let me=player()?;
    if !me.valid() || call(VISIBLE,&[])?[0]==0 || call(SWITCHING,&[])?[0]!=0 {
        return Err("player unavailable after settling".into());
    }
    if !crate::benchprofile::story_read() {
        return Err("expected story was never loaded".into());
    }
    s.me=me;
    fix_time_and_weather()?;
    set_invincible(me,true)?;
    freeze(me,true)?;
    let (x,y)=CORNER;
    teleport(me,x,y,HOLD_Z)?;
    tracing::info!("bench route: downtown: waiting for the ground");
    let since=Instant::now();
    let ground=loop {
        wait();
        let v=vector(x,y,HOLD_Z-200.0);
        call(REQUEST_COLLISION_AT_COORD,&v)?;
        if let Some(z)=ground_z(x,y)? { if z.is_finite() {break z} }
        if since.elapsed()>GROUND_WAIT { return Err("ground timeout".into()) }
    };
    if player()?!=me { return Err("player changed during setup".into()); }
    teleport(me,x+3.0,y,ground+1.0)?;
    freeze(me,false)?;
    let mut car=Vehicle([0;2]);
    // SAFETY: the SDK helper owns the asynchronous task and may yield the fiber.
    // Both 16-byte structures have the ABI of the pinned Windows SDK.
    let success=unsafe { (sdk.spawn)(CAR_MODEL,Position([x,y,ground+0.5,0.0]),0.0,&mut car) };
    let mover=Entity(car.0);
    if success==0 || !mover.valid() { return Err("vehicle creation failed".into()) }
    if player()?!=me || call(SWITCHING,&[])?[0]!=0 {
        return Err("player changed during spawn".into());
    }
    s.car=mover;
    call(SET_PED_INTO_VEHICLE,&[me.0[0],me.0[1],mover.0[0],mover.0[1],int(-1)])?;
    set_invincible(mover,true)?;
    set_collision(mover,false)?;
    freeze(mover,true)?;
    let seating=Instant::now();
    loop {
        wait();
        if player()? != me || call(SWITCHING,&[])?[0]!=0 {
            return Err("player changed during seating".into());
        }
        if call(VISIBLE,&[])?[0]!=0 && in_driver_seat(me,mover)? && call(CLOCK_HOUR,&[])?[0]==12 {
            break;
        }
        if seating.elapsed()>Duration::from_secs(10) {
            return Err("driver seat, visibility or noon could not be verified".into());
        }
    }
    let save=SAVE.get().ok_or("missing copy identity")?;
    tracing::info!("bench route: downtown: start (corner {x:.0} {y:.0}, {SIDE:.0} m square, {UP:.0} m up, {SPEED:.0} m/s, a lap about 320 s, save {save})");
    let start=Instant::now();
    larp_gpu::laps::start(start);
    let mut flight=Flight{mover,driver:me,start,last:start,next_sample:start,ground:None,laps:0,gaps:Vec::new(),score:Score::default(),export:Vec::with_capacity(3)};
    loop {
        wait();
        flight.step()?;
    }
}

extern "C" fn run() {
    let Some(sdk)=SDK.get() else {return};
    let mut session=Session::default();
    let result=std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_flight(&mut session,sdk)));
    let msg=match result {
        Ok(Err(msg))=>msg,
        Ok(Ok(()))=>"route unexpectedly ended".to_owned(),
        Err(_)=>"benchmark script panicked".to_owned(),
    };
    larp_gpu::laps::stop();
    tracing::warn!("bench route: stopped: {msg}");
    if session.me.valid() {
        for e in [session.car,session.me] {
            if e.valid() {
                let _=freeze(e,false);
                let _=set_collision(e,true);
                let _=set_invincible(e,false);
            }
        }
        let _=call(PAUSE_CLOCK,&[flag(false),flag(false)]);
    }
    // Await shutdown of the disposable copy. Never advance an invalid lap.
    loop {
        // SAFETY: still on the registered script fiber.
        unsafe { (sdk.wait)(1000) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wrong_or_unverified_build_never_registers_a_script() {
        assert!(!knows_build("00"));
        assert!(install("00", "fake").is_err());
        assert!(install(RETAIL_BUILD, "missing").is_err());
    }
    #[test]
    fn vector_packing_roundtrip() {
        assert_eq!(unpack(vector(-9.0,999.99,0.125)),[-9.0,999.99,0.125]);
    }
    #[test]
    fn the_flight_goes_round_the_square() {
        let ((x, y), h, laps) = flight_at(0.0);
        assert_eq!((x, y, laps), (CORNER.0, CORNER.1, 0));
        assert!((h - -90.0).abs() < 1e-3, "east is -90 degrees, got {h}");
        let ((x, y), _, _) = flight_at(SIDE / SPEED * 1.5);
        assert!((x - (CORNER.0 + SIDE)).abs() < 0.5 && (y - (CORNER.1 + SIDE / 2.0)).abs() < 0.5);
        let ((x, y), _, laps) = flight_at(4.0 * SIDE / SPEED + 1.0);
        assert_eq!(laps, 1);
        assert!((x - (CORNER.0 + SPEED)).abs() < 0.5 && (y - CORNER.1).abs() < 0.5);
    }

    #[test]
    fn the_camera_sweeps_sixty_degrees_each_way() {
        assert!(sweep(0.0).abs() < 1e-6);
        assert!((sweep(1.5) - 60f32.to_radians()).abs() < 1e-4);
        assert!((sweep(4.5) + 60f32.to_radians()).abs() < 1e-4);
    }

    #[test]
    fn the_flight_keeps_its_height_over_low_ground() {
        assert_eq!(height(None), REFERENCE_GROUND + UP);
        assert_eq!(height(Some(-20.0)), REFERENCE_GROUND + UP);
        assert_eq!(height(Some(100.0)), 100.0 + UP);
    }

    fn a_lap() -> larp_gpu::laps::Lap {
        larp_gpu::laps::Lap::of(&[16_000, 17_000])
    }

    fn test_gap(seconds: f32) -> RouteGap {
        let start = Instant::now();
        RouteGap { start, end: start + Duration::from_secs_f32(seconds) }
    }

    #[test]
    fn the_result_is_laps_two_and_three() {
        let mut score = Score::default();
        let first = score.lap(1, &[], a_lap(), "abc");
        assert_eq!(first.len(), 1);
        assert!(first[0].starts_with("bench route: downtown: lap 1: frames=2 ") && first[0].ends_with("save=abc (warm-up, does not count)"));
        assert_eq!(score.lap(2, &[], a_lap(), "abc").len(), 1);
        let last = score.lap(3, &[], a_lap(), "abc");
        assert!(last[1].starts_with("bench route: downtown: result of laps 2 to 3: frames=4 "), "{last:?}");
        assert!(last[1].ends_with(" save=abc"));
        assert_eq!(score.lap(4, &[], a_lap(), "abc").len(), 1);
    }

    #[test]
    fn a_measured_long_frame_is_scored_and_a_gap_is_reported() {
        let mut score = Score::default();
        score.lap(1, &[test_gap(60.0)], a_lap(), "");
        let gap = test_gap(3.5);
        let lagged = larp_gpu::laps::Lap::of_timed(&[(gap.start, 16_000), (gap.end, 3_500_000)]);
        let lines = score.lap(2, &[gap], lagged, "");
        assert!(lines[0].contains("route_update_gap_s=3.5"), "{lines:?}");
        let last = score.lap(3, &[], a_lap(), "");
        assert!(last[1].contains("result of laps 2 to 3"), "{last:?}");
        assert!(last[1].contains("longest_ms=3500.0"), "{last:?}");
        assert!(last[1].contains("over_50ms=1"), "{last:?}");
        assert!(last[1].contains("route_update_gap_s=3.5"), "{last:?}");
    }

    #[test]
    fn five_fps_still_produces_a_score() {
        let mut score = Score::default();
        score.lap(1, &[], a_lap(), "");
        let slow = || larp_gpu::laps::Lap::of(&[200_000; 10]);
        score.lap(2, &[], slow(), "");
        let last = score.lap(3, &[], slow(), "");
        assert!(last[1].contains("result of laps 2 to 3"), "{last:?}");
        assert!(last[1].contains("fps=5.00 low1_fps=5.00"), "{last:?}");
    }

    #[test]
    fn a_pause_the_title_presented_through_gives_no_result() {
        // The menu's frames are short: the lap's own line shows the gap.
        for paused in [2, 3] {
            let mut score = Score::default();
            score.lap(1, &[], a_lap(), "");
            let mut last = Vec::new();
            for n in [2, 3] {
                let gaps = if n == paused { vec![test_gap(60.0)] } else { vec![] };
                last = score.lap(n, &gaps, a_lap(), "");
                assert_eq!(last[0].contains("route_update_gap_s=60.0"), n == paused, "{last:?}");
            }
            assert!(last[1].contains("no result: a scored route gap lacks matching long presents"), "{last:?}");
        }
        // A comparable long hitch outside the actual pause cannot hide it.
        let hitch = test_gap(3.5);
        let later = RouteGap { start: hitch.end + Duration::from_secs(10), end: hitch.end + Duration::from_secs_f32(13.5) };
        let lap = larp_gpu::laps::Lap::of_timed(&[(hitch.end, 3_500_000), (later.end, 16_000)]);
        assert!(!interrupted(hitch, &lap));
        assert!(interrupted(later, &lap));
        let mut score = Score::default();
        score.lap(1, &[], a_lap(), "");
        score.lap(2, &[hitch, later], lap, "");
        assert!(score.lap(3, &[], a_lap(), "")[1].contains("no result"));
        // A hang spread over two measured frames still qualifies.
        let gap = test_gap(3.5);
        let first = gap.start + Duration::from_millis(1700);
        let lap = larp_gpu::laps::Lap::of_timed(&[(first, 1_700_000), (gap.end, 1_800_000)]);
        assert!(!interrupted(gap, &lap));
        assert!(!interrupted(test_gap(REPORT_ROUTE_GAP), &a_lap()));
        // A boundary for which the long present has not yet been recorded is unverified.
        assert!(interrupted(gap, &larp_gpu::laps::Lap::of(&[3_500_000])));

        // A paused warm-up lap is not in the result.
        let mut score = Score::default();
        score.lap(1, &[test_gap(60.0)], a_lap(), "");
        score.lap(2, &[], a_lap(), "");
        let last = score.lap(3, &[], a_lap(), "");
        assert!(last[1].contains("result of laps 2 to 3"), "{last:?}");
        assert!(!last[1].contains("route_update_gap_s"), "{last:?}");
    }

    #[test]
    fn skipped_scoring_boundaries_report_incomplete_once() {
        for (before, after) in [(1, 3), (2, 4), (0, 2)] {
            let mut score = Score::default();
            for n in 1..=before {
                score.lap(n, &[], a_lap(), "");
            }
            let jumped = score.lap(after, &[test_gap(400.0)], a_lap(), "");
            assert!(jumped[0].contains("not a single lap"), "{jumped:?}");
            let final_lines = if after < WARM_UP + COUNTED {
                score.lap(after + 1, &[], a_lap(), "")
            } else {
                jumped
            };
            assert!(final_lines[1].contains("no result: a lap boundary was skipped"), "{final_lines:?}");
            assert_eq!(score.lap(5, &[], a_lap(), "").len(), 1);
        }
    }

    #[test]
    fn a_scored_lap_with_no_presents_is_incomplete() {
        let mut score = Score::default();
        score.lap(1, &[], a_lap(), "");
        score.lap(2, &[], larp_gpu::laps::Lap::default(), "");
        let last = score.lap(3, &[], a_lap(), "");
        assert!(last[1].contains("no result: a scored lap had no presented frames"), "{last:?}");
    }

    #[test]
    fn vectors_take_two_cells() {
        let v = vector(1.0, 2.0, 3.0);
        assert_eq!(v[0] as u32, 1.0f32.to_bits());
        assert_eq!((v[0] >> 32) as u32, 2.0f32.to_bits());
        assert_eq!(v[1], u64::from(3.0f32.to_bits()));
        assert_eq!(int(-1), 0xffff_ffff);
        assert_eq!(crate::native_actions::joaat("sunny"), crate::native_actions::joaat("SUNNY"));
    }


}
