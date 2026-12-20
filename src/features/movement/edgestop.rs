//! Edge stop: stops the player at an edge without stepping off it.

use crate::cstypes;
use crate::math::Vector3;
use crate::proto::Usercmd;
use crate::settings::MOVEMENT;
use crate::systems::{local, prediction, tracing};

use super::{collision_hull, move_type};

const MOVE_BUTTONS: usize = cstypes::command_buttons::IN_FORWARD as usize
    | cstypes::command_buttons::IN_BACK as usize
    | cstypes::command_buttons::IN_MOVELEFT as usize
    | cstypes::command_buttons::IN_MOVERIGHT as usize;

fn apply_buttons(cmd: &mut Usercmd, forward: f32, left: f32) {
    cmd.buttons.value &= !MOVE_BUTTONS;
    if forward > 0.0 {
        cmd.buttons.value |= cstypes::command_buttons::IN_FORWARD as usize;
    } else if forward < 0.0 {
        cmd.buttons.value |= cstypes::command_buttons::IN_BACK as usize;
    }
    if left > 0.0 {
        cmd.buttons.value |= cstypes::command_buttons::IN_MOVELEFT as usize;
    } else if left < 0.0 {
        cmd.buttons.value |= cstypes::command_buttons::IN_MOVERIGHT as usize;
    }
}

pub fn on_create_move(cmd: *mut Usercmd) {
    if !MOVEMENT.edgestop() || MOVEMENT.edgejump() {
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
    let velocity = prestate.networked_velocity;
    let speed = velocity.length_2d();
    let kind = move_type(snapshot.pawn);
    if kind == cstypes::move_type::LADDER || kind == cstypes::move_type::NOCLIP {
        return;
    }
    let movement = super::movement_services(snapshot.pawn);
    if movement == 0 {
        return;
    }
    let hull = collision_hull(snapshot.pawn, movement);
    let Some(filter) = tracing::make_player_movement_filter(snapshot.pawn, hull.mask, 11) else {
        return;
    };
    let Some(standable) = crate::systems::cvar_f32("sv_standable_normal") else {
        return;
    };
    let bbox = tracing::BboxCollision {
        mins: hull.mins,
        maxs: hull.maxs,
    };
    let check_edge = |ticks_ahead: i32| -> bool {
        let mut predicted = hull.origin;
        predicted.x += velocity.x * cstypes::TICK_INTERVAL * ticks_ahead as f32;
        predicted.y += velocity.y * cstypes::TICK_INTERVAL * ticks_ahead as f32;
        let start = Vector3::new(predicted.x, predicted.y, predicted.z + 2.0);
        let end = Vector3::new(predicted.x, predicted.y, predicted.z - 4.0);
        let result = tracing::trace_player_bbox(&start, &end, &bbox, &filter, movement);
        result.fraction >= 1.0 || result.normal.z < standable
    };
    let at_edge = check_edge(1);
    let mut approaching_edge = false;
    if !at_edge && speed > 1.0 {
        let friction = crate::systems::cvar_f32("sv_friction").unwrap_or(0.0);
        let stop_speed = crate::systems::cvar_f32("sv_stopspeed").unwrap_or(0.0);
        let denominator = friction * prestate.surface_friction * speed.max(stop_speed)
            * cstypes::TICK_INTERVAL;
        if denominator > 0.0 {
            let ticks_needed = ((speed / denominator).ceil() as i32).max(2);
            for ahead in 2..=ticks_needed + 2 {
                if check_edge(ahead) {
                    approaching_edge = true;
                    break;
                }
            }
        }
    }
    if !at_edge && !approaching_edge {
        return;
    }
    let cmd = unsafe { &mut *cmd };
    let base = cmd.csgo_user_cmd.base_mut();
    if base.is_null() {
        return;
    }
    let base = unsafe { &mut *base };
    let view = base.viewangles_ptr();
    let view_yaw = if view.is_null() { 0.0 } else { unsafe { (*view).y } };
    let view_yaw_rad = view_yaw * (std::f32::consts::PI / 180.0);
    let max_weapon_speed = 250.0f32;
    let stop = |base: &mut crate::proto::BaseUsercmd, rotation: f32, move_speed: f32| {
        let fwd = (move_speed / max_weapon_speed).clamp(0.0, 1.0);
        base.set_forwardmove((rotation.cos() * fwd).clamp(-1.0, 1.0));
        base.set_leftmove((rotation.sin() * fwd * -1.0).clamp(-1.0, 1.0));
    };
    let accelerate = crate::systems::cvar_f32("sv_accelerate").unwrap_or(0.0);
    let accel_speed = accelerate * max_weapon_speed * prestate.surface_friction * cstypes::TICK_INTERVAL;
    if at_edge {
        let forward = base.forwardmove;
        let left = base.leftmove;
        let wish_x = view_yaw_rad.cos() * forward - view_yaw_rad.sin() * left;
        let wish_y = view_yaw_rad.sin() * forward + view_yaw_rad.cos() * left;
        let wish_len = (wish_x * wish_x + wish_y * wish_y).sqrt();
        if wish_len > 0.001 {
            let norm_x = wish_x / wish_len;
            let norm_y = wish_y / wish_len;
            let test_x = hull.origin.x + norm_x * 4.0;
            let test_y = hull.origin.y + norm_y * 4.0;
            let start = Vector3::new(test_x, test_y, hull.origin.z + 2.0);
            let end = Vector3::new(test_x, test_y, hull.origin.z - 4.0);
            let result = tracing::trace_player_bbox(&start, &end, &bbox, &filter, movement);
            let input_toward_edge = result.fraction >= 1.0 || result.normal.z < standable;
            if input_toward_edge {
                let pushback_yaw = norm_y.atan2(norm_x) * (180.0 / std::f32::consts::PI) + 180.0;
                let rotation = (view_yaw - pushback_yaw) * (std::f32::consts::PI / 180.0);
                let forward = (rotation.cos() * 0.3).clamp(-1.0, 1.0);
                let left = (rotation.sin() * -0.3).clamp(-1.0, 1.0);
                base.set_forwardmove(forward);
                base.set_leftmove(left);
                apply_buttons(cmd, forward, left);
                if speed <= 5.0 {
                    return;
                }
            }
        }
        if speed > 1.0 {
            let stop_yaw = velocity.y.atan2(velocity.x) * (180.0 / std::f32::consts::PI) + 180.0;
            let rotation = (view_yaw - stop_yaw) * (std::f32::consts::PI / 180.0);
            let move_speed = if speed < accel_speed { speed } else { max_weapon_speed };
            stop(base, rotation, move_speed);
            apply_buttons(cmd, base.forwardmove, base.leftmove);
        }
        return;
    }
    let stop_yaw = velocity.y.atan2(velocity.x) * (180.0 / std::f32::consts::PI) + 180.0;
    let rotation = (view_yaw - stop_yaw) * (std::f32::consts::PI / 180.0);
    let move_speed = if speed < accel_speed { speed } else { max_weapon_speed };
    stop(base, rotation, move_speed);
    apply_buttons(cmd, base.forwardmove, base.leftmove);
}
