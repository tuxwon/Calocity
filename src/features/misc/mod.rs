//! Misc: HUD crosshair/scope/velocity, hit markers, bullet impacts, camera
//! overrides and removals.

use std::sync::{Mutex, OnceLock};

use crate::memory;
use crate::settings;
use crate::systems::{cur_time, events, local, view};
use crate::math::{Vector2, Vector3};
pub mod scoreboard;

use crate::rendering::xdraw::{self, Color};
use crate::rendering::theme;

#[derive(Clone, Copy)]
struct Impact {
    position: Vector3,
    time: f32,
    local: bool,
}

fn impacts() -> &'static Mutex<Vec<Impact>> {
    static IMPACTS: OnceLock<Mutex<Vec<Impact>>> = OnceLock::new();
    IMPACTS.get_or_init(|| Mutex::new(Vec::with_capacity(64)))
}

fn hit_marker_time() -> &'static Mutex<f32> {
    static MARKER: OnceLock<Mutex<f32>> = OnceLock::new();
    MARKER.get_or_init(|| Mutex::new(-1.0))
}

fn event_float(event: usize, name: &str, fallback: f32) -> f32 {
    let address = crate::systems::function("game_event_get_float");
    if address == 0 || event == 0 {
        return fallback;
    }
    let call: unsafe extern "system" fn(usize, *const u8, f32) -> f32 =
        unsafe { memory::as_fn(address) };
    let mut key = name.as_bytes().to_vec();
    key.push(0);
    unsafe { call(event, key.as_ptr(), fallback) }
}

fn event_pawn(event: usize, name: &str) -> usize {
    let address = crate::systems::function("game_event_get_pawn");
    if address == 0 || event == 0 {
        return 0;
    }
    let call: unsafe extern "system" fn(usize, *const u8) -> usize =
        unsafe { memory::as_fn(address) };
    let mut key = name.as_bytes().to_vec();
    key.push(0);
    unsafe { call(event, key.as_ptr()) }
}

fn on_bullet_impact(event: usize) {
    let snapshot = local::get();
    if snapshot.pawn == 0 {
        return;
    }
    let shooter = event_pawn(event, "userid");
    let local_shooter = shooter == snapshot.controller || shooter == snapshot.pawn;
    let position = Vector3::new(
        event_float(event, "x", 0.0),
        event_float(event, "y", 0.0),
        event_float(event, "z", 0.0),
    );
    if position.length_sqr() <= 1.0 {
        return;
    }
    let mut list = impacts().lock().unwrap_or_else(|e| e.into_inner());
    if list.len() >= 64 {
        list.remove(0);
    }
    list.push(Impact {
        position,
        time: cur_time(),
        local: local_shooter,
    });
}

fn on_player_hurt(event: usize) {
    let snapshot = local::get();
    if snapshot.pawn == 0 {
        return;
    }
    let attacker = event_pawn(event, "attacker");
    if attacker != snapshot.controller && attacker != snapshot.pawn {
        return;
    }
    let victim = event_pawn(event, "userid");
    if victim == snapshot.controller || victim == snapshot.pawn {
        return;
    }
    if settings::MISC.impacts.hit_marker.get() {
        *hit_marker_time().lock().unwrap_or_else(|e| e.into_inner()) = cur_time();
    }
}

pub fn register_events() {
    events::register_listener("bullet_impact", on_bullet_impact);
    events::register_listener("player_hurt", on_player_hurt);
}

fn apply_removals() {
    let removals = &settings::MISC.removals;
    crate::systems::cvar_set_bool("cl_crosshairalpha", !removals.crosshair.get());
    crate::systems::cvar_set_bool("r_drawtracers_firstperson", true);
    if removals.decals.get() {
        crate::systems::cvar_set_i32("r_drawdecals", 0);
    }
    crate::systems::cvar_set_bool("cl_disable_ragdolls", removals.legs.get());
}

