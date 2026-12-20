//! Combat: shared weapon context, rage aimbot, legit aimbot, triggerbot,
//! anti-aim, autostop and resolver support.

use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

use crate::memory;
use crate::proto::{BaseUsercmd, Usercmd};
use crate::schema;
use crate::settings;
use crate::systems::{entities, frame_data, hitboxes, input, tracing};
use crate::math::{calculate_angle, normalize_angles, Vector3};

pub mod extras;

pub const IN_ATTACK: usize = 1 << 0;
pub const IN_JUMP: usize = 1 << 1;
pub const IN_DUCK: usize = 1 << 2;
pub const IN_USE: usize = 1 << 5;

/// Live weapon/player context, refreshed once per command.
#[derive(Clone, Copy, Default)]
pub struct Ctx {
    pub weapon: usize,
    pub vdata: usize,
    pub weapon_type: u32,
    pub item_def: u16,
    pub max_speed: f32,
    pub range: f32,
    pub scoped: bool,
    pub valid: bool,
}

static CTX: OnceLock<Mutex<Ctx>> = OnceLock::new();
static FIRING_THIS_TICK: AtomicBool = AtomicBool::new(false);
static AIR_STOP_THIS_COMMAND: AtomicBool = AtomicBool::new(false);
static ZEUS_FIRED: AtomicBool = AtomicBool::new(false);

fn ctx_slot() -> &'static Mutex<Ctx> {
    CTX.get_or_init(|| Mutex::new(Ctx::default()))
}

pub fn ctx() -> Ctx {
    *ctx_slot().lock().unwrap_or_else(|e| e.into_inner())
}

pub fn is_firing_this_tick() -> bool {
    FIRING_THIS_TICK.load(Ordering::Relaxed)
}

pub fn air_stop_this_command() -> bool {
    AIR_STOP_THIS_COMMAND.load(Ordering::Relaxed)
}

pub fn should_stop() -> bool {
    false
}

pub(super) fn set_firing() {
    FIRING_THIS_TICK.store(true, Ordering::Relaxed);
}

pub(super) fn set_zeus_fired() {
    ZEUS_FIRED.store(true, Ordering::Relaxed);
}

fn read<T: Copy>(address: usize) -> Option<T> {
    memory::safe_read::<T>(address)
}

fn read_or<T: Copy>(address: usize, fallback: T) -> T {
    read(address).unwrap_or(fallback)
}

pub fn update() {
    let mut out = Ctx::default();
    let local = crate::systems::local::get();
    if local.pawn == 0 {
        *ctx_slot().lock().unwrap_or_else(|e| e.into_inner()) = out;
        return;
    }
    out.scoped = read_or::<bool>(
        local.pawn + schema!("C_CSPlayerPawn", "m_bIsScoped"),
        false,
    );
    let services = read_or::<usize>(
        local.pawn + schema!("C_CSPlayerPawn", "m_pWeaponServices"),
        0,
    );
    if services != 0 {
        let handle = read_or::<u32>(services + schema!("CPlayer_WeaponServices", "m_hActiveWeapon"), 0);
        out.weapon = entities::lookup(handle);
    }
    if out.weapon != 0 {
        let subclass = read_or::<usize>(out.weapon + schema!("C_BaseEntity", "m_nSubclassID"), 0);
        out.vdata = read_or::<usize>(subclass + 0x8, 0);
        out.item_def = read_or::<u16>(
            out.weapon + schema!("C_EconEntity", "m_AttributeManager") + 0x10,
            0,
        );
        if out.vdata != 0 {
            out.weapon_type = read_or::<u32>(out.vdata + schema!("CCSWeaponBaseVData", "m_WeaponType"), 0);
            out.max_speed = read_or::<f32>(out.vdata + schema!("CCSWeaponBaseVData", "m_flMaxSpeed"), 0.0);
            out.range = read_or::<f32>(out.vdata + schema!("CCSWeaponBaseVData", "m_flRange"), 0.0);
        }
        out.valid = out.vdata != 0;
    }
    *ctx_slot().lock().unwrap_or_else(|e| e.into_inner()) = out;
}

