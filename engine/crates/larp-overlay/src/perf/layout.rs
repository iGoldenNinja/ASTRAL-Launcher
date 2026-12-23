use super::{Cpu, FrameWarp, Full, Lows, PerfView, Pipelines, Vram};
use crate::text::{self, Face, TextStyle};
use crate::{Pool, Rect, Size, count};

pub(super) const PAD: f32 = 12.0;
pub(super) const ROW: f32 = 17.0;
pub(super) const CAPTION: f32 = 17.0;
pub(super) const LABEL: TextStyle = TextStyle::new(Face::Regular, 12.5);
pub(super) const VALUE: TextStyle = TextStyle::new(Face::SemiBold, 12.5);
pub(super) const TITLE: TextStyle = TextStyle::new(Face::Bold, 14.0);
pub(super) const COLUMN_GAP: f32 = 15.0;
pub(super) const POOL_LABEL_X: f32 = 13.0;
pub(super) const POOL_GAP: f32 = 4.0;
pub(super) const WIDTH: f32 = 312.0;
const RATE_WIDTH: f32 = 111.0;
const RATE_HEIGHT: f32 = 49.0;
const METER_HEIGHT: f32 = 21.0;

// Prefer two columns, but give long names such as "Ray Reconstruction"
// their own row. Reserve three digits so changing usage won't move rows.
pub(super) fn pool_rows(mut pools: &[Pool], width: f32) -> impl Iterator<Item = &[Pool]> {
    let column = (width - COLUMN_GAP) / 2.0;
    let available = column - POOL_LABEL_X - POOL_GAP - text::measure("100.0", VALUE);
    std::iter::from_fn(move || {
        if pools.is_empty() {
            return None;
        }
        let pair = pools.len() >= 2 && pools[..2].iter().all(|p| text::measure(&p.name, LABEL) <= available);
        let (row, rest) = pools.split_at(if pair { 2 } else { 1 });
        pools = rest;
        Some(row)
    })
}

pub(super) struct Layout<'a> {
    pub size: Size,
    pub blocks: Vec<(Rect, Block<'a>)>,
}

