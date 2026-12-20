//! Bunny hop: places a fresh jump edge on the first landable fraction.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::cstypes;
use crate::math::Vector3;
use crate::movement_prediction;
use crate::proto::Usercmd;
use crate::settings::MOVEMENT;
use crate::systems::{input, local, prediction, tracing};

use super::{collision_hull, move_type, movement_services};

static WANTS_JUMP: AtomicBool = AtomicBool::new(false);
static JUMPED: AtomicBool = AtomicBool::new(false);
static JUMP_FRACTION: AtomicU32 = AtomicU32::new(0);
static NEXT_JUMP_FRACTION: AtomicU32 = AtomicU32::new(0);

pub fn jumped_this_command() -> bool {
    JUMPED.load(Ordering::Relaxed)
}

pub fn jump_fraction() -> f32 {
    f32::from_bits(JUMP_FRACTION.load(Ordering::Relaxed))
}

fn next_fraction() -> f32 {
    f32::from_bits(NEXT_JUMP_FRACTION.load(Ordering::Relaxed))
}

fn store_next(value: f32) {
    NEXT_JUMP_FRACTION.store(value.to_bits(), Ordering::Relaxed);
}

fn valid_movement(snapshot: &crate::systems::local::Snapshot) -> bool {
    if !snapshot.is_alive || snapshot.pawn == 0 {
        return false;
    }
    let kind = move_type(snapshot.pawn);
    kind != cstypes::move_type::LADDER && kind != cstypes::move_type::NOCLIP
}

fn jump_cooldown(snapshot: &crate::systems::local::Snapshot) -> f32 {
    if prediction::command_prepared() {
        return prediction::pre().next_jump_fraction;
    }
    let movement = movement_services(snapshot.pawn);
    let Some(penalty) = crate::systems::cvar_f32("sv_jump_spam_penalty_time") else {
        return 0.0;
    };
    let from_global = crate::signatures::find("prediction_from_global")
        .map(|signature| signature.resolve())
        .unwrap_or(0);
    if movement == 0 || snapshot.controller == 0 || from_global == 0 {
        return 0.0;
    }
    let tick = crate::memory::safe_read::<i32>(
        snapshot.controller + crate::schema!("CBasePlayerController", "m_nTickBase"),
    )
    .unwrap_or(0);
    let identity = crate::memory::safe_read::<usize>(
        snapshot.pawn + crate::schema!("CEntityInstance", "m_pEntity"),
    )
    .unwrap_or(0);
    let world = if identity != 0 {
        crate::memory::safe_read::<u32>(identity + 0x38).unwrap_or(0)
    } else {
        0
    };
    type FromGlobalFn = unsafe extern "system" fn(*mut i32, i32, u32);
    let from_global: FromGlobalFn = unsafe { crate::memory::as_fn(from_global) };
    let mut world_tick = 0i32;
    unsafe { from_global(&mut world_tick, tick, world) };
    let modern_jump = movement + crate::schema!("CCSPlayer_MovementServices", "m_ModernJump");
    let last_tick = crate::memory::safe_read::<i32>(
        modern_jump + crate::schema!("CCSPlayerModernJump", "m_nLastActualJumpPressTick"),
    )
    .unwrap_or(0);
    let last_fraction = crate::memory::safe_read::<f32>(
        modern_jump + crate::schema!("CCSPlayerModernJump", "m_flLastActualJumpPressFrac"),
    )
    .unwrap_or(0.0);
    movement_prediction::next_jump_fraction(last_tick, last_fraction, world_tick, penalty)
}

fn press_jump(cmd: &mut Usercmd, when: f32) -> bool {
    if !when.is_finite() || !(0.0..1.0).contains(&when) {
        return false;
    }
    let base = cmd.csgo_user_cmd.base_mut();
    if base.is_null() {
        return false;
    }
    let base = unsafe { &mut *base };
    let reserve = 2 + i32::from(crate::settings::COMBAT.ragebot());
    if !crate::subtick::reserve(base, reserve, when) {
        return false;
    }
    let grid = (when * 64.0).round() / 64.0;
    let mut when = when;
    for index in 0..base.subtick_moves.size() {
        let step = base.subtick_moves.at::<crate::proto::SubtickMoveStep>(index);
        if step.is_null() {
            continue;
        }
        let input_when = unsafe { (*step).when };
        if (input_when * 64.0).round() / 64.0 == grid {
            when = when.max(input_when);
        }
    }
    if when >= 1.0 {
        return false;
    }
    let original = base.subtick_moves.current_size;
    let release = input::acquire_subtick_step(&mut base.subtick_moves);
    let press = if release.is_null() {
        std::ptr::null_mut()
    } else {
        input::acquire_subtick_step(&mut base.subtick_moves)
    };
    if release.is_null() || press.is_null() {
        base.subtick_moves.current_size = original;
        return false;
    }
    unsafe {
        (*release).set_when(when);
        (*release).set_button(cstypes::command_buttons::IN_JUMP);
        (*release).set_pressed(false);
        (*press).set_when(when);
        (*press).set_button(cstypes::command_buttons::IN_JUMP);
        (*press).set_pressed(true);
    }
    crate::subtick::sort(base);
    JUMPED.store(true, Ordering::Relaxed);
    JUMP_FRACTION.store(when.to_bits(), Ordering::Relaxed);
    true
}