/// World-space eye position of a pawn.
pub fn eye_position(pawn: usize) -> Vector3 {
    if pawn == 0 {
        return Vector3::default();
    }
    let node = read_or::<usize>(pawn + schema!("C_BaseEntity", "m_pGameSceneNode"), 0);
    let origin = read_or::<Vector3>(node + schema!("CGameSceneNode", "m_vecAbsOrigin"), Vector3::default());
    let offset = read_or::<Vector3>(
        pawn + schema!("C_BaseModelEntity", "m_vecViewOffset"),
        Vector3::new(0.0, 0.0, 64.0),
    );
    origin + offset
}

pub fn shoot_position() -> Vector3 {
    if frame_data::valid() {
        frame_data::origin()
    } else {
        let local = crate::systems::local::get();
        eye_position(local.pawn)
    }
}

pub fn aim_punch(pawn: usize) -> Vector3 {
    let address = crate::systems::function("get_aim_punch");
    if address == 0 || pawn == 0 {
        return Vector3::default();
    }
    let services = read_or::<usize>(pawn + schema!("C_CSPlayerPawn", "m_pAimPunchServices"), 0);
    if services == 0 {
        return Vector3::default();
    }
    let mut out = Vector3::default();
    let call: unsafe extern "system" fn(usize, *mut Vector3, u32) =
        unsafe { memory::as_fn(address) };
    unsafe { call(services, &mut out, 0) };
    out
}

pub fn inaccuracy(weapon: usize) -> f32 {
    let address = crate::systems::function("get_inaccuracy");
    if address == 0 || weapon == 0 {
        return 0.0;
    }
    let call: unsafe extern "system" fn(usize, *mut f32, *mut f32) -> f32 =
        unsafe { memory::as_fn(address) };
    unsafe { call(weapon, null_mut(), null_mut()) }
}

pub fn spread(weapon: usize) -> f32 {
    let address = crate::systems::function("get_spread");
    if address == 0 || weapon == 0 {
        return 0.0;
    }
    let call: unsafe extern "system" fn(usize) -> f32 = unsafe { memory::as_fn(address) };
    unsafe { call(weapon) }
}

#[derive(Clone, Copy)]
pub struct Target {
    pub pawn: usize,
    pub controller: usize,
    pub health: i32,
    pub position: Vector3,
    pub hitgroup: i32,
    pub distance: f32,
    pub visible: bool,
    pub damage: f32,
    pub fov: f32,
    pub head: bool,
}

fn weapon_type_group(weapon_type: u32) -> usize {
    weapon_type
        .saturating_sub(crate::cstypes::weapon_type::PISTOL)
        .min(5) as usize
}

/// Damage of one bullet at this distance for the current weapon.
fn estimate_damage(ctx: &Ctx, distance: f32, head: bool) -> f32 {
    let base = if ctx.vdata != 0 {
        read_or::<i32>(ctx.vdata + schema!("CCSWeaponBaseVData", "m_nDamage"), 0) as f32
    } else {
        0.0
    };
    let range_modifier = if ctx.vdata != 0 {
        read_or::<f32>(ctx.vdata + schema!("CCSWeaponBaseVData", "m_flRangeModifier"), 0.98)
    } else {
        0.98
    };
    let mut damage = base * range_modifier.powf((distance / 100.0).max(0.0));
    if head {
        let multiplier = if ctx.vdata != 0 {
            read_or::<f32>(ctx.vdata + schema!("CCSWeaponBaseVData", "m_flHeadshotMultiplier"), 4.0)
        } else {
            4.0
        };
        damage *= multiplier;
    }
    damage
}

