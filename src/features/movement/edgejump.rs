//! Edge jump: jumps on the last tick the player still has ground under them.

use crate::cstypes;
use crate::math::{Vector2, Vector3};
use crate::proto::Usercmd;
use crate::settings::MOVEMENT;
use crate::systems::{local, prediction, tracing};

use super::{collision_hull, move_type};

pub fn on_create_move(cmd: *mut Usercmd) {
    if !MOVEMENT.edgejump() {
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
    let kind = move_type(snapshot.pawn);
    if kind == cstypes::move_type::LADDER || kind == cstypes::move_type::NOCLIP {
        return;
    }
    let velocity = prestate.networked_velocity;
    if velocity.length_2d() < 1.0 {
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
    let current_on_edge = check_edge(1);
    let next_on_edge = check_edge(2);
    if !next_on_edge || current_on_edge {
        return;
    }
    let velocity_xy = Vector2::new(velocity.x, velocity.y);
    let speed_xy = velocity_xy.length();
    let perp = if speed_xy >= 0.01 {
        Vector2::new(-velocity_xy.y / speed_xy, velocity_xy.x / speed_xy)
    } else {
        Vector2::new(0.0, 0.0)
    };
    const LATERAL: [f32; 9] = [0.0, 7.0, -7.0, 14.0, -14.0, 22.0, -22.0, 34.0, -34.0];
    let stair_step_ahead = |ticks_ahead: i32| -> bool {
        let delta = cstypes::TICK_INTERVAL * ticks_ahead as f32;
        let base_x = hull.origin.x + velocity.x * delta;
        let base_y = hull.origin.y + velocity.y * delta;
        for lateral in LATERAL {
            let wx = base_x + perp.x * lateral;
            let wy = base_y + perp.y * lateral;
            let start = Vector3::new(wx, wy, hull.origin.z + 2.0);
            let end = Vector3::new(wx, wy, hull.origin.z - 110.0);
            let result = tracing::trace_player_bbox(&start, &end, &bbox, &filter, movement);
            if result.fraction >= 1.0 || result.normal.z < standable {
                continue;
            }
            let step_down = hull.origin.z - result.position.z;
            if (0.12..=48.0).contains(&step_down) {
                return true;
            }
        }
        false
    };
    if stair_step_ahead(1) || stair_step_ahead(2) {
        return;
    }
    let cmd = unsafe { &mut *cmd };
    cmd.buttons.value |= cstypes::command_buttons::IN_JUMP as usize;
    cmd.buttons.value_changed |= cstypes::command_buttons::IN_JUMP as usize;
}