const VIEW_SETUP_EYE_POSITION: usize = 0x4a0;
const VIEW_SETUP_VIEW_FOV: usize = 0x498;
const VIEW_SETUP_RECOIL_ANGLES: usize = 0x4b8;
const VIEW_SETUP_ASPECT_RATIO: usize = 0x4d4;
const VIEW_SETUP_VIEW_FLAGS: usize = 0x551;
const VIEW_FLAG_EXPLICIT_ASPECT_RATIO: u8 = 1 << 1;

fn scale_horizontal_fov(fov: f32, aspect_ratio: f32) -> f32 {
    let to_half_radians = std::f32::consts::PI / 360.0;
    let to_degrees = 360.0 / std::f32::consts::PI;
    ((fov * to_half_radians).tan() * aspect_ratio * 0.75).atan() * to_degrees
}

#[derive(Default)]
struct CameraCache {
    scoped: bool,
    target_fov: f32,
    sensitivity: f32,
}

fn camera_cache() -> &'static Mutex<CameraCache> {
    static CACHE: OnceLock<Mutex<CameraCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(CameraCache::default()))
}

fn update_fov_sensitivity(camera: &settings::Camera, local_pawn: usize) {
    if !camera.change_fov.get() || local_pawn == 0 {
        return;
    }
    let scoped = memory::safe_read::<bool>(
        local_pawn + crate::schema!("C_CSPlayerPawn", "m_bIsScoped"),
    )
    .unwrap_or(false);
    let target_fov = if scoped && camera.scoped_fov_override.get() {
        camera.scoped_fov.get()
    } else {
        camera.fov.get()
    };
    let offset = crate::schema!("C_BasePlayerPawn", "m_flFOVSensitivityAdjust");
    let mut cache = camera_cache().lock().unwrap_or_else(|e| e.into_inner());
    if scoped == cache.scoped && target_fov == cache.target_fov && cache.sensitivity >= 0.0 {
        let current = memory::safe_read::<f32>(local_pawn + offset).unwrap_or(cache.sensitivity);
        if (current - cache.sensitivity).abs() < 0.0001 {
            return;
        }
    }
    let ratio = crate::systems::cvar_f32("zoom_sensitivity_ratio").unwrap_or(1.0);
    let desired = ratio * (target_fov / 90.0);
    cache.scoped = scoped;
    cache.target_fov = target_fov;
    cache.sensitivity = desired;
    if desired.is_finite() {
        memory::write(local_pawn + offset, desired);
    }
}

fn do_thirdperson(view_setup: usize, pawn: usize) {
    let camera = &settings::MISC.camera;
    if !camera.thirdperson.is_active() {
        return;
    }
    let node = memory::safe_read::<usize>(pawn + crate::schema!("C_BaseEntity", "m_pGameSceneNode"))
        .unwrap_or(0);
    if node == 0 {
        return;
    }
    let origin = memory::safe_read::<Vector3>(
        node + crate::schema!("CGameSceneNode", "m_vecAbsOrigin"),
    )
    .unwrap_or_default();
    let view_offset = memory::safe_read::<Vector3>(
        pawn + crate::schema!("C_BaseModelEntity", "m_vecViewOffset"),
    )
    .unwrap_or_default();
    let eye = origin + view_offset;
    let angles = crate::systems::input::get_camera_angles();
    let mut forward = Vector3::default();
    crate::math::angle_vectors_left(&angles, Some(&mut forward), None, None);
    let mut target = eye - forward * camera.thirdperson_distance.get();
    let size = camera.thirdperson_hull_size.get().max(0.0);
    let hull = Vector3::new(-size, -size, -size);
    if let Some(filter) = crate::systems::tracing::make_filter(pawn, crate::systems::tracing::MASK_ALL, 0, 7) {
        let result = crate::systems::tracing::trace_hull(&eye, &target, &hull, &hull, &filter);
        if result.fraction < 1.0 {
            let world = crate::systems::entities::get_by_index(0);
            if world != 0 && result.hit_entity == world {
                target = eye + (target - eye) * result.fraction;
            }
        }
    }
    memory::write(view_setup + VIEW_SETUP_EYE_POSITION, target);
}

