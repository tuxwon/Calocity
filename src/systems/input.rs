//! The command the cheat edits each CreateMove, plus its helper calls.

use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::math::Vector3;
use crate::memory;
use crate::proto::{
    self, BaseUsercmd, RepeatedPtrField, SubtickMoveStep, Usercmd,
};
use crate::schema;
use crate::signatures;

pub const LIVE_ANGLES_OFFSET: usize = 0x688;
const USB_BASE_SEQUENCE_OFFSET: usize = 0x5910;

static CURRENT_CMD: AtomicUsize = AtomicUsize::new(0);

fn function(name: &str) -> usize {
    signatures::resolve(name)
}

type GetUsercmdBaseFn = unsafe extern "system" fn(usize) -> usize;
type GetUsercmdFn = unsafe extern "system" fn(usize, i32) -> *mut Usercmd;
type GetViewAnglesFn = unsafe extern "system" fn(usize, i32) -> *mut Vector3;
type SetViewAnglesFn = unsafe extern "system" fn(usize, i32, *const Vector3);
type AllocFn = unsafe extern "system" fn(usize) -> *mut c_void;
type PushFn = unsafe extern "system" fn(usize, usize);
type CopyFn = unsafe extern "system" fn(usize, usize, usize);
type CrcFn = unsafe extern "system" fn(usize, usize, usize);
type WeaponIndexFn = unsafe extern "system" fn(usize, *mut i32) -> *mut i32;

/// Caches the current command for the CreateMove that is running.
pub fn update() {
    let base = crate::addresses::globals::get().local_player_controller;
    let controller = if base == 0 {
        0
    } else {
        memory::safe_read::<usize>(base).unwrap_or(0)
    };
    if controller == 0 {
        CURRENT_CMD.store(0, Ordering::Release);
        return;
    }
    let cmd = get_current_cmd(controller);
    CURRENT_CMD.store(cmd as usize, Ordering::Release);
}

pub fn set_current(cmd: *mut Usercmd) {
    CURRENT_CMD.store(cmd as usize, Ordering::Release);
}

pub fn get() -> *mut Usercmd {
    CURRENT_CMD.load(Ordering::Acquire) as *mut Usercmd
}

pub fn get_current_cmd(controller: usize) -> *mut Usercmd {
    let get_base = function("get_usercmd_base");
    let get_cmd = function("get_usercmd");
    if get_base == 0 || get_cmd == 0 || controller == 0 {
        return std::ptr::null_mut();
    }
    let get_base: GetUsercmdBaseFn = unsafe { memory::as_fn(get_base) };
    let manager = unsafe { get_base(controller) };
    if manager == 0 {
        return std::ptr::null_mut();
    }
    let Some(sequence) = memory::safe_read::<i32>(manager + USB_BASE_SEQUENCE_OFFSET) else {
        return std::ptr::null_mut();
    };
    let get_cmd: GetUsercmdFn = unsafe { memory::as_fn(get_cmd) };
    unsafe { get_cmd(controller, sequence) }
}

pub fn acquire_subtick_step(field: *mut RepeatedPtrField) -> *mut SubtickMoveStep {
    if field.is_null() {
        return std::ptr::null_mut();
    }
    let field = unsafe { &mut *field };
    if field.current_size >= crate::subtick::MAXIMUM {
        return std::ptr::null_mut();
    }
    if !field.rep.is_null() {
        let allocated = unsafe { (*field.rep).allocated_size };
        if field.current_size < allocated {
            let element = field.element(field.current_size);
            if !element.is_null() {
                field.current_size += 1;
                let step = proto::impl_ptr::<SubtickMoveStep>(element);
                unsafe { *step = SubtickMoveStep::default() };
                return step;
            }
        }
    }
    let allocate = function("subtick_move_alloc");
    let push = function("utl_vector_push");
    if allocate == 0 {
        return std::ptr::null_mut();
    }
    let allocate: AllocFn = unsafe { memory::as_fn(allocate) };
    let step = unsafe { allocate(field.arena as usize) };
    if step.is_null() {
        return std::ptr::null_mut();
    }
    if push != 0 {
        let push: PushFn = unsafe { memory::as_fn(push) };
        unsafe { push(field as *mut _ as usize, step as usize) };
    }
    proto::impl_ptr::<SubtickMoveStep>(step)
}

