//! Test strafer: quantized subtick yaw deltas.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};

use crate::cstypes;
use crate::math;
use crate::proto::{BaseUsercmd, Usercmd};
use crate::settings::MOVEMENT;
use crate::systems::{input, local, prediction};

use super::move_type;

const MIN_STRAFE_SPEED: f32 = 5.0;

static LAST_BUTTONS: AtomicUsize = AtomicUsize::new(0);
static LAST_PRESSED: AtomicUsize = AtomicUsize::new(0);
static HANDLED: AtomicBool = AtomicBool::new(false);
static SUBSTEP_COUNTER: AtomicI32 = AtomicI32::new(0);

pub fn handled_this_tick() -> bool {
    HANDLED.load(Ordering::Relaxed)
}

pub fn is_active() -> bool {
    if !MOVEMENT.airstrafe() {
        return false;
    }
    crate::systems::cvar_bool("sv_quantize_movement_input").unwrap_or(false)
}

fn movement_from_buttons(pressed: usize) -> (f32, f32) {
    let mut forward = 0.0;
    let mut left = 0.0;
    if pressed & cstypes::command_buttons::IN_FORWARD as usize != 0 {
        forward = 1.0;
    } else if pressed & cstypes::command_buttons::IN_BACK as usize != 0 {
        forward = -1.0;
    }
    if pressed & cstypes::command_buttons::IN_MOVELEFT as usize != 0 {
        left = -1.0;
    } else if pressed & cstypes::command_buttons::IN_MOVERIGHT as usize != 0 {
        left = 1.0;
    }
    (forward, left)
}

fn get_max_subtick_when(base: &BaseUsercmd) -> f32 {
    let mut max_when: f32 = 0.0;
    for i in 0..base.subtick_moves.size() {
        let step = base.subtick_moves.at::<crate::proto::SubtickMoveStep>(i);
        if step.is_null() {
            continue;
        }
        max_when = max_when.max(unsafe { (*step).when });
    }
    max_when
}

fn ref_ideal_angle(speed: f32, _dt: f32, wishspeed: f32, air_accel: f32, air_max_wishspeed: f32) -> f32 {
    if speed < 1.0 {
        return 15.0;
    }
    let accel_speed = wishspeed * air_accel * _dt;
    let mut cos_theta = if accel_speed >= air_max_wishspeed {
        air_max_wishspeed / (2.0 * speed)
    } else {
        (air_max_wishspeed - accel_speed) / speed
    };
    cos_theta = cos_theta.clamp(-1.0, 1.0);
    (cos_theta.acos() * (180.0 / std::f32::consts::PI)).max(1.0)
}

fn ref_air_strafer(
    vel_x: f32,
    vel_y: f32,
    target_yaw: f32,
    dt: f32,
    side_switch: bool,
    wishspeed: f32,
    air_accel: f32,
    air_max_wishspeed: f32,
) -> f32 {
    let speed = (vel_x * vel_x + vel_y * vel_y).sqrt();
    let theta = ref_ideal_angle(speed, dt, wishspeed, air_accel, air_max_wishspeed);
    if speed < 15.0 {
        return target_yaw;
    }
    let vel_angle = vel_y.atan2(vel_x) * (180.0 / std::f32::consts::PI);
    let mut vel_delta = target_yaw - vel_angle;
    math::normalize_angle(&mut vel_delta);
    if vel_delta.abs() > 2.0 {
        if vel_delta > 0.0 {
            let mut yaw = vel_angle + theta;
            math::normalize_angle(&mut yaw);
            return yaw;
        }
        let mut yaw = vel_angle - theta;
        math::normalize_angle(&mut yaw);
        return yaw;
    }
    if side_switch {
        let mut yaw = vel_angle + theta;
        math::normalize_angle(&mut yaw);
        return yaw;
    }
    let mut yaw = vel_angle - theta;
    math::normalize_angle(&mut yaw);
    yaw
}