fn predict_landing_fraction(
    pawn: usize,
    movement: usize,
    prestate: &prediction::State,
    holding_duck: bool,
) -> Option<f32> {
    if prestate.networked_velocity.z > 0.0 {
        return None;
    }
    let duck_amount = crate::memory::safe_read::<f32>(
        movement + crate::schema!("CCSPlayer_MovementServices", "m_flDuckAmount"),
    )
    .unwrap_or(0.0);
    let hull = collision_hull(pawn, movement);
    let mut origin = prestate.networked_origin;
    let mut maxs = hull.maxs;
    if holding_duck && duck_amount > 0.0 {
        let standing_height = 72.0f32;
        origin.z -= (standing_height - maxs.z) * 0.5;
        maxs.z = standing_height;
    }
    let filter = tracing::make_player_movement_filter(pawn, hull.mask, 11)?;
    let gravity = crate::systems::cvar_f32("sv_gravity")?;
    let standable = crate::systems::cvar_f32("sv_standable_normal")?;
    let gravity_scale = crate::memory::safe_read::<f32>(
        pawn + crate::schema!("C_BaseEntity", "m_flActualGravityScale"),
    )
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
    if result.fraction <= 0.0 || result.fraction >= 1.0 || result.normal.z < standable {
        return None;
    }
    Some(((result.fraction * 64.0).round() / 64.0).clamp(1.0 / 64.0, 63.0 / 64.0))
}

pub fn before_prediction(cmd: *mut Usercmd) {
    if cmd.is_null() {
        return;
    }
    let cmd_ref = unsafe { &mut *cmd };
    WANTS_JUMP.store(
        cmd_ref.buttons.value & cstypes::command_buttons::IN_JUMP as usize != 0,
        Ordering::Relaxed,
    );
    JUMPED.store(false, Ordering::Relaxed);
    JUMP_FRACTION.store(0, Ordering::Relaxed);
    store_next(0.0);
    if !WANTS_JUMP.load(Ordering::Relaxed) || super::jumpbug::active_this_tick() {
        return;
    }
    let snapshot = local::get();
    if !valid_movement(&snapshot) {
        WANTS_JUMP.store(false, Ordering::Relaxed);
        return;
    }
    let next = jump_cooldown(&snapshot);
    store_next(next);
    let state = prediction::pre();
    if state.flags & cstypes::entity_flags::ON_GROUND == 0 || !next.is_finite() || next >= 1.0 {
        return;
    }
    let automatic = crate::systems::cvar_i32("sv_autobunnyhopping").unwrap_or(0) != 0;
    if automatic || !MOVEMENT.bhop() {
        let jumped = automatic
            || (next == 0.0
                && state.movement_buttons & cstypes::command_buttons::IN_JUMP as usize == 0);
        JUMPED.store(jumped, Ordering::Relaxed);
        JUMP_FRACTION.store(next.to_bits(), Ordering::Relaxed);
        return;
    }
    press_jump(cmd_ref, next);
}

pub fn on_create_move(cmd: *mut Usercmd) {
    if !prediction::command_active() {
        fallback_create_move(cmd);
        return;
    }
    if !WANTS_JUMP.load(Ordering::Relaxed)
        || JUMPED.load(Ordering::Relaxed)
        || !MOVEMENT.bhop()
        || super::jumpbug::active_this_tick()
    {
        return;
    }
    if crate::systems::cvar_i32("sv_autobunnyhopping").unwrap_or(0) != 0 {
        return;
    }
    let state = prediction::pre();
    let when = movement_prediction::jump_when(
        state.command_tick,
        state.ground_tick,
        state.ground_fraction,
        state.landed_tick,
        state.landed_fraction,
        state.next_jump_fraction,
    );
    if let Some(when) = when {
        if cmd.is_null() {
            return;
        }
        press_jump(unsafe { &mut *cmd }, when);
    }
}

fn fallback_create_move(cmd: *mut Usercmd) {
    if cmd.is_null()
        || !WANTS_JUMP.load(Ordering::Relaxed)
        || JUMPED.load(Ordering::Relaxed)
        || !MOVEMENT.bhop()
        || super::jumpbug::active_this_tick()
    {
        return;
    }
    if crate::systems::cvar_i32("sv_autobunnyhopping").unwrap_or(0) != 0 {
        return;
    }
    let cmd_ref = unsafe { &mut *cmd };
    if cmd_ref.buttons.value & cstypes::command_buttons::IN_JUMP as usize == 0 {
        return;
    }
    let snapshot = local::get();
    if !valid_movement(&snapshot) {
        return;
    }
    let prestate = prediction::pre();
    if prestate.flags & cstypes::entity_flags::ON_GROUND != 0 {
        press_jump(cmd_ref, next_fraction());
        return;
    }
    let movement = movement_services(snapshot.pawn);
    if movement == 0 {
        return;
    }
    let holding_duck = cmd_ref.buttons.value & cstypes::command_buttons::IN_DUCK as usize != 0;
    let Some(landing) = predict_landing_fraction(snapshot.pawn, movement, &prestate, holding_duck)
    else {
        return;
    };
    press_jump(cmd_ref, landing.max(next_fraction()));
}
