//! ASTRAL mitigation for the NVIDIA SetPipelineState failure on indirect draws.
//! Neither mode controls D3D12 or driver background work.
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::*};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BindKind {
    Compute,
    Direct,
    IndirectDraw,
    IndirectMesh,
}

const OFF: u8 = 0;
const FIRST: u8 = 1;
const CROSS: u8 = 2;
static MODE: AtomicU8 = AtomicU8::new(OFF);
static GATE: RwLock<()> = RwLock::new(());
static DRAWS: AtomicU64 = AtomicU64::new(0);
static MESHES: AtomicU64 = AtomicU64::new(0);
static WRITES: AtomicU64 = AtomicU64::new(0);
static CONTENDED: AtomicU64 = AtomicU64::new(0);
static WAIT_NS: AtomicU64 = AtomicU64::new(0);
static MAX_NS: AtomicU64 = AtomicU64::new(0);

fn select(nvidia: bool, option: Option<&str>) -> u8 {
    match (nvidia, option) {
        (true, None | Some("first")) => FIRST,
        (true, Some("cross")) => CROSS,
        _ => OFF,
    }
}

pub(crate) fn configure(nvidia: bool) {
    let option = std::env::var("VODKA_NV_INDIRECT_GUARD").ok();
    let mode = select(nvidia, option.as_deref());
    MODE.store(mode, Relaxed);
    tracing::info!(mode, nvidia, "indirect PSO guard (0 off, 1 first, 2 cross)");
}

#[inline]
pub(crate) fn bind(kind: BindKind, used: &AtomicBool, call: impl FnOnce()) {
    if matches!(kind, BindKind::Direct | BindKind::Compute) {
        return call();
    }
    let mode = MODE.load(Relaxed);
    if mode == OFF {
        return call();
    }
    guarded(&GATE, kind, mode, used, call);
}

// A racing first use may conservatively take the write lock a second time.
// Publish completion only after SetPipelineState returns. The flag lives on
// the pipeline object so recycled pointers never inherit the previous state.
#[inline]
fn guarded(gate: &RwLock<()>, kind: BindKind, mode: u8, used: &AtomicBool, call: impl FnOnce()) {
    let draw = kind == BindKind::IndirectDraw;
    let exclusive = if mode == FIRST { !used.load(Acquire) } else { draw };
    let mut waited = None;
    if exclusive {
        let _guard = gate.try_write().unwrap_or_else(|_| {
            let start = Instant::now();
            let guard = gate.write().unwrap_or_else(|e| e.into_inner());
            waited = Some(start.elapsed().as_nanos() as u64);
            guard
        });
        call();
        if mode == FIRST {
            used.store(true, Release);
        }
    } else {
        let _guard = gate.try_read().unwrap_or_else(|_| {
            let start = Instant::now();
            let guard = gate.read().unwrap_or_else(|e| e.into_inner());
            waited = Some(start.elapsed().as_nanos() as u64);
            guard
        });
        call();
    }
    // Keep telemetry outside the graphics call and its critical section.
    (if draw { &DRAWS } else { &MESHES }).fetch_add(1, Relaxed);
    if exclusive {
        WRITES.fetch_add(1, Relaxed);
    }
    if let Some(ns) = waited {
        CONTENDED.fetch_add(1, Relaxed);
        WAIT_NS.fetch_add(ns, Relaxed);
        MAX_NS.fetch_max(ns, Relaxed);
    }
}

