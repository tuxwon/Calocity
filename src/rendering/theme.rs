//! Theme helpers shared by overlays, widgets and the menu.

use super::fonts;
use super::xdraw::{self, Color, CornerRadius, DrawList};

pub const BRAND: &str = "calocity";
pub const AUTHOR: &str = "surgethedude";
pub const HEADER_H: f32 = 24.0;
pub const ROW_H: f32 = 22.0;
pub const PADDING: f32 = 9.0;

pub const COL_ACCENT: Color = Color::rgba(174, 126, 226, 255);
pub const COL_DARK: Color = Color::rgba(25, 23, 29, 255);
pub const COL_TEXT: Color = Color::rgba(228, 224, 234, 255);
pub const COL_TEXT_DIM: Color = Color::rgba(150, 143, 161, 255);
pub const COL_CARD: Color = Color::rgba(29, 27, 33, 255);
pub const COL_ELEVATED: Color = Color::rgba(35, 32, 40, 255);
pub const COL_BORDER: Color = Color::rgba(49, 43, 57, 255);

/// Pushes the menu font onto the draw font stack for the scope of a panel.
pub struct FontScope {
    active: bool,
}

impl FontScope {
    pub fn new() -> Self {
        let active = match fonts::menu() {
            Some(f) => {
                xdraw::push_font(f as *const _ as *mut _);
                true
            }
            None => false,
        };
        Self { active }
    }
}

impl Default for FontScope {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for FontScope {
    fn drop(&mut self) {
        if self.active {
            xdraw::pop_font();
        }
    }
}

pub fn surface(dl: &mut DrawList, x: f32, y: f32, w: f32, h: f32) {
    dl.rect_filled(x, y, w, h, COL_CARD);
    dl.rect(x, y, w, h, COL_BORDER, 1.0, false);
}

pub fn header(dl: &mut DrawList, x: f32, y: f32, w: f32, title: &str) {
    dl.rect_filled(x + 1.0, y + 1.0, w - 2.0, HEADER_H - 1.0, COL_ELEVATED);
    dl.line(
        x + 1.0,
        y + HEADER_H,
        x + w - 1.0,
        y + HEADER_H,
        COL_ACCENT.alpha(140),
        1.0,
        false,
    );
    let th = xdraw::measure_text(title).1;
    dl.text(
        x + PADDING,
        (y + (HEADER_H - th) * 0.5).floor(),
        title,
        COL_TEXT,
    );
}

pub struct Row {
    pub label: String,
    pub value: String,
    pub value_color: Color,
}

impl Row {
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            value_color: Color::TRANSPARENT,
        }
    }
}

pub fn list_height(count: usize) -> f32 {
    HEADER_H + ROW_H * count as f32 + 1.0
}

pub fn list_width(title: &str, rows: &[Row], minimum: f32, maximum: f32) -> f32 {
    let _scope = FontScope::new();
    let mut width = minimum.max(xdraw::measure_text(title).0 + PADDING * 2.0);
    for r in rows {
        let vw = xdraw::measure_text(&r.value).0;
        let lw = xdraw::measure_text(&r.label).0;
        width = width.max(lw + vw + PADDING * 2.0 + 18.0);
    }
    width.min(maximum)
}

pub fn list_panel(
    dl: &mut DrawList,
    x: f32,
    y: f32,
    w: f32,
    title: &str,
    rows: &[Row],
    alpha: f32,
) {
    let _scope = FontScope::new();
    let base_alpha = dl.alpha();
    dl.push_alpha(base_alpha * alpha.clamp(0.0, 1.0));
    let height = list_height(rows.len());
    surface(dl, x, y, w, height);
    header(dl, x, y, w, title);
    for (i, r) in rows.iter().enumerate() {
        let ry = y + HEADER_H + i as f32 * ROW_H;
        let right = x + w - PADDING;
        if i > 0 {
            dl.line(x + PADDING, ry, right, ry, COL_BORDER.alpha(135), 1.0, false);
        }
        let (vw, vh) = xdraw::measure_text(&r.value);
        let reserve = if r.value.is_empty() { 0.0 } else { 14.0 };
        let label = truncate(
            &r.label,
            (right - x - PADDING - vw - reserve).max(0.0),
        );
        let lh = xdraw::measure_text(&label).1;
        dl.push_clip(x + 1.0, ry, w - 2.0, ROW_H);
        dl.text(
            x + PADDING,
            (ry + (ROW_H - lh) * 0.5).floor(),
            &label,
            COL_TEXT,
        );
        let value_color = if r.value_color.a > 0 {
            r.value_color
        } else {
            COL_ACCENT
        };
        dl.text(
            right - vw,
            (ry + (ROW_H - vh) * 0.5).floor(),
            &r.value,
            value_color,
        );
        dl.pop_clip();
    }
    dl.pop_alpha();
}

pub fn truncate(text: &str, max_width: f32) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    if xdraw::measure_text(text).0 <= max_width {
        return text.to_owned();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        candidate.push_str("...");
        if xdraw::measure_text(&candidate).0 > max_width {
            break;
        }
        out.push(ch);
    }
    out.push_str("...");
    out
}

pub fn watermark_width(segments: &[String]) -> f32 {
    let _scope = FontScope::new();
    let mut width = PADDING * 2.0;
    for (i, seg) in segments.iter().enumerate() {
        width += xdraw::measure_text(seg).0 + if i > 0 { 18.0 } else { 0.0 };
    }
    width
}

pub fn watermark(dl: &mut DrawList, x: f32, y: f32, w: f32, segments: &[String]) {
    let _scope = FontScope::new();
    const H: f32 = 26.0;
    surface(dl, x, y, w, H);
    dl.rect_filled(x + 1.0, y + 1.0, w - 2.0, H - 2.0, COL_ELEVATED);
    dl.line(x, y + H - 1.0, x + w, y + H - 1.0, COL_ACCENT.alpha(160), 1.0, false);
    dl.push_clip(x + 1.0, y + 1.0, w - 2.0, H - 2.0);
    let mut tx = x + PADDING;
    for (i, seg) in segments.iter().enumerate() {
        if i > 0 {
            dl.line(tx + 8.0, y + 7.0, tx + 8.0, y + H - 7.0, COL_BORDER, 1.0, false);
            tx += 18.0;
        }
        let (tw, th) = xdraw::measure_text(seg);
        let col = if i > 0 { COL_TEXT_DIM } else { COL_ACCENT };
        dl.text(tx, (y + (H - th) * 0.5).floor(), seg, col);
        tx += tw;
    }
    dl.pop_clip();
}

pub fn rounded(r: f32) -> CornerRadius {
    CornerRadius::all(r)
}
