//! Air strafing on the 1/64 grid, including shift counter-strafe.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::cstypes;
use crate::math::{self, Vector3};
use crate::proto::Usercmd;
use crate::settings::MOVEMENT;
use crate::systems::{input, local, prediction};

use super::{move_type, movement_services, strafe_math};

static LAST_BUTTONS: AtomicUsize = AtomicUsize::new(0);
static LAST_PRESSED: AtomicUsize = AtomicUsize::new(0);
static SIDE_SWITCH: AtomicBool = AtomicBool::new(false);
static HANDLED: AtomicBool = AtomicBool::new(false);

fn angles() -> &'static Mutex<Vector3> {
    static ANGLES: OnceLock<Mutex<Vector3>> = OnceLock::new();
    ANGLES.get_or_init(|| Mutex::new(Vector3::default()))
}

pub fn handled_this_tick() -> bool {
    HANDLED.load(Ordering::Relaxed)
}

pub fn store_angles() {
    *angles().lock().unwrap_or_else(|e| e.into_inner()) = input::get_camera_angles();
}

fn check_button(current: usize, button: usize) {
    let last_buttons = LAST_BUTTONS.load(Ordering::Relaxed);
    let mut last_pressed = LAST_PRESSED.load(Ordering::Relaxed);
    const MOVELEFT: usize = cstypes::command_buttons::IN_MOVELEFT as usize;
    const MOVERIGHT: usize = cstypes::command_buttons::IN_MOVERIGHT as usize;
    const FORWARD: usize = cstypes::command_buttons::IN_FORWARD as usize;
    const BACK: usize = cstypes::command_buttons::IN_BACK as usize;
    let fresh = current & button != 0
        && (last_buttons & button == 0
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
    } else if current & button == 0 {
        last_pressed &= !button;
    }
    LAST_PRESSED.store(last_pressed, Ordering::Relaxed);
}

fn rotate_movement(base: &mut crate::proto::BaseUsercmd, target_yaw: f32, view_yaw: f32) {
    let forward_move = base.forwardmove;
    let side_move = base.leftmove;
    let mut target_forward = Vector3::default();
    let mut target_right = Vector3::default();
    math::angle_vectors_2d(target_yaw, &mut target_forward, &mut target_right);
    let mut view_forward = Vector3::default();
    let mut view_right = Vector3::default();
    math::angle_vectors_2d(view_yaw, &mut view_forward, &mut view_right);
    let tf = target_forward * forward_move;
    let tr = target_right * side_move;
    let corrected_forward = view_forward.dot(tf) + view_forward.dot(tr);
    let corrected_side = view_right.dot(tf) + view_right.dot(tr);
    base.set_forwardmove((-corrected_forward).clamp(-1.0, 1.0));
    base.set_leftmove((-corrected_side).clamp(-1.0, 1.0));
}

fn rotate_to_stop(base: &mut crate::proto::BaseUsercmd, velocity: &Vector3) {
    let speed = velocity.length_2d();
    if speed < 0.1 {
        base.set_forwardmove(0.0);
        base.set_leftmove(0.0);
        return;
    }
    let wish_yaw = velocity.y.atan2(velocity.x) * (180.0 / std::f32::consts::PI) + 180.0;
    let max_speed = 250.0f32;
    let threshold = max_speed * 0.34 * 1.35;
    let brake = if speed <= threshold {
        (speed / threshold).clamp(0.15, 0.85)
    } else {
        1.0
    };
    base.set_forwardmove(brake);
    base.set_leftmove(0.0);
    let view_yaw = base.viewangles_ptr();
    let view_yaw = if view_yaw.is_null() {
        0.0
    } else {
        unsafe { (*view_yaw).y }
    };
    let rotation = (view_yaw - wish_yaw) * (std::f32::consts::PI / 180.0);
    let forward = base.forwardmove;
    let side = base.leftmove;
    base.set_forwardmove(
        (rotation.cos() * forward - rotation.sin() * side).clamp(-1.0, 1.0),
    );
    base.set_leftmove(
        ((rotation.sin() * forward + rotation.cos() * side) * -1.0).clamp(-1.0, 1.0),
    );
}

