use super::layout::{Block, COLUMN_GAP, LABEL, Layout, PAD, POOL_GAP, POOL_LABEL_X, ROW, TITLE, VALUE, gb, pool_rows};
use super::{FrameGeneration, Lows, PerfView, Vram, graph};
use crate::text::{Face, TextStyle, baseline, fit, measure};
use crate::{Canvas, Picture, Point, Rect, Rgb, Theme, widgets};

impl Layout<'_> {
    pub fn draw(self, t: &Theme, scale: f32, opacity: u32) -> Picture {
        let mut canvas = Canvas::panel(self.size, scale, t.bg, opacity);
        for (r, block) in self.blocks {
            let y = r.center().y;
            match block {
                Block::Header(view) => {
                    widgets::logo(&mut canvas, t, Point::new(r.x, r.y + 1.0), 15.0);
                    let brand = TextStyle::new(Face::ItalicBlack, 14.0);
                    let start = left(&mut canvas, r.x + 21.0, y, "ASTRAL", brand, t.fg) + 9.0;
                    let mut end = r.right();
                    if let Some(fg) = &view.frame_generation {
                        let txt = fit(&badge(fg), VALUE, 100.0);
                        end = right(&mut canvas, end, y, &txt, VALUE, t.accent) - 8.0;
                    }
                    let version = fit(&view.version, VALUE, end - start);
                    let x = ((r.center().x - measure(&version, VALUE) * 0.5).max(start)).min(end - measure(&version, VALUE));
                    left(&mut canvas, x, y, &version, VALUE, t.muted);
                }
                Block::Rate { displayed, real } => rate(&mut canvas, t, r, displayed, real, "native"),
                Block::NativeRate { native, output } => rate(&mut canvas, t, r, native, Some(output), "output"),
                Block::Average(avg) => {
                    let value = avg.fps.filter(|v| v.is_finite() && *v >= 0.0)
                        .map(|v| format!("{:.1}", v.min(9999.0))).unwrap_or_else(|| "–".to_owned());
                    let window = if avg.seconds == 0 { "Session".to_owned() } else { format!("{} s", avg.seconds) };
                    let stacked = r.height > ROW;
                    let end = left(&mut canvas, r.x, if stacked { y - 10.0 } else { y },
                        "Average FPS (native)", LABEL, t.muted);
                    let data = format!("{value}  ·  {window}");
                    let room = if stacked { r.width } else { r.right() - end - 4.0 };
                    if stacked {
                        left(&mut canvas, r.x, y + 10.0, &fit(&data, TITLE, room), TITLE, t.accent);
                    } else {
                        right(&mut canvas, r.right(), y, &fit(&data, VALUE, room), VALUE, t.accent);
                    }
                }
                Block::Resolution(view) => resolution(&mut canvas, t, r, view),
                Block::Graph(view) => graph::draw(&mut canvas, t, r, view),
                Block::Lows(lows) => trio(&mut canvas, t, r, lows),
                Block::Limiter { heading, tip, urgent } => {
                    canvas.surface(r, 0.0, t.surface);
                    let mut middle = r.y + 9.0 + ROW / 2.0;
                    for line in heading {
                        left(&mut canvas, PAD, middle, &line, TITLE, if urgent { t.warn } else { t.fg });
                        middle += ROW;
                    }
                    for line in tip {
                        left(&mut canvas, PAD, middle, &line, LABEL, t.muted);
                        middle += ROW;
                    }
                }
                Block::Meter { label, value, fraction, warn } => {
                    let bar = Rect::new(r.x, r.bottom() - 3.0, r.width, 3.0);
                    if let Some(f) = fraction.filter(|f| f.is_finite()) {
                        widgets::meter(&mut canvas, t, bar, f.clamp(0.0, 1.0), true);
                    }
                    let mid = r.y + 7.5;
                    let end = left(&mut canvas, r.x, mid, label, VALUE, t.muted);
                    let colour = if warn { t.warn } else { t.fg };
                    right(&mut canvas, r.right(), mid, &fit(&value, VALUE, r.right() - end - 4.0), VALUE, colour);
                }
                Block::Line { label, value, warn } => {
                    let end = left(&mut canvas, r.x, y, label, LABEL, t.muted);
                    let width = if label.is_empty() { r.width } else { r.right() - end - 10.0 };
                    let colour = if warn { t.warn } else { t.fg };
                    right(&mut canvas, r.right(), y, &fit(&value, VALUE, width), VALUE, colour);
                }
                Block::Memory(vram) => memory(&mut canvas, t, r, vram),
                Block::Divider => canvas.fill(r, t.line),
            }
        }
        canvas.outline(Rect::new(0.0, 0.0, self.size.width, self.size.height), 8.0, 1.0, t.line);
        canvas.finish(8.0)
    }
}

