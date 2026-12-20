//! Deferred mouse-delta injection for the legit aimbot.
//!
//! The delta is accumulated from the cheat thread and applied on the game's
//! input-processing thread where the live view angles are writable.

use std::sync::{Mutex, OnceLock};

use crate::memory;

#[derive(Clone, Copy, Default)]
struct Pending {
    pitch: f32,
    yaw: f32,
}

fn pending() -> &'static Mutex<Pending> {
    static PENDING: OnceLock<Mutex<Pending>> = OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(Pending::default()))
}

pub fn add_mouse_delta(pitch_degrees: f32, yaw_degrees: f32) {
    let mut state = pending().lock().unwrap_or_else(|e| e.into_inner());
    state.pitch += pitch_degrees;
    state.yaw += yaw_degrees;
}

pub fn on_process_input_event(csgo_input: usize, slot: i32) {
    if slot != 0 || csgo_input == 0 {
        return;
    }
    let mut state = pending().lock().unwrap_or_else(|e| e.into_inner());
    if state.pitch == 0.0 && state.yaw == 0.0 {
        return;
    }
    let pitch_address = csgo_input + 1672;
    let yaw_address = csgo_input + 1676;
    let mut pitch = memory::safe_read::<f32>(pitch_address).unwrap_or(0.0) + state.pitch;
    let yaw = memory::safe_read::<f32>(yaw_address).unwrap_or(0.0) + state.yaw;
    pitch = pitch.clamp(-89.0, 89.0);
    memory::write(pitch_address, pitch);
    memory::write(yaw_address, yaw);
    state.pitch = 0.0;
    state.yaw = 0.0;
}
