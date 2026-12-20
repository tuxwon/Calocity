//! Slow walk: scales movement input while grounded.

use crate::cstypes;
use crate::proto::Usercmd;
use crate::settings::MOVEMENT;
use crate::systems::{local, prediction};

pub fn on_create_move(cmd: *mut Usercmd) {
    if !MOVEMENT.slowwalk() {
        return;
    }
    let snapshot = local::get();
    if snapshot.pawn == 0 {
        return;
    }
    let prestate = prediction::pre();
    if prestate.flags & cstypes::entity_flags::ON_GROUND == 0 {
        return;
    }
    let cmd = unsafe { &mut *cmd };
    let base = cmd.csgo_user_cmd.base_mut();
    if base.is_null() {
        return;
    }
    let base = unsafe { &mut *base };
    let forward = base.forwardmove;
    let left = base.leftmove;
    if forward == 0.0 && left == 0.0 {
        return;
    }
    let target_ratio = MOVEMENT.slowwalk_speed() / 100.0;
    let length = (forward * forward + left * left).sqrt();
    if length < 0.001 {
        return;
    }
    let scaled = length.min(target_ratio);
    base.set_forwardmove((forward / length) * scaled);
    base.set_leftmove((left / length) * scaled);
}