fn ref_air_accel_sim(
    vel_x: &mut f32,
    vel_y: &mut f32,
    wishdir_yaw: f32,
    frame_time: f32,
    _friction: f32,
    wishspeed: f32,
    air_accel: f32,
    air_max_wishspeed: f32,
) {
    let yaw_rad = wishdir_yaw * (std::f32::consts::PI / 180.0);
    let wish_dir_x = yaw_rad.cos();
    let wish_dir_y = yaw_rad.sin();
    let capped = wishspeed.min(air_max_wishspeed);
    let dot = *vel_x * wish_dir_x + *vel_y * wish_dir_y;
    let add_speed = capped - dot;
    if add_speed <= 0.0 {
        return;
    }
    let accel_speed = wishspeed * air_accel * _friction * frame_time;
    let step = accel_speed.min(add_speed);
    *vel_x += wish_dir_x * step;
    *vel_y += wish_dir_y * step;
}

fn apply_yaw_subtick(base: &mut BaseUsercmd, when: f32, yaw_delta: f32) -> bool {
    let mut yaw_delta = yaw_delta;
    math::normalize_angle(&mut yaw_delta);
    if yaw_delta.abs() <= 0.01 {
        return false;
    }
    let step = input::acquire_subtick_step(&mut base.subtick_moves);
    if step.is_null() {
        return false;
    }
    unsafe {
        (*step).set_when(when);
        (*step).set_button(0);
        (*step).set_pressed(false);
        (*step).set_analog_forward_delta(0.0);
        (*step).set_analog_left_delta(0.0);
        (*step).set_yaw_delta(yaw_delta);
        (*step).set_pitch_delta(0.0);
    }
    true
}

pub fn check_button(current_buttons: usize, button: usize) {
    const MOVELEFT: usize = cstypes::command_buttons::IN_MOVELEFT as usize;
    const MOVERIGHT: usize = cstypes::command_buttons::IN_MOVERIGHT as usize;
    const FORWARD: usize = cstypes::command_buttons::IN_FORWARD as usize;
    const BACK: usize = cstypes::command_buttons::IN_BACK as usize;
    let mut last_pressed = LAST_PRESSED.load(Ordering::Relaxed);
    let last_buttons = LAST_BUTTONS.load(Ordering::Relaxed);
    let fresh = current_buttons & button != 0
        && (!(last_buttons & button != 0)
            || (button & MOVELEFT != 0 && last_pressed & MOVERIGHT == 0)
            || (button & MOVERIGHT != 0 && last_pressed & MOVELEFT == 0)
            || (button & FORWARD != 0 && last_pressed & BACK == 0)
            || (button & BACK != 0 && last_pressed & FORWARD == 0));
    if fresh {
        if button & MOVELEFT != 0 {
            last_pressed &= !MOVERIGHT;
        } else if button & MOVERIGHT != 0 {
            last_pressed &= !MOVELEFT;
        } else if button & FORWARD != 0 {
            last_pressed &= !BACK;
        } else if button & BACK != 0 {
            last_pressed &= !FORWARD;
        }
        last_pressed |= button;
    } else if current_buttons & button == 0 {
        last_pressed &= !button;
    }
    LAST_PRESSED.store(last_pressed, Ordering::Relaxed);
}

