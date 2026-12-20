//! Embedded font faces loaded once when the renderer comes up.

use std::sync::{Mutex, OnceLock};

use super::xdraw::{self, Font};

pub const INTER_BOLD: &[u8] = include_bytes!("../../assets/fonts/inter_bold.ttf");
pub const MUSEO_BOLD: &[u8] = include_bytes!("../../assets/fonts/museo_bold.ttf");
pub const PIXEL7_SMALLEST: &[u8] = include_bytes!("../../assets/fonts/pixel7_smallest.ttf");

#[derive(Default)]
pub struct Fonts {
    pub inter_bold: Option<&'static Font>,
    pub menu: Option<&'static Font>,
    pub smallest_pixel7: Option<&'static Font>,
    initialized: bool,
}

static FONTS: OnceLock<Mutex<Fonts>> = OnceLock::new();

/// The renderer owns every font for its whole lifetime, so the reference is
/// valid for as long as the draw lists exist.
fn to_ref(ptr: *mut Font) -> Option<&'static Font> {
    if ptr.is_null() {
        None
    } else {
        Some(unsafe { &*ptr })
    }
}

pub fn state() -> &'static Mutex<Fonts> {
    FONTS.get_or_init(|| Mutex::new(Fonts::default()))
}

pub fn initialize() -> bool {
    let mut fonts = state().lock().unwrap_or_else(|e| e.into_inner());
    if fonts.initialized {
        return true;
    }
    // Load only the faces that are still missing, so a retry after a partial
    // failure never leaks a second atlas for an already loaded face.
    if fonts.inter_bold.is_none() {
        fonts.inter_bold = to_ref(xdraw::load_font(INTER_BOLD, 16.0, 1024, 1024));
    }
    if fonts.menu.is_none() {
        fonts.menu = to_ref(xdraw::load_font(MUSEO_BOLD, 13.0, 1024, 1024));
    }
    if fonts.smallest_pixel7.is_none() {
        fonts.smallest_pixel7 =
            to_ref(xdraw::load_font(PIXEL7_SMALLEST, 10.5, 512, 512));
    }
    fonts.initialized = fonts.menu.is_some();
    if fonts.initialized {
        if let Some(menu) = fonts.menu {
            xdraw::set_primary_font(menu as *const Font as *mut Font);
        }
    }
    fonts.initialized
}

pub fn initialized() -> bool {
    state().lock().map(|f| f.initialized).unwrap_or(false)
}

pub fn inter_bold() -> Option<&'static Font> {
    state().lock().ok().and_then(|f| f.inter_bold)
}

pub fn menu() -> Option<&'static Font> {
    state().lock().ok().and_then(|f| f.menu)
}

pub fn smallest() -> Option<&'static Font> {
    state().lock().ok().and_then(|f| f.smallest_pixel7)
}