pub(crate) fn report() {
    if MODE.load(Relaxed) != OFF {
        tracing::info!(
            draws = DRAWS.swap(0, Relaxed), meshes = MESHES.swap(0, Relaxed),
            exclusive = WRITES.swap(0, Relaxed), contended = CONTENDED.swap(0, Relaxed),
            total_wait_us = WAIT_NS.swap(0, Relaxed) / 1000, max_wait_us = MAX_NS.swap(0, Relaxed) / 1000,
            "indirect PSO guard since last report"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::BindKind::*;
    use super::*;
    use std::sync::{Barrier, atomic::AtomicUsize};

    #[test]
    fn only_recognized_modes_on_nvidia() {
        assert_eq!(select(true, Some("first")), FIRST);
        assert_eq!(select(true, Some("cross")), CROSS);
        for option in [None, Some("first"), Some("cross"), Some("1")] {
            assert_eq!(select(false, option), OFF);
        }
        assert_eq!(select(true, None), FIRST);
        assert_eq!(select(true, Some("on")), OFF);
    }

    #[test]
    fn direct_and_compute_bypass_the_gate() {
        let used = AtomicBool::new(false);
        MODE.store(FIRST, Relaxed);
        for kind in [Direct, Compute] {
            bind(kind, &used, || assert!(GATE.try_write().is_ok()));
            assert!(!used.load(Relaxed));
        }
        MODE.store(OFF, Relaxed);
    }

    #[test]
    fn first_bind_publishes_after_return_and_repeat_shares() {
        let gate = RwLock::new(());
        let used = AtomicBool::new(false);
        guarded(&gate, IndirectMesh, FIRST, &used, || {
            assert!(!used.load(Acquire));
            assert!(gate.try_read().is_err());
        });
        assert!(used.load(Acquire));
        guarded(&gate, IndirectMesh, FIRST, &used, || {
            assert!(gate.try_read().is_ok());
            assert!(gate.try_write().is_err());
        });
    }

    #[test]
    fn cross_mode_allows_parallel_mesh() {
        let gate = RwLock::new(());
        guarded(&gate, IndirectMesh, CROSS, &AtomicBool::new(false), || {
            assert!(gate.try_read().is_ok());
            assert!(gate.try_write().is_err());
        });
    }

    #[test]
    fn mixed_recorders_exclude_writers_without_losing_calls() {
        for mode in [FIRST, CROSS] {
            let gate = RwLock::new(());
            let start = Barrier::new(8);
            let inside = AtomicUsize::new(0);
            let count = AtomicUsize::new(0);
            std::thread::scope(|scope| {
                for i in 0..8 {
                    let worker = i;
                    let (gate, start, inside, count) = (&gate, &start, &inside, &count);
                    scope.spawn(move || {
                        start.wait();
                        for j in 0..10000 {
                            let write = (worker + j) % 4 == 0;
                            let kind = if write { IndirectDraw } else { IndirectMesh };
                            let used = AtomicBool::new(!write);
                            guarded(gate, kind, mode, &used, || {
                                if write {
                                    assert_eq!(inside.swap(100, SeqCst), 0);
                                    count.fetch_add(1, Relaxed);
                                    assert_eq!(inside.swap(0, SeqCst), 100);
                                } else {
                                    assert!(inside.fetch_add(1, SeqCst) < 8);
                                    count.fetch_add(1, Relaxed);
                                    assert!(inside.fetch_sub(1, SeqCst) <= 8);
                                }
                            });
                        }
                    });
                }
            });
            assert_eq!(count.load(Relaxed), 80000);
        }
    }

    #[test]
    fn simultaneous_first_users_of_one_object_never_see_a_partial_bind() {
        let gate = RwLock::new(());
        let start = Barrier::new(8);
        let used = AtomicBool::new(false);
        let first = AtomicUsize::new(0);
        let count = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    start.wait();
                    guarded(&gate, IndirectDraw, FIRST, &used, || {
                        if !used.load(Acquire) {
                            assert!(gate.try_read().is_err());
                            assert_eq!(first.fetch_add(1, SeqCst), 0);
                            std::thread::yield_now();
                            assert!(!used.load(Acquire));
                        }
                        assert_eq!(first.load(SeqCst), 1);
                        count.fetch_add(1, Relaxed);
                    });
                });
            }
        });
        assert!(used.load(Acquire));
        assert_eq!(count.load(Relaxed), 8);
        assert_eq!(first.load(Relaxed), 1);
    }
}