pub fn on_create_move(cmd: *mut Usercmd) {
    HANDLED.store(false, Ordering::Relaxed);
    if crate::features::combat::air_stop_this_command() {
        return;
    }
    if super::subtick_strafer::handled_this_tick() {
        return;
    }
    if !is_active() {
        return;
    }
    if super::jumpbug::active_this_tick() {
        return;
    }
    if cmd.is_null() {
        return;
    }
    let mt = {
        let snapshot = local::get();
        if snapshot.pawn == 0 {
            return;
        }
        move_type(snapshot.pawn)
    };
    if mt == cstypes::move_type::LADDER || mt == cstypes::move_type::NOCLIP {
        return;
    }
    let prestate = prediction::pre();
    if prestate.flags & cstypes::entity_flags::ON_GROUND != 0 {
        return;
    }
    if crate::features::combat::is_firing_this_tick() {
        return;
    }
    let base = unsafe { (*cmd).csgo_user_cmd.base_mut() };
    if base.is_null() {
        return;
    }
    let base = unsafe { &mut *base };
    let current_buttons = unsafe { (*cmd).buttons.value };
    if current_buttons & cstypes::command_buttons::IN_SPRINT as usize != 0 {
        return;
    }
    check_button(current_buttons, cstypes::command_buttons::IN_MOVELEFT as usize);
    check_button(current_buttons, cstypes::command_buttons::IN_MOVERIGHT as usize);
    check_button(current_buttons, cstypes::command_buttons::IN_FORWARD as usize);
    check_button(current_buttons, cstypes::command_buttons::IN_BACK as usize);
    LAST_BUTTONS.store(current_buttons, Ordering::Relaxed);

    let snapshot = local::get();
    if snapshot.pawn == 0 {
        return;
    }
    let velocity = prestate.networked_velocity;
    let speed_2d = (velocity.x * velocity.x + velocity.y * velocity.y).sqrt();
    let command_yaw = base.viewangles_ptr();
    let command_yaw = if command_yaw.is_null() {
        0.0
    } else {
        unsafe { (*command_yaw).y }
    };
    // antiaim intent not available; use command_yaw
    let last_pressed = LAST_PRESSED.load(Ordering::Relaxed);
    let player_move = movement_from_buttons(last_pressed);
    if player_move.0 == 0.0 && player_move.1 == 0.0 {
        return;
    }
    if speed_2d < MIN_STRAFE_SPEED {
        return;
    }
    let start_when = get_max_subtick_when(base);
    if start_when >= 0.99 {
        return;
    }
    let sv_airaccelerate = crate::systems::cvar_f32("sv_airaccelerate").unwrap_or(0.0);
    let sv_maxspeed = crate::systems::cvar_f32("sv_maxspeed").unwrap_or(0.0);
    let sv_air_max_wishspeed = crate::systems::cvar_f32("sv_air_max_wishspeed").unwrap_or(0.0);
    let surface_friction = prestate.surface_friction;
    let base_yaw_offset = (-player_move.1).atan2(player_move.0) * (180.0 / std::f32::consts::PI);
    let mut target_yaw = command_yaw + base_yaw_offset;
    math::normalize_angle(&mut target_yaw);
    let samples = super::strafe_math::sample_count(base.subtick_moves.size(), crate::settings::COMBAT.ragebot(), start_when);
    if samples == 0 {
        return;
    }
    let sub_frame = cstypes::TICK_INTERVAL / samples as f32;
    let when_step = (1.0 - start_when) / (samples + 1) as f32;
    let mut acc_yaw = command_yaw;
    let mut sim_vx = velocity.x;
    let mut sim_vy = velocity.y;
    let mut injected = 0;
    let counter = SUBSTEP_COUNTER.load(Ordering::Relaxed);
    for i in 1..=samples {
        let entry_side = (counter + i) % 2 == 0;
        let wishdir_yaw = ref_air_strafer(
            sim_vx,
            sim_vy,
            target_yaw,
            sub_frame,
            entry_side,
            sv_maxspeed,
            sv_airaccelerate,
            sv_air_max_wishspeed,
        );
        let mut target_view_yaw = wishdir_yaw - base_yaw_offset;
        math::normalize_angle(&mut target_view_yaw);
        let mut yaw_delta = target_view_yaw - acc_yaw;
        math::normalize_angle(&mut yaw_delta);
        let when_frac = start_when + i as f32 * when_step;
        if !apply_yaw_subtick(base, when_frac, yaw_delta) {
            break;
        }
        acc_yaw = target_view_yaw;
        ref_air_accel_sim(
            &mut sim_vx,
            &mut sim_vy,
            wishdir_yaw,
            sub_frame,
            surface_friction,
            sv_maxspeed,
            sv_airaccelerate,
            sv_air_max_wishspeed,
        );
        injected += 1;
    }
    if injected > 0 {
        HANDLED.store(true, Ordering::Relaxed);
        SUBSTEP_COUNTER.fetch_add(1, Ordering::Relaxed);
    }
}