/// Enumerates enemy players with a visible hitbox position.
pub fn scan_targets(local_pawn: usize, eye: &Vector3, view_angles: &Vector3) -> Vec<Target> {
    let mut targets = Vec::new();
    let local = crate::systems::local::get();
    let ctx = ctx();
    for cached in entities::by_type(entities::EntityType::Player) {
        let controller = cached.pointer;
        if controller == local.controller {
            continue;
        }
        let pawn = entities::lookup(read_or::<u32>(controller + schema!("CBasePlayerController", "m_hPawn"), 0));
        if pawn == 0 || pawn == local_pawn {
            continue;
        }
        let health = read_or::<i32>(pawn + schema!("C_BaseEntity", "m_iHealth"), 0);
        let life = read_or::<u8>(pawn + schema!("C_BaseEntity", "m_lifeState"), 1);
        if health <= 0 || life != 0 {
            continue;
        }
        let team = read_or::<i32>(pawn + schema!("C_BaseEntity", "m_iTeamNum"), 0);
        if !local.is_this_other_team(team) {
            continue;
        }
        let node = read_or::<usize>(pawn + schema!("C_BaseEntity", "m_pGameSceneNode"), 0);
        if node == 0 {
            continue;
        }
        let skeleton = extras::lagcomp_skeleton(pawn)
            .unwrap_or_else(|| crate::systems::bones::get_skeleton(pawn));
        let set = hitboxes::query(node, false);
        let mut best: Option<Target> = None;
        for entry in set.as_slice() {
            if entry.bone < 0 || entry.bone as usize >= skeleton.len() {
                continue;
            }
            let bone = &skeleton[entry.bone as usize];
            if bone.position.length_sqr() <= 1.0 {
                continue;
            }
            let angle = calculate_angle(eye, &bone.position);
            let fov = crate::math::angle_distance(view_angles, &angle);
            let distance = eye.distance(bone.position);
            let head = entry.hitgroup == crate::cstypes::hit_groups::HEAD as i32;
            let candidate = Target {
                pawn,
                controller,
                health,
                position: bone.position,
                hitgroup: entry.hitgroup,
                distance,
                visible: false,
                damage: estimate_damage(&ctx, distance, head),
                fov,
                head,
            };
            if best.map(|b| candidate.fov < b.fov).unwrap_or(true) {
                best = Some(candidate);
            }
        }
        if let Some(mut target) = best {
            target.visible = tracing::is_visible(eye, &target.position, target.pawn, local_pawn, 0x1c3003);
            targets.push(target);
        }
    }
    targets
}

fn group(weapon_type: u32) -> &'static settings::RageWeaponGroup {
    &settings::COMBAT.ragebot.groups[weapon_type_group(weapon_type)]
}

pub(super) fn set_cmd_angles(cmd: *mut Usercmd, angles: Vector3) {
    if cmd.is_null()
        || !angles.x.is_finite()
        || !angles.y.is_finite()
        || !angles.z.is_finite()
    {
        return;
    }
    let cmd = unsafe { &mut *cmd };
    let base = cmd.csgo_user_cmd.base_mut();
    if base.is_null() {
        return;
    }
    let base = unsafe { &mut *base };
    let ptr = base.viewangles_mut();
    if ptr.is_null() {
        return;
    }
    let msg = unsafe { &mut *ptr };
    msg.set_x(angles.x.clamp(-89.0, 89.0));
    // Remainder keeps yaw in [-180, 180] without a long loop on large inputs.
    msg.set_y(angles.y - (angles.y / 360.0).round() * 360.0);
    msg.set_z(0.0);
    input::set_view_angles(angles);
}

pub(super) fn set_attack(cmd: *mut Usercmd, pressed: bool) {
    if cmd.is_null() {
        return;
    }
    let cmd = unsafe { &mut *cmd };
    cmd.buttons.set_button(IN_ATTACK, pressed);
}

