//! Native title frames from the host meter, independent of swap-chain
//! presents and frame generation. One bounded update per reporting interval.
use std::{sync::Mutex, time::Duration};

#[derive(Clone, Copy, Default)]
struct Sample {
    frames: u32,
    seconds: f64,
}

// The meter closes each bucket after at least one second. Sixty buckets
// cover every selectable window. The session total uses constant space.
#[derive(Default)]
struct History {
    recent: std::collections::VecDeque<Sample>,
    frames: u64,
    seconds: f64,
}

impl History {
    fn push(&mut self, frames: u32, elapsed: Duration) {
        let seconds = elapsed.as_secs_f64();
        if seconds == 0.0 { return; }
        if self.recent.len() == 60 { self.recent.pop_front(); }
        self.recent.push_back(Sample { frames, seconds });
        self.frames = self.frames.saturating_add(u64::from(frames));
        self.seconds += seconds;
    }

    fn rate(&self, window: u32) -> Option<f32> {
        if self.seconds == 0.0 { return None; }
        if window == 0 { return Some((self.frames as f64 / self.seconds) as f32); }
        let mut seconds = 0.0;
        let mut frames = 0.0;
        for sample in self.recent.iter().rev() {
            // Pro-rate only the oldest, partially covered one-second bucket.
            let used = sample.seconds.min(f64::from(window) - seconds);
            frames += f64::from(sample.frames) * (used / sample.seconds);
            seconds += used;
            if seconds >= f64::from(window) { break; }
        }
        (seconds > 0.0).then(|| (frames / seconds) as f32)
    }
}

static HISTORY: std::sync::LazyLock<Mutex<History>> = std::sync::LazyLock::new(|| Mutex::new(History::default()));

pub(super) fn record(frames: u32, elapsed: Duration) {
    HISTORY.lock().unwrap_or_else(|e| e.into_inner()).push(frames, elapsed);
}
pub(super) fn read(window: u32) -> Option<f32> {
    HISTORY.lock().unwrap_or_else(|e| e.into_inner()).rate(window)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_average_weights_elapsed_time_and_ignores_generated_presents() {
        let mut h = History::default();
        assert_eq!(h.rate(30), None);
        h.push(99, Duration::ZERO);
        h.push(60, Duration::from_secs(1));
        h.push(60, Duration::from_secs(2));
        assert_eq!(h.rate(0), Some(40.0));
        assert_eq!(h.rate(30), Some(40.0));
        assert_eq!(h.rate(2), Some(30.0));
        h.push(0, Duration::from_secs(1));
        assert_eq!(h.rate(1), Some(0.0));
        assert_eq!(h.rate(2), Some(15.0));
    }
    #[test]
    fn history_is_bounded_and_switches_windows_without_losing_the_session() {
        let mut h = History::default();
        for n in 0..120 {
            h.push(if n < 60 { 30 } else if n < 110 { 42 } else { 60 }, Duration::from_secs(1));
        }
        assert_eq!(h.recent.len(),60);
        assert_eq!(h.rate(10),Some(60.0));
        assert_eq!(h.rate(30),Some(48.0));
        assert_eq!(h.rate(60),Some(45.0));
        assert_eq!(h.rate(0),Some(37.5));
        h.push(10,Duration::from_secs(20));
        assert_eq!(h.rate(10),Some(0.5));
    }
}
