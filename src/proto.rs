//! The engine's protobuf command wrappers, mirrored field for field.
//!
//! Every message has a 16-byte wrapper in front of the storage that the getters
//! and setters touch, so a pointer to the storage is the wrapper address plus
//! [`MESSAGE_IMPL_OFFSET`].

#![allow(non_snake_case, non_camel_case_types)]

use std::ffi::c_void;

pub const MESSAGE_IMPL_OFFSET: usize = 0x10;

#[inline]
pub fn impl_ptr<T>(message: *mut c_void) -> *mut T {
    if message.is_null() {
        return std::ptr::null_mut();
    }
    (message as usize + MESSAGE_IMPL_OFFSET) as *mut T
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct HasBits {
    pub bits: u32,
}

impl HasBits {
    #[inline]
    pub fn test(self, mask: u32) -> bool {
        self.bits & mask != 0
    }
    #[inline]
    pub fn set(&mut self, mask: u32) {
        self.bits |= mask;
    }
    #[inline]
    pub fn clear(&mut self, mask: u32) {
        self.bits &= !mask;
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RepeatedRep {
    pub allocated_size: i32,
    pub elements: [*mut c_void; 1],
}

/// Mirrors `proto::repeated_ptr_field<T>`. The arena, current and total size
/// are the real fields; `rep` points at the allocated element array.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RepeatedPtrField {
    pub arena: *mut c_void,
    pub current_size: i32,
    pub total_size: i32,
    pub rep: *mut RepeatedRep,
}

impl Default for RepeatedPtrField {
    fn default() -> Self {
        Self {
            arena: std::ptr::null_mut(),
            current_size: 0,
            total_size: 0,
            rep: std::ptr::null_mut(),
        }
    }
}

impl RepeatedPtrField {
    #[inline]
    pub fn size(&self) -> i32 {
        self.current_size
    }
    #[inline]
    pub fn empty(&self) -> bool {
        self.current_size == 0
    }
    #[inline]
    pub fn clear(&mut self) {
        self.current_size = 0;
    }
    /// Storage pointer of element `index`, or null.
    #[inline]
    pub fn element(&self, index: i32) -> *mut c_void {
        if self.rep.is_null() || index < 0 || index >= self.current_size {
            return std::ptr::null_mut();
        }
        unsafe { *(*self.rep).elements.as_ptr().add(index as usize) }
    }
    #[inline]
    pub fn at<T>(&self, index: i32) -> *mut T {
        impl_ptr(self.element(index))
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MsgQAngle {
    pub has_bits: HasBits,
    pub cached_size: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl MsgQAngle {
    pub fn set_x(&mut self, value: f32) {
        self.has_bits.set(0x1);
        self.x = value;
    }
    pub fn set_y(&mut self, value: f32) {
        self.has_bits.set(0x2);
        self.y = value;
    }
    pub fn set_z(&mut self, value: f32) {
        self.has_bits.set(0x4);
        self.z = value;
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MsgVector {
    pub has_bits: HasBits,
    pub cached_size: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct InterpolationInfo {
    pub has_bits: HasBits,
    pub cached_size: u32,
    pub frac: f32,
    pub src_tick: i32,
    pub dst_tick: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct InterpolationInfoCl {
    pub has_bits: HasBits,
    pub cached_size: u32,
    pub frac: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct InButtonState {
    pub has_bits: HasBits,
    pub cached_size: u32,
    pub buttonstate1: u64,
    pub buttonstate2: u64,
    pub buttonstate3: u64,
}

impl InButtonState {
    pub fn set_buttonstate1(&mut self, value: u64) {
        self.has_bits.set(0x1);
        self.buttonstate1 = value;
    }
    pub fn set_buttonstate2(&mut self, value: u64) {
        self.has_bits.set(0x2);
        self.buttonstate2 = value;
    }
    pub fn set_buttonstate3(&mut self, value: u64) {
        self.has_bits.set(0x4);
        self.buttonstate3 = value;
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SubtickMoveStep {
    pub has_bits: HasBits,
    pub cached_size: u32,
    pub button: u64,
    pub pressed: bool,
    pub when: f32,
    pub analog_forward_delta: f32,
    pub analog_left_delta: f32,
    pub pitch_delta: f32,
    pub yaw_delta: f32,
}

impl SubtickMoveStep {
    pub fn set_button(&mut self, value: u64) {
        self.has_bits.set(0x1);
        self.button = value;
    }
    pub fn set_pressed(&mut self, value: bool) {
        self.has_bits.set(0x2);
        self.pressed = value;
    }
    pub fn set_when(&mut self, value: f32) {
        self.has_bits.set(0x4);
        self.when = value;
    }
    pub fn set_analog_forward_delta(&mut self, value: f32) {
        self.has_bits.set(0x8);
        self.analog_forward_delta = value;
    }
    pub fn set_analog_left_delta(&mut self, value: f32) {
        self.has_bits.set(0x10);
        self.analog_left_delta = value;
    }
    pub fn set_pitch_delta(&mut self, value: f32) {
        self.has_bits.set(0x20);
        self.pitch_delta = value;
    }
    pub fn set_yaw_delta(&mut self, value: f32) {
        self.has_bits.set(0x40);
        self.yaw_delta = value;
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct BaseUsercmd {
    pub has_bits: HasBits,
    pub cached_size: u32,
    pub subtick_moves: RepeatedPtrField,
    pub move_crc: *mut c_void,
    pub buttons_pb: *mut c_void,
    pub viewangles: *mut c_void,
    pub execution_notes: *mut c_void,
    pub legacy_command_number: i32,
    pub client_tick: i32,
    pub forwardmove: f32,
    pub leftmove: f32,
    pub upmove: f32,
    pub impulse: i32,
    pub weaponselect: i32,
    pub random_seed: i32,
    pub mousedx: i32,
    pub mousedy: i32,
    pub prediction_offset_ticks_x256: u32,
    pub consumed_server_angle_changes: u32,
    pub cmd_flags: i32,
    pub pawn_entity_handle: u32,
}

impl Default for BaseUsercmd {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

impl BaseUsercmd {
    pub fn buttons(&self) -> *mut InButtonState {
        impl_ptr(self.buttons_pb)
    }
    pub fn viewangles_ptr(&self) -> *const MsgQAngle {
        impl_ptr(self.viewangles)
    }
    pub fn viewangles_mut(&mut self) -> *mut MsgQAngle {
        self.has_bits.set(0x4);
        impl_ptr(self.viewangles)
    }
    pub fn set_forwardmove(&mut self, value: f32) {
        self.has_bits.set(0x40);
        self.forwardmove = value;
    }
    pub fn set_leftmove(&mut self, value: f32) {
        self.has_bits.set(0x80);
        self.leftmove = value;
    }
    pub fn set_weaponselect(&mut self, value: i32) {
        self.has_bits.set(0x400);
        self.weaponselect = value;
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct InputHistoryEntry {
    pub has_bits: HasBits,
    pub cached_size: u32,
    pub view_angles: *mut c_void,
    pub cl_interp: *mut c_void,
    pub sv_interp0: *mut c_void,
    pub sv_interp1: *mut c_void,
    pub player_interp: *mut c_void,
    pub shoot_position: *mut c_void,
    pub target_head_pos_check: *mut c_void,
    pub target_abs_pos_check: *mut c_void,
    pub target_abs_ang_check: *mut c_void,
    pub render_tick_count: i32,
    pub render_tick_fraction: f32,
    pub player_tick_count: i32,
    pub player_tick_fraction: f32,
    pub frame_number: i32,
    pub target_ent_index: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CsgoUsercmd {
    pub has_bits: HasBits,
    pub cached_size: u32,
    pub input_history: RepeatedPtrField,
    pub base: *mut c_void,
    pub left_hand_desired: bool,
    pub is_predicting_body_shot_fx: bool,
    pub is_predicting_head_shot_fx: bool,
    pub is_predicting_kill_ragdolls: bool,
    pub attack1_start_history_index: i32,
    pub attack2_start_history_index: i32,
}

impl Default for CsgoUsercmd {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

impl CsgoUsercmd {
    pub fn has_base(&self) -> bool {
        self.has_bits.test(0x1)
    }
    pub fn base_mut(&mut self) -> *mut BaseUsercmd {
        self.has_bits.set(0x1);
        impl_ptr(self.base)
    }
    pub fn base_ptr(&self) -> *const BaseUsercmd {
        impl_ptr(self.base)
    }
    pub fn input_history_size(&self) -> i32 {
        self.input_history.size()
    }
    pub fn set_attack1_start_history_index(&mut self, value: i32) {
        self.has_bits.set(0x20);
        self.attack1_start_history_index = value;
    }
    pub fn set_attack2_start_history_index(&mut self, value: i32) {
        self.has_bits.set(0x40);
        self.attack2_start_history_index = value;
    }
}

/// The command's own button block (not the protobuf copy).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ButtonState {
    pub vtable: *mut c_void,
    pub value: usize,
    pub value_changed: usize,
    pub value_scroll: usize,
}

impl ButtonState {
    pub fn set_button(&mut self, button: usize, pressed: bool) {
        let changed = (self.value ^ if pressed { button } else { 0 }) & button;
        self.value_scroll |= self.value_changed & changed;
        self.value_changed ^= changed;
        self.value ^= changed;
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Usercmd {
    pub vtable: *mut c_void,
    pub command_number: i32,
    pub simulation_time: f32,
    pub proto_vtable: *mut c_void,
    pub proto_arena: *mut c_void,
    pub csgo_user_cmd: CsgoUsercmd,
    pub buttons: ButtonState,
    pub pad1: [u8; 0x8],
    pub last_server_time: f64,
    pub has_been_predicted: bool,
    pub flag: i32,
    pub command_type: i32,
}

/// Reads the arena pointer behind a message wrapper.
pub fn message_arena(message: *mut c_void) -> usize {
    if message.is_null() {
        return 0;
    }
    let raw = message as usize - MESSAGE_IMPL_OFFSET;
    let Some(bits) = crate::memory::safe_read::<usize>(raw + 0x08) else {
        return 0;
    };
    let mut arena = bits & !0x3usize;
    if bits & 1 != 0 {
        arena = crate::memory::safe_read::<usize>(arena).unwrap_or(0);
    }
    arena
}
