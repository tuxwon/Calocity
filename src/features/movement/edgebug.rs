//! Edge bug: ducks at the landing fraction so the player slides along the edge.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::cstypes;
use crate::math::Vector3;
use crate::proto::Usercmd;
use crate::settings::MOVEMENT;
use crate::systems::{input, local, prediction, tracing};

use super::{collision_hull, move_type};

static ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn active_this_tick() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

fn mode_allows(mode: i32, holding_jump: bool, vel2d: f32, vz: f32) -> bool {
    match mode {
        2 => !holding_jump,
        3 => vel2d > 15.0,
        4 => vel2d > 25.0 && vz < -100.0,
        _ => true,
    }
}

fn edge_geometry_ok(mode: i32, left_ok: bool, right_ok: bool) -> bool {
    if mode == 0 {
        return true;
    }
    !(left_ok && right_ok)
}

fn side_has_ground(
    reference: &Vector3,
    offset_x: f32,
    offset_y: f32,
    bbox: &tracing::BboxCollision,
    filter: &tracing::PlayerMovementFilter,
    movement: usize,
    standable: f32,
) -> bool {
    let start = Vector3::new(reference.x + offset_x, reference.y + offset_y, reference.z + 2.0);
    let end = Vector3::new(reference.x + offset_x, reference.y + offset_y, reference.z - 4.0);
    let result = tracing::trace_player_bbox(&start, &end, bbox, filter, movement);
    result.fraction > 0.0 && result.fraction < 1.0 && result.normal.z >= standable
}

pub fn on_create_move(cmd: *mut Usercmd) {
    ACTIVE.store(false, Ordering::Relaxed);
    if !MOVEMENT.edgebug() {
        return;
    }
    let mode = MOVEMENT.edgebug_mode();
    let passes = MOVEMENT.edgebug_passes();
    let snapshot = local::get();
    if snapshot.pawn == 0 {
        return;
    }
    let kind = move_type(snapshot.pawn);
    if kind == cstypes::move_type::LADDER || kind == cstypes::move_type::NOCLIP {
        return;
    }
    let prestate = prediction::pre();
    if prestate.flags & cstypes::entity_flags::ON_GROUND != 0 {
        return;
    }
    if prestate.networked_velocity.z > 0.0 {
        return;
    }
    let cmd_ref = unsafe { &mut *cmd };
    let holding_jump = cmd_ref.buttons.value & cstypes::command_buttons::IN_JUMP as usize != 0;
    let vel2d = prestate.networked_velocity.length_2d();
    if !mode_allows(mode, holding_jump, vel2d, prestate.networked_velocity.z) {
        return;
    }
    let movement = super::movement_services(snapshot.pawn);
    if movement == 0 {
        return;
    }
    let duck_amount = crate::schema!(
        "CCSPlayer_MovementServices",
        "m_flDuckAmount"
    );
    let duck_amount = crate::memory::safe_read::<f32>(movement + duck_amount).unwrap_or(0.0);
    let holding_duck = cmd_ref.buttons.value & cstypes::command_buttons::IN_DUCK as usize != 0;
    let hull = collision_hull(snapshot.pawn, movement);
    let mut origin = prestate.networked_origin;
    let mut maxs = hull.maxs;
    if holding_duck && duck_amount > 0.0 {
        let standing_height = 72.0f32;
        let duck_diff = standing_height - maxs.z;
        origin.z -= duck_diff * 0.5;
        maxs.z = standing_height;
    }
    let Some(filter) = tracing::make_player_movement_filter(snapshot.pawn, hull.mask, 11) else {
        return;
    };
    let gravity = crate::systems::cvar_f32("sv_gravity").unwrap_or(0.0);
    let Some(standable) = crate::systems::cvar_f32("sv_standable_normal") else {
        return;
    };
    let gravity_scale =
        crate::memory::safe_read::<f32>(snapshot.pawn + crate::schema!("C_BaseEntity", "m_flGravityScale"))
            .unwrap_or(0.0);
    let mut velocity = prestate.networked_velocity;
    velocity.z -= gravity_scale * gravity * cstypes::TICK_INTERVAL * 0.5;
    let start = origin;
    let end = Vector3::new(
        origin.x + velocity.x * cstypes::TICK_INTERVAL,
        origin.y + velocity.y * cstypes::TICK_INTERVAL,
        origin.z + velocity.z * cstypes::TICK_INTERVAL - 2.0,
    );
    let bbox = tracing::BboxCollision {
        mins: hull.mins,
        maxs,
    };
    let result = tracing::trace_player_bbox(&start, &end, &bbox, &filter, movement);
    if !(result.fraction > 0.0 && result.fraction < 1.0) || result.normal.z < standable {
        return;
    }
    let dot = velocity.x * result.normal.x + velocity.y * result.normal.y;
    if !(result.normal.z >= 0.98 || dot >= 0.0) {
        return;
    }
    let length = (velocity.x * velocity.x + velocity.y * velocity.y).sqrt();
    let (perp_x, perp_y) = if length > 0.01 {
        (-velocity.y / length, velocity.x / length)
    } else {
        (1.0, 0.0)
    };
    let side_distance = 14.0f32.max(maxs.x.abs().max(maxs.y.abs()) * 1.25);
    let reference = Vector3::new(result.position.x, result.position.y, origin.z);
    let left_ok = side_has_ground(
        &reference,
        -perp_x * side_distance,
        -perp_y * side_distance,
        &bbox,
        &filter,
        movement,
        standable,
    );
    let right_ok = side_has_ground(
        &reference,
        perp_x * side_distance,
        perp_y * side_distance,
        &bbox,
        &filter,
        movement,
        standable,
    );
    if !edge_geometry_ok(mode, left_ok, right_ok) {
        return;
    }
    let when = result.fraction.clamp(0.001, 0.99);
    let base = cmd_ref.csgo_user_cmd.base_mut();
    if base.is_null() {
        return;
    }
    let base = unsafe { &mut *base };
    ACTIVE.store(true, Ordering::Relaxed);
    let segment = when / passes as f32;
    for pass in 0..passes {
        let down_at = segment * pass as f32;
        let up_at = segment * (pass + 1) as f32;
        if let Some(step) = unsafe { input::acquire_subtick_step(&mut base.subtick_moves).as_mut() } {
            step.set_button(cstypes::command_buttons::IN_DUCK);
            step.set_pressed(true);
            step.set_when(down_at);
            step.set_analog_forward_delta(0.0);
            step.set_analog_left_delta(0.0);
        }
        if let Some(step) = unsafe { input::acquire_subtick_step(&mut base.subtick_moves).as_mut() } {
            step.set_button(cstypes::command_buttons::IN_DUCK);
            step.set_pressed(false);
            step.set_when(up_at);
            step.set_analog_forward_delta(0.0);
            step.set_analog_left_delta(0.0);
        }
    }
    if MOVEMENT.edgebug_include_jump_steps() && holding_jump {
        if let Some(step) = unsafe { input::acquire_subtick_step(&mut base.subtick_moves).as_mut() } {
            step.set_button(cstypes::command_buttons::IN_JUMP);
            step.set_pressed(false);
            step.set_when(when);
            step.set_analog_forward_delta(0.0);
            step.set_analog_left_delta(0.0);
        }
        if let Some(step) = unsafe { input::acquire_subtick_step(&mut base.subtick_moves).as_mut() } {
            step.set_button(cstypes::command_buttons::IN_JUMP);
            step.set_pressed(true);
            step.set_when(when);
            step.set_analog_forward_delta(0.0);
            step.set_analog_left_delta(0.0);
        }
    }
}
