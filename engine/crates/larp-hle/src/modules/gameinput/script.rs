//! Scripted gamepad input, `LARP_INPUT_SCRIPT=<path>`: timed steps that
//! press host pad slot 0's buttons, sticks and triggers, for runs nobody
//! plays. Slot 0 is then always connected: the script's state on top of the
//! host pad there (buttons added, a stick or trigger the script sets taking
//! its value), or the script's alone with none there. The steps run in the
//! poll thread, so a reading is made per change of the merged state.
//!
//! One step a line, `#` starts a comment:
//!
//! ```text
//! <when> <what>
//! <when>: <seconds>s since the process started | f<frame> (frames begun)
//! <what>: press <button> [<ms>]   down, held <ms> (150), up
//!         down <button> | up <button>
//!         stick <l|r> <x> <y>     -1 to 1, up positive; held until the
//!                                 next; 0 0 hands it back to the host
//!         trigger <l|r> <v>       0 to 1; 0 hands it back to the host
//! ```
//!
//! Buttons: A, B, X, Y, MENU, VIEW, UP, DOWN, LEFT, RIGHT, LEFT_SHOULDER,
//! RIGHT_SHOULDER, LEFT_STICK, RIGHT_STICK (any case). Each step happens
//! once, at the first poll at or after its moment; steps due at the same
//! poll happen in file order. A bad line refuses the whole script.

use std::fmt;
use std::time::{Duration, Instant};

use super::{
    A, B, DOWN, LEFT, LEFT_SHOULDER, LEFT_STICK, MENU, PadState, RIGHT, RIGHT_SHOULDER,
    RIGHT_STICK, Source, UP, VIEW, X, Y,
};

const BUTTONS: [(&str, u32); 14] = [
    ("A", A),
    ("B", B),
    ("X", X),
    ("Y", Y),
    ("MENU", MENU),
    ("VIEW", VIEW),
    ("UP", UP),
    ("DOWN", DOWN),
    ("LEFT", LEFT),
    ("RIGHT", RIGHT),
    ("LEFT_SHOULDER", LEFT_SHOULDER),
    ("RIGHT_SHOULDER", RIGHT_SHOULDER),
    ("LEFT_STICK", LEFT_STICK),
    ("RIGHT_STICK", RIGHT_STICK),
];

const PRESS: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, Debug, PartialEq)]
enum When {
    Seconds(Duration),
    Frame(u64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    Press(u32, Duration),
    Down(u32),
    Up(u32),
    /// Left (0) or right (1), x, y.
    Stick(usize, f32, f32),
    Trigger(usize, f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Step {
    when: When,
    what: What,
}

fn button_name(bit: u32) -> &'static str {
    BUTTONS.iter().find(|b| b.1 == bit).map_or("?", |b| b.0)
}

fn side_name(side: usize) -> &'static str {
    if side == 0 { "l" } else { "r" }
}

impl fmt::Display for What {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            What::Press(b, held) => write!(f, "press {} {} ms", button_name(b), held.as_millis()),
            What::Down(b) => write!(f, "down {}", button_name(b)),
            What::Up(b) => write!(f, "up {}", button_name(b)),
            What::Stick(s, x, y) => write!(f, "stick {} {x} {y}", side_name(s)),
            What::Trigger(s, v) => write!(f, "trigger {} {v}", side_name(s)),
        }
    }
}

fn when(word: &str) -> Result<When, String> {
    if let Some(frame) = word.strip_prefix('f') {
        frame
            .parse()
            .map(When::Frame)
            .map_err(|_| format!("bad frame `{word}`"))
    } else if let Some(seconds) = word.strip_suffix('s') {
        seconds
            .parse::<f64>()
            .ok()
            .filter(|s| *s >= 0.0)
            .and_then(|s| Duration::try_from_secs_f64(s).ok())
            .map(When::Seconds)
            .ok_or_else(|| format!("bad time `{word}`"))
    } else {
        Err(format!("`{word}` is no time (`<seconds>s` or `f<frame>`)"))
    }
}

fn button(word: &str) -> Result<u32, String> {
    BUTTONS
        .iter()
        .find(|b| b.0.eq_ignore_ascii_case(word))
        .map(|b| b.1)
        .ok_or_else(|| format!("unknown button `{word}`"))
}

