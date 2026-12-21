use super::layout::*;
use super::{Control, Row, Setting, SettingsMotion, SettingsView, Target, SIZE};
use crate::text::{baseline, fit, measure, Face, TextStyle};
use crate::widgets::{self, ButtonLook, Stepper};
use crate::{Canvas, Picture, Point, Rect, Rgb, Theme, Vram};

/// Card surface colour: `#161B26` on the Redline obsidian theme, `t.panel` on
/// other presets so light themes and contrast checks stay balanced.
fn card_fill(t: &Theme) -> Rgb {
    if widgets::is_redline(t) { Rgb::hex(0x161b26) } else { t.panel }
}

pub(super) fn panel(
    view: &SettingsView, theme: &Theme, scale: f32, opacity: u32, motion: SettingsMotion<'_>,
) -> Picture {
    let mut canvas = Canvas::panel(SIZE, scale, theme.bg, opacity);
    header(&mut canvas, theme, view, motion.badge);
    rail(&mut canvas, theme, view, motion);
    lead(&mut canvas, theme, view);
    list(&mut canvas, theme, view, motion.hover_alpha);
    if let Some(memory) = &view.vram {
        vram(&mut canvas, theme, memory);
    }
    if view.info != Default::default() {
        info(&mut canvas, theme, view);
    }
    footer(&mut canvas, theme, view);
    canvas.outline(PANEL, 10.0, 1.0, theme.line);
    // Crisp crimson racing accent bar along the top edge.
    canvas.fill(Rect::new(24.0, 0.0, SIZE.width - 48.0, 2.0), Theme::REDLINE_STRIPE);
    canvas.finish(10.0)
}

fn text(c: &mut Canvas, x: f32, y: f32, s: &str, style: TextStyle, colour: Rgb) -> f32 {
    c.text(Point::new(x, baseline(y, style)), s, style, colour)
}

fn centred(c: &mut Canvas, rect: Rect, s: &str, style: TextStyle, colour: Rgb) {
    let s = fit(s, style, rect.width);
    text(c, rect.center().x - measure(&s, style) / 2.0, rect.center().y, &s, style, colour);
}