pub fn sync_buttons(cmd: *mut Usercmd) -> bool {
    if cmd.is_null() {
        return false;
    }
    let cmd = unsafe { &mut *cmd };
    let base = cmd.csgo_user_cmd.base_mut();
    if base.is_null() {
        return false;
    }
    let base = unsafe { &mut *base };
    let mut buttons = base.buttons();
    if buttons.is_null() {
        let allocate = function("button_state_alloc");
        if allocate == 0 {
            return false;
        }
        let arena = proto::message_arena(base as *mut _ as *mut c_void);
        let allocate: AllocFn = unsafe { memory::as_fn(allocate) };
        let raw = unsafe { allocate(arena) };
        if raw.is_null() {
            return false;
        }
        base.buttons_pb = raw;
        buttons = proto::impl_ptr(raw);
    }
    base.has_bits.set(0x2);
    let buttons = unsafe { &mut *buttons };
    buttons.set_buttonstate1(cmd.buttons.value as u64);
    buttons.set_buttonstate2(cmd.buttons.value_changed as u64);
    buttons.set_buttonstate3(cmd.buttons.value_scroll as u64);
    true
}

fn has_move_subticks(base: &BaseUsercmd) -> bool {
    for index in 0..base.subtick_moves.size() {
        let step = base.subtick_moves.at::<SubtickMoveStep>(index);
        if step.is_null() {
            continue;
        }
        let step = unsafe { &*step };
        if step.has_bits.test(0x8) || step.has_bits.test(0x10) || step.has_bits.test(0x1) {
            return true;
        }
    }
    false
}

pub fn apply(suppress_move_alignment: bool) {
    let cmd = get();
    if cmd.is_null() {
        return;
    }
    let cmd = unsafe { &mut *cmd };
    let base = cmd.csgo_user_cmd.base_mut();
    if base.is_null() {
        return;
    }
    let base = unsafe { &mut *base };
    if !suppress_move_alignment && !has_move_subticks(base) {
        if let Some(step) = acquire_step(base) {
            let local = crate::systems::local::get();
            let movement_services = if local.pawn == 0 {
                0
            } else {
                memory::safe_read::<usize>(
                    local.pawn + schema!("C_BasePlayerPawn", "m_pMovementServices"),
                )
                .unwrap_or(0)
            };
            if movement_services != 0 {
                let step = unsafe { &mut *step };
                step.set_button(0);
                step.set_pressed(false);
                step.set_when(0.0);
                let forward = memory::safe_read::<f32>(
                    movement_services + schema!("CPlayer_MovementServices", "m_flCmdForwardMove"),
                )
                .unwrap_or(0.0);
                let left = memory::safe_read::<f32>(
                    movement_services + schema!("CPlayer_MovementServices", "m_flCmdLeftMove"),
                )
                .unwrap_or(0.0);
                step.set_analog_forward_delta(base.forwardmove - forward);
                step.set_analog_left_delta(base.leftmove - left);
            }
        }
    }
    let _ = sync_buttons(cmd as *mut Usercmd);
    let history_size = cmd.csgo_user_cmd.input_history_size();
    let csgo = &mut cmd.csgo_user_cmd;
    if csgo.attack1_start_history_index < -1 || csgo.attack1_start_history_index >= history_size {
        csgo.set_attack1_start_history_index(-1);
    }
    if csgo.attack2_start_history_index < -1 || csgo.attack2_start_history_index >= history_size {
        csgo.set_attack2_start_history_index(-1);
    }
    let base = cmd.csgo_user_cmd.base_mut();
    if !base.is_null() {
        calculate_crc(unsafe { &mut *base });
    }
}

fn acquire_step(base: &mut BaseUsercmd) -> Option<*mut SubtickMoveStep> {
    let step = acquire_subtick_step(&mut base.subtick_moves);
    if step.is_null() {
        None
    } else {
        Some(step)
    }
}

pub fn get_view_angles() -> Vector3 {
    let address = function("get_view_angles");
    let input = crate::addresses::globals::get().csgo_input;
    if address == 0 || input == 0 {
        return Vector3::default();
    }
    let getter: GetViewAnglesFn = unsafe { memory::as_fn(address) };
    let pointer = unsafe { getter(input, 0) };
    if pointer.is_null() {
        return Vector3::default();
    }
    unsafe { *pointer }
}

pub fn get_camera_angles() -> Vector3 {
    let input = crate::addresses::globals::get().csgo_input;
    if input == 0 {
        return Vector3::default();
    }
    memory::safe_read::<Vector3>(input + LIVE_ANGLES_OFFSET).unwrap_or_default()
}

pub fn set_view_angles(angles: Vector3) {
    if !angles.x.is_finite() || !angles.y.is_finite() || !angles.z.is_finite() {
        return;
    }
    let address = function("set_view_angles");
    let input = crate::addresses::globals::get().csgo_input;
    if address == 0 || input == 0 {
        return;
    }
    let camera = Vector3 {
        x: angles.x.clamp(-89.0, 89.0),
        y: angles.y - (angles.y / 360.0).round() * 360.0,
        z: 0.0,
    };
    let setter: SetViewAnglesFn = unsafe { memory::as_fn(address) };
    unsafe { setter(input, 0, &camera) };
}