fn side(word: &str) -> Result<usize, String> {
    match word {
        "l" | "L" => Ok(0),
        "r" | "R" => Ok(1),
        _ => Err(format!("`{word}` is neither l nor r")),
    }
}

fn level(word: &str, low: f32) -> Result<f32, String> {
    word.parse::<f32>()
        .ok()
        .filter(|v| (low..=1.0).contains(v))
        .ok_or_else(|| format!("`{word}` is not a number from {low} to 1"))
}

fn what(words: &[&str]) -> Result<What, String> {
    Ok(match words {
        ["press", b] => What::Press(button(b)?, PRESS),
        ["press", b, ms] => {
            let ms = ms
                .parse::<u64>()
                .ok()
                .filter(|&ms| ms > 0)
                .ok_or_else(|| format!("`{ms}` is no hold in milliseconds"))?;
            What::Press(button(b)?, Duration::from_millis(ms))
        }
        ["down", b] => What::Down(button(b)?),
        ["up", b] => What::Up(button(b)?),
        ["stick", s, x, y] => What::Stick(side(s)?, level(x, -1.0)?, level(y, -1.0)?),
        ["trigger", s, v] => What::Trigger(side(s)?, level(v, 0.0)?),
        _ => return Err("not a step (press, down, up, stick, trigger)".into()),
    })
}

/// The steps of a script, or the first bad line (from 1) and what is wrong.
fn parse(text: &str) -> Result<Vec<Step>, (usize, String)> {
    let mut steps = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or_default();
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some((first, rest)) = words.split_first() else {
            continue;
        };
        let step = when(first).and_then(|when| what(rest).map(|what| Step { when, what }));
        steps.push(step.map_err(|e| (i + 1, e))?);
    }
    Ok(steps)
}

/// Opt-in lab clock. Keep startup presses on process time. Once the requested
/// boundary is reached, only count time when the title can accept movement.
/// Frame-based steps keep their original meaning.
struct RouteClock {
    start: Option<Duration>,
    roam: Option<super::roam::Roam>,
    elapsed: Duration,
    previous: Duration,
    next_report: Duration,
    in_world: bool,
    timed_ordered: bool,
}

impl RouteClock {
    fn new(steps: &[Step]) -> Option<Self> {
        if std::env::var("ASTRAL_ROUTE").as_deref() != Ok("1") {
            return None;
        }
        let roam = super::roam::Roam::new();
        let start = std::env::var("ASTRAL_ROUTE_START").ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
            .map(|s| Duration::from_secs(u64::from(s)))
            .or_else(|| roam.as_ref().map(|_| Duration::ZERO));
        let timed_ordered = steps.iter().all(|s| matches!(s.when, When::Seconds(_)))
            && steps.windows(2).all(|pair| {
                matches!((pair[0].when, pair[1].when), (When::Seconds(a), When::Seconds(b)) if a <= b)
            });
        tracing::info!(?start, timed_ordered, "astral route enabled");
        Some(Self {
            start, roam, timed_ordered, elapsed: Duration::ZERO, previous: Duration::ZERO,
            next_report: Duration::ZERO, in_world: false,
        })
    }

    fn tick(&mut self, age: Duration, in_world: bool) -> Duration {
        self.elapsed = match self.start {
            Some(start) if age >= start => {
                let delta = age.saturating_sub(self.previous.max(start));
                let active = if in_world && self.in_world { delta } else { Duration::ZERO };
                self.elapsed.max(start).saturating_add(active)
            }
            _ => age,
        };
        self.previous = age;
        self.in_world = in_world;
        self.elapsed
    }
}

#[test]
fn route_clock_counts_only_consecutive_active_polls_after_start() {
    let s = Duration::from_secs;
    let mut route = RouteClock {
        start: Some(s(70)),
        roam: None,
        elapsed: Duration::ZERO,
        previous: Duration::ZERO,
        next_report: Duration::ZERO,
        in_world: false,
        timed_ordered: true,
    };
    // Startup still reaches the menu during loading.
    assert_eq!(route.tick(s(14), false), s(14));
    assert_eq!(route.tick(s(75), false), s(70));
    assert_eq!(route.tick(s(80), true), s(70));
    assert_eq!(route.tick(s(91), true), s(81));
    // Focus, F10, or leaving the world suspends the clock, including the
    // interval ending on the first active poll after the interruption.
    assert_eq!(route.tick(s(95), false), s(81));
    assert_eq!(route.tick(s(121), true), s(81));
    assert_eq!(route.tick(s(123), true), s(83));
}

