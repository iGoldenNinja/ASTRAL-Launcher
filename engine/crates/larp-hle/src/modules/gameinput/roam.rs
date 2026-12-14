//! Optional intervention on top of a scripted lab route. Only this poller
//! owns the route state. The render thread publishes one camera sample a
//! second via the existing telemetry hook and never waits for the poller.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::{A, PadState};
use crate::vehicle::Seat;

type Sample = (Instant, [f32; 3]);
static CAMERA: OnceLock<Mutex<Option<Sample>>> = OnceLock::new();

/// Called with the existing ASTRAL_ROUTE viewport sample.
pub fn roam_camera(xyz: [f32; 3]) {
    if let Some(camera) = CAMERA.get()
        && let Ok(mut sample) = camera.try_lock()
    {
        *sample = Some((Instant::now(), xyz));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Idle,
    Startup,
    Car,
    Foot,
}

impl Mode {
    pub(super) fn select(focused: bool, in_world: bool, startup: bool, seat: Seat) -> Self {
        match (focused, in_world, startup, seat) {
            (true, false, true, _) => Self::Startup,
            (true, true, false, Seat::Driver) => Self::Car,
            (true, true, false, Seat::None) => Self::Foot,
            _ => Self::Idle,
        }
    }

    /// Final gate after script and recovery. Never manufacture buttons or
    /// trigger input for a walker. Keep all physical host input available.
    pub(super) fn filter(self, pad: PadState, host: PadState) -> PadState {
        match self {
            Self::Car => pad,
            Self::Foot => PadState {
                buttons: host.buttons, left_trigger: host.left_trigger, right_trigger: host.right_trigger, ..pad
            },
            Self::Startup => PadState { buttons: host.buttons | (pad.buttons & A), ..host },
            Self::Idle => host,
        }
    }
}

#[derive(Default)]
pub(super) struct Roam {
    armed: Option<(Mode, Instant)>,
    anchor: Option<Sample>,
    recovery: Option<Instant>,
    next_check: Option<Instant>,
    pub(super) starts: u32,
}

impl Roam {
    /// Created only from a successfully parsed script with ASTRAL_ROUTE=1.
    pub(super) fn new() -> Option<Self> {
        if std::env::var("ASTRAL_ROAM").as_deref() != Ok("1") {
            return None;
        }
        CAMERA.get_or_init(|| Mutex::new(None));
        tracing::info!("astral roam enabled");
        Some(Self::default())
    }

    pub(super) fn overlay(
        &mut self, now: Instant, mode: Mode, active: bool, intent: bool, host: PadState,
    ) -> Option<PadState> {
        if !active || !matches!(mode, Mode::Car | Mode::Foot)
            || self.armed.is_some_and(|(prior, _)| prior != mode)
            || (!intent && self.recovery.is_none())
        {
            self.disarm();
            return None;
        }
        let (_, since) = *self.armed.get_or_insert((mode, now));
        if self.next_check.is_none_or(|next| now >= next) {
            self.next_check = Some(now + Duration::from_millis(400));
            let sample = CAMERA.get().and_then(|camera| camera.try_lock().ok().and_then(|s| *s));
            self.observe(now, mode, since, sample);
        }
        let age_ms = now.saturating_duration_since(self.recovery?).as_millis();
        let pad = maneuver(mode, self.starts, age_ms, host);
        if pad.is_none() {
            self.disarm();
        }
        pad
    }

    fn disarm(&mut self) {
        self.armed = None;
        self.anchor = None;
        self.recovery = None;
        self.next_check = None;
    }

    fn observe(&mut self, now: Instant, mode: Mode, since: Instant, sample: Option<Sample>) {
        let Some((at, xyz)) = sample.filter(|(at, xyz)| {
            *at >= since && now.saturating_duration_since(*at) <= Duration::from_millis(2400)
                && xyz.iter().all(|v| v.is_finite())
        }) else {
            self.anchor = None;
            self.recovery = None;
            return;
        };
        if self.recovery.is_some() {
            return;
        }
        let (base, origin) = *self.anchor.get_or_insert((at, xyz));
        let distance_sq: f32 = xyz.into_iter().zip(origin).map(|(a, b)| (a - b) * (a - b)).sum();
        let radius = if mode == Mode::Car { 21.0 } else { 8.0 };
        if distance_sq > radius * radius {
            self.anchor = Some((at, xyz));
        } else if at.saturating_duration_since(base) >= Duration::from_secs(12) {
            self.starts += 1;
            self.recovery = Some(now);
            tracing::info!(
                ?mode, starts = self.starts, x = xyz[0], y = xyz[1], z = xyz[2],
                span = distance_sq.sqrt(), "astral roam recovery"
            );
        }
    }
}

/// Alternate steering and vary the reverse length and exit angle. Motion
/// is bounded even if the position never changes. No entry or action keys.
fn maneuver(mode: Mode, n: u32, ms: u128, host: PadState) -> Option<PadState> {
    let turn = if n % 2 == 1 { 1.0 } else { -1.0 };
    let mut pad = host;
    match mode {
        Mode::Car => {
            let reverse = [3600, 2350, 3000][n as usize % 3];
            if ms < reverse {
                pad.left_trigger = 0.79;
                pad.left_x = if ms < 550 { 0.0 } else { -turn * 0.82 };
            } else if ms < reverse + 250 {
                pad.left_x = turn * 0.75;
            } else if ms < reverse + 4100 {
                pad.right_trigger = 0.76;
                pad.left_x = if ms < reverse + 2050 { turn * 0.88 } else { 0.0 };
            } else {
                return None;
            }
        }
        Mode::Foot => {
            let (x, y, look) = match ms {
                0..1500 => (turn * 0.38, -0.84, 0.0),
                1500..3100 => (turn * 0.89, 0.1, turn * 0.58),
                3100..5800 => (turn * 0.22, 0.89, 0.0),
                _ => return None,
            };
            pad.left_x = x;
            pad.left_y = y;
            pad.right_x = look;
        }
        _ => return None,
    }
    Some(pad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_script_and_recovery_on_each_poll() {
        let host = PadState { buttons: super::super::B, left_trigger: 0.1, ..PadState::default() };
        let input = PadState { buttons: A | super::super::Y, right_trigger: 0.8, left_y: 0.75, ..PadState::default() };
        assert_eq!(Mode::select(false, true, false, Seat::Driver), Mode::Idle);
        assert_eq!(Mode::select(true, false, false, Seat::Driver), Mode::Idle);
        assert_eq!(Mode::select(true, true, true, Seat::None), Mode::Idle);
        assert_eq!(Mode::select(true, false, true, Seat::None).filter(input, host).buttons, A | host.buttons);
        for seat in [Seat::Passenger, Seat::BoatDriver, Seat::AircraftPilot] {
            assert_eq!(Mode::select(true, true, false, seat).filter(input, host), host);
        }
        assert_eq!(Mode::select(true, true, false, Seat::Driver).filter(input, host), input);
        assert_eq!(Mode::select(true, true, false, Seat::None).filter(input, host),
                   PadState { left_y: 0.75, ..host });
    }

    #[test]
    fn fresh_sustained_local_motion_required() {
        let t = Instant::now();
        let mut r = Roam::default();
        for i in 0..=24 {
            let at = t + Duration::from_secs(i);
            let xyz = [0.0, 0.0, if i < 12 { 10.0 } else { 32.0 }];
            r.observe(at, Mode::Car, t, Some((at, xyz)));
            assert_eq!(r.starts, u32::from(i == 24));
        }
        let at = t + Duration::from_secs(25);
        r.observe(at, Mode::Car, t, Some((at, [0.0; 3])));
        assert_eq!(r.starts, 1);
        r.observe(at + Duration::from_secs(3), Mode::Car, t, Some((at, [0.0; 3])));
        assert!(r.recovery.is_none() && r.anchor.is_none());
        r.observe(at, Mode::Foot, at, Some((at, [f32::NAN; 3])));
        assert!(r.anchor.is_none());
    }

    #[test]
    fn no_stale_recovery_after_mode_change_or_script_end() {
        let t = Instant::now();
        for (mode, active) in [(Mode::Idle, true), (Mode::Foot, true), (Mode::Car, false)] {
            let mut r = Roam { armed: Some((Mode::Car, t)), recovery: Some(t), starts: 1, ..Roam::default() };
            assert_eq!(r.overlay(t, mode, active, true, PadState::default()), None);
            assert!(r.recovery.is_none() && r.armed.is_none());
            assert_eq!(r.starts, 1);
        }
    }

    #[test]
    fn bounded_alternating_maneuvers_are_seat_specific() {
        let host = PadState::default();
        for n in 1..=6 {
            let backwards = maneuver(Mode::Car, n, 1000, host).unwrap();
            let forwards = maneuver(Mode::Car, n, 4100, host).unwrap();
            assert!(backwards.left_trigger > 0.0 && forwards.right_trigger > 0.0);
            assert!(backwards.left_x * forwards.left_x < 0.0);
            assert!(backwards.left_x * maneuver(Mode::Car, n + 1, 1000, host).unwrap().left_x < 0.0);
            assert!(maneuver(Mode::Car, n, 7700, host).is_none());
            for ms in [0, 1600, 3200, 5799] {
                let foot = maneuver(Mode::Foot, n, ms, host).unwrap();
                assert_eq!((foot.buttons, foot.left_trigger, foot.right_trigger), (0, 0.0, 0.0));
            }
            assert!(maneuver(Mode::Foot, n, 5800, host).is_none());
        }
    }
}
