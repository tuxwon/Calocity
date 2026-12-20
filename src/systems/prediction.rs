//! Engine movement prediction.
//!
//! The cheat edits the live command and then runs the game's own movement step
//! on it, so jump timing, ground state and landing fractions match the server.

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

use crate::cstypes;
use crate::math::Vector3;
use crate::memory;
use crate::movement_prediction::{self as movepred, MoveData, PredictionContext};
use crate::proto::{self, Usercmd};
use crate::schema;

#[derive(Clone, Copy, Default)]
pub struct State {
    pub flags: u32,
    pub networked_velocity: Vector3,
    pub velocity: Vector3,
    pub origin: Vector3,
    pub networked_origin: Vector3,
    pub last_movement_impulses: Vector3,
    pub surface_friction: f32,
    pub stamina: f32,
    pub command_tick: i32,
    pub ground_tick: i32,
    pub landed_tick: i32,
    pub ground_fraction: f32,
    pub landed_fraction: f32,
    pub next_jump_fraction: f32,
    pub movement_buttons: usize,
}

impl State {
    fn reset_landing(&mut self) {
        self.command_tick = 0;
        self.ground_tick = -1;
        self.landed_tick = -1;
        self.ground_fraction = 0.0;
        self.landed_fraction = 0.0;
        self.next_jump_fraction = 0.0;
    }
}

struct Inner {
    prestate: State,
    move_data: MoveData,
    command: *mut Usercmd,
    movement: usize,
    modern_jump: usize,
    globals: usize,
    prediction: usize,
    player_slot: usize,
    old_player: usize,
    old_time: f32,
    old_frame: f32,
    old_interpolation: f32,
    old_tick: i32,
    old_thread: i32,
    old_in_prediction: bool,
    prepared: bool,
    active: bool,
    capture_landing: bool,
    late_command: bool,
}

unsafe impl Send for Inner {}

impl Default for Inner {
    fn default() -> Self {
        Self {
            prestate: State::default(),
            move_data: MoveData::default(),
            command: std::ptr::null_mut(),
            movement: 0,
            modern_jump: 0,
            globals: 0,
            prediction: 0,
            player_slot: 0,
            old_player: 0,
            old_time: 0.0,
            old_frame: 0.0,
            old_interpolation: 0.0,
            old_tick: 0,
            old_thread: 0,
            old_in_prediction: false,
            prepared: false,
            active: false,
            capture_landing: false,
            late_command: false,
        }
    }
}

fn inner() -> &'static Mutex<Inner> {
    static INNER: OnceLock<Mutex<Inner>> = OnceLock::new();
    INNER.get_or_init(|| Mutex::new(Inner::default()))
}

fn lock() -> std::sync::MutexGuard<'static, Inner> {
    inner().lock().unwrap_or_else(|e| e.into_inner())
}

pub fn pre() -> State {
    lock().prestate
}

pub fn command_prepared() -> bool {
    lock().prepared
}

pub fn command_active() -> bool {
    lock().active
}

pub fn predicted_tick() -> i32 {
    lock().move_data.target_tick
}

fn resolve(name: &str) -> usize {
    crate::signatures::resolve(name)
}

fn thread_id() -> i32 {
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    unsafe { GetCurrentThreadId() as i32 }
}

/// `command_repeats::prediction_mode`: `Some(true)` means a late command.
fn prediction_mode(
    command: i32,
    last_executed: i32,
    tick: i32,
    server_tick: i32,
    grounded: bool,
    jumping: bool,
    repeat_budget: i32,
) -> Option<bool> {
    if command <= 0 || server_tick < 0 {
        return None;
    }
    if command > last_executed {
        if tick as i64 == server_tick as i64 + command as i64 - last_executed as i64 - 1 {
            return Some(false);
        }
        return None;
    }
    let late = last_executed as i64 - command as i64 + 1;
    if repeat_budget > 0 && late <= repeat_budget as i64 && grounded && !jumping && tick == server_tick {
        return Some(true);
    }
    None
}

