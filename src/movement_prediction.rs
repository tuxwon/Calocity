//! Movement prediction data that the game's movement code reads and writes,
//! plus the jump timing helpers shared by bhop and jumpbug.

use crate::math::Vector3;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct NativeVector {
    pub size: i32,
    pub elements: usize,
    pub capacity: u32,
    pub flags: i32,
}

const _: () = assert!(std::mem::size_of::<NativeVector>() == 24);

/// `CCSPlayer_MovementServices` move data. The field order reproduces the
/// engine layout; the game writes into this memory.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MoveData {
    pub flags: u8,
    pub player_handle: i32,
    pub abs_viewangles: Vector3,
    pub viewangles: Vector3,
    pub last_movement_impulses: Vector3,
    pub forward: f32,
    pub left: f32,
    pub up: f32,
    pub velocity: Vector3,
    pub angles: Vector3,
    pub input_rotated: Vector3,
    pub subticks: NativeVector,
    pub attacks: NativeVector,
    pub has_subticks: bool,
    pub weapon_switch_time: f32,
    pub touches: NativeVector,
    pub collision_normal: Vector3,
    pub ground_normal: Vector3,
    pub abs_origin: Vector3,
    pub tick: i32,
    pub target_tick: i32,
    pub start_fraction: f32,
    pub end_fraction: f32,
    pub wish_velocity: Vector3,
    pub old_angles: Vector3,
    pub walk_wish_velocity: Vector3,
    pub acceleration: Vector3,
    pub frame_delta: Vector3,
    pub max_speed: f32,
    pub client_max_speed: f32,
    pub friction_deceleration: f32,
    pub pre_air_position_z: f32,
    pub pre_air_velocity_z: f32,
    pub pre_air_acceleration_z: f32,
    pub in_air: bool,
    pub gamecode_move_player: bool,
    pub in_setup_move: bool,
}

impl Default for MoveData {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

const _: () = assert!(std::mem::offset_of!(MoveData, player_handle) == 4);
const _: () = assert!(std::mem::offset_of!(MoveData, tick) == 212);
const _: () = assert!(std::mem::offset_of!(MoveData, target_tick) == 216);
const _: () = assert!(std::mem::offset_of!(MoveData, pre_air_position_z) == 300);

impl MoveData {
    /// Clears the state but keeps the three native vectors' storage.
    pub fn reset(&mut self) {
        let subticks = self.subticks;
        let attacks = self.attacks;
        let touches = self.touches;
        *self = Self::default();
        self.subticks = subticks;
        self.subticks.size = 0;
        self.attacks = attacks;
        self.attacks.size = 0;
        self.touches = touches;
        self.touches.size = 0;
        if self.touches.elements == 0 {
            self.touches.flags = 0x80;
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PredictionContext {
    pub slot_state: i32,
    pub slot: i32,
    pub spectating: i32,
    pub state: i32,
    pub unknown: usize,
    pub controller: usize,
    pub padding0: [u8; 16],
    pub dirty_count: i16,
    pub dirty_capacity: i16,
    pub padding1: i32,
    pub dirty_data: usize,
    pub padding2: i16,
    pub bone_flag: i16,
    pub field: i32,
    pub predictable_count: i32,
    pub padding3: i32,
    pub predictables: usize,
    pub padding4: [u8; 24],
    pub error_time: f32,
    pub error_ticks: i32,
    pub user_errors: i32,
    pub errors: i32,
    pub last_executed: i32,
    pub first_predicted: i32,
    pub last_predicted: i32,
    pub predicted_view: [f32; 3],
    pub intermediate_command: i32,
    pub padding5: i32,
    pub data_count: i32,
    pub padding6: i32,
    pub data: usize,
    pub data_max: i32,
    pub padding7: i32,
}

const _: () = assert!(std::mem::offset_of!(PredictionContext, controller) == 0x18);
const _: () = assert!(std::mem::offset_of!(PredictionContext, last_executed) == 0x80);
const _: () = assert!(std::mem::size_of::<PredictionContext>() == 0xB8);

/// Earliest grid fraction at which the next jump can start.
pub fn next_jump_fraction(
    last_press_tick: i32,
    last_press_fraction: f32,
    world_tick: i32,
    penalty_seconds: f32,
) -> f32 {
    let fraction = (last_press_tick - world_tick) as f32 + last_press_fraction + penalty_seconds * 64.0;
    ((fraction * 64.0).floor().max(0.0) + 1.0) / 64.0
}

/// Landing boundary inside the current command, or `None`.
pub fn jump_when(
    command_tick: i32,
    mut ground_tick: i32,
    ground_fraction: f32,
    mut landed_tick: i32,
    mut landed_fraction: f32,
    next_allowed: f32,
) -> Option<f32> {
    if !next_allowed.is_finite() || next_allowed >= 1.0 {
        return None;
    }
    if ground_tick == command_tick && ground_fraction == 0.0 {
        landed_tick = command_tick;
        landed_fraction = 0.0;
    } else if landed_tick < command_tick && ground_tick == command_tick {
        landed_tick = command_tick;
        landed_fraction = ground_fraction;
    }
    if landed_tick != command_tick
        || !landed_fraction.is_finite()
        || !(0.0..1.0).contains(&landed_fraction)
    {
        return None;
    }
    let _ = &mut ground_tick;
    Some(landed_fraction.max(next_allowed))
}