fn header_badge_text(view: &SettingsView, arch: Option<&str>) -> Option<String> {
    let mut parts: Vec<String> = Vec::with_capacity(3);
    if let Some(arch) = arch.filter(|s| !s.is_empty()) {
        parts.push(arch.to_owned());
    }
    if let Some(fps) = view.fps.filter(|v| v.is_finite() && *v >= 0.0) {
        parts.push(format!("{fps:.0} FPS"));
    }
    if let Some(vram) = &view.vram {
        let gb = vram.used as f64 / 1_073_741_824.0;
        if gb > 0.0 {
            parts.push(format!("{gb:.1} GB"));
        }
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn header(c: &mut Canvas, t: &Theme, view: &SettingsView, arch: Option<&str>) {
    c.surface(HEADER, 0.0, t.panel);
    c.fill(rule(0.0, HEADER.bottom() - 1.0, HEADER.right()), t.line);
    let mark_w = widgets::wordmark(c, t, Point::new(LOGO.x, LOGO.y), LOGO.height);
    let mark_right = LOGO.x + mark_w;

    if let Some(badge) = header_badge_text(view, arch) {
        let style = TextStyle::new(Face::SemiBold, 12.0);
        let max_w = (CLOSE.x - 14.0 - mark_right.max(BADGE_MIN_X)).max(0.0);
        let label = fit(&badge, style, (max_w - 22.0).max(0.0));
        if !label.is_empty() && max_w >= 56.0 {
            let w = (measure(&label, style) + 20.0).min(max_w);
            let rect = Rect::new(CLOSE.x - 12.0 - w, (HEADER_H - BADGE_H) / 2.0, w, BADGE_H);
            c.surface(rect, BADGE_H / 2.0, card_fill(t));
            c.outline(rect, BADGE_H / 2.0, 1.0, t.line);
            // Tiny crimson live dot inside the badge.
            c.circle(Point::new(rect.x + 9.0, rect.center().y), 2.5, Theme::REDLINE_STRIPE);
            text(c, rect.x + 15.0, rect.center().y, &label, style, t.muted);
        }
    }

    let hover = view.hover == Some(Target::Close);
    if hover {
        c.rounded(CLOSE, 7.0, t.surface);
    }
    let style = TextStyle::new(Face::SemiBold, 14.5);
    let y = CLOSE.center().y;
    let x = CLOSE.x + 10.0;
    let width = text(c, x, y, &super::labels().close, style, if hover { t.fg } else { t.muted });
    widgets::key_cap(c, t, Point::new(x + width + 8.0, y), "Esc");
}

fn rail(c: &mut Canvas, t: &Theme, view: &SettingsView, motion: SettingsMotion<'_>) {
    c.surface(RAIL, 0.0, t.panel.mix(t.bg, 0.35));
    c.fill(Rect::new(RAIL.right() - 1.0, RAIL.y, 1.0, RAIL.height), t.line);
    let hover_alpha = motion.hover_alpha.clamp(0.0, 1.0);
    let mut active_center = None;
    for (i, rect) in tabs(view) {
        let active = i == view.tab;
        let hovered = view.hover == Some(Target::Tab(i));
        let colour = if active {
            widgets::tab_rail_pill(c, t, rect);
            active_center = Some(rect.center().y);
            t.fg
        } else if hovered {
            let fill = t.panel.mix(t.bg, 0.35).mix(t.hover, hover_alpha);
            c.rounded(rect, 7.0, fill);
            t.fg
        } else {
            t.muted
        };
        let label = fit(&view.tabs[i], TAB, rect.width - 24.0);
        text(c, rect.x + 14.0, rect.center().y, &label, TAB, colour);
    }
    if let Some(target_y) = motion.tab_indicator_y.or(active_center) {
        let bar_h = 20.0;
        let y = (target_y - bar_h / 2.0).clamp(RAIL.y + 8.0, RAIL.bottom() - bar_h - 8.0);
        let bar = Rect::new(10.0, y, 3.0, bar_h);
        c.rounded(bar, 1.5, Theme::REDLINE_STRIPE);
    }
}

fn lead(c: &mut Canvas, t: &Theme, view: &SettingsView) {
    let middle = LEAD.center().y;
    let mut width = LEAD.width;
    let mut right_limit = LEAD.right();
    if let Some(fps) = view.fps.filter(|v| v.is_finite() && *v >= 0.0) {
        let unit = TextStyle::new(Face::ItalicBold, 13.0);
        let number = TextStyle::new(Face::ItalicBlack, 28.0);
        let y = baseline(middle, number);
        let unit_x = LEAD.right() - measure("FPS", unit);
        let digits = format!("{fps:.0}");
        let x = unit_x - 5.0 - measure(&digits, number);
        c.text(Point::new(x, y), &digits, number, t.fg);
        c.text(Point::new(unit_x, y), "FPS", unit, t.muted);
        right_limit = x - 16.0;
        width = right_limit - LEAD.x;
    }
    if let Some(limit) = &view.limiter {
        let banner = Rect::new(LEAD.x, LEAD.y, LEAD.width, LEAD.height);
        c.surface(banner, 9.0, card_fill(t));
        c.outline(banner, 9.0, 1.0, if limit.urgent { t.warn } else { t.line });
        if limit.urgent {
            c.clipped(Rect::new(banner.x, banner.y, 3.0, banner.height), |c| {
                c.rounded(banner, 9.0, t.warn);
            });
        }
        let mut detail = String::new();
        for s in [&limit.figure, &limit.tip].into_iter().flatten().filter(|s| !s.is_empty()) {
            if !detail.is_empty() {
                detail.push(' ');
            }
            detail.push_str(s);
            if !s.ends_with(['.', '!', '?']) {
                detail.push('.');
            }
        }
        let text_x = LEAD.x + 14.0;
        let max_w = (right_limit - text_x - 8.0).max(0.0);
        let y = if detail.is_empty() { middle } else { middle - 9.0 };
        let colour = if limit.urgent { t.warn } else { t.fg };
        text(c, text_x, y, &fit(&limit.headline, TITLE, max_w), TITLE, colour);
        if !detail.is_empty() {
            text(c, text_x, middle + 10.5, &fit(&detail, NOTE, max_w), NOTE, t.muted);
        }
    } else if let Some(tab_name) = view.tabs.get(view.tab) {
        let title = TextStyle::new(Face::Heading, 22.0);
        text(c, LEAD.x + 2.0, middle, &fit(tab_name, title, width), title, t.fg);
        c.fill(rule(LEAD.x, LEAD.bottom() - 1.0, LEAD.right()), t.line);
    }
}

fn list(c: &mut Canvas, t: &Theme, view: &SettingsView, hover_alpha: f32) {
    let list = List::new(view);
    let fill = card_fill(t);
    c.clipped(LIST, |c| {
        for group_rect in list.visible_groups() {
            c.surface(group_rect, 10.0, fill);
            c.outline(group_rect, 10.0, 1.0, t.line);
        }
        for (i, rect, line) in list.visible_rows() {
            match &view.rows[i] {
                Row::Heading { title, major, .. } => {
                    let style = if *major {
                        TextStyle::new(Face::Bold, 14.5)
                    } else {
                        TextStyle::new(Face::Bold, 13.5)
                    };
                    let y = rect.y + line.title_middle;
                    if y + NOTE_HEIGHT / 2.0 > LIST.bottom() {
                        break;
                    }
                    let right = rect.right() - (LABEL_X - rect.x);
                    let heading_colour = if *major { t.fg } else { t.muted };
                    text(c, LABEL_X, y, &fit(title, style, right - LABEL_X), style, heading_colour);
                    let mut y = rect.y + line.note_top;
                    for note in &line.notes {
                        text(c, LABEL_X, y + NOTE_HEIGHT / 2.0, note, NOTE, t.muted);
                        y += NOTE_HEIGHT;
                    }
                    c.fill(rule(rect.x + 12.0, rect.bottom() - 1.0, rect.right() - 12.0), t.line.mix(fill, 0.35));
                }
                Row::Setting(setting) => {
                    row(c, t, view, i, rect, setting, fill, hover_alpha);
                    if !line.is_last_in_group {
                        c.fill(rule(rect.x + 14.0, rect.bottom() - 1.0, rect.right() - 14.0), t.line.mix(fill, 0.55));
                    }
                }
            }
        }
    });
    if let Some(thumb) = list.thumb() {
        let hover = matches!(view.hover, Some(Target::Scrollbar(_)));
        c.rounded(thumb, 2.0, if hover { t.muted } else { t.line_strong });
    }
}

fn row(
    c: &mut Canvas, t: &Theme, view: &SettingsView, i: usize, rect: Rect,
    setting: &Setting, card_bg: Rgb, hover_alpha: f32,
) {
    let selected = view.selected == i;
    let inner_row = Rect::new(rect.x + 6.0, rect.y + 3.0, rect.width - 12.0, rect.height - 6.0);
    if selected {
        c.rounded(inner_row, 7.0, t.surface);
        c.rounded(Rect::new(inner_row.x + 2.0, inner_row.y + 8.0, 2.5, inner_row.height - 16.0), 1.25, Theme::REDLINE_STRIPE);
    } else if matches!(view.hover, Some(Target::Row(n)) if n == i) {
        c.rounded(inner_row, 7.0, card_bg.mix(t.hover, hover_alpha.clamp(0.0, 1.0) * 0.55));
    }
    let y = rect.center().y;
    let control = control_rect(&setting.control, y);
    let label = label(setting, control);
    text(c, LABEL_X, y, &label.text, LABEL, t.fg);
    if let (Some(tag), Some(bounds)) = (&setting.tag, label.tag) {
        let (line, ink) = if tag.warn { (t.warn, t.warn) } else { (t.line_strong, t.muted) };
        c.outline(bounds, 5.0, 1.0, line);
        centred(c, bounds.inset(4.0), &tag.text, TAG, ink);
    }
    if let Some(dot) = label.dot {
        c.circle(dot, DOT_RADIUS, t.accent);
    }

    let hover = view.hover;
    let pressed = hover == Some(Target::Press(i));
    match &setting.control {
        Control::Stepper { value, index, count } => {
            let hover = match hover {
                Some(Target::Previous(n)) if n == i => -1,
                Some(Target::Next(n)) if n == i => 1,
                _ => 0,
            };
            let stepper = Stepper {
                value, pips: (*index, *count), previous: *index > 0, next: *index < count.saturating_sub(1),
                hover, selected,
            };
            widgets::stepper(c, t, control, &stepper);
        }
        Control::Switch(on) => {
            if hover == Some(Target::Switch(i)) {
                c.rounded(highlight(control), 16.0, t.hover);
            }
            widgets::switch(c, t, control, *on);
        }
        Control::Slider { value, fraction } => {
            if matches!(hover, Some(Target::Slider(n, _)) if n == i) {
                c.rounded(highlight(control), 7.0, t.hover);
            }
            widgets::slider(c, t, control, *fraction);
            let bounds = slider_value(control);
            let s = fit(value, VALUE, bounds.width);
            text(c, bounds.right() - measure(&s, VALUE), y, &s, VALUE, t.fg);
        }
        Control::Key { text, listening } => {
            let look = if *listening { ButtonLook::Listening } else { ButtonLook::Key };
            widgets::button(c, t, control, text, look, pressed, selected);
        }
        Control::Button(text) => widgets::button(c, t, control, text, ButtonLook::Plain, pressed, selected),
        Control::Fixed(value) => centred(c, control, value, VALUE, t.muted),
    }
}

fn card(c: &mut Canvas, t: &Theme, rect: Rect) {
    c.surface(rect, 10.0, card_fill(t));
    c.outline(rect, 10.0, 1.0, t.line);
}

fn vram(c: &mut Canvas, t: &Theme, memory: &Vram) {
    card(c, t, VRAM);
    let y = VRAM.y + 24.0;
    let bold = TextStyle::new(Face::Bold, BODY.size);
    text(c, BAR.x, y, &super::labels().vram_in_use, bold, t.fg);
    let gb = |bytes: u64| bytes as f64 / 1_073_741_824.0;
    let limit = memory.target.unwrap_or(memory.budget);
    let suffix = if limit == 0 { " GB".into() } else { crate::lang::pick(format!(" of {:.1} GB", gb(limit)), || format!(" / {:.1} GB", gb(limit))) };
    let x = BAR.right() - measure(&suffix, BODY);
    let used = format!("{:.1}", gb(memory.used));
    let used_colour = widgets::vram_heat_colour(t, memory);
    text(c, x - measure(&used, bold), y, &used, bold, if used_colour == t.ok { t.fg } else { used_colour });
    text(c, x, y, &suffix, BODY, t.muted);
    widgets::vram_bar_heat(c, t, BAR, memory);
}

fn info(c: &mut Canvas, t: &Theme, view: &SettingsView) {
    let layout = InfoCard::new(view);
    card(c, t, layout.rect);
    let x = layout.rect.x + INSET;
    let mut y = layout.title_y + TITLE_HEIGHT / 2.0;
    for title in &layout.title {
        text(c, x, y, title, TITLE, t.fg);
        y += TITLE_HEIGHT;
    }
    y = layout.notice_y + NOTE_HEIGHT / 2.0;
    for line in &layout.notice {
        text(c, x, y, line, BODY, t.warn);
        y += NOTE_HEIGHT;
    }
    y = layout.about_y + NOTE_HEIGHT / 2.0;
    for line in &layout.about {
        text(c, x, y, line, BODY, t.muted);
        y += NOTE_HEIGHT;
    }
    y = layout.facts_y + NOTE_HEIGHT / 2.0;
    for (label, value) in view.info.facts.iter().take(layout.fact_count) {
        let label = fit(label, BODY, INNER / 2.0);
        let width = text(c, x, y, &label, BODY, t.muted);
        let style = TextStyle::new(Face::SemiBold, BODY.size);
        let value = fit(value, style, INNER - width - 14.0);
        text(c, x + INNER - measure(&value, style), y, &value, style, t.fg);
        y += FACT_HEIGHT;
    }
    if let Some(rect) = layout.reset {
        widgets::button(c, t, rect, &super::labels().reset, ButtonLook::Plain, view.hover == Some(Target::Reset), false);
    }
}

fn footer(c: &mut Canvas, t: &Theme, view: &SettingsView) {
    c.surface(FOOT, 0.0, t.panel);
    c.fill(rule(FOOT.x, FOOT.y, FOOT.right()), t.line);
    let style = TextStyle::new(Face::SemiBold, 13.0);
    let y = FOOT.center().y;
    let version = fit(&format!("REDLINE {}", view.version), style, 220.0);
    let left = EDGE + text(c, EDGE, y, &version, style, t.muted) + 18.0;
    let mut x = FOOT.right() - EDGE;
    // Signature concise shortcut strip at bottom-right.
    let shortcuts = [("F11", "FG"), ("F9", "Perf"), ("F10", "Menü")];
    let sep = "·";
    let sep_w = measure(sep, style);
    for (idx, (key, action)) in shortcuts.iter().enumerate() {
        let hint = crate::KeyHint { keys: vec![(*key).to_owned()], action: (*action).to_owned() };
        let w = widgets::key_hint_width(&hint);
        let start = x - w;
        if start < left {
            break;
        }
        widgets::key_hint(c, t, Point::new(start, y), &hint);
        x = start - 8.0;
        if idx + 1 < shortcuts.len() && x - sep_w >= left {
            text(c, x - sep_w, y, sep, style, t.subtle);
            x -= sep_w + 8.0;
        }
    }
    if let Some(status) = &view.status {
        let s = fit(&status.text, style, (x - left - 10.0).max(0.0));
        text(c, left, y, &s, style, if status.problem { t.danger } else { t.fg });
    }
}