fn clear_move_buttons(cmd: &mut Usercmd) {
    cmd.buttons.value &= !(cstypes::command_buttons::IN_FORWARD
        | cstypes::command_buttons::IN_BACK
        | cstypes::command_buttons::IN_MOVELEFT
        | cstypes::command_buttons::IN_MOVERIGHT) as usize;
}

pub fn on_create_move(cmd: *mut Usercmd) {
    HANDLED.store(false, Ordering::Relaxed);
    if super::jumpbug::active_this_tick() || cmd.is_null() {
        return;
    }
    let cmd = unsafe { &mut *cmd };
    let base = cmd.csgo_user_cmd.base_mut();
    if base.is_null() {
        return;
    }
    let base = unsafe { &mut *base };
    let current_buttons = cmd.buttons.value;
    let shift_held = current_buttons & cstypes::command_buttons::IN_SPRINT as usize != 0;
    let prestate = prediction::pre();
    let in_air = prestate.flags & cstypes::entity_flags::ON_GROUND == 0;
    if shift_held && in_air {
        let velocity = prestate.networked_velocity;
        let mut forward_move = 0.0f32;
        let mut left_move = 0.0f32;
        if velocity.length_2d() > 10.0 {
            let velocity_yaw = velocity.y.atan2(velocity.x) * (180.0 / std::f32::consts::PI);
            let view_yaw = base.viewangles_ptr();
            let view_yaw = if view_yaw.is_null() {
                0.0
            } else {
                unsafe { (*view_yaw).y }
            };
            let relative = (velocity_yaw - view_yaw) * (std::f32::consts::PI / 180.0);
            forward_move = (-relative.cos()).clamp(-1.0, 1.0);
            left_move = (-relative.sin()).clamp(-1.0, 1.0);
        }
        base.set_forwardmove(forward_move);
        base.set_leftmove(left_move);
        if let Some(step) = unsafe { input::acquire_subtick_step(&mut base.subtick_moves).as_mut() } {
            step.set_button(0);
            step.set_pressed(false);
            step.set_when(0.0);
            step.set_analog_forward_delta(forward_move - prestate.last_movement_impulses.x);
            step.set_analog_left_delta(left_move - prestate.last_movement_impulses.y);
        }
        return;
    }
    let wants_stop = false;
    if !MOVEMENT.airstrafe() && !wants_stop {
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
    if !wants_stop && super::test_strafer_handled() {
        return;
    }
    if prestate.flags & cstypes::entity_flags::ON_GROUND != 0 {
        return;
    }
    if current_buttons & cstypes::command_buttons::IN_SPRINT as usize != 0 {
        return;
    }
    if !wants_stop {
        check_button(current_buttons, cstypes::command_buttons::IN_MOVELEFT as usize);
        check_button(current_buttons, cstypes::command_buttons::IN_MOVERIGHT as usize);
        check_button(current_buttons, cstypes::command_buttons::IN_FORWARD as usize);
        check_button(current_buttons, cstypes::command_buttons::IN_BACK as usize);
        LAST_BUTTONS.store(current_buttons, Ordering::Relaxed);
    }
    let movement = movement_services(snapshot.pawn);
    if movement == 0 {
        return;
    }
    let air_accelerate = crate::systems::cvar_f32("sv_airaccelerate").unwrap_or(0.0);
    let air_max_wishspeed = crate::systems::cvar_f32("sv_air_max_wishspeed").unwrap_or(0.0);
    let gravity = crate::systems::cvar_f32("sv_gravity").unwrap_or(0.0);
    let stamina_recovery = crate::systems::cvar_f32("sv_staminarecoveryrate").unwrap_or(0.0);
    let view_angles = *angles().lock().unwrap_or_else(|e| e.into_inner());
    let mut backup_forward = 0.0f32;
    let mut backup_left = 0.0f32;
    if current_buttons & cstypes::command_buttons::IN_FORWARD as usize != 0 {
        backup_forward = 1.0;
    } else if current_buttons & cstypes::command_buttons::IN_BACK as usize != 0 {
        backup_forward = -1.0;
    }
    if current_buttons & cstypes::command_buttons::IN_MOVELEFT as usize != 0 {
        backup_left = -1.0;
    } else if current_buttons & cstypes::command_buttons::IN_MOVERIGHT as usize != 0 {
        backup_left = 1.0;
    }
    let effective_maxspeed = crate::memory::safe_read::<f32>(
        movement + crate::schema!("CPlayer_MovementServices", "m_flMaxspeed"),
    )
    .unwrap_or(0.0);
    let subtick_count = strafe_math::sample_count(
        base.subtick_moves.size(),
        crate::settings::COMBAT.ragebot(),
        0.0,
    );
    if subtick_count == 0 {
        return;
    }
    let frame_time = cstypes::TICK_INTERVAL / subtick_count as f32;
    let last_pressed = LAST_PRESSED.load(Ordering::Relaxed);
    let mut yaw_offset = 0.0f32;
    if !wants_stop {
        if last_pressed & cstypes::command_buttons::IN_MOVELEFT as usize != 0 {
            yaw_offset += 90.0;
        }
        if last_pressed & cstypes::command_buttons::IN_MOVERIGHT as usize != 0 {
            yaw_offset -= 90.0;
        }
        if last_pressed & cstypes::command_buttons::IN_FORWARD as usize != 0 {
            yaw_offset *= 0.5;
        } else if last_pressed & cstypes::command_buttons::IN_BACK as usize != 0 {
            yaw_offset = -yaw_offset * 0.5 + 180.0;
        }
    }
    let has_direction_input = last_pressed
        & (cstypes::command_buttons::IN_MOVELEFT as usize
            | cstypes::command_buttons::IN_MOVERIGHT as usize
            | cstypes::command_buttons::IN_FORWARD as usize
            | cstypes::command_buttons::IN_BACK as usize)
        != 0;
    let effective_wants_stop = wants_stop || !has_direction_input;
    let mut velocity = prestate.networked_velocity;
    let mut last_impulses = prestate.last_movement_impulses;
    let mut stamina = prestate.stamina;
    let surface_friction = prestate.surface_friction;
    if effective_wants_stop {
        rotate_to_stop(base, &velocity);
        last_impulses.x = base.forwardmove;
        last_impulses.y = base.leftmove;
        clear_move_buttons(cmd);
        if velocity.length_2d() <= 10.0 {
            return;
        }
    }
    if last_impulses.y < 0.0 {
        SIDE_SWITCH.store(false, Ordering::Relaxed);
    } else if last_impulses.y > 0.0 {
        SIDE_SWITCH.store(true, Ordering::Relaxed);
    }
    for index in 0..subtick_count {
        base.set_forwardmove(backup_forward);
        base.set_leftmove(backup_left);
        let mut speed_2d = (velocity.x * velocity.x + velocity.y * velocity.y).sqrt();
        if stamina > 0.0 {
            let scale = (1.0 - stamina / 100.0).clamp(0.0, 1.0);
            speed_2d *= scale * scale;
            stamina = (stamina - frame_time * stamina_recovery).max(0.0);
        }
        velocity.z -= gravity * frame_time * 0.5;
        if speed_2d > 0.0001 {
            let view_yaw = base.viewangles_ptr();
            let view_yaw = if view_yaw.is_null() {
                0.0
            } else {
                unsafe { (*view_yaw).y }
            };
            let mut forward_dir = Vector3::default();
            let mut right_dir = Vector3::default();
            math::angle_vectors_2d(view_yaw, &mut forward_dir, &mut right_dir);
            let mut wish_dir = Vector3::new(
                forward_dir.x * last_impulses.x * effective_maxspeed
                    + right_dir.x * last_impulses.y * effective_maxspeed,
                forward_dir.y * last_impulses.x * effective_maxspeed
                    + right_dir.y * last_impulses.y * effective_maxspeed,
                0.0,
            );
            let mut wish_speed = (wish_dir.x * wish_dir.x + wish_dir.y * wish_dir.y).sqrt();
            if wish_speed > 0.0001 {
                wish_dir.x /= wish_speed;
                wish_dir.y /= wish_speed;
                wish_dir.z = 0.0;
            }
            wish_speed = wish_speed.min(effective_maxspeed);
            let capped_wish = wish_speed.min(air_max_wishspeed);
            let current_speed = velocity.x * wish_dir.x + velocity.y * wish_dir.y;
            let add_speed = capped_wish - current_speed;
            if add_speed > 0.0 {
                let accel_speed = air_accelerate * capped_wish * frame_time * surface_friction;
                let gain = accel_speed.min(add_speed);
                velocity.x += wish_dir.x * gain;
                velocity.y += wish_dir.y * gain;
            }
        }
        velocity.z -= gravity * frame_time * 0.5;
        speed_2d = (velocity.x * velocity.x + velocity.y * velocity.y).sqrt();
        if speed_2d >= 5.0 {
            base.set_forwardmove(0.0);
            base.set_leftmove(0.0);
            if effective_wants_stop {
                rotate_to_stop(base, &velocity);
            } else {
                let velocity_angle = velocity.y.atan2(velocity.x) * (180.0 / std::f32::consts::PI);
                let accel_speed = air_accelerate * air_max_wishspeed * frame_time * surface_friction;
                let optimal_floor = (accel_speed * 0.5).max(air_max_wishspeed - accel_speed);
                let ideal_angle = ((optimal_floor / speed_2d).atan() * (180.0 / std::f32::consts::PI))
                    .clamp(0.0, 45.0);
                let mut target_yaw = view_angles.y + yaw_offset;
                math::normalize_angle(&mut target_yaw);
                let mut velocity_delta = target_yaw - velocity_angle;
                math::normalize_angle(&mut velocity_delta);
                if (velocity_delta.abs() > 170.0 && speed_2d > 80.0)
                    || (velocity_delta > ideal_angle && speed_2d > 80.0)
                {
                    target_yaw = velocity_angle + ideal_angle;
                    base.set_leftmove(-1.0);
                } else if -ideal_angle <= velocity_delta || speed_2d <= 80.0 {
                    if SIDE_SWITCH.load(Ordering::Relaxed) {
                        target_yaw -= ideal_angle;
                        base.set_leftmove(-1.0);
                    } else {
                        target_yaw += ideal_angle;
                        base.set_leftmove(1.0);
                    }
                } else {
                    target_yaw = velocity_angle - ideal_angle;
                    base.set_leftmove(1.0);
                }
                math::normalize_angle(&mut target_yaw);
                let view_yaw = base.viewangles_ptr();
                let view_yaw = if view_yaw.is_null() {
                    0.0
                } else {
                    unsafe { (*view_yaw).y }
                };
                rotate_movement(base, target_yaw, view_yaw);
            }
        }
        let Some(step) = (unsafe { input::acquire_subtick_step(&mut base.subtick_moves).as_mut() }) else {
            break;
        };
        step.set_button(0);
        step.set_pressed(false);
        step.set_when(index as f32 / subtick_count as f32);
        step.set_analog_forward_delta(base.forwardmove - last_impulses.x);
        step.set_analog_left_delta(base.leftmove - last_impulses.y);
        last_impulses.x = base.forwardmove;
        last_impulses.y = base.leftmove;
        if !effective_wants_stop {
            SIDE_SWITCH.fetch_xor(true, Ordering::Relaxed);
        }
        HANDLED.store(true, Ordering::Relaxed);
    }
    crate::subtick::sort(base);
}