/// The host's input with the script's pad on host slot 0.
struct Scripted {
    host: Box<dyn Source>,
    started: Instant,
    route: Option<RouteClock>,
    /// Steps still to happen, in file order.
    pending: Vec<Step>,
    buttons: u32,
    /// A press's release: when, and the button.
    releases: Vec<(Instant, u32)>,
    sticks: [Option<(f32, f32)>; 2],
    triggers: [Option<f32>; 2],
}

impl Scripted {
    /// Brings the script up to now: releases first, so a press made in this
    /// poll is seen down by at least one reading.
    fn advance(&mut self, now: Instant, elapsed: Duration) {
        let buttons = &mut self.buttons;
        self.releases.retain(|&(at, bit)| {
            let due = at <= now;
            if due {
                *buttons &= !bit;
            }
            !due
        });
        if self.pending.is_empty() {
            return;
        }
        // Long lab routes can have thousands of steps. Avoid partitioning the
        // entire remaining array on every poll before the next timed event.
        if self.route.as_ref().is_some_and(|r| r.timed_ordered)
            && matches!(self.pending[0].when, When::Seconds(at) if at > elapsed) {
            return;
        }
        let frame = larp_gpu::frame::current();
        let due = |s: &Step| match s.when {
            When::Seconds(at) => elapsed >= at,
            When::Frame(at) => frame >= at,
        };
        let (due, left): (Vec<Step>, Vec<Step>) =
            std::mem::take(&mut self.pending).into_iter().partition(due);
        self.pending = left;
        for step in due {
            tracing::debug!(
                "input script: frame {frame}, {:.1} s: {}",
                elapsed.as_secs_f64(),
                step.what
            );
            match step.what {
                What::Press(bit, held) => {
                    self.buttons |= bit;
                    self.releases.push((now + held, bit));
                }
                What::Down(bit) => self.buttons |= bit,
                What::Up(bit) => self.buttons &= !bit,
                What::Stick(s, x, y) => self.sticks[s] = (x != 0.0 || y != 0.0).then_some((x, y)),
                What::Trigger(s, v) => self.triggers[s] = (v != 0.0).then_some(v),
            }
        }
    }

    /// The host pad with the script's state on top.
    fn over(&self, pad: PadState) -> PadState {
        let [(left_x, left_y), (right_x, right_y)] = [
            self.sticks[0].unwrap_or((pad.left_x, pad.left_y)),
            self.sticks[1].unwrap_or((pad.right_x, pad.right_y)),
        ];
        PadState {
            buttons: pad.buttons | self.buttons,
            left_trigger: self.triggers[0].unwrap_or(pad.left_trigger),
            right_trigger: self.triggers[1].unwrap_or(pad.right_trigger),
            left_x,
            left_y,
            right_x,
            right_y,
        }
    }
}

