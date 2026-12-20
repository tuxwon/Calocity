//! Combat extras: lag compensation records, double tap bookkeeping, quick
//! peek, duck peek, zeusbot, knifebot and auto-buy.

use std::collections::{HashMap, VecDeque};
use std::ffi::CString;
use std::sync::{Mutex, OnceLock};

use crate::addresses;
use crate::cstypes::bone_ids;
use crate::math::{calculate_angle, normalize_angles, Vector3};
use crate::memory;
use crate::proto::Usercmd;
use crate::schema;
use crate::settings;
use crate::systems::{self, bones, entities, local, tracing};

use super::{can_shoot, ctx, eye_position, set_attack, set_cmd_angles, IN_ATTACK, IN_DUCK};

const IN_FORWARD: usize = 1 << 3;
const IN_BACK: usize = 1 << 4;
const IN_MOVELEFT: usize = 1 << 9;
const IN_MOVERIGHT: usize = 1 << 10;
const MOVEMENT_MASK: usize = IN_FORWARD | IN_BACK | IN_MOVELEFT | IN_MOVERIGHT;
const INVALID_EFFECT: i32 = -1;

// ---------------------------------------------------------------------------
// Lag compensation / backtrack records
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Record {
    tick: i32,
    time: f32,
    skeleton: [bones::BoneData; 27],
}

fn records() -> &'static Mutex<HashMap<usize, VecDeque<Record>>> {
    static RECORDS: OnceLock<Mutex<HashMap<usize, VecDeque<Record>>>> = OnceLock::new();
    RECORDS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Captures one skeleton snapshot per player each frame.
pub fn update_records() {
    let local_snapshot = local::get();
    if local_snapshot.pawn == 0 {
        return;
    }
    let tick = systems::tick_count();
    let time = systems::cur_time();
    let mut map = records().lock().unwrap_or_else(|e| e.into_inner());
    let mut alive = Vec::new();
    for cached in entities::by_type(entities::EntityType::Player) {
        let controller = cached.pointer;
        if controller == local_snapshot.controller {
            continue;
        }
        let pawn = entities::lookup(
            memory::safe_read::<u32>(
                controller + schema!("CBasePlayerController", "m_hPawn"),
            )
            .unwrap_or(0),
        );
        if pawn == 0 {
            continue;
        }
        let health = memory::safe_read::<i32>(pawn + schema!("C_BaseEntity", "m_iHealth"))
            .unwrap_or(0);
        if health <= 0 {
            continue;
        }
        alive.push(pawn);
        let entry = map.entry(pawn).or_default();
        if entry.back().map(|r| r.tick == tick).unwrap_or(false) {
            continue;
        }
        entry.push_back(Record {
            tick,
            time,
            skeleton: bones::get_skeleton(pawn),
        });
        while entry.len() > 64 {
            entry.pop_front();
        }
    }
    map.retain(|pawn, _| alive.contains(pawn));
}

/// Returns the skeleton of the newest record that is old enough to be
/// historically valid, when backtrack is enabled.
pub fn lagcomp_skeleton(pawn: usize) -> Option<[bones::BoneData; 27]> {
    let max_ticks = settings::COMBAT.lagcomp.max_backtrack_ticks.get().clamp(0, 64);
    if max_ticks <= 0 {
        return None;
    }
    let current_tick = systems::tick_count();
    let map = records().lock().unwrap_or_else(|e| e.into_inner());
    let list = map.get(&pawn)?;
    list.iter()
        .rev()
        .find(|record| {
            let age = current_tick - record.tick;
            age >= 1 && age <= max_ticks
        })
        .map(|record| record.skeleton)
}

pub fn clear_records() {
    records().lock().unwrap_or_else(|e| e.into_inner()).clear();
}

pub fn on_level_init() {
    reset_quickpeek();
    clear_records();
    double_tap::reset();
    autobuy::reset();
}

// ---------------------------------------------------------------------------
// Double tap bookkeeping
// ---------------------------------------------------------------------------

pub mod double_tap {
    use super::*;

