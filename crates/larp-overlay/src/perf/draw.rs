use super::layout::{Block, COLUMN_GAP, LABEL, Layout, PAD, POOL_GAP, POOL_LABEL_X, ROW, TITLE, VALUE, gb, pool_rows};
use super::{FrameGeneration, Lows, Vram, graph};
use crate::text::{Face, TextStyle, baseline, fit, measure};
use crate::{Canvas, Picture, Point, Rect, Rgb, Theme, widgets};
use crate::lang::tr;

impl Layout<'_> {
    pub fn draw(self, t: &Theme, scale: f32, opacity: u32) -> Picture {
        let redline = widgets::is_redline(t);
        let radius = if redline { 12.0 } else { 10.0 };
        let bg = if redline { t.bg.mix(t.panel, 0.25) } else { t.bg };
        let mut canvas = Canvas::panel(self.size, scale, bg, opacity);
        for (r, block) in self.blocks {
            let y = r.center().y;
            match block {
                Block::Header(version) => {
                    widgets::logo(&mut canvas, t, Point::new(r.x, r.y), ROW);
                    let brand = TextStyle::new(Face::ItalicBlack, 13.5);
                    let end = left(&mut canvas, r.x + ROW + 6.0, y, "REDLINE", brand, t.fg);
                    // Minimal crimson rev-line tick right after the wordmark.
                    canvas.fill(Rect::new(end + 5.0, y - 0.75, 8.0, 1.5), Theme::REDLINE_STRIPE);
                    if !version.is_empty() {
                        let badge_style = TextStyle::new(Face::SemiBold, 10.5);
                        let max_w = (r.right() - (end + 18.0) - 10.0).max(0.0);
                        if max_w >= 16.0 {
                            let label = fit(version, badge_style, max_w);
                            let bw = measure(&label, badge_style) + 10.0;
                            let pill = Rect::new(end + 17.0, y - 7.5, bw, 15.0);
                            canvas.rounded(pill, 4.0, t.surface);
                            canvas.outline(pill, 4.0, 1.0, t.line_strong);
                            left(&mut canvas, pill.x + 5.0, y, &label, badge_style, t.fg.mix(t.muted, 0.25));
                        }
                    }
                }
                Block::Rate { displayed, real } => rate(&mut canvas, t, r, displayed, real),
                Block::Resolution(render, fg) => resolution(&mut canvas, t, r, render, fg),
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
                    let bar = Rect::new(r.x + 106.0, y - 2.5, r.width - 106.0 - 72.0, 5.0);
                    if let Some(f) = fraction.filter(|f| f.is_finite()) {
                        widgets::meter(&mut canvas, t, bar, f.clamp(0.0, 1.0), false);
                    }
                    left(&mut canvas, r.x, y, label, LABEL, t.muted);
                    let colour = if warn { t.warn } else { t.fg };
                    right(&mut canvas, r.right(), y, &fit(&value, VALUE, 62.0), VALUE, colour);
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
        let bounds = Rect::new(0.0, 0.0, self.size.width, self.size.height);
        canvas.outline(bounds, radius, 1.0, if redline { t.line_strong } else { t.line });
        if redline {
            // Subtle 1 px crimson top rim highlight + crisp 2 px left accent rail.
            canvas.fill(
                Rect::new(radius, 0.0, (self.size.width - 2.0 * radius).max(0.0), 1.0),
                t.bg.mix(Theme::REDLINE_STRIPE, 0.72),
            );
            canvas.clipped(Rect::new(0.0, 0.0, 2.0, self.size.height), |c| {
                c.rounded(bounds, radius, Theme::REDLINE_STRIPE);
            });
        } else {
            canvas.fill(Rect::new(16.0, 0.0, self.size.width - 32.0, 2.0), Theme::REDLINE_STRIPE);
        }
        canvas.finish(radius)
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

fn rate(c: &mut Canvas, t: &Theme, r: Rect, displayed: f32, real: Option<f32>) {
    let redline = widgets::is_redline(t);
    let units = TextStyle::new(Face::ItalicBold, 15.0);
    let number = TextStyle::new(Face::Bold, 21.0);
    let label = TextStyle::new(Face::SemiBold, 11.5);
    let digits = |fps: f32| format!("{:.0}", fps.clamp(0.0, 9999.0));
    let real = real.map(digits);
    let side = real.as_ref().map_or(0.0, |value| {
        measure(value, number) + 6.0 + measure(tr("real FPS"), label) + if redline { 10.0 } else { 0.0 }
    });
    let available = r.width - 8.0 - side.max(measure("FPS", units));
    let displayed = digits(displayed);
    let mut style = TextStyle::new(Face::ItalicBlack, if redline { 52.0 } else { 50.0 });
    style.size *= (available / measure(&displayed, style)).min(1.0);
    let x = left(c, r.x, r.center().y - 0.5, &displayed, style, t.fg) + 8.0;
    if let Some(value) = real {
        left(c, x, r.y + 8.5, "FPS", units, if redline { t.subtle } else { t.muted });
        // Both runs share the baseline of the lower line.
        let base = r.bottom() - 6.0;
        let advance = c.text(Point::new(x, base), &value, number, t.fg);
        let tag_x = x + advance + 5.0;
        let tag_text = tr("real FPS");
        if redline {
            let tw = measure(tag_text, label) + 8.0;
            let pill = Rect::new(tag_x, base - 12.0, tw, 15.0);
            c.rounded(pill, 3.5, t.surface);
            c.outline(pill, 3.5, 1.0, t.line);
            left(c, pill.x + 4.0, pill.center().y, tag_text, label, t.muted);
        } else {
            c.text(Point::new(tag_x, base), tag_text, label, t.muted);
        }
    } else {
        left(c, x, r.bottom() - 10.0, "FPS", units, t.muted);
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
    let backend = if fg.backend.is_empty() { tr("Frame gen") } else { &fg.backend };
    let ratio = fg.ratio;
    let nearest = ratio.round();
    if (nearest - 0.15..=nearest + 0.15).contains(&ratio) {
        format!("{backend} {nearest:.0}x")
    } else {
        format!("{backend} {ratio:.1}x")
    }
}

fn resolution(c: &mut Canvas, t: &Theme, r: Rect, render: Option<([u32; 2], [u32; 2])>, fg: Option<&FrameGeneration>) {
    let y = r.center().y;
    let mut end = r.right();
    if let Some(fg) = fg {
        let width = if render.is_some() { r.width * 0.4 } else { r.width };
        end = right(c, end, y, &fit(&badge(fg), VALUE, width), VALUE, t.fg) - 10.0;
    }
    if let Some(([w, h], [ow, oh])) = render {
        let from = fit(&format!("{w}×{h}"), VALUE, (end - r.x) * 0.5);
        let x = left(c, r.x, y, &from, VALUE, t.fg);
        let to = if crate::lang::chinese() { format!(" → {ow}×{oh}") } else { format!(" to {ow}×{oh}") };
        left(c, x, y, &fit(&to, LABEL, end - x), LABEL, t.muted);
    }
}

fn trio(c: &mut Canvas, t: &Theme, r: Rect, lows: Lows) {
    let labels = ["1% low", "0.1% low", "Longest, last minute"].map(tr);
    let figures = [low(lows.one_percent_ms), low(lows.tenth_percent_ms), format!("{:.1} ms", lows.longest_ms)];
    let widths = labels.map(|s| measure(s, LABEL));
    let gap = (r.width - widths.iter().sum::<f32>()) / 2.0;
    let style = TextStyle::new(Face::Bold, 16.0);
    let mut x = r.x;
    for ((label, value), width) in labels.into_iter().zip(figures).zip(widths) {
        left(c, x, r.y + ROW / 2.0, label, LABEL, t.muted);
        let value = fit(&value, style, (r.right() - x).min(width + gap - 4.0));
        left(c, x, r.bottom() - ROW / 2.0, &value, style, t.fg);
        x += width + gap;
    }
}

fn pressure_colour(t: &Theme, level: u32) -> Rgb {
    match level {
        0 => t.ok,
        1 | 2 => t.warn,
        _ => if widgets::is_redline(t) { Theme::REDLINE_STRIPE } else { t.danger },
    }
}

fn memory(c: &mut Canvas, t: &Theme, r: Rect, vram: &Vram) {
    let y = r.y + ROW / 2.0;
    left(c, r.x, y, tr("VRAM"), LABEL, t.muted);
    let mut end = r.right();
    if let Some(level) = vram.pressure_level {
        let badge = format!("L{level}");
        let colour = pressure_colour(t, level);
        end = right(c, end, y, &badge, VALUE, colour);
        end = right(c, end, y, " · ", LABEL, t.subtle);
    }
    let limit = if vram.budget > 0 { vram.budget } else { vram.target.unwrap_or(0) };
    let of = if limit > 0 {
        crate::lang::pick(format!(" of {:.1} GB", gb(limit)), || format!(" / {:.1} GB", gb(limit)))
    } else {
        " GB".into()
    };
    let end = right(c, end, y, &of, LABEL, t.muted);
    let warn_limit = vram.target.filter(|&n| n > 0).unwrap_or(limit);
    let colour = if warn_limit > 0 && vram.used > warn_limit { t.warn } else { t.fg };
    right(c, end, y, &format!("{:.1}", gb(vram.used)), VALUE, colour);

    let bar = Rect::new(r.x, r.y + ROW + 6.0, r.width, 8.0);
    widgets::vram_bar_heat(c, t, bar, vram);
    let mut index = 0;
    let mut y = bar.bottom() + 8.0 + ROW / 2.0;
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
        y += ROW + 1.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_digit_rate_keeps_the_side_column_inside_the_padding() {
        let theme = Theme::EMBER;
        let mut canvas = Canvas::new(crate::Size::new(280.0, 40.0), 1.0, theme.bg);
        rate(&mut canvas, &theme, Rect::new(PAD, 0.0, 280.0 - 2.0 * PAD, 40.0), 1248.0, Some(312.0));
        let picture = canvas.finish(0.0);
        let rows = picture.pixels.chunks_exact(280);
        for row in rows {
            assert!(row[264..].iter().all(|pixel| *pixel == theme.bg.0));
        }
        // The real rate and its label both occupy the bottom line.
        let ink = |x| picture.pixels.chunks_exact(280).skip(18).any(|row| row[x] != theme.bg.0);
        assert!((250..264).any(ink));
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

    #[test]
    fn redline_overlay_renders_version_pill_gradient_and_vram_pressure_levels() {
        let theme = Theme::REDLINE;
        assert_eq!(pressure_colour(&theme, 0), theme.ok);
        assert_eq!(pressure_colour(&theme, 1), theme.warn);
        assert_eq!(pressure_colour(&theme, 2), theme.warn);
        assert_eq!(pressure_colour(&theme, 3), Theme::REDLINE_STRIPE);
        assert_eq!(pressure_colour(&theme, 4), Theme::REDLINE_STRIPE);

        for level in [0, 2, 4] {
            let v = super::super::PerfView {
                version: "v0.1.4".into(),
                fps: Some(28.0),
                frame_ms: Some(35.7),
                frames_ms: (0..90).map(|i| if i == 40 { 72.0 } else { 33.0 + (i % 5) as f32 }).collect(),
                frame_generation: Some(FrameGeneration { backend: "XeSS".into(), ratio: 3.0, fps: 84.0 }),
                render: Some(([1280, 720], [1920, 1080])),
                lows: Some(Lows { one_percent_ms: 48.0, tenth_percent_ms: 62.0, longest_ms: 72.0 }),
                full: Some(Box::new(super::super::Full {
                    vram: Some(Vram {
                        used: (6.6 * 1_073_741_824.0) as u64,
                        budget: (6.9 * 1_073_741_824.0) as u64,
                        target: Some((6.7 * 1_073_741_824.0) as u64),
                        pressure_level: Some(level),
                        pools: vec![crate::Pool { name: "Textures".into(), bytes: 1 << 30 }],
                    }),
                    ..Default::default()
                })),
                ..Default::default()
            };
            let pic = v.draw(&theme, 1.0);
            assert_eq!(pic.corner, 12);
            // Left racing-crimson rail pixel present on mid-row.
            let mid = (pic.height / 2) as usize * pic.width as usize;
            assert_eq!(pic.pixels[mid], Theme::REDLINE_STRIPE.0);
            // Compact panel respects requested opacity and renders frosted alpha when translucent.
            let compact = super::super::PerfView { full: None, ..v };
            let cpic = compact.draw_with_opacity(&theme, 1.0, 88);
            assert_eq!(cpic.corner, 12);
            assert!(cpic.alpha[(cpic.height / 2) as usize * cpic.width as usize + 8] < 255);
        }
    }
}