impl Source for Scripted {
    fn pad(&mut self, slot: usize) -> Option<(PadState, u32)> {
        self.host.pad(slot)
    }
    fn pad_is_playstation(&self, slot: usize) -> bool {
        self.host.pad_is_playstation(slot)
    }
    fn apply_script(&mut self, slot_zero: &mut Option<PadState>) -> bool {
        let now = Instant::now();
        let age = now.saturating_duration_since(self.started);
        let focused = self.route.as_ref().is_none_or(|r| {
            r.roam.is_none() || (super::host::focused() && !super::f10_open())
        });
        let elapsed = self.route.as_mut().map_or(age, |r| r.tick(age, focused && crate::vehicle::in_world()));
        self.advance(now, elapsed);
        let host = slot_zero.unwrap_or_default();
        let mut pad = self.over(host);
        let mut script_b = self.buttons & B != 0;
        if let Some(route) = &mut self.route {
            let in_world = route.in_world;
            let report = age >= route.next_report;
            let driving_input = self.triggers.iter().any(Option::is_some);
            let seat = if in_world && (route.roam.is_some() || driving_input || report) {
                crate::vehicle::seat()
            } else {
                crate::vehicle::Seat::None
            };
            // Preserve real host input. Scripted brake or throttle can never
            // be applied on foot, or while navigating a menu.
            if !in_world {
                pad = PadState { buttons: pad.buttons, ..host };
            } else if driving_input && seat != crate::vehicle::Seat::Driver {
                pad.left_trigger = host.left_trigger;
                pad.right_trigger = host.right_trigger;
            }
            if in_world && route.start.is_some_and(|start| elapsed < start) {
                pad.buttons = host.buttons;
                script_b = false;
            }
            if let Some(roam) = &mut route.roam {
                use super::roam::Mode;
                let startup = route.start.is_some_and(|start| elapsed < start);
                let mode = Mode::select(focused, in_world, startup, seat);
                // Start a recovery only for sustained scripted movement. A
                // real controller or a camera-only script cannot arm one.
                let intent = match mode {
                    Mode::Car => self.triggers[1].is_some_and(|rt| rt >= 0.2),
                    Mode::Foot => self.sticks[0].is_some_and(|(x, y)| x * x + y * y >= 0.16),
                    _ => false,
                };
                let active = !self.pending.is_empty();
                let overlay = roam.overlay(now, mode, active, intent, host);
                pad = mode.filter(overlay.unwrap_or(pad), host);
                // F10 handles script Back separately from physical B, even on overlap.
                script_b &= mode == Mode::Car && overlay.is_none();
                if report {
                    tracing::info!(
                        route_ms = elapsed.as_millis() as u64, focused, ?mode,
                        recovering = overlay.is_some(), starts = roam.starts, "astral roam"
                    );
                }
            }
            if report {
                route.next_report = age + Duration::from_secs(1);
                tracing::info!(
                    age_ms = age.as_millis() as u64, route_ms = elapsed.as_millis() as u64,
                    frame = larp_gpu::frame::current(), in_world, ?seat,
                    lt = pad.left_trigger, rt = pad.right_trigger, lx = pad.left_x,
                    ly = pad.left_y, rx = pad.right_x, ry = pad.right_y,
                    remaining = self.pending.len(), "astral route"
                );
            }
        }
        *slot_zero = Some(pad);
        script_b
    }
    fn keys(&mut self) -> Vec<super::KeyState> {
        self.host.keys()
    }
    fn rumbler(&self) -> super::Rumbler {
        self.host.rumbler()
    }
}

/// When the process was created; the script's seconds count from it.
fn process_start() -> Instant {
    use std::time::{SystemTime, UNIX_EPOCH};
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: our own process and four valid out pointers.
    let ok = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    };
    let now = Instant::now();
    // FILETIME: 100 ns units since 1601, 11,644,473,600 s before 1970.
    let created = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
    let created = Duration::from_nanos(created.saturating_mul(100));
    let since_1601 = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        + Duration::from_secs(11_644_473_600);
    let start = since_1601
        .checked_sub(created)
        .filter(|_| ok != 0 && created != Duration::ZERO)
        .and_then(|age| now.checked_sub(age));
    match start {
        Some(start) => start,
        None => {
            tracing::warn!("input script: no process start time; seconds count from now");
            now
        }
    }
}

/// The host's input, with the script `LARP_INPUT_SCRIPT` names played on
/// slot 0; the host's alone when it is unset, unreadable or has a bad line.
pub(super) fn wrap(host: Box<dyn Source>) -> Box<dyn Source> {
    let Some(path) = std::env::var_os("LARP_INPUT_SCRIPT").filter(|p| !p.is_empty()) else {
        return host;
    };
    let path = std::path::PathBuf::from(path);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) => {
            tracing::warn!(path = %path.display(), %e, "input script: not read, none is played");
            return host;
        }
    };
    match parse(&text) {
        Ok(steps) => {
            let started = process_start();
            tracing::info!(
                path = %path.display(),
                steps = steps.len(),
                process_age_s = format_args!("{:.1}", started.elapsed().as_secs_f64()),
                "input script: played on pad slot 0, which is connected from now on"
            );
            Box::new(Scripted {
                host,
                started,
                route: RouteClock::new(&steps),
                pending: steps,
                buttons: 0,
                releases: Vec::new(),
                sticks: [None; 2],
                triggers: [None; 2],
            })
        }
        Err((line, e)) => {
            tracing::warn!(path = %path.display(), line, "input script: refused, none is played: {e}");
            host
        }
    }
}
