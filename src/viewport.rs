//! Back-buffer size shared by projection and drawing.

use std::sync::atomic::{AtomicU32, Ordering};

static WIDTH: AtomicU32 = AtomicU32::new(0);
static HEIGHT: AtomicU32 = AtomicU32::new(0);

pub fn set(width: u32, height: u32) {
    WIDTH.store(width, Ordering::Relaxed);
    HEIGHT.store(height, Ordering::Relaxed);
}

pub fn size() -> (f32, f32) {
    (
        WIDTH.load(Ordering::Relaxed) as f32,
        HEIGHT.load(Ordering::Relaxed) as f32,
    )
}