pub fn capture_prestate(local_pawn: usize, movement_services: usize) {
    let mut state = State::default();
    state.reset_landing();
    let buttons_base = memory::safe_read::<usize>(
        movement_services + schema!("CPlayer_MovementServices", "m_nButtons"),
    )
    .unwrap_or(0);
    if buttons_base != 0 {
        state.movement_buttons = memory::safe_read::<usize>(buttons_base + 8).unwrap_or(0);
    }
    state.flags =
        memory::safe_read::<u32>(local_pawn + schema!("C_BaseEntity", "m_fFlags")).unwrap_or(0);
    state.networked_velocity =
        memory::safe_read::<Vector3>(local_pawn + schema!("C_BaseEntity", "m_vecVelocity"))
            .unwrap_or_default();
    state.velocity =
        memory::safe_read::<Vector3>(local_pawn + schema!("C_BaseEntity", "m_vecAbsVelocity"))
            .unwrap_or_default();
    state.stamina = memory::safe_read::<f32>(
        movement_services + schema!("CCSPlayer_MovementServices", "m_flStamina"),
    )
    .unwrap_or(0.0);
    state.surface_friction = memory::safe_read::<f32>(
        movement_services + schema!("CPlayer_MovementServices_Humanoid", "m_flSurfaceFriction"),
    )
    .unwrap_or(0.0);
    state.last_movement_impulses.x = memory::safe_read::<f32>(
        movement_services + schema!("CPlayer_MovementServices", "m_flCmdForwardMove"),
    )
    .unwrap_or(0.0);
    state.last_movement_impulses.y = memory::safe_read::<f32>(
        movement_services + schema!("CPlayer_MovementServices", "m_flCmdLeftMove"),
    )
    .unwrap_or(0.0);
    state.last_movement_impulses.z = memory::safe_read::<f32>(
        movement_services + schema!("CPlayer_MovementServices", "m_flCmdUpMove"),
    )
    .unwrap_or(0.0);
    let node = memory::safe_read::<usize>(local_pawn + schema!("C_BaseEntity", "m_pGameSceneNode"))
        .unwrap_or(0);
    if node != 0 {
        state.origin = memory::safe_read::<Vector3>(node + schema!("CGameSceneNode", "m_vecAbsOrigin"))
            .unwrap_or_default();
        state.networked_origin = state.origin;
    }
    lock().prestate = state;
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn prepare_command(cmd: *mut Usercmd, local: &crate::systems::local::Snapshot) -> bool {
    let mut inner = lock();
    inner.prepared = false;
    inner.late_command = false;
    if inner.active || cmd.is_null() || local.pawn == 0 || local.controller == 0 {
        return false;
    }
    let cmd_ref = unsafe { &mut *cmd };
    if cmd_ref.command_number <= 0 {
        return false;
    }
    let prediction = crate::addresses::globals::get().source2client_prediction;
    if prediction == 0
        || memory::safe_read::<bool>(prediction + 0x34).unwrap_or(true)
        || memory::safe_read::<bool>(prediction + 0xD4).unwrap_or(true)
    {
        return false;
    }
    let get_base = resolve("get_usercmd_base");
    if get_base == 0 {
        return false;
    }
    type GetBaseFn = unsafe extern "system" fn(usize) -> usize;
    let get_base: GetBaseFn = unsafe { memory::as_fn(get_base) };
    let manager = unsafe { get_base(local.controller) };
    if manager == 0 {
        return false;
    }
    let Some(sequence) = memory::safe_read::<i32>(manager + 0x5910) else {
        return false;
    };
    if sequence != cmd_ref.command_number {
        return false;
    }
    memory::write::<i32>(manager + 0x5910, cmd_ref.command_number - 1);
    // The vfunc takes a pointer and one integer argument.
    unsafe {
        let address = memory::get_vfunc(prediction, 11);
        if address != 0 {
            let update: unsafe extern "system" fn(usize, i32) = memory::as_fn(address);
            update(prediction, 0);
        }
    }
    memory::write::<i32>(manager + 0x5910, sequence);

    let count = memory::safe_read::<i32>(prediction + 0x50).unwrap_or(0);
    let contexts = memory::safe_read::<usize>(prediction + 0x58).unwrap_or(0);
    let tick = memory::safe_read::<i32>(
        local.controller + schema!("CBasePlayerController", "m_nTickBase"),
    )
    .unwrap_or(0);
    let server_tick = memory::safe_read::<i32>(prediction + 0x44).unwrap_or(-1);
    let mut valid = false;
    if contexts != 0 && count > 0 && count <= 64 {
        for index in 0..count {
            let Some(context) = memory::safe_read::<PredictionContext>(
                contexts + index as usize * std::mem::size_of::<PredictionContext>(),
            ) else {
                continue;
            };
            if context.controller != local.controller {
                continue;
            }
            let flags = memory::safe_read::<u32>(local.pawn + schema!("C_BaseEntity", "m_fFlags"))
                .unwrap_or(0);
            let mode = prediction_mode(
                cmd_ref.command_number,
                context.last_executed,
                tick,
                server_tick,
                flags & cstypes::entity_flags::ON_GROUND != 0,
                cmd_ref.buttons.value & cstypes::command_buttons::IN_JUMP as usize != 0,
                0,
            );
            valid = context.predictable_count > 0 && mode.is_some();
            inner.late_command = valid && mode == Some(true);
            break;
        }
    }
    inner.movement = memory::safe_read::<usize>(
        local.pawn + schema!("C_BasePlayerPawn", "m_pMovementServices"),
    )
    .unwrap_or(0);
    if inner.movement == 0 {
        return false;
    }
    let movement = inner.movement;
    drop(inner);
    capture_prestate(local.pawn, movement);
    let mut inner = lock();
    if !valid {
        return false;
    }
    inner.globals = memory::safe_read::<usize>(crate::addresses::globals::get().global_vars)
        .unwrap_or(0);
    inner.player_slot = resolve("prediction_movement_player");
    if inner.globals == 0
        || inner.player_slot == 0
        || resolve("prediction_process_movement") == 0
        || resolve("movement_process_impacts") == 0
        || resolve("movement_force_button") == 0
    {
        return false;
    }
    inner.prediction = prediction;
    inner.modern_jump = movement + schema!("CCSPlayer_MovementServices", "m_ModernJump");
    let mut prestate = inner.prestate;
    prestate.command_tick = tick;
    let ground = memory::safe_read::<u32>(local.pawn + schema!("C_BaseEntity", "m_hGroundEntity"))
        .unwrap_or(0xFFFF_FFFF);
    prestate.ground_tick = if ground != 0xFFFF_FFFF && ground != 0xFFFF_FFFE {
        tick
    } else {
        -1
    };
    prestate.ground_fraction = 0.0;
    prestate.landed_tick = -1;
    prestate.landed_fraction = 0.0;
    prestate.next_jump_fraction = 0.0;
    let buttons_base = memory::safe_read::<usize>(
        movement + schema!("CPlayer_MovementServices", "m_nButtons"),
    )
    .unwrap_or(0);
    if buttons_base != 0 {
        prestate.movement_buttons = memory::safe_read::<usize>(buttons_base + 8).unwrap_or(0);
    }
    inner.prestate = prestate;
    let penalty = crate::systems::cvar_f32("sv_jump_spam_penalty_time");
    let from_global = resolve("prediction_from_global");
    if let (Some(penalty), true) = (penalty, from_global != 0) {
        let identity = memory::safe_read::<usize>(local.pawn + schema!("CEntityInstance", "m_pEntity"))
            .unwrap_or(0);
        let world = if identity != 0 {
            memory::safe_read::<u32>(identity + 0x38).unwrap_or(0)
        } else {
            0
        };
        type FromGlobalFn = unsafe extern "system" fn(*mut i32, i32, u32);
        let from_global: FromGlobalFn = unsafe { memory::as_fn(from_global) };
        let mut world_tick = 0i32;
        unsafe { from_global(&mut world_tick, tick, world) };
        let modern_jump = inner.modern_jump;
        let last_tick = memory::safe_read::<i32>(
            modern_jump + schema!("CCSPlayerModernJump", "m_nLastActualJumpPressTick"),
        )
        .unwrap_or(0);
        let last_fraction = memory::safe_read::<f32>(
            modern_jump + schema!("CCSPlayerModernJump", "m_flLastActualJumpPressFrac"),
        )
        .unwrap_or(0.0);
        inner.prestate.next_jump_fraction =
            movepred::next_jump_fraction(last_tick, last_fraction, world_tick, penalty);
    }
    inner.command = cmd;
    inner.prepared = true;
    true
}

pub fn start_command(cmd: *mut Usercmd, local: &crate::systems::local::Snapshot) -> bool {
    let mut inner = lock();
    if !inner.prepared || inner.active || cmd != inner.command || !crate::systems::input::sync_buttons(cmd)
    {
        return false;
    }
    let globals = inner.globals;
    let prediction = inner.prediction;
    let movement = inner.movement;
    let player_slot = inner.player_slot;
    inner.old_time = memory::safe_read::<f32>(globals + 48).unwrap_or(0.0);
    inner.old_frame = memory::safe_read::<f32>(globals + 52).unwrap_or(0.0);
    inner.old_tick = memory::safe_read::<i32>(globals + 68).unwrap_or(0);
    inner.old_interpolation = memory::safe_read::<f32>(globals + 80).unwrap_or(0.0);
    inner.old_thread = memory::safe_read::<i32>(globals + 88).unwrap_or(0);
    inner.old_in_prediction = memory::safe_read::<bool>(prediction + 0x34).unwrap_or(false);
    inner.old_player = memory::safe_read::<usize>(player_slot).unwrap_or(0);
    inner.active = true;

    call_vfunc(movement, 37, cmd as usize, 0, 0);
    let next_tick = inner.prestate.command_tick + if inner.late_command { 0 } else { 1 };
    memory::write::<i32>(
        local.controller + schema!("CBasePlayerController", "m_nTickBase"),
        next_tick,
    );
    memory::write::<i32>(globals + 68, next_tick);
    memory::write::<f32>(globals + 48, next_tick as f32 * cstypes::TICK_INTERVAL);
    let frame_time = if inner.late_command {
        0.0
    } else {
        cstypes::TICK_INTERVAL
    };
    memory::write::<f32>(globals + 52, frame_time);
    memory::write::<f32>(globals + 80, 0.0);
    memory::write::<i32>(globals + 88, thread_id());
    memory::write::<bool>(prediction + 0x34, true);

    unsafe {
        std::ptr::copy_nonoverlapping(
            (movement + 0x58) as *const u8,
            (movement + 0x1E0) as *mut u8,
            0x30,
        );
        std::ptr::copy_nonoverlapping(
            (movement + 0x190) as *const u8,
            (movement + 0x210) as *mut u8,
            8,
        );
        std::ptr::copy_nonoverlapping(
            (movement + 0x1A0) as *const u8,
            (movement + 0x218) as *mut u8,
            12,
        );
    }
    memory::write::<usize>(player_slot, local.pawn);
    call_vfunc_f32(movement, 50, frame_time);

    inner.move_data.reset();
    inner.move_data.flags = if inner.late_command { 3 } else { 0 };
    inner.move_data.target_tick = next_tick;
    inner.move_data.tick = inner.prestate.command_tick;
    inner.move_data.end_fraction = 1.0;
    let data = &mut inner.move_data as *mut MoveData as usize;
    call_vfunc(movement, 39, cmd as usize, data, 0);
    memory::write::<u64>(movement + 0x198, 0);

    inner.capture_landing = true;
    let process = resolve("prediction_process_movement");
    if process != 0 {
        type ProcessFn = unsafe extern "system" fn(usize, usize, usize);
        let process: ProcessFn = unsafe { memory::as_fn(process) };
        unsafe { process(movement, cmd as usize, data) };
    }
    inner.capture_landing = false;
    call_vfunc(movement, 43, cmd as usize, data, 0);
    let impacts = resolve("movement_process_impacts");
    if impacts != 0 {
        type ImpactsFn = unsafe extern "system" fn(usize, usize, usize);
        let impacts: ImpactsFn = unsafe { memory::as_fn(impacts) };
        unsafe { impacts(movement, cmd as usize, data) };
    }
    unsafe {
        std::ptr::copy_nonoverlapping(
            (movement + 0x198) as *const u8,
            (movement + 0x238) as *mut u8,
            8,
        );
        std::ptr::copy_nonoverlapping(
            (movement + 0x1E0) as *const u8,
            (movement + 0x58) as *mut u8,
            0x30,
        );
        std::ptr::copy_nonoverlapping(
            (movement + 0x210) as *const u8,
            (movement + 0x190) as *mut u8,
            8,
        );
        std::ptr::copy_nonoverlapping(
            (movement + 0x218) as *const u8,
            (movement + 0x1A0) as *mut u8,
            12,
        );
    }
    let modern_jump = inner.modern_jump;
    let landed_tick = memory::safe_read::<i32>(
        modern_jump + schema!("CCSPlayerModernJump", "m_nLastLandedTick"),
    )
    .unwrap_or(-1);
    let landed_fraction = memory::safe_read::<f32>(
        modern_jump + schema!("CCSPlayerModernJump", "m_flLastLandedFrac"),
    )
    .unwrap_or(0.0);
    if inner.prestate.landed_tick < 0 {
        inner.prestate.landed_tick = landed_tick;
        inner.prestate.landed_fraction = landed_fraction;
    }
    true
}

pub fn end_command() {
    let mut inner = lock();
    if !inner.active {
        return;
    }
    let movement = inner.movement;
    let globals = inner.globals;
    let prediction = inner.prediction;
    let player_slot = inner.player_slot;
    let command = inner.command;
    let _ = crate::systems::input::sync_buttons(command);
    call_vfunc(movement, 30, command as usize, 0, 0);
    let forced = memory::safe_read::<u64>(movement + 0x238).unwrap_or(0);
    let force = resolve("movement_force_button");
    if force != 0 {
        type ForceFn = unsafe extern "system" fn(usize, u64, bool);
        let force: ForceFn = unsafe { memory::as_fn(force) };
        let mut button = 1u64;
        while button != 0 {
            if forced & button != 0 {
                unsafe { force(movement, button, false) };
            }
            button <<= 1;
        }
    }
    call_vfunc(movement, 31, 0, 0, 0);
    memory::write::<usize>(player_slot, inner.old_player);
    call_vfunc(movement, 47, 0, 0, 0);
    memory::write::<f32>(globals + 48, inner.old_time);
    memory::write::<f32>(globals + 52, inner.old_frame);
    memory::write::<i32>(globals + 68, inner.old_tick);
    memory::write::<f32>(globals + 80, inner.old_interpolation);
    memory::write::<i32>(globals + 88, inner.old_thread);
    memory::write::<bool>(prediction + 0x34, inner.old_in_prediction);
    inner.command = std::ptr::null_mut();
    inner.prepared = false;
    inner.active = false;
}

fn call_vfunc(object: usize, index: usize, a: usize, b: usize, c: usize) {
    let address = memory::get_vfunc(object, index);
    if address == 0 {
        return;
    }
    type VFn = unsafe extern "system" fn(usize, usize, usize, usize);
    let function: VFn = unsafe { memory::as_fn(address) };
    unsafe { function(object, a, b, c) };
}

fn call_vfunc_f32(object: usize, index: usize, value: f32) {
    let address = memory::get_vfunc(object, index);
    if address == 0 {
        return;
    }
    type VFn = unsafe extern "system" fn(usize, f32);
    let function: VFn = unsafe { memory::as_fn(address) };
    unsafe { function(object, value) };
}

/// Landing timing capture, called from the movement record-landing hook.
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn capture_landing(jump: usize, data: *const MoveData) {
    let mut inner = lock();
    if !inner.capture_landing || jump != inner.modern_jump || data.is_null() || inner.prestate.landed_tick >= 0 {
        return;
    }
    let data = unsafe { &*data };
    let mut fraction = data.end_fraction;
    let height = data.abs_origin.z - data.pre_air_position_z;
    let velocity = data.pre_air_velocity_z;
    let acceleration = data.pre_air_acceleration_z;
    let discriminant = velocity * velocity + 2.0 * acceleration * height;
    if height < 0.0 && velocity < 0.0 && acceleration < 0.0 && discriminant >= 0.0 {
        let time = ((-velocity - discriminant.sqrt()) / acceleration)
            .clamp(0.0, cstypes::TICK_INTERVAL);
        fraction = data.start_fraction + time / cstypes::TICK_INTERVAL;
    }
    if fraction < data.start_fraction || fraction > data.end_fraction {
        return;
    }
    inner.prestate.landed_tick = data.tick;
    inner.prestate.landed_fraction = fraction;
}

/// Ground timing capture, called from the movement set-ground hook.
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn capture_ground(movement: usize, data: *const MoveData, trace: *const c_void) {
    let mut inner = lock();
    if !inner.capture_landing || movement != inner.movement || data.is_null() || trace.is_null() {
        return;
    }
    let entity = memory::safe_read::<usize>(trace as usize + 8).unwrap_or(0);
    if entity == 0 {
        return;
    }
    let data = unsafe { &*data };
    if inner.prestate.ground_tick == data.tick {
        return;
    }
    inner.prestate.ground_tick = data.tick;
    inner.prestate.ground_fraction = data.end_fraction;
}

/// Reserves the last substep so a shot event survives a movement rewrite.
pub fn reserve_for_shot(base: *mut proto::BaseUsercmd, count: i32, when: f32) -> bool {
    crate::subtick::reserve(base, count + i32::from(crate::settings::COMBAT.ragebot()), when)
}