    struct State {
        last_command: i32,
        last_shot_command: i32,
        budget_reported: i32,
    }

    fn state() -> &'static Mutex<State> {
        static STATE: OnceLock<Mutex<State>> = OnceLock::new();
        STATE.get_or_init(|| {
            Mutex::new(State {
                last_command: 0,
                last_shot_command: 0,
                budget_reported: -1,
            })
        })
    }

    pub fn reset() {
        if let Ok(mut state) = state().lock() {
            *state = State {
                last_command: 0,
                last_shot_command: 0,
                budget_reported: -1,
            };
        }
    }

    /// Repeat budget advertised by the server cvars.
    pub fn repeat_budget() -> i32 {
        if !settings::COMBAT.ragebot.enabled.get() || !settings::COMBAT.ragebot.double_tap.get() {
            return 0;
        }
        let late = systems::cvar_i32("sv_late_commands_allowed").unwrap_or(0);
        let message = systems::cvar_i32("cl_usercmd_max_per_movemsg").unwrap_or(0);
        let substitutes = systems::cvar_i32("cq_max_starved_substitute_commands").unwrap_or(0);
        if late <= 0 || message <= 0 {
            return 0;
        }
        late.min(message).min(substitutes.max(1))
    }

    pub fn is_active() -> bool {
        repeat_budget() > 0
    }

    pub fn note_shot(command: i32) {
        if let Ok(mut state) = state().lock() {
            state.last_shot_command = command;
        }
    }

    pub fn on_command(cmd: *mut Usercmd) {
        if cmd.is_null() {
            return;
        }
        let cmd_ref = unsafe { &*cmd };
        let budget = repeat_budget();
        if let Ok(mut state) = state().lock() {
            state.last_command = cmd_ref.command_number;
            if budget != state.budget_reported {
                state.budget_reported = budget;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Quick peek
// ---------------------------------------------------------------------------

#[repr(C)]
struct BufferString {
    unknown1: u32,
    unknown2: u32,
    data: [u8; 0xc8],
    unknown3: usize,
    unknown4: usize,
}

impl BufferString {
    fn zeroed() -> Self {
        Self {
            unknown1: 0,
            unknown2: 0xc000_00c8,
            data: [0; 0xc8],
            unknown3: 0,
            unknown4: 0,
        }
    }
}

#[derive(Default)]
struct QuickPeekState {
    saved_origin: Vector3,
    prev_movement: usize,
    should_retrack: bool,
    fired: bool,
    active: bool,
    particle_effect: i32,
    particle_loaded: bool,
}

fn quickpeek_state() -> &'static Mutex<QuickPeekState> {
    static STATE: OnceLock<Mutex<QuickPeekState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(QuickPeekState { particle_effect: INVALID_EFFECT, ..Default::default() }))
}

fn release_quickpeek_particle(state: &mut QuickPeekState) {
    if state.particle_effect == INVALID_EFFECT {
        return;
    }
    let manager = memory::safe_read::<usize>(addresses::globals::get().particle_manager)
        .unwrap_or(0);
    let destroy = systems::function("particle_destroy_effect");
    if manager != 0 && destroy != 0 {
        let f: unsafe extern "system" fn(usize, i32, bool, bool) =
            unsafe { memory::as_fn(destroy) };
        unsafe { f(manager, state.particle_effect, true, true) };
    }
    state.particle_effect = INVALID_EFFECT;
}

pub fn reset_quickpeek() {
    let mut state = quickpeek_state().lock().unwrap_or_else(|e| e.into_inner());
    release_quickpeek_particle(&mut state);
    *state = QuickPeekState { particle_effect: INVALID_EFFECT, ..Default::default() };
}

fn create_quickpeek_particle(state: &mut QuickPeekState) {
    let manager = memory::safe_read::<usize>(addresses::globals::get().particle_manager)
        .unwrap_or(0);
    if manager == 0 {
        return;
    }
    let path = b"particles/embedded/halo.vpcf\0";
    if !state.particle_loaded {
        let init = systems::function("init_particle_path_buffer");
        let precache = systems::function("resource_system_precache");
        let resource = addresses::globals::get().resource_system;
        if init != 0 && precache != 0 && resource != 0 {
            let init_fn: unsafe extern "system" fn(*mut BufferString, *const i8) =
                unsafe { memory::as_fn(init) };
            let precache_fn: unsafe extern "system" fn(usize, *mut BufferString, *const i8) =
                unsafe { memory::as_fn(precache) };
            let mut buffer = BufferString::zeroed();
            let empty = b"\0";
            unsafe {
                init_fn(&mut buffer, path.as_ptr() as *const i8);
                buffer.unknown4 = u32::from_be_bytes(*b"fcpv") as usize;
                precache_fn(resource, &mut buffer, empty.as_ptr() as *const i8);
            }
            state.particle_loaded = true;
        }
    }
    let create = systems::function("particle_create_effect");
    if create == 0 {
        return;
    }
    let f: unsafe extern "system" fn(
        usize,
        *mut i32,
        *const i8,
        i32,
        usize,
        usize,
        usize,
        i32,
    ) -> *mut i32 = unsafe { memory::as_fn(create) };
    let mut effect = INVALID_EFFECT;
    unsafe { f(manager, &mut effect, path.as_ptr() as *const i8, 8, 0, 0, 0, 0) };
    state.particle_effect = effect;
    if effect == INVALID_EFFECT {
        return;
    }
    let set_control = systems::function("particle_set_control_point");
    if set_control != 0 {
        let cp: unsafe extern "system" fn(usize, i32, i32, *const Vector3, i32) -> bool =
            unsafe { memory::as_fn(set_control) };
        unsafe { cp(manager, effect, 0, &state.saved_origin, 0) };
    }
}

fn update_quickpeek_particle(state: &mut QuickPeekState) {
    if state.particle_effect == INVALID_EFFECT {
        return;
    }
    let manager = memory::safe_read::<usize>(addresses::globals::get().particle_manager)
        .unwrap_or(0);
    let set_control = systems::function("particle_set_control_point");
    if manager == 0 || set_control == 0 {
        return;
    }
    let cp: unsafe extern "system" fn(usize, i32, i32, *const Vector3, i32) -> bool =
        unsafe { memory::as_fn(set_control) };
    let cfg = &settings::COMBAT.quickpeek;
    let c = if state.should_retrack {
        cfg.retrack_color.get()
    } else {
        cfg.color.get()
    };
    let color = Vector3::new(c[0] as f32, c[1] as f32, c[2] as f32);
    unsafe {
        cp(manager, state.particle_effect, 1, &color, 0);
        cp(manager, state.particle_effect, 0, &state.saved_origin, 0);
    }
}

fn origin_of(pawn: usize) -> Vector3 {
    let node = memory::safe_read::<usize>(pawn + schema!("C_BaseEntity", "m_pGameSceneNode"))
        .unwrap_or(0);
    memory::safe_read::<Vector3>(node + schema!("CGameSceneNode", "m_vecAbsOrigin"))
        .unwrap_or_default()
}

fn trace_ground_snap(pawn: usize, origin: Vector3) -> Vector3 {
    let end = Vector3::new(origin.x, origin.y, origin.z - 64.0);
    let result = tracing::trace_skip(&origin, &end, pawn, 0x1c3003, 0);
    if result.fraction < 1.0 {
        return result.position;
    }
    origin
}

pub fn quickpeek(cmd: *mut Usercmd) {
    let enabled = settings::COMBAT.quickpeek.enabled.get();
    let mut state = quickpeek_state().lock().unwrap_or_else(|e| e.into_inner());
    if !enabled || cmd.is_null() {
        release_quickpeek_particle(&mut state);
        *state = QuickPeekState { particle_effect: INVALID_EFFECT, ..Default::default() };
        return;
    }
    let snapshot = local::get();
    let ctx = ctx();
    if snapshot.pawn == 0
        || !snapshot.is_alive
        || ctx.weapon_type < crate::cstypes::weapon_type::PISTOL
        || ctx.weapon_type > crate::cstypes::weapon_type::LMG
    {
        release_quickpeek_particle(&mut state);
        *state = QuickPeekState { particle_effect: INVALID_EFFECT, ..Default::default() };
        return;
    }
    let origin = origin_of(snapshot.pawn);
    let cmd_ref = unsafe { &mut *cmd };
    let movement_bits = (cmd_ref.buttons.value as usize) & MOVEMENT_MASK;
    if state.saved_origin.length_sqr() < 0.001 {
        state.saved_origin = trace_ground_snap(snapshot.pawn, origin);
        state.should_retrack = false;
        state.fired = false;
        state.active = true;
        state.prev_movement = movement_bits;
        create_quickpeek_particle(&mut state);
        return;
    }
    update_quickpeek_particle(&mut state);
    let dx = origin.x - state.saved_origin.x;
    let dy = origin.y - state.saved_origin.y;
    let distance = (dx * dx + dy * dy).sqrt();
    if state.should_retrack && (movement_bits & !state.prev_movement) != 0 {
        state.should_retrack = false;
    }
    let flags = memory::safe_read::<u32>(snapshot.pawn + schema!("C_BaseEntity", "m_fFlags"))
        .unwrap_or(0);
    if state.should_retrack && flags & crate::cstypes::entity_flags::ON_GROUND != 0 {
        let velocity = memory::safe_read::<Vector3>(
            snapshot.pawn + schema!("C_BaseEntity", "m_vecAbsVelocity"),
        )
        .unwrap_or_default();
        let speed = (velocity.x * velocity.x + velocity.y * velocity.y).sqrt();
        if distance < 5.0 && speed < 15.0 {
            state.should_retrack = false;
            state.fired = false;
        } else {
            let target = if distance < speed * 0.1 && speed > 15.0 {
                Vector3::new(-velocity.x, -velocity.y, 0.0)
            } else {
                Vector3::new(state.saved_origin.x - origin.x, state.saved_origin.y - origin.y, 0.0)
            };
            let angle_to_pos = calculate_angle(&Vector3::default(), &target);
            let view = crate::systems::input::get_view_angles();
            let yaw_diff =
                crate::math::deg_to_rad(crate::math::normalize_yaw(view.y - angle_to_pos.y));
            let forward = yaw_diff.cos();
            let left = -yaw_diff.sin();
            let base = cmd_ref.csgo_user_cmd.base_mut();
            if !base.is_null() {
                let base = unsafe { &mut *base };
                base.set_forwardmove(forward);
                base.set_leftmove(left);
            }
            let mut buttons = cmd_ref.buttons.value as usize;
            buttons &= !MOVEMENT_MASK;
            if forward > 0.0 {
                buttons |= IN_FORWARD;
            } else if forward < 0.0 {
                buttons |= IN_BACK;
            }
            if left > 0.0 {
                buttons |= IN_MOVELEFT;
            } else if left < 0.0 {
                buttons |= IN_MOVERIGHT;
            }
            cmd_ref.buttons.value = buttons;
        }
    }
    if (cmd_ref.buttons.value as usize) & IN_ATTACK != 0 {
        state.should_retrack = true;
        state.fired = true;
    }
    state.prev_movement = movement_bits;
}

pub fn duckpeek(cmd: *mut Usercmd) {
    if cmd.is_null() {
        return;
    }
    if !settings::COMBAT.duckpeek.enabled.get() {
        return;
    }
    let snapshot = local::get();
    if snapshot.pawn == 0 || !snapshot.is_alive {
        return;
    }
    let cmd_ref = unsafe { &mut *cmd };
    cmd_ref.buttons.set_button(IN_DUCK, true);
}

// ---------------------------------------------------------------------------
// Zeusbot and knifebot
// ---------------------------------------------------------------------------

fn valid_targets(local_pawn: usize, max_distance: f32) -> Vec<(usize, Vector3, f32)> {
    let local_snapshot = local::get();
    let mut out = Vec::new();
    for cached in entities::by_type(entities::EntityType::Player) {
        let controller = cached.pointer;
        if controller == local_snapshot.controller {
            continue;
        }
        let pawn = entities::lookup(
            memory::safe_read::<u32>(
                controller + schema!("CBasePlayerController", "m_hPawn"),
            )
            .unwrap_or(0),
        );
        if pawn == 0 || pawn == local_pawn {
            continue;
        }
        let health = memory::safe_read::<i32>(pawn + schema!("C_BaseEntity", "m_iHealth"))
            .unwrap_or(0);
        let life = memory::safe_read::<u8>(pawn + schema!("C_BaseEntity", "m_lifeState"))
            .unwrap_or(1);
        if health <= 0 || life != 0 {
            continue;
        }
        let team = memory::safe_read::<i32>(pawn + schema!("C_BaseEntity", "m_iTeamNum"))
            .unwrap_or(0);
        if !local_snapshot.is_this_other_team(team) {
            continue;
        }
        let skeleton = lagcomp_skeleton(pawn).unwrap_or_else(|| bones::get_skeleton(pawn));
        let head = skeleton[bone_ids::HEAD as usize].position;
        let chest = skeleton[bone_ids::SPINE_3 as usize].position;
        let point = if head.length_sqr() > 1.0 { head } else { chest };
        if point.length_sqr() <= 1.0 {
            continue;
        }
        out.push((pawn, point, max_distance));
    }
    out
}

fn aim_and_fire(cmd: *mut Usercmd, eye: &Vector3, target: &Vector3, local_pawn: usize, pawn: usize) -> bool {
    let mut angle = calculate_angle(eye, target);
    normalize_angles(&mut angle);
    if tracing::is_visible(eye, target, pawn, local_pawn, 0x1c3003) {
        set_cmd_angles(cmd, angle);
        set_attack(cmd, true);
        return true;
    }
    false
}

pub fn zeusbot(cmd: *mut Usercmd) {
    let cfg = &settings::COMBAT.zeusbot;
    if !cfg.enabled.get() || cmd.is_null() {
        return;
    }
    let local_snapshot = local::get();
    let ctx = ctx();
    if local_snapshot.pawn == 0 || !local_snapshot.is_alive || !ctx.valid {
        return;
    }
    if ctx.weapon_type != crate::cstypes::weapon_type::TASER || !can_shoot(&ctx) {
        return;
    }
    let eye = eye_position(local_snapshot.pawn);
    let view = crate::systems::input::get_view_angles();
    let range = if ctx.range > 1.0 { ctx.range * 0.85 } else { 180.0 };
    let mut best: Option<(usize, Vector3, f32)> = None;
    for (pawn, point, _) in valid_targets(local_snapshot.pawn, range) {
        let distance = eye.distance(point);
        if distance > range {
            continue;
        }
        let angle = calculate_angle(&eye, &point);
        let fov = crate::math::angle_distance(&view, &angle);
        if fov > cfg.max_fov.get() {
            continue;
        }
        if best.map(|(_, _, b)| fov < b).unwrap_or(true) {
            best = Some((pawn, point, fov));
        }
    }
    if let Some((pawn, point, _)) = best {
        if aim_and_fire(cmd, &eye, &point, local_snapshot.pawn, pawn) {
            super::set_firing();
            if cfg.drop_after.get() && !local::is_in_deathmatch() {
                super::set_zeus_fired();
            }
        }
    }
}

pub fn knifebot(cmd: *mut Usercmd) {
    let cfg = &settings::COMBAT.knifebot;
    if !cfg.enabled.get() || cmd.is_null() {
        return;
    }
    let local_snapshot = local::get();
    let ctx = ctx();
    if local_snapshot.pawn == 0 || !local_snapshot.is_alive || !ctx.valid {
        return;
    }
    if ctx.weapon_type != crate::cstypes::weapon_type::KNIFE || !can_shoot(&ctx) {
        return;
    }
    let eye = eye_position(local_snapshot.pawn);
    let view = crate::systems::input::get_view_angles();
    let mut best: Option<(usize, Vector3, f32)> = None;
    for (pawn, point, _) in valid_targets(local_snapshot.pawn, 80.0) {
        let distance = eye.distance(point);
        if distance > 75.0 {
            continue;
        }
        let angle = calculate_angle(&eye, &point);
        let fov = crate::math::angle_distance(&view, &angle);
        if fov > cfg.max_fov.get() {
            continue;
        }
        if best.map(|(_, _, b)| fov < b).unwrap_or(true) {
            best = Some((pawn, point, fov));
        }
    }
    if let Some((pawn, point, _)) = best {
        aim_and_fire(cmd, &eye, &point, local_snapshot.pawn, pawn);
    }
}

// ---------------------------------------------------------------------------
// Auto-buy
// ---------------------------------------------------------------------------

pub mod autobuy {
    use super::*;

    fn last_round() -> &'static Mutex<f32> {
        static LAST: OnceLock<Mutex<f32>> = OnceLock::new();
        LAST.get_or_init(|| Mutex::new(-1.0))
    }

    pub fn reset() {
        *last_round().lock().unwrap_or_else(|e| e.into_inner()) = -1.0;
    }

    fn engine_command(command: &str) {
        let address = systems::function("engine_client_cmd");
        let engine = addresses::globals::get().source2engine_to_client;
        if address == 0 || engine == 0 {
            return;
        }
        let Ok(text) = CString::new(command) else {
            return;
        };
        let f: unsafe extern "system" fn(usize, usize, *const i8, i32) =
            unsafe { memory::as_fn(address) };
        unsafe { f(engine, 0, text.as_ptr(), 0x7ffef001) };
    }

    fn build_command() -> String {
        let cfg = &settings::MISC.autobuy;
        let mut cmd = String::new();
        match cfg.primary_weapon.get() {
            1 => cmd.push_str("buy ak47; buy m4a1; "),
            2 => cmd.push_str("buy sg556; buy aug; "),
            3 => cmd.push_str("buy ssg08; "),
            4 => cmd.push_str("buy awp; "),
            5 => cmd.push_str("buy g3sg1; buy scar20; "),
            _ => {}
        }
        if cfg.armor.get() {
            cmd.push_str("buy vesthelm; buy vest; ");
        }
        if cfg.taser.get() {
            cmd.push_str("buy taser; ");
        }
        if cfg.defuser.get() {
            cmd.push_str("buy defuser; ");
        }
        match cfg.secondary_weapon.get() {
            1 => cmd.push_str("buy elite; "),
            2 => cmd.push_str("buy fiveseven; buy tec9; "),
            3 => cmd.push_str("buy deagle; "),
            4 => cmd.push_str("buy revolver; "),
            _ => {}
        }
        let names = ["buy molotov; buy incgrenade; ", "buy hegrenade; ", "buy smokegrenade; ", "buy flashbang; ", "buy decoy; "];
        for (i, name) in names.iter().enumerate() {
            if cfg.grenades.get(i) {
                cmd.push_str(name);
            }
        }
        cmd
    }

    /// Runs once when a new round starts and the local player is alive.
    pub fn on_frame_stage() {
        if !settings::MISC.autobuy.enabled.get() {
            return;
        }
        let snapshot = local::get();
        if snapshot.pawn == 0 || !snapshot.is_alive {
            return;
        }
        let game_rules = memory::safe_read::<usize>(addresses::globals::get().game_rules)
            .unwrap_or(0);
        if game_rules == 0 {
            return;
        }
        let round_start = memory::safe_read::<f32>(
            game_rules + schema!("C_CSGameRules", "m_fRoundStartTime"),
        )
        .unwrap_or(0.0);
        if round_start <= 0.0 {
            return;
        }
        let mut last = last_round().lock().unwrap_or_else(|e| e.into_inner());
        if *last == round_start {
            return;
        }
        *last = round_start;
        let command = build_command();
        if !command.is_empty() {
            engine_command(&command);
        }
    }
}