pub fn desubtick(cmd: *mut Usercmd) {
    if cmd.is_null() {
        return;
    }
    let cmd = unsafe { &mut *cmd };
    let base = cmd.csgo_user_cmd.base_mut();
    if !base.is_null() {
        crate::subtick::reset_movement(base);
    }
}

/// Writes the active weapon's entity index on every subtick overwrite.
pub fn set_weapon_select(cmd: *mut Usercmd, csgo_input: usize) {
    if cmd.is_null() || csgo_input == 0 {
        return;
    }
    let frame_data = csgo_input + 552;
    let handle = memory::safe_read::<u32>(frame_data + 1132).unwrap_or(0);
    if handle == 0 {
        return;
    }
    let weapon = crate::systems::entities::lookup(handle);
    if weapon == 0 {
        return;
    }
    let get_index = function("weapon_get_entity_index");
    if get_index == 0 {
        return;
    }
    let get_index: WeaponIndexFn = unsafe { memory::as_fn(get_index) };
    let mut index = -1i32;
    unsafe { get_index(weapon, &mut index) };
    if index == -1 {
        return;
    }
    let cmd = unsafe { &mut *cmd };
    let base = cmd.csgo_user_cmd.base_mut();
    if !base.is_null() {
        unsafe { (*base).set_weaponselect(index) };
    }
}

pub fn is_subtick_overwrite(cmd: *mut Usercmd) -> bool {
    if cmd.is_null() {
        return false;
    }
    memory::safe_read::<i32>(cmd as usize + 148).unwrap_or(0) == 2
}

/// Recomputes the movement CRC the server checks.
pub fn calculate_crc(base: &mut BaseUsercmd) -> bool {
    let copy = function("string_copy");
    let serialize = function("serialize_move_crc");
    if copy == 0 || serialize == 0 {
        return false;
    }
    let buttons = base.buttons();
    let (bs1, bs2, bs3) = if buttons.is_null() {
        (0u64, 0u64, 0u64)
    } else {
        let buttons = unsafe { &*buttons };
        (buttons.buttonstate1, buttons.buttonstate2, buttons.buttonstate3)
    };
    let view = base.viewangles_ptr();
    let (pitch, yaw, roll) = if view.is_null() {
        (0.0f32, 0.0f32, 0.0f32)
    } else {
        let view = unsafe { &*view };
        (view.x, view.y, view.z)
    };
    let mut buffer = [0u8; 64];
    let mut length = 0usize;
    let mut button_size = 0u8;
    if bs1 != 0 {
        button_size += 9;
    }
    if bs2 != 0 {
        button_size += 9;
    }
    if bs3 != 0 {
        button_size += 9;
    }
    if button_size > 0 {
        buffer[length] = 0x1a;
        buffer[length + 1] = button_size;
        length += 2;
        let write_u64 = |buffer: &mut [u8; 64], length: &mut usize, tag: u8, value: u64| {
            buffer[*length] = tag;
            buffer[*length + 1..*length + 9].copy_from_slice(&value.to_ne_bytes());
            *length += 9;
        };
        if bs1 != 0 {
            write_u64(&mut buffer, &mut length, 0x09, bs1);
        }
        if bs2 != 0 {
            write_u64(&mut buffer, &mut length, 0x11, bs2);
        }
        if bs3 != 0 {
            write_u64(&mut buffer, &mut length, 0x19, bs3);
        }
    }
    let mut angle_size = 0u8;
    if pitch != 0.0 {
        angle_size += 5;
    }
    if yaw != 0.0 {
        angle_size += 5;
    }
    if roll != 0.0 {
        angle_size += 5;
    }
    if angle_size > 0 {
        buffer[length] = 0x22;
        buffer[length + 1] = angle_size;
        length += 2;
        let write_angle = |buffer: &mut [u8; 64], length: &mut usize, tag: u8, value: f32| {
            buffer[*length] = tag;
            buffer[*length + 1..*length + 5].copy_from_slice(&value.to_ne_bytes());
            *length += 5;
        };
        if pitch != 0.0 {
            write_angle(&mut buffer, &mut length, 0x0d, pitch);
        }
        if yaw != 0.0 {
            write_angle(&mut buffer, &mut length, 0x15, yaw);
        }
        if roll != 0.0 {
            write_angle(&mut buffer, &mut length, 0x1d, roll);
        }
    }
    base.has_bits.set(0x1);
    let arena = proto::message_arena(base as *mut _ as *mut c_void);
    let mut message = [0u8; 64];
    let copy: CopyFn = unsafe { memory::as_fn(copy) };
    unsafe {
        copy(
            message.as_mut_ptr() as usize,
            buffer.as_ptr() as usize,
            length,
        )
    };
    let serialize: CrcFn = unsafe { memory::as_fn(serialize) };
    unsafe {
        serialize(
            &mut base.move_crc as *mut _ as usize,
            message.as_ptr() as usize,
            arena,
        )
    };
    true
}

