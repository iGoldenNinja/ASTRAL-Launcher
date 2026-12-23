//! The F9 performance panel: compact, or with everything.

use crate::canvas::Picture;
use crate::geometry::Size;
use crate::theme::Theme;
use crate::{Limiter, Vram};

mod draw;
mod graph;
mod layout;

use layout::Layout;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PerfView {
    /// The version of the running engine.
    pub version: String,
    /// The title's own frames a second, over the last second.
    pub fps: Option<f32>,
    pub native_average: Option<NativeAverage>,
    pub native_first: bool,
    pub hide_graph: bool,
    pub hide_pipelines: bool,
    pub frame_ms: Option<f32>,
    /// The last frames' times in milliseconds, oldest first.
    pub frames_ms: Vec<f32>,
    /// What reaches the screen while frame generation runs.
    pub frame_generation: Option<FrameGeneration>,
    /// The size rendered at and the size put out.
    pub render: Option<([u32; 2], [u32; 2])>,
    pub lows: Option<Lows>,
    /// In the compact panel only memory problems are handed over.
    pub limiter: Option<Limiter>,
    /// Everything else; `None` draws the compact panel.
    pub full: Option<Box<Full>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NativeAverage {
    pub fps: Option<f32>,
    /// Zero denotes the entire session.
    pub seconds: u32,
}

/// The last minute's slowest frames, as frame times.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lows {
    pub one_percent_ms: f32,
    pub tenth_percent_ms: f32,
    pub longest_ms: f32,
}

