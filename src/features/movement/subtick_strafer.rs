//! Subtick strafer: builds a dense list of subtick move steps on the 1/64 grid.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};


use crate::cstypes;
use crate::math;
use crate::proto::Usercmd;
use crate::settings::MOVEMENT;
use crate::systems::{input, local, prediction};

use super::strafe_math;

static LAST_BUTTONS: AtomicUsize = AtomicUsize::new(0);
static LAST_PRESSED: AtomicUsize = AtomicUsize::new(0);
static SIDE_SWITCH: AtomicBool = AtomicBool::new(false);
static HANDLED: AtomicBool = AtomicBool::new(false);

pub fn handled_this_tick() -> bool {
    HANDLED.load(Ordering::Relaxed)
}

pub fn on_create_move(cmd: *mut Usercmd) {
    let buttons = if cmd.is_null() { 0 } else { unsafe { (*cmd).buttons.value } };
    on_create_move_with_buttons(cmd, buttons);
}

pub fn on_create_move_with_buttons(cmd: *mut Usercmd, input_buttons: usize) {
    HANDLED.store(false, Ordering::Relaxed);
    if cmd.is_null() {
        return;
    }
    if !MOVEMENT.subtick_strafer.get() && !MOVEMENT.airstrafe() {
        return;
    }
    if super::jumpbug::active_this_tick() {
        return;
    }
    if crate::features::combat::is_firing_this_tick() {
        return;
    }
    if crate::features::combat::should_stop() {
        return;
    }
    // projectile trajectory stop not ported; skip.
    let snapshot = local::get();
    if !snapshot.is_alive || snapshot.pawn == 0 {
        return;
    }
    let pre = prediction::pre();
    if (pre.flags & cstypes::entity_flags::ON_GROUND) != 0
        && !super::bhop::jumped_this_command()
    {
        return;
    }
    let buttons = unsafe { (*cmd).buttons.value };
    if buttons & cstypes::command_buttons::IN_SPRINT as usize != 0 {
        return;
    }
    let mt = super::move_type(snapshot.pawn);
    if mt == cstypes::move_type::LADDER || mt == cstypes::move_type::NOCLIP {
        return;
    }
    let base = unsafe { (*cmd).csgo_user_cmd.base_mut() };
    if base.is_null() {
        return;
    }
    let base = unsafe { &mut *base };
    let takeoff = if (pre.flags & cstypes::entity_flags::ON_GROUND) != 0 {
        super::bhop::jump_fraction()
    } else {
        0.0
    };
    if strafe_math::sample_count(base.subtick_moves.size(), crate::settings::COMBAT.ragebot(), takeoff)
        == 0
    {
        return;
    }
    let movement = super::movement_services(snapshot.pawn);
    let air_accelerate = crate::systems::cvar_f32("sv_airaccelerate").unwrap_or(0.0);
    let air_max_wishspeed = crate::systems::cvar_f32("sv_air_max_wishspeed").unwrap_or(0.0);
    let quantize = crate::systems::cvar_bool("sv_quantize_movement_input").unwrap_or(false);
    let maxspeed = crate::systems::cvar_f32("sv_maxspeed").unwrap_or(0.0);
    let gravity = crate::systems::cvar_f32("sv_gravity").unwrap_or(0.0);
    let stamina_recovery = crate::systems::cvar_f32("sv_staminarecoveryrate").unwrap_or(0.0);
    if movement == 0
        || air_accelerate == 0.0
        || air_max_wishspeed == 0.0
        || maxspeed == 0.0
        || gravity == 0.0
        || stamina_recovery == 0.0
    {
        return;
    }

    // track pressed buttons
    let mut last_pressed = LAST_PRESSED.load(Ordering::Relaxed);
    let ib = input_buttons;
    let check = |last_pressed: &mut usize, button: usize, opposite: usize, ib: usize| {
        if ib & button == 0 {
            *last_pressed &= !button;
        } else {
            let last_buttons = LAST_BUTTONS.load(Ordering::Relaxed);
            if (last_buttons & button == 0) || ((*last_pressed & opposite) == 0) {
                *last_pressed = (*last_pressed & !opposite) | button;
            }
        }
    };
    check(&mut last_pressed, cstypes::command_buttons::IN_MOVELEFT as usize, cstypes::command_buttons::IN_MOVERIGHT as usize, ib);
    check(&mut last_pressed, cstypes::command_buttons::IN_MOVERIGHT as usize, cstypes::command_buttons::IN_MOVELEFT as usize, ib);
    check(&mut last_pressed, cstypes::command_buttons::IN_FORWARD as usize, cstypes::command_buttons::IN_BACK as usize, ib);
    check(&mut last_pressed, cstypes::command_buttons::IN_BACK as usize, cstypes::command_buttons::IN_FORWARD as usize, ib);
    LAST_PRESSED.store(last_pressed, Ordering::Relaxed);
    LAST_BUTTONS.store(ib, Ordering::Relaxed);

    let mut offset = 0.0f32;
    if last_pressed & cstypes::command_buttons::IN_MOVELEFT as usize != 0 {
        offset = 90.0;
    } else if last_pressed & cstypes::command_buttons::IN_MOVERIGHT as usize != 0 {
        offset = -90.0;
    }
    if last_pressed & cstypes::command_buttons::IN_FORWARD as usize != 0 {
        offset *= 0.5;
    } else if last_pressed & cstypes::command_buttons::IN_BACK as usize != 0 {
        offset = -offset * 0.5 + 180.0;
    }
    let target_yaw = math::normalize_yaw(input::get_camera_angles().y + offset);
    let command_yaw = base.viewangles_ptr();
    let command_yaw = if command_yaw.is_null() {
        0.0
    } else {
        unsafe { (*command_yaw).y }
    };
    if !target_yaw.is_finite() || !command_yaw.is_finite() {
        return;
    }

    let mut move_speed = maxspeed.min(260.0);
    let movement_max = crate::memory::safe_read::<f32>(movement + crate::schema!("CPlayer_MovementServices", "m_flMaxspeed")).unwrap_or(0.0);
    if movement_max > 0.0 {
        move_speed = move_speed.min(movement_max);
    }
    let ctx = crate::features::combat::ctx();
    if ctx.valid && ctx.max_speed > 0.0 {
        move_speed = move_speed.min(ctx.max_speed);
    }
    if (pre.flags & cstypes::entity_flags::DUCKING) != 0 || (buttons & cstypes::command_buttons::IN_DUCK as usize) != 0 {
        move_speed *= 0.34;
    }
    let gravity_scale = crate::memory::safe_read::<f32>(snapshot.pawn + crate::schema!("C_BaseEntity", "m_flActualGravityScale")).unwrap_or(1.0);
    let config = strafe_math::Parameters {
        move_speed,
        air_accelerate,
        air_max_wishspeed,
        gravity: gravity * gravity_scale,
        stamina_recovery,
        quantize,
    };
    let mut state = strafe_math::State {
        velocity_x: pre.networked_velocity.x,
        velocity_y: pre.networked_velocity.y,
        velocity_z: pre.networked_velocity.z,
        friction: pre.surface_friction,
        stamina: pre.stamina,
        forward: pre.last_movement_impulses.x,
        left: pre.last_movement_impulses.y,
        yaw_delta: 0.0,
        side_switch: SIDE_SWITCH.load(Ordering::Relaxed),
    };
    if (pre.movement_buttons & (cstypes::command_buttons::IN_FORWARD as usize | cstypes::command_buttons::IN_BACK as usize)) == 0 {
        state.forward = 0.0;
    }
    if (pre.movement_buttons & (cstypes::command_buttons::IN_MOVELEFT as usize | cstypes::command_buttons::IN_MOVERIGHT as usize)) == 0 {
        state.left = 0.0;
    }
    // bunnyhop speed clamp
    let bunnyhopping = crate::systems::cvar_bool("sv_enablebunnyhopping").unwrap_or(false);
    if (pre.flags & cstypes::entity_flags::ON_GROUND) != 0 && !bunnyhopping {
        let limit = movement_max * 1.1;
        let speed = (state.velocity_x * state.velocity_x + state.velocity_y * state.velocity_y + state.velocity_z * state.velocity_z).sqrt();
        if limit > 0.0 && speed > limit {
            state.velocity_x *= limit / speed;
            state.velocity_y *= limit / speed;
            state.velocity_z *= limit / speed;
        }
    }

    let ticks = strafe_math::sample_count(base.subtick_moves.size(), crate::settings::COMBAT.ragebot(), takeoff);
    // Use adaptive count not available; use ticks from sample_count (min). For dense, use 32 cap.
    let ticks = ticks.max(1);
    let direction = strafe_math::make_directions(target_yaw, command_yaw);
    let mut injected = 0;
    for i in 0..ticks {
        let mut next = state;
        let sample = strafe_math::advance(
            &mut next,
            &config,
            &direction,
            strafe_math::sample_fraction(takeoff, i, ticks),
            strafe_math::sample_fraction(takeoff, i + 1, ticks),
        );
        let step = input::acquire_subtick_step(&mut base.subtick_moves);
        if step.is_null() {
            break;
        }
        unsafe {
            (*step).set_when(sample.when);
            (*step).set_analog_forward_delta(sample.forward_delta);
            (*step).set_analog_left_delta(sample.left_delta);
            if sample.yaw_delta != 0.0 {
                (*step).set_yaw_delta(sample.yaw_delta);
            }
        }
        state = next;
        injected += 1;
    }
    if injected == 0 {
        return;
    }
    base.set_forwardmove(state.forward);
    base.set_leftmove(state.left);
    let cmd_ref = unsafe { &mut *cmd };
    cmd_ref.buttons.set_button(cstypes::command_buttons::IN_FORWARD as usize, state.forward > 0.0);
    cmd_ref.buttons.set_button(cstypes::command_buttons::IN_BACK as usize, state.forward < 0.0);
    cmd_ref.buttons.set_button(cstypes::command_buttons::IN_MOVELEFT as usize, state.left > 0.0);
    cmd_ref.buttons.set_button(cstypes::command_buttons::IN_MOVERIGHT as usize, state.left < 0.0);
    crate::subtick::sort(base);
    SIDE_SWITCH.store(state.side_switch, Ordering::Relaxed);
    HANDLED.store(true, Ordering::Relaxed);
}