fn move_values(cmd: *mut Usercmd) -> (f32, f32) {
    if cmd.is_null() {
        return (0.0, 0.0);
    }
    let cmd = unsafe { &*cmd };
    let base = cmd.csgo_user_cmd.base_ptr();
    if base.is_null() {
        return (0.0, 0.0);
    }
    let base = unsafe { &*base };
    (base.forwardmove, base.leftmove)
}

fn set_move(cmd: *mut Usercmd, forward: f32, left: f32) {
    if cmd.is_null() {
        return;
    }
    let cmd = unsafe { &mut *cmd };
    let base = cmd.csgo_user_cmd.base_mut();
    if base.is_null() {
        return;
    }
    let base = unsafe { &mut *base };
    base.set_forwardmove(forward);
    base.set_leftmove(left);
}

pub(super) fn can_shoot(ctx: &Ctx) -> bool {
    if ctx.weapon == 0 {
        return false;
    }
    let next_attack = read_or::<f32>(
        ctx.weapon + schema!("CPlayer_WeaponServices", "m_flNextAttack"),
        0.0,
    );
    let now = crate::systems::cur_time();
    if next_attack > now {
        return false;
    }
    let clip = read_or::<i32>(ctx.weapon + schema!("C_BasePlayerWeapon", "m_iClip1"), 1);
    clip != 0
}

fn key_down(vk: i32) -> bool {
    if vk <= 0 || vk > 0xFF {
        return false;
    }
    (unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000) != 0
}

/// Chooses and fires at the best target. Respects FOV, hitchance, minimum
/// damage and visibility.
pub fn rage(cmd: *mut Usercmd, view_angles: Vector3) {
    let rage = &settings::COMBAT.ragebot;
    if !rage.enabled.get() {
        return;
    }
    let local = crate::systems::local::get();
    if local.pawn == 0 || !local.is_alive {
        return;
    }
    let ctx = ctx();
    if !ctx.valid || ctx.weapon_type == crate::cstypes::weapon_type::KNIFE {
        return;
    }
    if !can_shoot(&ctx) {
        return;
    }
    let cfg = group(ctx.weapon_type);
    let eye = shoot_position();
    let inaccuracy = inaccuracy(ctx.weapon);
    let spread = spread(ctx.weapon);
    let targets = scan_targets(local.pawn, &eye, &view_angles);
    let mut best: Option<Target> = None;
    for target in targets {
        if target.fov > cfg.max_fov.get() {
            continue;
        }
        if !target.visible {
            continue;
        }
        let min_damage = if cfg.min_damage_override.is_active() {
            cfg.min_damage_override_value.get() as f32
        } else {
            cfg.min_damage.get() as f32
        };
        if target.damage < min_damage || (target.damage < target.health as f32 && min_damage > 0.0) {
            continue;
        }
        let viewpoint_scale = (target.damage / target.health.max(1) as f32).clamp(0.0, 1.0);
        let score = target.fov - viewpoint_scale * 10.0;
        if best.map(|b| score < b.fov - (b.damage / b.health.max(1) as f32).clamp(0.0, 1.0) * 10.0).unwrap_or(true) {
            best = Some(target);
        }
    }
    let Some(target) = best else {
        return;
    };
    // Hitchance: compare the cone of the weapon to the angular size of the
    // hitbox at this distance.
    let radius = 5.0_f32;
    let angular = (radius / target.distance.max(1.0)).atan().to_degrees();
    let cone = (inaccuracy * inaccuracy + spread * spread).sqrt().max(0.0001) * 57.2958;
    let hitchance = (angular / cone).clamp(0.0, 1.0) * 100.0;
    let required = if cfg.hitchance_override.is_active() {
        cfg.hitchance_override_value.get() as f32
    } else {
        cfg.hitchance.get() as f32
    };
    if hitchance < required {
        return;
    }
    // Resolver: brute-force the yaw when the enemy is not visible to the
    // current eye (re-aims at shoulders and head at fixed offsets).
    let mut angle = calculate_angle(&eye, &target.position);
    if rage.resolver.get() && !target.visible {
        let offset = [(58.0, 0.0_f32), (-58.0, 0.0), (0.0, 25.0), (0.0, -25.0)];
        for (yaw_off, _) in offset {
            let mut probe = angle;
            probe.y += yaw_off;
            if tracing::is_visible(&eye, &target.position, target.pawn, local.pawn, 0x1c3003) {
                angle = probe;
                break;
            }
        }
    }
    normalize_angles(&mut angle);
    set_cmd_angles(cmd, angle);
    if cfg.autostop.get() {
        let (forward, left) = move_values(cmd);
        let friction = 0.85_f32;
        set_move(cmd, forward * friction, left * friction);
    }
    if inaccuracy <= 0.009 && spread <= 0.009 || hitchance >= required {
        set_attack(cmd, true);
        FIRING_THIS_TICK.store(true, Ordering::Relaxed);
    }
}

