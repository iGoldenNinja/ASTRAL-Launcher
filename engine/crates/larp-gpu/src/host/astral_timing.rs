//! ASTRAL_TIMING=1 logs title presents in the meter's native order.
//! Schema v1 uses raw window totals. Divide phase totals by frames and use
//! intervals * 1_000_000 / interval_us for base FPS. The first present has
//! no predecessor. Phase counters overlap across threads and nested work.

use std::fmt;
use std::sync::OnceLock;
use std::sync::atomic::Ordering;

use super::{
    CARD_CLOCK_US, HITCH_DLSSFG, HITCH_FRAME_WAIT, HITCH_GPU_WAIT, HITCH_HEAPFEED,
    HITCH_PREP, HITCH_PRE_PREP, HITCH_PRESENT, HITCH_PSO_WAIT, HITCH_REFLEX, HITCH_THIN_WAIT, HOST,
};

const VERSION: u32 = 1;
// Keep each line below 1.6 KiB even for 10-digit microsecond values.
const CHUNK: usize = 128;

pub(super) fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("ASTRAL_TIMING").is_some_and(|v| v == "1"))
}

/// Only the opt-in meter allocates these totals. Read the existing counters
/// as the meter drains them, without more timestamps or atomic operations.
#[derive(Default)]
pub(super) struct Window {
    sequence: u64,
    draws: u64,
    phase_us: [u64; 10],
    card_us: [u64; 6],
}

impl Window {
    pub(super) fn frame(&mut self, draws: u64, phase_us: [u64; 10]) {
        self.draws += draws;
        for (sum, sample) in self.phase_us.iter_mut().zip(phase_us) {
            *sum += sample;
        }
    }

    pub(super) fn card(&mut self, card_us: [u64; 6]) {
        for (sum, sample) in self.card_us.iter_mut().zip(card_us) {
            *sum += sample;
        }
    }

    #[cold]
    pub(super) fn report(&mut self, frames: u64, times: &[u32], partial: bool) {
        if frames == 0 {
            return;
        }
        let window = self.sequence + 1;
        let intervals = times.len();
        let interval_us = times.iter().copied().map(u64::from).sum::<u64>();
        let draws = self.draws;
        let h = &self.phase_us;
        // Queue-clock deltas describe the layer's own fences. They are
        // estimates of work available to the GPU, including queued work.
        let [idle, behind, stood, both, graphics, compute] = self.card_us;
        tracing::info!(
            "ASTRAL_TIMING v={VERSION} window={window} partial={} frames={frames} \
             intervals={intervals} interval_us={interval_us} draws={draws} \
             prep_us={} gpu_wait_us={} thin_wait_us={} pre_prep_us={} present_us={} \
             dlssfg_us={} reflex_us={} frame_wait_us={} heapfeed_us={} pso_wait_us={} \
             queues_idle_us={idle} idle_during_submit_us={behind} submitter_wait_us={stood} \
             queues_ready_us={both} graphics_wait_us={graphics} compute_wait_us={compute}",
            u8::from(partial),
            h[HITCH_PREP], h[HITCH_GPU_WAIT], h[HITCH_THIN_WAIT], h[HITCH_PRE_PREP],
            h[HITCH_PRESENT], h[HITCH_DLSSFG], h[HITCH_REFLEX], h[HITCH_FRAME_WAIT],
            h[HITCH_HEAPFEED], h[HITCH_PSO_WAIT],
        );
        for (index, chunk) in times.chunks(CHUNK).enumerate() {
            tracing::info!(
                "ASTRAL_INTERVALS v={VERSION} window={window} start={} us={}",
                index * CHUNK,
                Intervals(chunk),
            );
        }
        *self = Self { sequence: window, ..Self::default() };
    }
}

/// Stream comma-separated decimal values into the existing log buffer.
struct Intervals<'a>(&'a [u32]);

impl fmt::Display for Intervals<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, us) in self.0.iter().enumerate() {
            if i != 0 {
                f.write_str(",")?;
            }
            write!(f, "{us}")?;
        }
        Ok(())
    }
}

/// Best-effort final partial window from the existing exit path. The game
/// terminates without dropping the global presenter. Never create a device,
/// wait for the GPU, or hold its presenter mutex while writing this report.
pub(crate) fn finish() {
    if !enabled() {
        return;
    }
    let Some(host) = HOST.get().and_then(|result| result.as_ref().ok()) else {
        return;
    };
    let Ok(mut presenter) = host.presenter.try_lock() else {
        tracing::warn!("ASTRAL_TIMING_END v={VERSION} skipped=presenter_busy");
        return;
    };
    let Some(p) = presenter.as_mut() else {
        return;
    };
    let meter = &mut p.meter;
    let Some(mut timing) = meter.timing.take() else {
        return;
    };
    let frames = meter.report_frames + u64::from(meter.frames);
    let times = std::mem::take(&mut meter.intervals);
    timing.card(CARD_CLOCK_US.each_ref().map(|c| c.load(Ordering::Relaxed)));
    drop(presenter);
    timing.report(frames, &times, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unequal_samples_keep_totals_and_reset_only_after_reporting() {
        let mut meter = Window::default();
        let mut frames = 0;
        for n in [31, 28, 35, 32, 29] {
            for _ in 0..n {
                meter.frame(6100, [360; 10]);
                frames += 1;
            }
            meter.card([n * 510; 6]);
        }
        assert_eq!(frames, 155);
        assert_eq!(meter.draws, 6100 * frames);
        assert_eq!(meter.phase_us, [360 * frames; 10]);
        assert_eq!(meter.card_us, [510 * frames; 6]);
        // The first present has no interval. Test a stall and chunk boundary.
        let mut times = vec![30_000; frames as usize - 1];
        times[128] = 1_996_500;
        meter.report(frames, &times, false);
        assert_eq!(meter.sequence, 1);
        assert_eq!((meter.draws, meter.phase_us, meter.card_us), (0, [0; 10], [0; 6]));
        meter.frame(2800, [12; 10]);
        meter.report(1, &[16_666], true);
        meter.report(0, &[], true);
        assert_eq!(meter.sequence, 2);
    }

    #[test]
    fn interval_text_preserves_order_repeats_and_long_frames() {
        let mut times = vec![30_000; CHUNK - 1];
        times.extend([0, 4_982_100, 1, 13, 13, u32::MAX]);
        let mut decoded = Vec::new();
        for (index, chunk) in times.chunks(CHUNK).enumerate() {
            assert_eq!(decoded.len(), index * CHUNK);
            let text = Intervals(chunk).to_string();
            decoded.extend(text.split(',').map(|v| v.parse::<u32>().unwrap()));
        }
        assert_eq!(decoded, times);
    }
}