/// Estimated from the presents.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameGeneration {
    pub backend: String,
    pub ratio: f32,
    pub fps: f32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Full {
    pub gpu_percent: Option<f32>,
    pub copied_mb: Option<f32>,
    pub cpu: Option<Cpu>,
    pub ram: u64,
    /// Physical memory of the PC, for the RAM bar; 0 if not known.
    pub ram_total: u64,
    pub vram: Option<Vram>,
    /// The PC's memory shared with the card: used and budget.
    pub shared: Option<(u64, u64)>,
    pub frame_warp: Option<FrameWarp>,
    pub pipelines: Pipelines,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cpu {
    /// Of all processors, in percent: this process and the whole PC.
    pub own: f32,
    pub pc: f32,
    /// Of one processor.
    pub busiest_thread: Option<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FrameWarp {
    Active { input_age_ms: f32, gpu_ms: f32, degrees: f32 },
    /// "Ready", or why it does not run.
    Note { text: String, problem: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pipelines {
    pub ready: u64,
    pub making: u64,
    pub queued: u64,
}

impl PerfView {
    pub fn size(&self) -> Size {
        Layout::new(self).size
    }

    /// F9 and F10 share the same night palette independently of the launcher.
    pub fn draw_wide(&self, scale: f32, opacity: u32) -> Picture {
        self.draw_with_opacity(&Theme::WIDE.for_opacity(opacity), scale, opacity)
    }

    pub fn draw(&self, theme: &Theme, scale: f32) -> Picture {
        self.draw_with_opacity(theme, scale, 100)
    }

    pub fn draw_with_opacity(&self, theme: &Theme, scale: f32, opacity: u32) -> Picture {
        Layout::new(self).draw(theme, scale, opacity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::layout::Block;
    use crate::Pool;

    fn check_size(view: &PerfView, scale: f32) {
        let size = view.size();
        let picture = view.draw(&Theme::EMBER, scale);
        assert_eq!(picture.width, (size.width * scale).round() as u32);
        assert_eq!(picture.height, (size.height * scale).round() as u32);
        assert_eq!(picture.pixels.len(), (picture.width * picture.height) as usize);
    }

    #[test]
    fn optional_blocks_take_space_only_when_present() {
        let mut v = PerfView {
            version: "0.7.8-beta.4".into(),
            fps: Some(61.0),
            frame_ms: Some(16.5),
            render: Some(([1280, 720], [1920, 1080])),
            lows: Some(Lows { one_percent_ms: 19.6, tenth_percent_ms: 26.3, longest_ms: 41.7 }),
            ..PerfView::default()
        };
        assert_eq!(v.size(), Size::new(312.0, 111.0));
        check_size(&v, 1.23);
        v.frame_generation = Some(FrameGeneration { backend: "DLSS".into(), ratio: 2.0, fps: 124.0 });
        assert_eq!(v.size(), Size::new(312.0, 111.0));
        v.limiter = Some(Limiter {
            headline: "VRAM nearly full".into(), figure: None, tip: Some("Lower texture quality".into()), urgent: true,
        });
        assert!(v.size().height > 111.0);
        check_size(&v, 0.82);
        v.full = Some(Box::default());
        let sparse = Layout::new(&v);
        assert_eq!(sparse.size.width, 312.0);
        assert!(!sparse.blocks.iter().any(|(_, b)| matches!(b, Block::Memory(_))));
        assert!(sparse.blocks.iter().any(|(_, b)| matches!(b, Block::Lows(_))));
        let before = sparse.size.height;
        let full = v.full.as_mut().unwrap();
        full.cpu = Some(Cpu { own: 46.0, pc: 92.0, busiest_thread: Some(90.0) });
        full.vram = Some(Vram { target: Some(7 << 30), budget: 8 << 30, ..Vram::default() });
        let layout = Layout::new(&v);
        assert!(layout.size.height > before);
        assert_eq!(layout.blocks.iter().filter(|(_, b)| matches!(b, Block::Meter { warn: true, .. })).count(), 2);
        assert!(layout.blocks.iter().any(|(_, b)| matches!(b, Block::Line { label: "Windows budget", .. })));
        for n in [0, 1, 5, 120] {
            v.frames_ms = vec![5.0; n];
            check_size(&v, 1.17);
        }
    }

    #[test]
    fn wide_chart_stays_next_to_fps_and_above_advice() {
        let mut v = PerfView {
            fps: Some(62.0), frame_ms: Some(16.1), render: Some(([1280, 720], [1920, 1080])),
            ..Default::default()
        };
        for n in [0, 1, 120] {
            v.frames_ms = vec![16.1; n];
            for ratio in [1.0, 2.0, 3.0, 4.0] {
                v.frame_generation = (ratio > 1.0).then(|| FrameGeneration {
                    backend: "DLSS".into(), ratio, fps: 62.0 * ratio,
                });
                let layout = Layout::new(&v);
                assert_eq!(layout.size, Size::new(312.0, 111.0));
                let [_, (rate, Block::Rate { .. }), (graph, Block::Graph(_)), (res, Block::Resolution(_))]
                    = layout.blocks.as_slice() else { panic!() };
                assert_eq!((rate.y, rate.bottom()), (graph.y, graph.bottom()));
                assert!(rate.right() < graph.x && graph.right() <= layout.size.width - layout::PAD);
                assert!(res.y > graph.bottom());
                let picture = v.draw_wide(1.0, 80);
                assert!(!picture.span(picture.height - 1).contains(&0));
                assert!(picture.pixels.contains(&Theme::WIDE.accent.0));
            }
        }
        v.limiter = Some(Limiter {
            headline: "VRAM nearly full".into(), figure: None, tip: None, urgent: true,
        });
        let layout = Layout::new(&v);
        let [.., (res, Block::Resolution(_)), (strip, Block::Limiter { .. })] = layout.blocks.as_slice() else { panic!() };
        assert!(res.bottom() < strip.y);
        assert_eq!(strip.bottom() + 10.0, layout.size.height);
        let with_chart = layout.size;
        v.frames_ms.clear();
        v.frame_ms = None;
        assert_eq!(v.size(), with_chart);
    }

    #[test]
    fn native_first_swaps_only_the_live_rates() {
        let average = NativeAverage { fps: Some(48.5), seconds: 30 };
        let mut view = PerfView {
            fps: Some(50.0), frame_ms: Some(20.0),
            frame_generation: Some(FrameGeneration { backend: "DLSS".into(), ratio: 2.0, fps: 100.0 }),
            native_average: Some(average), ..Default::default()
        };
        let before = view.size();
        assert!(matches!(Layout::new(&view).blocks.as_slice(), [
            _, (_, Block::Rate { displayed: 100.0, real: Some(50.0) }), (_, Block::Graph(_)),
            (_, Block::Average(a)),
        ] if *a == average));
        view.native_first = true;
        assert_eq!(view.size(), before);
        assert!(matches!(Layout::new(&view).blocks.as_slice(), [
            _, (_, Block::NativeRate { native: 50.0, output: 100.0 }), (_, Block::Graph(_)),
            (_, Block::Average(a)),
        ] if *a == average));
        view.frame_generation = None;
        assert!(matches!(Layout::new(&view).blocks.as_slice(), [
            _, (_, Block::Rate { displayed: 50.0, real: None }), _, (_, Block::Average(a)),
        ] if *a == average));
    }

    #[test]
    fn graph_off_reuses_its_column_for_the_average_only_when_a_rate_exists() {
        let mut view = PerfView {
            hide_graph: true, frames_ms: vec![20.0; 30], frame_ms: Some(20.0),
            native_average: Some(NativeAverage { fps: None, seconds: 0 }), ..Default::default()
        };
        assert!(matches!(Layout::new(&view).blocks.as_slice(), [
            (_, Block::Header(_)), (r, Block::Average(_))
        ] if r.height == layout::ROW && r.x == layout::PAD));
        view.fps = Some(50.0);
        let pending = view.draw_wide(0.96, 80);
        view.native_average.as_mut().unwrap().fps = Some(f32::NAN);
        assert_eq!(pending, view.draw_wide(0.96, 80));
        view.native_average.as_mut().unwrap().fps = Some(49.4);
        let layout = Layout::new(&view);
        let [_, (rate, Block::Rate { .. }), (avg, Block::Average(_))]
            = layout.blocks.as_slice() else { panic!("expected a two-column header") };
        assert_eq!((rate.y, rate.height), (avg.y, avg.height));
        assert!(rate.right() < avg.x && avg.right() <= layout.size.width - layout::PAD);
        assert!(crate::text::measure("Average FPS (native)", layout::LABEL) <= avg.width);
        assert!(crate::text::measure("9999.0  ·  Session", layout::TITLE) <= avg.width);
        let live = view.draw_wide(0.96, 80);
        assert_eq!(live.height, pending.height);
        assert_ne!(live.pixels, pending.pixels);
        let compact_height = layout.size.height;
        view.hide_graph = false;
        assert!(view.size().height > compact_height);
    }

    #[test]
    fn compact_and_full_respect_optional_average_chart_and_pipeline_rows() {
        for full in [false, true] {
            for hide_graph in [false, true] {
                for show_average in [false, true] {
                    for hide_pipelines in [false, true] {
                        let view = PerfView {
                            fps: Some(50.0), frame_ms: Some(20.0), hide_graph, hide_pipelines,
                            native_average: show_average.then_some(NativeAverage { fps: Some(49.4), seconds: 60 }),
                            full: full.then(|| Box::new(Full {
                                pipelines: Pipelines { ready: 946, making: 4, queued: 2 }, ..Default::default()
                            })), ..Default::default()
                        };
                        let layout = Layout::new(&view);
                        let rows = &layout.blocks;
                        assert_eq!(rows.iter().any(|(_, b)| matches!(b, Block::Graph(_))), !hide_graph);
                        assert_eq!(rows.iter().any(|(_, b)| matches!(b, Block::Average(_))), show_average);
                        for name in ["Pipelines", "In progress"] {
                            let seen = rows.iter().any(|(_, b)| matches!(b, Block::Line { label, .. } if *label == name));
                            assert_eq!(seen, full && !hide_pipelines);
                        }
                        for (i, (r, _)) in rows.iter().enumerate() {
                            assert!(r.x >= 0.0 && r.y >= 0.0);
                            assert!(r.right() <= layout.size.width && r.bottom() <= layout.size.height);
                            for (other, _) in &rows[i + 1..] {
                                let overlap = r.intersect(*other);
                                assert!(overlap.width == 0.0 || overlap.height == 0.0);
                            }
                        }
                        let p = view.draw_wide(1.28, 80);
                        assert_eq!(p.height, (layout.size.height * 1.28).round() as u32);
                    }
                }
            }
        }
    }

    #[test]
    fn paired_meters_fit_odd_counts_and_preserve_unusual_rows() {
        let mut v = PerfView {
            fps: Some(47.0), frame_ms: Some(21.3),
            full: Some(Box::new(Full {
                cpu: Some(Cpu { own: 64.0, pc: 93.0, busiest_thread: Some(93.0) }),
                gpu_percent: Some(81.0), ram_total: 64 << 30, ram: 12 << 30, copied_mb: Some(5.6),
                ..Default::default()
            })), ..Default::default()
        };
        for whole_pc in [true, false] {
            let layout = Layout::new(&v);
            let rows: Vec<_> = layout.blocks.iter().filter(|(_, b)| matches!(b, Block::Meter { .. })).collect();
            assert_eq!(rows.len(), if whole_pc { 5 } else { 4 });
            assert_eq!(rows[0].0.y, rows[1].0.y);
            for (i, (a, _)) in layout.blocks.iter().enumerate() {
                assert!(a.right() <= layout.size.width && a.bottom() <= layout.size.height);
                for (b, _) in &layout.blocks[i + 1..] {
                    assert!(a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y);
                }
            }
            for scale in [0.75, 1.0, 1.15, 1.5, 2.0] {
                let img = v.draw_wide(scale, 80);
                assert_eq!(img.width, (layout.size.width * scale).round() as u32);
                assert_eq!(img.height, (layout.size.height * scale).round() as u32);
            }
            v.full.as_mut().unwrap().cpu.as_mut().unwrap().pc = 68.0;
        }
    }

    #[test]
    fn generation_without_render_size_keeps_the_badge_and_real_rate() {
        let mut v = PerfView {
            fps: Some(312.0), frame_ms: Some(3.2), frames_ms: vec![3.2; 120],
            frame_generation: Some(FrameGeneration { backend: String::new(), ratio: 4.0, fps: 1248.0 }),
            ..Default::default()
        };
        let layout = Layout::new(&v);
        assert!(matches!(layout.blocks.as_slice(), [
            (_, Block::Header(_)), (_, Block::Rate { displayed: 1248.0, real: Some(312.0) }),
            (_, Block::Graph(_)),
        ]));
        check_size(&v, 11.0 / 13.5);
        v.frame_generation = None;
        assert!(matches!(Layout::new(&v).blocks.as_slice(), [
            (_, Block::Header(_)), (_, Block::Rate { displayed: 312.0, real: None }), (_, Block::Graph(_)),
        ]));
        v.full = Some(Box::default());
        let full = Layout::new(&v);
        assert!(matches!(&full.blocks[2], (r, Block::Graph(_)) if r.height == 49.0 && r.y == 31.0));
    }

    #[test]
    fn extremes_and_long_text_render() {
        let long = "A very long name × ".repeat(20);
        let v = PerfView {
            version: long.clone(),
            fps: Some(f32::MAX),
            native_average: Some(NativeAverage { fps: Some(f32::MAX), seconds: 0 }),
            native_first: true,
            hide_graph: false,
            hide_pipelines: false,
            frame_ms: Some(f32::INFINITY),
            frame_generation: Some(FrameGeneration { backend: long.clone(), ratio: 4.0, fps: 9999.0 }),
            render: Some(([u32::MAX; 2], [u32::MAX; 2])),
            lows: Some(Lows { one_percent_ms: 0.0, tenth_percent_ms: f32::NAN, longest_ms: f32::MAX }),
            limiter: Some(Limiter { headline: long.clone(), figure: None, tip: Some(long.clone()), urgent: true }),
            frames_ms: vec![5.0, 5.0, f32::MAX, 500.0, f32::NAN, -1.0, f32::INFINITY],
            full: Some(Box::new(Full {
                gpu_percent: Some(f32::NAN),
                ram: u64::MAX,
                vram: Some(Vram {
                    used: u64::MAX, target: Some(1), budget: 0,
                    pools: vec![Pool { name: long.clone(), bytes: u64::MAX }; 3],
                }),
                shared: Some((u64::MAX, 0)),
                frame_warp: Some(FrameWarp::Note { text: long, problem: true }),
                pipelines: Pipelines { ready: u64::MAX, making: u64::MAX, queued: u64::MAX },
                ..Full::default()
            })),
        };
        check_size(&v, 1.0);
    }
}