/// Camera override values applied from the override_view detour.
pub fn apply_camera(view_setup: usize) {
    if view_setup == 0 {
        return;
    }
    let snapshot = local::get();
    let can_view = snapshot.is_alive
        && !local::is_in_cinematic()
        && snapshot.team >= 2
        && snapshot.pawn != 0;
    let camera = &settings::MISC.camera;
    if can_view {
        do_thirdperson(view_setup, snapshot.pawn);
        if camera.change_fov.get() {
            let scoped = memory::safe_read::<bool>(
                snapshot.pawn + crate::schema!("C_CSPlayerPawn", "m_bIsScoped"),
            )
            .unwrap_or(false);
            let target = if scoped && camera.scoped_fov_override.get() {
                camera.scoped_fov.get()
            } else {
                camera.fov.get()
            };
            memory::write(view_setup + VIEW_SETUP_VIEW_FOV, target);
            update_fov_sensitivity(camera, snapshot.pawn);
        }
        if settings::MISC.removals.recoil.get() {
            memory::write(
                view_setup + VIEW_SETUP_RECOIL_ANGLES,
                crate::systems::input::get_camera_angles(),
            );
        }
    }
    let flags = memory::safe_read::<u8>(view_setup + VIEW_SETUP_VIEW_FLAGS).unwrap_or(0);
    if camera.change_aspect_ratio.get() {
        let aspect = camera.aspect_ratio.get();
        if aspect.is_finite() && aspect > 0.0 {
            let base_fov = memory::safe_read::<f32>(view_setup + VIEW_SETUP_VIEW_FOV)
                .unwrap_or(90.0);
            memory::write(
                view_setup + VIEW_SETUP_VIEW_FOV,
                scale_horizontal_fov(base_fov, aspect),
            );
            memory::write(view_setup + VIEW_SETUP_ASPECT_RATIO, aspect);
            memory::write(
                view_setup + VIEW_SETUP_VIEW_FLAGS,
                flags | VIEW_FLAG_EXPLICIT_ASPECT_RATIO,
            );
        }
    } else if flags & VIEW_FLAG_EXPLICIT_ASPECT_RATIO != 0 {
        memory::write(
            view_setup + VIEW_SETUP_VIEW_FLAGS,
            flags & !VIEW_FLAG_EXPLICIT_ASPECT_RATIO,
        );
    }
}

fn engine_command(command: &str) {
    let address = crate::systems::function("engine_client_cmd");
    let engine = crate::addresses::globals::get().source2engine_to_client;
    if address == 0 || engine == 0 {
        return;
    }
    let Ok(text) = std::ffi::CString::new(command) else {
        return;
    };
    let call: unsafe extern "system" fn(usize, usize, *const i8, i32) =
        unsafe { memory::as_fn(address) };
    unsafe { call(engine, 0, text.as_ptr(), 0x7ffef001) };
}

fn reveal_radar() {
    if !settings::MISC.reveal_radar.get() {
        return;
    }
    let snapshot = local::get();
    if !snapshot.is_valid() {
        return;
    }
    let spotted_state = crate::schema!("C_CSPlayerPawn", "m_entitySpottedState");
    let spotted = crate::schema!("EntitySpottedState_t", "m_bSpotted");
    for cached in crate::systems::entities::by_type(crate::systems::entities::EntityType::Player) {
        let controller = cached.pointer;
        if controller == 0 {
            continue;
        }
        let alive = memory::safe_read::<bool>(
            controller + crate::schema!("CCSPlayerController", "m_bPawnIsAlive"),
        )
        .unwrap_or(false);
        if !alive {
            continue;
        }
        let handle = memory::safe_read::<u32>(
            controller + crate::schema!("CBasePlayerController", "m_hPawn"),
        )
        .unwrap_or(0);
        let pawn = crate::systems::entities::lookup(handle);
        if pawn == 0 || pawn == snapshot.view_pawn() {
            continue;
        }
        let team = memory::safe_read::<i32>(pawn + crate::schema!("C_BaseEntity", "m_iTeamNum"))
            .unwrap_or(0);
        if !snapshot.is_this_other_team(team) {
            continue;
        }
        let _ = memory::safe_write::<bool>(pawn + spotted_state + spotted, &true);
    }
}

