//! Camera state and world-to-screen projection.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::math::{Matrix4x4, Vector2, Vector3};
use crate::memory;

const INVALID: f32 = 0xdead as f32;

#[derive(Clone, Copy, Default)]
pub struct Projection {
    pub screen: Vector2,
    pub w: f32,
    pub on_screen: bool,
}

struct State {
    matrix: Matrix4x4,
    origin: Vector3,
    angles: Vector3,
    fov: f32,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(State {
            matrix: Matrix4x4::default(),
            origin: Vector3::new(INVALID, INVALID, INVALID),
            angles: Vector3::new(INVALID, INVALID, INVALID),
            fov: INVALID,
        })
    })
}

static MATRIX_VALID: AtomicBool = AtomicBool::new(false);

pub fn update(view: usize) {
    update_matrix();
    let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
    if view != 0 {
        state.origin = memory::safe_read::<Vector3>(view).unwrap_or_default();
        state.angles = memory::safe_read::<Vector3>(view + 0xc).unwrap_or_default();
        state.fov = memory::safe_read::<f32>(view + 0x18).unwrap_or(INVALID);
    } else {
        state.origin = Vector3::new(INVALID, INVALID, INVALID);
        state.angles = Vector3::new(INVALID, INVALID, INVALID);
        state.fov = INVALID;
    }
}

pub fn update_matrix() {
    let address = crate::addresses::globals::get().view_matrix;
    if address == 0 {
        MATRIX_VALID.store(false, Ordering::Release);
        return;
    }
    let Some(matrix) = memory::safe_read::<Matrix4x4>(address) else {
        MATRIX_VALID.store(false, Ordering::Release);
        return;
    };
    let mut valid = true;
    let mut magnitude = 0.0f32;
    for row in &matrix.mat {
        for value in row {
            valid = valid && value.is_finite();
            magnitude += value.abs();
        }
    }
    valid = valid && magnitude > 0.001;
    if valid {
        state().lock().unwrap_or_else(|e| e.into_inner()).matrix = matrix;
    }
    MATRIX_VALID.store(valid, Ordering::Release);
}

pub fn has_camera() -> bool {
    MATRIX_VALID.load(Ordering::Acquire)
}

pub fn matrix() -> Matrix4x4 {
    state().lock().unwrap_or_else(|e| e.into_inner()).matrix
}

pub fn origin() -> Vector3 {
    state().lock().unwrap_or_else(|e| e.into_inner()).origin
}

pub fn angles() -> Vector3 {
    state().lock().unwrap_or_else(|e| e.into_inner()).angles
}

pub fn fov() -> f32 {
    state().lock().unwrap_or_else(|e| e.into_inner()).fov
}

fn project_into(matrix: &Matrix4x4, world: &Vector3) -> Option<(Vector2, f32)> {
    let m = &matrix.mat;
    let w = m[3][0] * world.x + m[3][1] * world.y + m[3][2] * world.z + m[3][3];
    if w < 0.001 {
        return None;
    }
    let x = m[0][0] * world.x + m[0][1] * world.y + m[0][2] * world.z + m[0][3];
    let y = m[1][0] * world.x + m[1][1] * world.y + m[1][2] * world.z + m[1][3];
    let (width, height) = crate::viewport::size();
    let inv_w = 1.0 / w;
    Some((
        Vector2::new(
            width * 0.5 * (1.0 + x * inv_w),
            height * 0.5 * (1.0 - y * inv_w),
        ),
        w,
    ))
}

pub fn project(world: &Vector3) -> Vector2 {
    if !has_camera() {
        return Vector2::new(INVALID, INVALID);
    }
    match project_into(&matrix(), world) {
        Some((screen, _)) => screen,
        None => Vector2::new(INVALID, INVALID),
    }
}

pub fn projection_valid(screen: &Vector2) -> bool {
    screen.x != INVALID && screen.y != INVALID
}

pub fn project_full(world: &Vector3) -> Projection {
    if !has_camera() {
        return Projection::default();
    }
    let Some((screen, w)) = project_into(&matrix(), world) else {
        return Projection::default();
    };
    let (width, height) = crate::viewport::size();
    Projection {
        screen,
        w,
        on_screen: w > 0.01
            && screen.x >= 0.0
            && screen.x < width
            && screen.y >= 0.0
            && screen.y < height,
    }
}