pub(super) fn left(c: &mut Canvas, x: f32, y: f32, text: &str, style: TextStyle, colour: Rgb) -> f32 {
    x + c.text(Point::new(x, baseline(y, style)), text, style, colour)
}

pub(super) fn right(c: &mut Canvas, x: f32, y: f32, text: &str, style: TextStyle, colour: Rgb) -> f32 {
    let start = x - measure(text, style);
    left(c, start, y, text, style, colour);
    start
}

fn rate(c: &mut Canvas, t: &Theme, r: Rect, displayed: f32, real: Option<f32>, secondary: &str) {
    let units = TextStyle::new(Face::ItalicBold, 13.0);
    let digits = |fps: f32| format!("{:.0}", fps.clamp(0.0, 9999.0));
    let displayed = digits(displayed);
    let mut style = TextStyle::new(Face::ItalicBlack, 30.0);
    let available = r.width - 10.0 - measure("FPS", units);
    style.size *= (available / measure(&displayed, style)).min(1.0);
    let y = if real.is_some() { r.y + 15.0 } else { r.center().y };
    let x = left(c, r.x, y, &displayed, style, t.fg);
    left(c, x + 4.0, y + 2.0, "FPS", units, t.accent);
    if let Some(value) = real {
        let y = r.bottom() - 8.0;
        let x = left(c, r.x, y, &digits(value), TextStyle::new(Face::Bold, 14.0), t.fg);
        left(c, x + 5.0, y, secondary, VALUE, t.muted);
    }
}

pub(super) fn low(ms: f32) -> String {
    if ms.is_finite() && ms > 0.0 {
        format!("{:.0}", (1000.0 / ms).min(9999.0))
    } else {
        "-".to_owned()
    }
}

fn badge(fg: &FrameGeneration) -> String {
    let backend = if fg.backend.is_empty() { "Frame gen" } else { &fg.backend };
    let ratio = fg.ratio;
    let nearest = ratio.round();
    if (nearest - 0.15..=nearest + 0.15).contains(&ratio) {
        format!("{backend} {nearest:.0}x")
    } else {
        format!("{backend} {ratio:.1}x")
    }
}

fn resolution(c: &mut Canvas, t: &Theme, r: Rect, view: &PerfView) {
    let y = r.center().y;
    let mut end = r.right();
    if view.full.is_none() {
        if let Some(lows) = view.lows {
            let x = right(c, end, y, &low(lows.one_percent_ms), VALUE, t.fg);
            end = right(c, x - 5.0, y, "1% low", LABEL, t.muted) - 8.0;
        }
    }
    if let Some(([w, h], [ow, oh])) = view.render {
        let text = format!("{w}×{h} → {ow}×{oh}");
        left(c, r.x, y, &fit(&text, VALUE, end - r.x), VALUE, t.muted);
    }
}

// Keep the unit visible even when a loading hitch lasts a full second.
fn longest(ms: f32) -> String {
    if !ms.is_finite() || ms < 0.0 {
        return "-".into();
    }
    if ms < 99.95 { return format!("{ms:.1} ms"); }
    if ms < 999.5 { return format!("{ms:.0} ms"); }
    let seconds = ms / 1000.0;
    if seconds < 9.995 { return format!("{seconds:.2} s"); }
    if seconds < 99.95 { return format!("{seconds:.1} s"); }
    if seconds < 999.5 { return format!("{seconds:.0} s"); }
    ">999 s".into()
}