#[derive(Default)]
struct ViewmodelCache {
    x: f32,
    y: f32,
    z: f32,
    fov: f32,
    valid: bool,
}

fn viewmodel_adjust() {
    static CACHE: OnceLock<Mutex<ViewmodelCache>> = OnceLock::new();
    let cfg = &settings::MISC.viewmodel_adjust;
    if !cfg.enabled.get() {
        if let Ok(mut cache) = CACHE.get_or_init(|| Mutex::new(ViewmodelCache::default())).lock() {
            cache.valid = false;
        }
        return;
    }
    let x = cfg.offset_x.get();
    let y = cfg.offset_y.get();
    let z = cfg.offset_z.get();
    let fov = cfg.fov.get();
    let mut cache = CACHE
        .get_or_init(|| Mutex::new(ViewmodelCache::default()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if !cache.valid || cache.x != x {
        crate::systems::cvar_set_f32("viewmodel_offset_x", x);
    }
    if !cache.valid || cache.y != y {
        crate::systems::cvar_set_f32("viewmodel_offset_y", y);
    }
    if !cache.valid || cache.z != z {
        crate::systems::cvar_set_f32("viewmodel_offset_z", z);
    }
    if !cache.valid || cache.fov != fov {
        crate::systems::cvar_set_f32("viewmodel_fov", fov);
    }
    cache.x = x;
    cache.y = y;
    cache.z = z;
    cache.fov = fov;
    cache.valid = true;
}

#[derive(Default)]
struct NameState {
    active: bool,
    controller: usize,
    original: String,
    last_sent: String,
}

fn name_changer() {
    static STATE: OnceLock<Mutex<NameState>> = OnceLock::new();
    let state = STATE.get_or_init(|| Mutex::new(NameState::default()));
    let cfg = &settings::MISC.name_changer;
    let enabled = cfg.clantag.get() || cfg.override_name.get();
    let snapshot = local::get();
    let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
    if !enabled {
        if st.active && snapshot.controller != 0 && !st.original.is_empty() {
            let original = st.original.clone();
            drop(st);
            engine_command(&format!("setinfo name \"{original}\""));
            *state.lock().unwrap_or_else(|e| e.into_inner()) = NameState::default();
        } else {
            *st = NameState::default();
        }
        return;
    }
    if snapshot.controller == 0 {
        return;
    }
    if !st.active {
        let pointer = memory::safe_read::<usize>(
            snapshot.controller + crate::schema!("CCSPlayerController", "m_sSanitizedPlayerName"),
        )
        .unwrap_or(0);
        let original = if pointer != 0 {
            memory::try_read_string(pointer, 127).unwrap_or_default()
        } else {
            String::new()
        };
        st.original = if original.is_empty() { "Player".to_owned() } else { original };
        st.active = true;
        st.controller = snapshot.controller;
        st.last_sent.clear();
    } else if st.controller != snapshot.controller {
        st.controller = snapshot.controller;
        st.last_sent.clear();
    }
    let configured = cfg.name.get();
    let base_name = if cfg.override_name.get() && !configured.is_empty() {
        configured
    } else {
        st.original.clone()
    };
    let mut display = base_name.clone();
    if cfg.clantag.get() {
        const TAG: &[u8] = b"blanket.wtf";
        let tick = crate::systems::tick_count().max(0);
        let phase_count = (TAG.len() * 2) as i32;
        let phase = (tick / 16) % phase_count;
        let reveal = if phase <= TAG.len() as i32 {
            phase as usize
        } else {
            (phase_count - phase) as usize
        };
        let visible = &TAG[..reveal.min(TAG.len())];
        if !visible.is_empty() {
            let tag = String::from_utf8_lossy(visible);
            display = format!("[{tag}] {base_name}");
        }
    }
    if display == st.last_sent {
        return;
    }
    st.last_sent = display.clone();
    drop(st);
    engine_command(&format!("setinfo name \"{display}\""));
}

fn preserve_killfeed() {
    static LAST_SPAWN: Mutex<f32> = Mutex::new(f32::NAN);
    let snapshot = local::get();
    if !snapshot.is_alive || snapshot.pawn == 0 {
        return;
    }
    let find = crate::systems::function("find_hud_element");
    if find == 0 {
        return;
    }
    let find_fn: unsafe extern "system" fn(*const i8) -> usize = unsafe { memory::as_fn(find) };
    let name = b"CCSGO_HudDeathNotice\0";
    let hud = unsafe { find_fn(name.as_ptr() as *const i8) };
    if hud == 0 {
        return;
    }
    let timeout = if settings::MISC.preserve_killfeed.get() { 1000.0 } else { 1.5 };
    let _ = memory::safe_write::<f32>(hud + 0x58, &timeout);
    let spawn = memory::safe_read::<f32>(
        snapshot.pawn + crate::schema!("C_CSPlayerPawnBase", "m_flLastSpawnTimeIndex"),
    )
    .unwrap_or(0.0);
    let mut last = LAST_SPAWN.lock().unwrap_or_else(|e| e.into_inner());
    if *last != spawn {
        let clear = crate::systems::function("hud_death_notice_clear");
        if clear != 0 {
            let clear_fn: unsafe extern "system" fn(usize) = unsafe { memory::as_fn(clear) };
            unsafe { clear_fn(hud.wrapping_sub(0x20)) };
        }
        *last = spawn;
    }
}

/// Frame-stage features that are driven from the world frame hook.
pub fn on_frame_stage() {
    viewmodel_adjust();
    reveal_radar();
    name_changer();
    preserve_killfeed();
}

pub fn on_level_init() {
    apply_removals();
    scoreboard::on_level_change();
}

pub fn draw() {
    let misc = &settings::MISC;
    let (sw, sh) = xdraw::viewport_size();
    let (sw, sh) = (sw as f32, sh as f32);
    let cx = sw * 0.5;
    let cy = sh * 0.5;
    let dl = xdraw::get(xdraw::Layer::Middle);
    let _scope = theme::FontScope::new();

    if misc.hud_crosshair.enabled.get() {
        let size = misc.hud_crosshair.size.get().max(0.5);
        let gap = 2.0 + size;
        let color = Color::rgba(
            misc.hud_crosshair.color.get()[0],
            misc.hud_crosshair.color.get()[1],
            misc.hud_crosshair.color.get()[2],
            misc.hud_crosshair.color.get()[3],
        );
        let outline = Color::rgba(
            misc.hud_crosshair.outline_color.get()[0],
            misc.hud_crosshair.outline_color.get()[1],
            misc.hud_crosshair.outline_color.get()[2],
            misc.hud_crosshair.outline_color.get()[3],
        );
        let outline_size = misc.hud_crosshair.outline.get();
        for (x0, y0, x1, y1) in [
            (cx - gap - size, cy, cx - gap, cy),
            (cx + gap, cy, cx + gap + size, cy),
            (cx, cy - gap - size, cx, cy - gap),
            (cx, cy + gap, cx, cy + gap + size),
        ] {
            if outline_size > 0.0 {
                dl.line(x0, y0, x1, y1, outline, size + outline_size * 2.0, false);
            }
            dl.line(x0, y0, x1, y1, color, size, false);
        }
    }

    if misc.hud_scope.enabled.get() {
        let snapshot = local::get();
        let scoped = snapshot.pawn != 0
            && memory::safe_read::<bool>(
                snapshot.pawn + crate::schema!("C_CSPlayerPawn", "m_bIsScoped"),
            )
            .unwrap_or(false);
        if scoped {
            let color = Color::rgba(
                misc.hud_scope.color.get()[0],
                misc.hud_scope.color.get()[1],
                misc.hud_scope.color.get()[2],
                misc.hud_scope.color.get()[3],
            );
            let length = misc.hud_scope.line_length.get();
            let gap = misc.hud_scope.gap.get();
            let thickness = misc.hud_scope.thickness.get().max(0.5);
            dl.line(cx - gap - length, cy, cx - gap, cy, color, thickness, false);
            dl.line(cx + gap, cy, cx + gap + length, cy, color, thickness, false);
            dl.line(cx, cy - gap - length, cx, cy - gap, color, thickness, false);
            dl.line(cx, cy + gap, cx, cy + gap + length, color, thickness, false);
        }
    }

    if misc.hud_velocity.counter.get() || misc.hud_velocity.chart.get() {
        let snapshot = local::get();
        let mut speed = 0.0;
        if snapshot.pawn != 0 {
            if let Some(value) = memory::safe_read::<Vector3>(
                snapshot.pawn + crate::schema!("C_BaseEntity", "m_vecAbsVelocity"),
            ) {
                speed = Vector2::new(value.x, value.y).length();
            }
        }
        let offset = misc.hud_velocity.bottom_offset.get();
        let color = Color::rgba(
            misc.hud_velocity.color.get()[0],
            misc.hud_velocity.color.get()[1],
            misc.hud_velocity.color.get()[2],
            255,
        );
        let text = format!("{speed:.0} u/s");
        let (tw, _) = xdraw::measure_text(&text);
        dl.text(cx - tw * 0.5, sh - offset, &text, color);
    }

    // Bullet impact overlays.
    if misc.impacts.bullet_impact_effect.get() {
        let now = cur_time();
        let duration = misc.impacts.bullet_impact_effect_duration.get().max(0.05);
        let fill = Color::rgba(
            misc.impacts.bullet_impact_effect_fill_color.get()[0],
            misc.impacts.bullet_impact_effect_fill_color.get()[1],
            misc.impacts.bullet_impact_effect_fill_color.get()[2],
            misc.impacts.bullet_impact_effect_fill_color.get()[3],
        );
        let edge = Color::rgba(
            misc.impacts.bullet_impact_effect_edge_color.get()[0],
            misc.impacts.bullet_impact_effect_edge_color.get()[1],
            misc.impacts.bullet_impact_effect_edge_color.get()[2],
            255,
        );
        let mut list = impacts().lock().unwrap_or_else(|e| e.into_inner());
        list.retain(|impact| now - impact.time <= duration);
        for impact in list.iter() {
            if !impact.local {
                continue;
            }
            let screen = view::project(&impact.position);
            if !view::projection_valid(&screen) {
                continue;
            }
            let alpha = (1.0 - (now - impact.time) / duration).clamp(0.0, 1.0);
            dl.circle_filled(
                screen.x,
                screen.y,
                6.0,
                Color::rgba(fill.r, fill.g, fill.b, (fill.a as f32 * alpha) as u8),
                0,
                true,
            );
            dl.line(
                screen.x - 6.0,
                screen.y,
                screen.x + 6.0,
                screen.y,
                edge.alpha((255.0 * alpha) as u8),
                1.0,
                false,
            );
            dl.line(
                screen.x,
                screen.y - 6.0,
                screen.x,
                screen.y + 6.0,
                edge.alpha((255.0 * alpha) as u8),
                1.0,
                false,
            );
        }
    }

    if misc.impacts.hit_marker.get() {
        let start = *hit_marker_time().lock().unwrap_or_else(|e| e.into_inner());
        let now = cur_time();
        let duration = misc.impacts.hit_marker_duration.get().max(0.1);
        if start > 0.0 && now - start <= duration {
            let alpha = (1.0 - (now - start) / duration).clamp(0.0, 1.0);
            let color = Color::rgba(
                misc.impacts.hit_marker_color.get()[0],
                misc.impacts.hit_marker_color.get()[1],
                misc.impacts.hit_marker_color.get()[2],
                (255.0 * alpha) as u8,
            );
            let size = 8.0;
            dl.line(cx - size, cy - size, cx - size * 0.4, cy - size * 0.4, color, 1.5, false);
            dl.line(cx - size, cy + size, cx - size * 0.4, cy + size * 0.4, color, 1.5, false);
            dl.line(cx + size, cy - size, cx + size * 0.4, cy - size * 0.4, color, 1.5, false);
            dl.line(cx + size, cy + size, cx + size * 0.4, cy + size * 0.4, color, 1.5, false);
        }
    }
    draw_projectile_trajectory(dl, &misc.projectile_trajectory);
}

fn draw_projectile_trajectory(dl: &mut xdraw::DrawList, cfg: &settings::ProjectileTrajectory) {
    if !cfg.enabled.get() {
        return;
    }
    let snapshot = local::get();
    if snapshot.pawn == 0 || !snapshot.is_alive || local::is_in_cinematic() {
        return;
    }
    let services = memory::safe_read::<usize>(
        snapshot.pawn + crate::schema!("C_BasePlayerPawn", "m_pWeaponServices"),
    )
    .unwrap_or(0);
    if services == 0 {
        return;
    }
    let handle = memory::safe_read::<u32>(
        services + crate::schema!("CPlayer_WeaponServices", "m_hActiveWeapon"),
    )
    .unwrap_or(0);
    let weapon = crate::systems::entities::lookup(handle);
    if weapon == 0 {
        return;
    }
    let subclass = memory::safe_read::<usize>(
        weapon + crate::schema!("C_BaseEntity", "m_nSubclassID"),
    )
    .unwrap_or(0);
    let vdata = memory::safe_read::<usize>(subclass + 0x8).unwrap_or(0);
    if vdata == 0 {
        return;
    }
    let weapon_type = memory::safe_read::<u32>(
        vdata + crate::schema!("CCSWeaponBaseVData", "m_WeaponType"),
    )
    .unwrap_or(0);
    if weapon_type != crate::cstypes::weapon_type::GRENADE {
        return;
    }
    let eye = crate::features::combat::eye_position(snapshot.pawn);
    let view = crate::systems::input::get_view_angles();
    let pitch = crate::math::deg_to_rad(view.x);
    let yaw = crate::math::deg_to_rad(view.y);
    let forward = Vector3::new(yaw.cos() * pitch.cos(), yaw.sin() * pitch.cos(), -pitch.sin());
    let mut pos = eye + forward * 16.0;
    let speed = memory::safe_read::<f32>(
        vdata + crate::schema!("CCSWeaponBaseVData", "m_flThrowVelocity"),
    )
    .unwrap_or(750.0);
    let speed = if speed.is_finite() && speed > 50.0 { speed } else { 750.0 };
    let mut velocity = forward * speed + Vector3::new(0.0, 0.0, if cfg.straight_throw.get() { 50.0 } else { 0.0 });
    let interval = crate::systems::interval_per_tick().max(0.001);
    let gravity = 800.0f32;
    let color = cfg.held_color.get();
    let mut points: Vec<(f32, f32)> = Vec::new();
    for _ in 0..96 {
        velocity.z -= gravity * interval;
        let next = pos + velocity * interval;
        let trace = crate::systems::tracing::trace_skip(&pos, &next, snapshot.pawn, 0x1c3003, 0);
        if trace.fraction < 1.0 {
            pos = trace.position;
            let screen = crate::systems::view::project(&pos);
            if crate::systems::view::projection_valid(&screen) {
                points.push((screen.x, screen.y));
            }
            break;
        }
        pos = next;
        let screen = crate::systems::view::project(&pos);
        if crate::systems::view::projection_valid(&screen) {
            points.push((screen.x, screen.y));
        }
    }
    if points.len() < 2 {
        return;
    }
    let c = Color::rgba(color[0], color[1], color[2], color[3]);
    for pair in points.windows(2) {
        dl.line(pair[0].0, pair[0].1, pair[1].0, pair[1].1, c, 1.5, false);
    }
}