/// Smooth legit aim with FOV limit, plus triggerbot and recoil control.
pub fn legit(cmd: *mut Usercmd, view_angles: Vector3) {
    let legit = &settings::COMBAT.legitbot;
    if !legit.enabled.get() {
        return;
    }
    let local = crate::systems::local::get();
    if local.pawn == 0 || !local.is_alive {
        return;
    }
    let ctx = ctx();
    if !ctx.valid {
        return;
    }
    let cfg = legit.get_group(ctx.weapon_type);
    let eye = shoot_position();
    let targets = scan_targets(local.pawn, &eye, &view_angles);
    let Some(target) = targets
        .into_iter()
        .filter(|t| t.fov <= cfg.fov.get() * 2.0)
        .min_by(|a, b| a.fov.partial_cmp(&b.fov).unwrap_or(std::cmp::Ordering::Equal))
    else {
        return;
    };
    let mut aim = calculate_angle(&eye, &target.position);
    normalize_angles(&mut aim);
    if cfg.rcs.get() {
        let punch = aim_punch(local.pawn);
        let strength = (cfg.rcs_max.get() - cfg.rcs_min.get()) as f32 / 100.0;
        aim.x -= punch.x * strength;
        aim.y -= punch.y * strength;
    }
    let delta_x = crate::math::normalize_yaw(aim.x - view_angles.x);
    let delta_y = crate::math::normalize_yaw(aim.y - view_angles.y);
    let smooth = cfg.smooth.get().max(1) as f32;
    let step = Vector3::new(
        view_angles.x + delta_x / smooth,
        view_angles.y + delta_y / smooth,
        0.0,
    );
    crate::systems::legit_input::add_mouse_delta(delta_x, delta_y);
    if cfg.aimbot.get() {
        set_cmd_angles(cmd, step);
    }
    if cfg.triggerbot.get() && can_shoot(&ctx) && target.visible {
        let head = target.head || !cfg.trigger_head_only.get();
        if head {
            set_attack(cmd, true);
        }
    }
    if cfg.autostop.get() && target.visible {
        let (forward, left) = move_values(cmd);
        set_move(cmd, forward * 0.5, left * 0.5);
    }
}

/// Clamps an option value to a safe range, falling back when it is not finite.
fn aa_bounded(value: f32, low: f32, high: f32, fallback: f32) -> f32 {
    (if value.is_finite() { value } else { fallback }).clamp(low, high)
}

fn aa_command_index(command_number: i32) -> u32 {
    (command_number.max(1) - 1) as u32
}

fn aa_phase(command_number: i32, interval: i32) -> u32 {
    aa_command_index(command_number) / interval.clamp(1, 64) as u32
}

