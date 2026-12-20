//! Fast ladder: turns ladder movement into a straight climb.

use crate::cstypes;
use crate::math;
use crate::proto::Usercmd;
use crate::settings::MOVEMENT;
use crate::systems::{input, local};

use super::move_type;

pub fn on_create_move(cmd: *mut Usercmd) {
    if !MOVEMENT.fastladder() {
        return;
    }
    let snapshot = local::get();
    if snapshot.pawn == 0 || move_type(snapshot.pawn) != cstypes::move_type::LADDER {
        return;
    }
    let cmd = unsafe { &mut *cmd };
    let base = cmd.csgo_user_cmd.base_mut();
    if base.is_null() {
        return;
    }
    let base = unsafe { &mut *base };
    let forward = base.forwardmove;
    let side = base.leftmove;
    if forward == 0.0 && side == 0.0 {
        return;
    }
    let going_up = if forward.abs() > 0.01 {
        forward > 0.0
    } else {
        input::get_view_angles().x < 0.0
    };
    let mut modified = input::get_view_angles();
    modified.x = 89.0;
    modified.y += if going_up { -90.0 } else { 90.0 };
    math::normalize_angles(&mut modified);
    base.set_forwardmove(-1.0);
    base.set_leftmove(if going_up { 1.0 } else { -1.0 });
    let mut buttons = cmd.buttons.value;
    buttons &= !((cstypes::command_buttons::IN_FORWARD
        | cstypes::command_buttons::IN_BACK
        | cstypes::command_buttons::IN_MOVELEFT
        | cstypes::command_buttons::IN_MOVERIGHT) as usize);
    buttons |= cstypes::command_buttons::IN_BACK as usize;
    buttons |= if going_up {
        cstypes::command_buttons::IN_MOVELEFT as usize
    } else {
        cstypes::command_buttons::IN_MOVERIGHT as usize
    };
    cmd.buttons.value = buttons;
    let view = base.viewangles_mut();
    if !view.is_null() {
        let view = unsafe { &mut *view };
        view.set_x(modified.x);
        view.set_y(modified.y);
        view.set_z(0.0);
    }
}
