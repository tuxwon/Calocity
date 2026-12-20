//! Jump bug: ducks, then unducks and jumps at the landing fraction so the
//! player keeps forward speed and gains height.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::cstypes;
use crate::math::Vector3;
use crate::movement_prediction;
use crate::proto::Usercmd;
use crate::settings::MOVEMENT;
use crate::systems::{input, local, prediction, tracing};

use super::{collision_hull, move_type};

static ACTIVE: AtomicBool = AtomicBool::new(false);
static LANDING_FRACTION: AtomicU32 = AtomicU32::new(1.0f32.to_bits());

pub fn active_this_tick() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

pub fn landing_fraction() -> f32 {
    f32::from_bits(LANDING_FRACTION.load(Ordering::Relaxed))
}

pub fn on_create_move(cmd: *mut Usercmd) {
    ACTIVE.store(false, Ordering::Relaxed);
    if prediction::command_prepared() && !prediction::command_active() {
        return;
    }
    if !MOVEMENT.jumpbug() || super::edgebug::active_this_tick() {
        return;
    }
    let cmd_ref = unsafe { &mut *cmd };
    if cmd_ref.buttons.value & cstypes::command_buttons::IN_JUMP as usize == 0 {
        return;
    }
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
    if prediction::command_active() {
        let when = movement_prediction::jump_when(
            prestate.command_tick,
            prestate.ground_tick,
            prestate.ground_fraction,
            prestate.landed_tick,
            prestate.landed_fraction,
            prestate.next_jump_fraction,
        );
        let base = cmd_ref.csgo_user_cmd.base_mut();
        let Some(when) = when else { return };
        if base.is_null() {
            return;
        }
        let base = unsafe { &mut *base };
        let reserve = 4 + i32::from(crate::settings::COMBAT.ragebot());
        if !crate::subtick::reserve(base, reserve, when) {
            return;
        }
        let original = base.subtick_moves.current_size;
        let mut steps = [std::ptr::null_mut(); 4];
        for step in steps.iter_mut() {
            *step = input::acquire_subtick_step(&mut base.subtick_moves);
            if step.is_null() {
                base.subtick_moves.current_size = original;
                return;
            }
        }
        let duck = cstypes::command_buttons::IN_DUCK;
        let jump = cstypes::command_buttons::IN_JUMP;
        unsafe {
            (*steps[0]).set_button(duck);
            (*steps[0]).set_pressed(true);
            (*steps[0]).set_when(0.0);
            (*steps[1]).set_button(duck);
            (*steps[1]).set_pressed(false);
            (*steps[1]).set_when(when);
            (*steps[2]).set_button(jump);
            (*steps[2]).set_pressed(false);
            (*steps[2]).set_when(when);
            (*steps[3]).set_button(jump);
            (*steps[3]).set_pressed(true);
            (*steps[3]).set_when(when);
        }
        crate::subtick::sort(base);
        LANDING_FRACTION.store(when.to_bits(), Ordering::Relaxed);
        ACTIVE.store(true, Ordering::Relaxed);
        return;
    }
    let movement = super::movement_services(snapshot.pawn);
    if movement == 0 {
        return;
    }
    let duck_amount = crate::memory::safe_read::<f32>(
        movement + crate::schema!("CCSPlayer_MovementServices", "m_flDuckAmount"),
    )
    .unwrap_or(0.0);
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
    let active = result.normal.z >= 0.98 || dot >= 0.0;
    let when = result.fraction.clamp(0.001, 0.99);
    LANDING_FRACTION.store(when.to_bits(), Ordering::Relaxed);
    let base = cmd_ref.csgo_user_cmd.base_mut();
    if base.is_null() {
        return;
    }
    let base = unsafe { &mut *base };
    let active = active && result.normal.z >= 0.985;
    let duck = cstypes::command_buttons::IN_DUCK;
    let jump = cstypes::command_buttons::IN_JUMP;
    if let Some(step) = unsafe { input::acquire_subtick_step(&mut base.subtick_moves).as_mut() } {
        step.set_button(duck);
        step.set_pressed(true);
        step.set_when(0.0);
        step.set_analog_forward_delta(0.0);
        step.set_analog_left_delta(0.0);
    }
    if let Some(step) = unsafe { input::acquire_subtick_step(&mut base.subtick_moves).as_mut() } {
        step.set_button(duck);
        step.set_pressed(false);
        step.set_when(when);
        step.set_analog_forward_delta(0.0);
        step.set_analog_left_delta(0.0);
    }
    if let Some(step) = unsafe { input::acquire_subtick_step(&mut base.subtick_moves).as_mut() } {
        step.set_button(jump);
        step.set_pressed(false);
        step.set_when(when);
        step.set_analog_forward_delta(0.0);
        step.set_analog_left_delta(0.0);
    }
    if let Some(step) = unsafe { input::acquire_subtick_step(&mut base.subtick_moves).as_mut() } {
        step.set_button(jump);
        step.set_pressed(true);
        step.set_when(when);
        step.set_analog_forward_delta(0.0);
        step.set_analog_left_delta(0.0);
    }
    ACTIVE.store(active, Ordering::Relaxed);
}