fn aa_pitch(aa: &settings::Antiaim, view_pitch: f32, command_number: i32) -> f32 {
    match aa.pitch.get() {
        settings::PITCH_DOWN => 89.0,
        settings::PITCH_UP => -89.0,
        settings::PITCH_ZERO => 0.0,
        settings::PITCH_CUSTOM => aa_bounded(aa.custom_pitch.get(), -89.0, 89.0, 0.0),
        settings::PITCH_JITTER => {
            let first = aa_bounded(aa.pitch_jitter_min.get(), -89.0, 89.0, -89.0);
            let second = aa_bounded(aa.pitch_jitter_max.get(), -89.0, 89.0, 89.0);
            if aa_phase(command_number, aa.pitch_jitter_interval.get()) & 1 != 0 {
                first.max(second)
            } else {
                first.min(second)
            }
        }
        _ => aa_bounded(view_pitch, -89.0, 89.0, 0.0),
    }
}

fn aa_yaw(aa: &settings::Antiaim, view_yaw: f32, command_number: i32, manual_side: i32) -> f32 {
    let mut base = -180.0f32;
    match aa.yaw_base.get() {
        settings::YAW_FORWARD => base = 0.0,
        settings::YAW_LEFT => base = 90.0,
        settings::YAW_RIGHT => base = -90.0,
        _ => {}
    }
    // Manual directions stay relative to the real view, regardless of yaw base.
    if manual_side != 0 {
        base = if manual_side < 0 { 90.0 } else { -90.0 };
    }
    let mut result = if view_yaw.is_finite() {
        crate::math::normalize_yaw(view_yaw)
    } else {
        0.0
    };
    result += base + aa_bounded(aa.yaw_offset.get(), -180.0, 180.0, 0.0);
    if aa.auto_yaw_adjust.get() {
        result += aa_bounded(aa.roll_compensation.get(), -90.0, 90.0, 33.0);
    }
    if manual_side == 0 || !aa.static_manual.get() {
        let block = aa_phase(command_number, aa.yaw_jitter_interval.get());
        let range = aa_bounded(aa.yaw_jitter_range.get(), 0.0, 180.0, 30.0);
        match aa.yaw_modifier.get() {
            settings::YAW_MOD_CENTERED_JITTER => {
                result += if block & 1 != 0 { range } else { -range };
            }
            settings::YAW_MOD_OFFSET_JITTER => {
                result += if block & 1 != 0 { range } else { 0.0 };
            }
            settings::YAW_MOD_RANDOM_JITTER => {
                // Stateless mixing keeps repeated edits of the same command identical.
                let mut bits = block ^ 0x9e37_79b9;
                bits ^= bits >> 16;
                bits = bits.wrapping_mul(0x7feb_352d);
                bits ^= bits >> 15;
                bits = bits.wrapping_mul(0x846c_a68b);
                bits ^= bits >> 16;
                let unit = (bits & 0x00ff_ffff) as f32 / 16_777_215.0;
                result += (unit * 2.0 - 1.0) * range;
            }
            settings::YAW_MOD_SPIN => {
                let speed = aa_bounded(aa.spin_speed.get(), -720.0, 720.0, 180.0);
                let angle = aa_command_index(command_number) as f64
                    * crate::cstypes::TICK_INTERVAL as f64
                    * speed as f64;
                result += (angle - (angle / 360.0).round() * 360.0) as f32;
            }
            _ => {}
        }
    }
    if result.is_finite() {
        result - (result / 360.0).round() * 360.0
    } else {
        0.0
    }
}