fn trio(c: &mut Canvas, t: &Theme, r: Rect, lows: Lows) {
    let labels = ["1% low", "0.1% low", "Longest"];
    let figures = [low(lows.one_percent_ms), low(lows.tenth_percent_ms), longest(lows.longest_ms)];
    let mut x = r.x;
    for (i, width) in [79.0, 89.0, r.width - 178.0].into_iter().enumerate() {
        c.surface(Rect::new(x, r.y, width, r.height), 4.0, t.surface);
        let label = if i == 2 && measure(labels[i], LABEL) + measure(&figures[i], VALUE) > width - 15.0 {
            "Max"
        } else {
            labels[i]
        };
        let end = left(c, x + 6.0, r.center().y, label, LABEL, t.muted);
        let right_x = x + width - 6.0;
        let value = fit(&figures[i], VALUE, right_x - end - 3.0);
        right(c, right_x, r.center().y, &value, VALUE, t.fg);
        x += width + 5.0;
    }
}

fn memory(c: &mut Canvas, t: &Theme, r: Rect, vram: &Vram) {
    let y = r.y + ROW / 2.0;
    left(c, r.x, y, "VRAM", LABEL, t.muted);
    let target = vram.target.filter(|&n| n > 0).unwrap_or(vram.budget);
    let of = if target > 0 { format!(" / {:.1} GB", gb(target)) } else { " GB".into() };
    let end = right(c, r.right(), y, &of, LABEL, t.muted);
    let colour = if target > 0 && vram.used > target { t.warn } else { t.fg };
    right(c, end, y, &format!("{:.1}", gb(vram.used)), VALUE, colour);

    let bar = Rect::new(r.x, r.y + ROW + 3.0, r.width, 5.0);
    widgets::vram_bar(c, t, bar, vram);
    let mut index = 0;
    let mut y = bar.bottom() + 5.0 + ROW / 2.0;
    for row in pool_rows(&vram.pools, r.width) {
        let column = if row.len() == 1 { r.width } else { (r.width - COLUMN_GAP) / 2.0 };
        let mut x = r.x;
        for pool in row {
            let colour = widgets::segment_colour(t, index, vram.pools.len());
            c.rounded(Rect::new(x, y - 4.0, 8.0, 8.0), 2.0, colour);
            let amount = fit(&format!("{:.1}", gb(pool.bytes)), VALUE, column * 0.5);
            let end = right(c, x + column, y, &amount, VALUE, t.fg);
            let label = fit(&pool.name, LABEL, end - x - POOL_LABEL_X - POOL_GAP);
            left(c, x + POOL_LABEL_X, y, &label, LABEL, t.muted);
            index += 1;
            x += column + COLUMN_GAP;
        }
        y += ROW;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_digit_rate_keeps_the_side_column_inside_the_padding() {
        let theme = Theme::EMBER;
        let mut canvas = Canvas::new(crate::Size::new(135.0, 49.0), 1.0, theme.bg);
        rate(&mut canvas, &theme, Rect::new(PAD, 0.0, 111.0, 49.0), 1248.0, Some(1312.0), "native");
        let picture = canvas.finish(0.0);
        for row in picture.pixels.chunks_exact(135) {
            assert!(row[123..].iter().all(|pixel| *pixel == theme.bg.0));
        }
        // The real rate and its label occupy the bottom line.
        let ink = |x| picture.pixels.chunks_exact(135).skip(34).any(|row| row[x] != theme.bg.0);
        assert!((12..45).any(ink));
        assert!((66..121).any(ink));
    }

    #[test]
    fn loading_spikes_retain_units_in_the_wide_panel() {
        for (ms, text) in [(41.8, "41.8 ms"), (326.7, "327 ms"), (1016.0, "1.02 s"),
                           (12000.0, "12.0 s"), (f32::MAX, ">999 s"), (f32::NAN, "-")] {
            assert_eq!(longest(ms), text);
            let available = super::super::layout::WIDTH - PAD * 2.0 - 178.0 - 15.0;
            assert!(measure("Max", LABEL) + measure(text, VALUE) <= available);
        }
    }

    #[test]
    fn generation_badge_snaps_near_whole_multipliers() {
        let badge_for = |backend: &str, ratio| badge(&FrameGeneration { backend: backend.into(), ratio, fps: 124.0 });
        for ratio in [1.85, 2.0, 2.15] {
            assert_eq!(badge_for("DLSS", ratio), "DLSS 2x");
        }
        assert_eq!(badge_for("FSR", 3.0), "FSR 3x");
        assert_eq!(badge_for("DLSS", 3.99), "DLSS 4x");
        assert_eq!(badge_for("XeSS", 1.6), "XeSS 1.6x");
        assert_eq!(badge_for("", 2.0), "Frame gen 2x");
    }
}
