//! Origin of the local pawn for the current frame, used by visuals.

use std::sync::{Mutex, OnceLock};

use crate::math::Vector3;
use crate::memory;
use crate::schema;

struct State {
    origin: Vector3,
    valid: bool,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(State {
            origin: Vector3::default(),
            valid: false,
        })
    })
}

pub fn update() {
    let local = crate::systems::local::get();
    let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
    if !local.is_alive || local.pawn == 0 {
        *state = State {
            origin: Vector3::default(),
            valid: false,
        };
        return;
    }
    let node = memory::safe_read::<usize>(local.pawn + schema!("C_BaseEntity", "m_pGameSceneNode"))
        .unwrap_or(0);
    if node == 0 {
        *state = State {
            origin: Vector3::default(),
            valid: false,
        };
        return;
    }
    state.origin = memory::safe_read::<Vector3>(node + schema!("CGameSceneNode", "m_vecAbsOrigin"))
        .unwrap_or_default();
    state.valid = true;
}

pub fn origin() -> Vector3 {
    state().lock().unwrap_or_else(|e| e.into_inner()).origin
}

pub fn valid() -> bool {
    state().lock().unwrap_or_else(|e| e.into_inner()).valid
}