/// Anti-aim: pitch and yaw modification with movement correction.
pub fn antiaim(cmd: *mut Usercmd, view_angles: Vector3) {
    let aa = &settings::COMBAT.antiaim;
    if !aa.enabled.get() || cmd.is_null() {
        return;
    }
    let local = crate::systems::local::get();
    if local.pawn == 0 || !local.is_alive {
        return;
    }
    if input::is_subtick_overwrite(cmd) {
        return;
    }
    let sequence = unsafe { (*(cmd as *const Usercmd)).command_number };
    let manual_side = if aa.manual_left.get() {
        -1
    } else if aa.manual_right.get() {
        1
    } else {
        0
    };
    let pitch = aa_pitch(aa, view_angles.x, sequence);
    let yaw = aa_yaw(aa, view_angles.y, sequence, manual_side);
    let mut angles = Vector3::new(pitch, yaw, 0.0);
    normalize_angles(&mut angles);
    // Correct the movement so inputs stay relative to the original view.
    let delta = crate::math::deg_to_rad(crate::math::normalize_yaw(view_angles.y - angles.y));
    let (forward, left) = move_values(cmd);
    let (sin, cos) = delta.sin_cos();
    let corrected_forward = cos * forward - sin * left;
    let corrected_left = sin * forward + cos * left;
    set_cmd_angles(cmd, angles);
    set_move(cmd, corrected_forward, corrected_left);
}

#[derive(Clone, Copy)]
struct Sniper {
    enabled: bool,
    pitch: f32,
}

fn sniper() -> &'static Mutex<Sniper> {
    static SNIPER: OnceLock<Mutex<Sniper>> = OnceLock::new();
    SNIPER.get_or_init(|| {
        Mutex::new(Sniper {
            enabled: false,
            pitch: 0.0,
        })
    })
}

/// Stores the base angles for the resolver display and future records.
pub fn store_sniper(enabled: bool, pitch: f32) {
    let mut guard = sniper().lock().unwrap_or_else(|e| e.into_inner());
    guard.enabled = enabled;
    guard.pitch = pitch;
}

pub fn sniper_state() -> (bool, f32) {
    let guard = sniper().lock().unwrap_or_else(|e| e.into_inner());
    (guard.enabled, guard.pitch)
}

/// Called from the CreateMove detour before movement runs.
pub fn on_create_move(cmd: *mut Usercmd) {
    FIRING_THIS_TICK.store(false, Ordering::Relaxed);
    AIR_STOP_THIS_COMMAND.store(false, Ordering::Relaxed);
    if cmd.is_null() {
        return;
    }
    if ZEUS_FIRED.swap(false, Ordering::Relaxed)
        && settings::COMBAT.zeusbot.drop_after.get()
        && !crate::systems::local::is_in_deathmatch()
    {
        let address = crate::systems::function("engine_client_cmd");
        let engine = crate::addresses::globals::get().source2engine_to_client;
        if address != 0 && engine != 0 {
            let call: unsafe extern "system" fn(usize, usize, *const i8, i32) =
                unsafe { memory::as_fn(address) };
            let command = b"drop ";
            unsafe { call(engine, 0, command.as_ptr() as *const i8, 0x7ffef001) };
        }
    }
    update();
    let view_angles = input::get_view_angles();
    antiaim(cmd, view_angles);
}

/// Called after movement features have written the command.
pub fn on_post_movement(cmd: *mut Usercmd) {
    if cmd.is_null() {
        return;
    }
    let angle_now = input::get_view_angles();
    extras::duckpeek(cmd);
    extras::zeusbot(cmd);
    extras::knifebot(cmd);
    rage(cmd, angle_now);
    legit(cmd, angle_now);
    extras::quickpeek(cmd);
    extras::double_tap::on_command(cmd);
    let ctx = ctx();
    if ctx.valid && settings::COMBAT.autos.scope.get() {
        let clip = read_or::<i32>(ctx.weapon + schema!("C_BasePlayerWeapon", "m_iClip1"), 1);
        if clip > 0 && !ctx.scoped && ctx.weapon_type == crate::cstypes::weapon_type::SNIPER {
            let cmd_ref = unsafe { &mut *cmd };
            cmd_ref.buttons.set_button(IN_ATTACK, false);
        }
    }
}

#[allow(dead_code)]
fn _anchor() -> usize {
    std::mem::size_of::<BaseUsercmd>() + key_down(0) as usize
}