pub(super) enum Block<'a> {
    Header(&'a PerfView),
    Rate { displayed: f32, real: Option<f32> },
    NativeRate { native: f32, output: f32 },
    Average(super::NativeAverage),
    Resolution(&'a PerfView),
    Graph(&'a PerfView),
    Lows(Lows),
    Limiter { heading: Vec<String>, tip: Vec<String>, urgent: bool },
    Meter { label: &'static str, value: String, fraction: Option<f32>, warn: bool },
    Line { label: &'static str, value: String, warn: bool },
    Memory(&'a Vram),
    Divider,
}

impl<'a> Layout<'a> {
    pub fn new(view: &'a PerfView) -> Self {
        let full = view.full.as_deref();
        let width = WIDTH;
        let mut layout = Self { size: Size::new(width, 0.0), blocks: Vec::with_capacity(20) };
        layout.push(8.0, ROW, Block::Header(view));
        let fg = view.frame_generation.as_ref();
        let displayed = fg.map(|f| f.fps).or(view.fps);
        let graph = !view.hide_graph && (!view.frames_ms.is_empty() || view.frame_ms.is_some());
        // Keep both sides of the headline still when frame generation engages.
        if displayed.is_some() || graph {
            let y = layout.size.height + 6.0;
            if let Some(displayed) = displayed {
                let r = Rect::new(PAD, y, RATE_WIDTH, RATE_HEIGHT);
                let primary = match (view.native_first, fg.and(view.fps)) {
                    (true, Some(native)) => Block::NativeRate { native, output: displayed },
                    (_, real) => Block::Rate { displayed, real },
                };
                layout.blocks.push((r, primary));
            }
            if graph {
                let x = PAD + if displayed.is_some() { RATE_WIDTH + 10.0 } else { 0.0 };
                layout.blocks.push((Rect::new(x, y, width - x - PAD, RATE_HEIGHT), Block::Graph(view)));
            }
            layout.size.height = y + RATE_HEIGHT;
        }
        if let Some(avg) = view.native_average {
            if view.hide_graph && displayed.is_some() {
                let x = PAD + RATE_WIDTH + 10.0;
                let r = Rect::new(x, layout.size.height - RATE_HEIGHT, width - x - PAD, RATE_HEIGHT);
                layout.blocks.push((r, Block::Average(avg)));
            } else {
                layout.push(4.0, ROW, Block::Average(avg));
            }
        }
        if view.render.is_some() || (full.is_none() && view.lows.is_some()) {
            layout.push(4.0, ROW, Block::Resolution(view));
        }
        if full.is_some() {
            if let Some(lows) = view.lows {
                layout.push(6.0, 23.0, Block::Lows(lows));
            }
        }
        if let Some(limit) = &view.limiter {
            let width = width - 2.0 * PAD;
            // The compact panel has no memory meters to explain a warning.
            let headline = limit.figure.as_ref().filter(|_| full.is_none())
                .map(|figure| format!("{}, {figure}", limit.headline));
            let heading = text::wrap(headline.as_deref().unwrap_or(&limit.headline), TITLE, width, 2);
            let tip = limit.tip.as_deref().filter(|s| !s.is_empty())
                .map(|s| wrap_tip(s, width)).unwrap_or_default();
            let height = 9.0 + ROW * (heading.len() + tip.len()) as f32 + 10.0;
            layout.push(10.0, height, Block::Limiter { heading, tip, urgent: limit.urgent });
        }
        if let Some(full) = full {
            layout.resources(full);
            if let Some(warp) = &full.frame_warp {
                layout.warp(warp);
            }
            if !view.hide_pipelines { layout.pipelines(full.pipelines); }
        }
        layout.size.height += 10.0;
        layout
    }

    fn push(&mut self, gap: f32, height: f32, block: Block<'a>) {
        let inset = match block {
            Block::Limiter { .. } => 0.0,
            _ => PAD,
        };
        let rect = Rect::new(inset, self.size.height + gap, self.size.width - 2.0 * inset, height);
        self.blocks.push((rect, block));
        self.size.height = rect.bottom();
    }

    fn line(&mut self, gap: f32, label: &'static str, value: String, warn: bool) {
        self.push(gap, ROW, Block::Line { label, value, warn });
    }

    fn meter(&mut self, label: &'static str, value: String, fraction: Option<f32>, warn: bool) {
        let width = (self.size.width - PAD * 2.0 - COLUMN_GAP) / 2.0;
        let previous = self.blocks.last();
        let y = match previous {
            Some((r, Block::Meter { .. })) if r.x == PAD => r.y,
            Some((_, Block::Meter { .. })) => self.size.height + 4.0,
            _ => self.size.height + 8.0,
        };
        let x = if y < self.size.height { PAD + width + COLUMN_GAP } else { PAD };
        let r = Rect::new(x, y, width, METER_HEIGHT);
        self.blocks.push((r, Block::Meter { label, value, fraction, warn }));
        self.size.height = r.bottom();
    }

    fn resources(&mut self, full: &'a Full) {
        if let Some(gpu) = full.gpu_percent {
            self.meter("GPU", percent(gpu), Some(gpu / 100.0), false);
        }
        if let Some(Cpu { own, pc, busiest_thread }) = full.cpu {
            self.meter("CPU", percent(own), Some(own / 100.0), own >= 90.0);
            if pc >= 90.0 || pc - own >= 20.0 {
                self.meter("Whole PC", percent(pc), Some(pc / 100.0), pc >= 90.0);
            }
            if let Some(thread) = busiest_thread {
                self.meter("Peak thread", percent(thread), Some(thread / 100.0), thread >= 90.0);
            }
        }
        let ram = (full.ram_total > 0).then(|| full.ram as f32 / full.ram_total as f32);
        self.meter("RAM", format!("{:.1} GB", gb(full.ram)), ram, ram.is_some_and(|f| f >= 1.0));
        if let Some(mb) = full.copied_mb {
            self.line(3.0, "Copied per frame", format!("{mb:.1} MB"), false);
        }
        if let Some(vram) = &full.vram {
            let rows = pool_rows(&vram.pools, self.size.width - 2.0 * PAD).count() as f32;
            let legend = if rows > 0.0 { 5.0 + rows * ROW } else { 0.0 };
            self.push(5.0, ROW + 3.0 + 5.0 + legend, Block::Memory(vram));
            if vram.budget > 0 && vram.target.is_some_and(|target| target > 0 && target != vram.budget) {
                self.line(4.0, "Windows budget", format!("{:.1} GB", gb(vram.budget)), vram.used > vram.budget);
            }
        }
        if let Some((used, budget)) = full.shared.filter(|&(used, _)| used > 0) {
            let value = if budget > 0 {
                format!("{:.1} of {:.1} GB", gb(used), gb(budget))
            } else {
                format!("{:.1} GB", gb(used))
            };
            self.line(4.0, "Shared memory", value, budget > 0 && used >= budget);
        }
    }

    fn warp(&mut self, warp: &FrameWarp) {
        match warp {
            FrameWarp::Note { text, problem } => {
                let width = self.size.width - 2.0 * PAD;
                if text::measure(text, VALUE) + text::measure("Reflex Frame Warp", LABEL) + 10.0 <= width {
                    self.line(9.0, "Reflex Frame Warp", text.clone(), *problem);
                } else {
                    self.line(9.0, "Reflex Frame Warp", String::new(), false);
                    for line in text::wrap(text, VALUE, width, 2) {
                        self.line(0.0, "", line, *problem);
                    }
                }
            }
            FrameWarp::Active { input_age_ms, gpu_ms, degrees } => {
                self.line(9.0, "Reflex Frame Warp", format!("{degrees:.1}°"), false);
                self.line(1.0, "Input age", format!("{input_age_ms:.1} ms"), false);
                self.line(1.0, "Warp GPU time", format!("{gpu_ms:.2} ms"), false);
            }
        }
    }

    fn pipelines(&mut self, p: Pipelines) {
        self.push(6.0, 1.0, Block::Divider);
        self.line(5.0, "Pipelines", format!("{} ready", count(p.ready)), false);
        if p.making > 0 || p.queued > 0 {
            self.line(1.0, "In progress", format!("{} building, {} queued", count(p.making), count(p.queued)), false);
        }
    }
}

// Balance short, two-line advice like the launcher does.
fn wrap_tip(tip: &str, width: f32) -> Vec<String> {
    let lines = text::wrap(tip, LABEL, width, 3);
    if lines.len() != 2 {
        return lines;
    }
    let mut best = width;
    let mut split = None;
    for (i, _) in tip.match_indices(' ') {
        let left = text::measure(&tip[..i], LABEL);
        if left > width {
            break;
        }
        let longest = left.max(text::measure(&tip[i + 1..], LABEL));
        if longest < best {
            best = longest;
            split = Some(i);
        }
    }
    match split {
        Some(i) => vec![tip[..i].to_owned(), tip[i + 1..].to_owned()],
        None => lines,
    }
}

pub(super) fn gb(bytes: u64) -> f64 {
    bytes as f64 / (1u64 << 30) as f64
}

fn percent(value: f32) -> String {
    format!("{:.0}%", value.clamp(0.0, 100.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_legend_keeps_long_names_and_bar_order() {
        let pools = ["Streamed", "Textures", "Ray Reconstruction", "Frame generation", "Ray tracing", "Other"]
            .map(|name| Pool { name: name.into(), bytes: 1 << 30 });
        let width = WIDTH - 2.0 * PAD;
        let rows: Vec<_> = pool_rows(&pools, width).collect();
        assert_eq!(rows, [&pools[..2], &pools[2..3], &pools[3..4], &pools[4..]]);
        for row in rows {
            let column = if row.len() == 1 { width } else { (width - COLUMN_GAP) / 2.0 };
            for pool in row {
                let used = POOL_LABEL_X + text::measure(&pool.name, LABEL) + POOL_GAP + text::measure("100.0", VALUE);
                assert!(used <= column);
            }
        }
    }
}
