//! imgui-rs menu with a Direct3D 11 backend.

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use imgui::{
    ColorEdit, Condition, Context, FontSource, InputText, Slider, TreeNodeFlags, Ui, Window,
};
use imgui_dx11_renderer::Renderer;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

use crate::settings::{self, Bool, Bound, Flags, Int, Num};

struct State {
    context: Context,
    renderer: Renderer,
    last_frame: std::time::Instant,
}

unsafe impl Send for State {}

static STATE: OnceLock<Mutex<Option<State>>> = OnceLock::new();
static AVAILABLE: AtomicBool = AtomicBool::new(false);
static OPEN: AtomicBool = AtomicBool::new(false);
static TOGGLE_DOWN: AtomicBool = AtomicBool::new(false);

fn slot() -> &'static Mutex<Option<State>> {
    STATE.get_or_init(|| Mutex::new(None))
}

pub fn available() -> bool {
    AVAILABLE.load(Ordering::Acquire)
}

pub fn initialize(device: *mut c_void) -> bool {
    if AVAILABLE.load(Ordering::Acquire) {
        return true;
    }
    if device.is_null() {
        return false;
    }
    let mut context = Context::create();
    context.set_ini_filename(None::<PathBuf>);
    context.set_log_filename(None::<PathBuf>);
    context.fonts().add_font(&[FontSource::DefaultFontData { config: None }]);
    context.io_mut().config_windows_move_from_title_bar_only = true;
    let renderer = unsafe {
        // imgui-dx11-renderer uses windows 0.36 interface wrappers, which are
        // a transparent pointer. The raw COM pointer is stored in `device`;
        // read that slot as the wrapper instead of treating the COM object
        // itself as a wrapper (which would use the vtable as the object).
        let raw_device: &_ = &*(&device as *const *mut c_void as *const _);
        Renderer::new(&mut context, raw_device)
    };
    let Ok(renderer) = renderer else {
        return false;
    };
    *slot().lock().unwrap_or_else(|e| e.into_inner()) = Some(State {
        context,
        renderer,
        last_frame: std::time::Instant::now(),
    });
    AVAILABLE.store(true, Ordering::Release);
    true
}

fn key_down(vk: i32) -> bool {
    if vk <= 0 || vk > 255 {
        return false;
    }
    (unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000) != 0
}

pub fn render(width: u32, height: u32) {
    if !AVAILABLE.load(Ordering::Acquire) {
        return;
    }
    let mut guard = slot().lock().unwrap_or_else(|e| e.into_inner());
    let Some(state) = guard.as_mut() else {
        return;
    };
    let toggle = settings::MISC.menu_key.get().clamp(1, 255);
    let down = key_down(toggle);
    if down && !TOGGLE_DOWN.swap(true, Ordering::Relaxed) {
        OPEN.fetch_xor(true, Ordering::Relaxed);
    } else if !down {
        TOGGLE_DOWN.store(false, Ordering::Relaxed);
    }
    if !OPEN.load(Ordering::Relaxed) {
        return;
    }
    let now = std::time::Instant::now();
    let delta = now.duration_since(state.last_frame).as_secs_f32().min(0.1);
    state.last_frame = now;
    {
        let io = state.context.io_mut();
        io.display_size = [width as f32, height as f32];
        io.delta_time = delta;
        if let Some((x, y)) = crate::rendering::context::cursor_client() {
            io.mouse_pos = [x, y];
        } else {
            io.mouse_pos = [-f32::MAX, -f32::MAX];
        }
        io.mouse_down[0] = key_down(0x01);
        io.mouse_down[1] = key_down(0x02);
        io.mouse_down[2] = key_down(0x04);
        for (i, state) in io.keys_down.iter_mut().enumerate() {
            *state = key_down(i as i32);
        }
    }
    {
        let ui = state.context.frame();
        let mut open = true;
        Window::new("Calocity")
            .size([760.0, 540.0], Condition::FirstUseEver)
            .opened(&mut open)
            .build(&ui, || {
                draw_menu(&ui);
            });
        if !open {
            OPEN.store(false, Ordering::Relaxed);
        }
        let draw_data = ui.render();
        let _ = state.renderer.render(draw_data);
    }
}

fn controller(ui: &Ui<'_>, label: impl AsRef<str>, value: &Bool) -> bool {
    let mut v = value.get();
    let changed = ui.checkbox(label, &mut v);
    if changed {
        value.set(v);
    }
    changed
}

fn num(ui: &Ui<'_>, label: impl AsRef<str>, value: &Num, min: f32, max: f32) -> bool {
    let mut v = value.get();
    let changed = Slider::new(label, min, max).build(ui, &mut v);
    if changed {
        value.set(v);
    }
    changed
}

fn int(ui: &Ui<'_>, label: impl AsRef<str>, value: &Int, min: i32, max: i32) -> bool {
    let mut v = value.get();
    let changed = Slider::new(label, min, max).build(ui, &mut v);
    if changed {
        value.set(v);
    }
    changed
}

fn color(ui: &Ui<'_>, label: impl AsRef<str>, value: &settings::Color) -> bool {
    let c = value.get();
    let mut rgba = [
        c[0] as f32 / 255.0,
        c[1] as f32 / 255.0,
        c[2] as f32 / 255.0,
        c[3] as f32 / 255.0,
    ];
    let changed = ColorEdit::new(label, &mut rgba).alpha(true).build(ui);
    if changed {
        value.set(
            (rgba[0].clamp(0.0, 1.0) * 255.0).round() as u8,
            (rgba[1].clamp(0.0, 1.0) * 255.0).round() as u8,
            (rgba[2].clamp(0.0, 1.0) * 255.0).round() as u8,
            (rgba[3].clamp(0.0, 1.0) * 255.0).round() as u8,
        );
    }
    changed
}

fn flags(ui: &Ui<'_>, label: &str, value: &Flags, names: &[&str]) {
    for (i, name) in names.iter().enumerate() {
        let mut v = value.get(i);
        if ui.checkbox(format!("{label} {name}"), &mut v) {
            value.set(i, v);
        }
    }
}

fn bound(ui: &Ui<'_>, label: &str, value: &Bound) {
    let mut enabled = value.get();
    if ui.checkbox(label, &mut enabled) {
        value.set(enabled);
    }
}

fn draw_menu(ui: &Ui<'_>) {
    draw_rage(ui);
    draw_legit(ui);
    draw_antiaim(ui);
    draw_players(ui);
    draw_skins(ui);
    draw_misc(ui);
    draw_world(ui);
}

fn draw_rage(ui: &Ui<'_>) {
    if ui.collapsing_header("Rage", TreeNodeFlags::DEFAULT_OPEN) {
        let combat = &settings::COMBAT;
        let rage = &combat.ragebot;
        controller(ui, "Enabled", &rage.enabled);
        controller(ui, "Silent aim", &rage.silent);
        controller(ui, "Double tap", &rage.double_tap);
        controller(ui, "No spread", &rage.no_spread);
        controller(ui, "Resolver", &rage.resolver);
        int(ui, "Max backtrack ticks", &combat.lagcomp.max_backtrack_ticks, 0, 32);
        bound(ui, "Quick peek", &combat.quickpeek.enabled);
        color(ui, "Quick peek colour", &combat.quickpeek.color);
        color(ui, "Quick peek retrack colour", &combat.quickpeek.retrack_color);
        bound(ui, "Duck peek", &combat.duckpeek.enabled);
        controller(ui, "Zeusbot", &combat.zeusbot.enabled);
        controller(ui, "Drop zeus after shot", &combat.zeusbot.drop_after);
        num(ui, "Zeus max FOV", &combat.zeusbot.max_fov, 0.0, 180.0);
        controller(ui, "Knifebot", &combat.knifebot.enabled);
        num(ui, "Knife max FOV", &combat.knifebot.max_fov, 0.0, 180.0);
        for (index, group) in rage.groups.iter().enumerate() {
            let group_names = ["Pistol", "SMG", "Rifle", "Shotgun", "Sniper", "LMG"];
            let name = group_names.get(index).copied().unwrap_or("Group");
            if ui.collapsing_header(format!("{name} group"), TreeNodeFlags::empty()) {
                controller(ui, "Autostop", &group.autostop);
                num(ui, "Max FOV", &group.max_fov, 0.0, 180.0);
                int(ui, "Hitchance", &group.hitchance, 0, 100);
                int(ui, "Min damage", &group.min_damage, 0, 100);
                num(ui, "Pointscale", &group.pointscale, 0.0, 100.0);
                controller(ui, "Dynamic pointscale", &group.dynamic_pointscale);
            }
        }
    }
}

fn draw_legit(ui: &Ui<'_>) {
    if ui.collapsing_header("Legit", TreeNodeFlags::empty()) {
        let legit = &settings::COMBAT.legitbot;
        controller(ui, "Enabled", &legit.enabled);
        for (index, group) in legit.groups.iter().enumerate() {
            let group_names = ["Pistol", "SMG", "Rifle", "Shotgun", "Sniper", "LMG"];
            let name = group_names.get(index).copied().unwrap_or("Group");
            if ui.collapsing_header(format!("Legit {name}"), TreeNodeFlags::empty()) {
                controller(ui, "Autostop", &group.autostop);
                controller(ui, "Autoscope", &group.autoscope);
                num(ui, "FOV", &group.fov, 0.0, 45.0);
                int(ui, "Smooth", &group.smooth, 1, 30);
                controller(ui, "RCS", &group.rcs);
                controller(ui, "Autowall", &group.autowall);
                int(ui, "Min damage", &group.min_damage, 0, 101);
                controller(ui, "Triggerbot head only", &group.trigger_head_only);
                int(ui, "Trigger delay", &group.trigger_delay, 0, 500);
                int(ui, "Trigger hitchance", &group.trigger_hitchance, 0, 100);
            }
        }
    }
}

fn draw_antiaim(ui: &Ui<'_>) {
    if ui.collapsing_header("Anti-Aim", TreeNodeFlags::empty()) {
        let aa = &settings::COMBAT.antiaim;
        controller(ui, "Enabled", &aa.enabled);
        int(ui, "Pitch", &aa.pitch, 0, 3);
        num(ui, "Custom pitch", &aa.custom_pitch, -89.0, 89.0);
        int(ui, "Yaw base", &aa.yaw_base, 0, 3);
        num(ui, "Yaw offset", &aa.yaw_offset, -180.0, 180.0);
        int(ui, "Yaw modifier", &aa.yaw_modifier, 0, 5);
        num(ui, "Yaw jitter range", &aa.yaw_jitter_range, 0.0, 180.0);
        int(ui, "Yaw jitter interval", &aa.yaw_jitter_interval, 1, 20);
        num(ui, "Spin speed", &aa.spin_speed, 0.0, 720.0);
        controller(ui, "Hide shots", &aa.hide_shots);
        controller(ui, "Avoid backstab", &aa.avoid_backstab);
        controller(ui, "Direction indicator", &aa.direction_indicator);
        color(ui, "Indicator colour", &aa.direction_indicator_color);
    }
}

fn draw_chams(ui: &Ui<'_>, label: &str, cfg: &settings::ChamsConfig) {
    if ui.collapsing_header(label, TreeNodeFlags::empty()) {
        controller(ui, "Enabled", &cfg.enabled);
        controller(ui, "Primary", &cfg.primary.enabled);
        color(ui, "Primary colour", &cfg.primary.color);
        int(ui, "Primary material", &cfg.primary.material, 0, settings::CHAM_COUNT as i32 - 1);
        controller(ui, "Secondary", &cfg.secondary.enabled);
        color(ui, "Secondary colour", &cfg.secondary.color);
        int(ui, "Secondary material", &cfg.secondary.material, 0, settings::CHAM_COUNT as i32 - 1);
        controller(ui, "Overlay", &cfg.overlay.enabled);
        color(ui, "Overlay colour", &cfg.overlay.color);
        int(ui, "Overlay material", &cfg.overlay.material, 0, settings::CHAM_COUNT as i32 - 1);
    }
}

fn draw_glow(ui: &Ui<'_>, label: &str, target: &settings::GlowTarget) {
    if ui.collapsing_header(label, TreeNodeFlags::empty()) {
        controller(ui, "Enabled", &target.enabled);
        color(ui, "Colour", &target.color);
    }
}

fn draw_players(ui: &Ui<'_>) {
    if ui.collapsing_header("Players", TreeNodeFlags::empty()) {
        let esp = &settings::ESP;
        let player = &esp.player;
        for (index, overlay) in player.overlay.iter().enumerate() {
            let name = if index == 0 { "Enemy overlay" } else { "Team overlay" };
            if ui.collapsing_header(name, TreeNodeFlags::empty()) {
                controller(ui, "Enabled", &overlay.enabled);
                controller(ui, "Box", &overlay.bbox.enabled);
                color(ui, "Box colour", &overlay.bbox.color);
                controller(ui, "Health bar", &overlay.health_bar.enabled);
                controller(ui, "Ammo bar", &overlay.ammo_bar.enabled);
                controller(ui, "Name", &overlay.name.enabled);
                color(ui, "Name colour", &overlay.name.color);
                controller(ui, "Weapon", &overlay.weapon.enabled);
                controller(ui, "Info flags", &overlay.info_flags.enabled);
                controller(ui, "Skeleton", &overlay.skeleton.enabled);
                controller(ui, "OOF arrow", &overlay.oof_arrow.enabled);
            }
        }
        draw_chams(ui, "Enemy chams", &player.chams.enemy);
        draw_chams(ui, "Enemy ragdoll chams", &player.chams.enemy_ragdoll);
        draw_chams(ui, "Team chams", &player.chams.team);
        draw_chams(ui, "Team ragdoll chams", &player.chams.team_ragdoll);
        draw_chams(ui, "Local chams", &player.chams.local);
        draw_chams(ui, "Local ragdoll chams", &player.chams.local_ragdoll);
        draw_glow(ui, "Enemy glow", &player.glow.enemy);
        draw_glow(ui, "Team glow", &player.glow.team);
        draw_glow(ui, "Local glow", &player.glow.local);
        if ui.collapsing_header("Local alpha", TreeNodeFlags::empty()) {
            controller(ui, "Enabled", &esp.local_alpha.enabled);
            num(ui, "Opacity", &esp.local_alpha.opacity, 0.0, 1.0);
            controller(ui, "Only scoped", &esp.local_alpha.only_scoped);
        }
        draw_chams(ui, "Viewmodel weapon", &esp.viewmodel.weapon);
        draw_chams(ui, "Viewmodel arms", &esp.viewmodel.arms);
        if ui.collapsing_header("Item chams", TreeNodeFlags::empty()) {
            controller(ui, "Enabled", &esp.item.chams.enabled);
            for (index, name) in settings::ITEM_GROUP_NAMES.iter().enumerate() {
                let cfg = esp.item.chams.group(index);
                if ui.collapsing_header(*name, TreeNodeFlags::empty()) {
                    controller(ui, "Enabled", &cfg.enabled);
                    controller(ui, "Primary", &cfg.primary.enabled);
                    color(ui, "Primary colour", &cfg.primary.color);
                    controller(ui, "Secondary", &cfg.secondary.enabled);
                    color(ui, "Secondary colour", &cfg.secondary.color);
                }
            }
        }
        if ui.collapsing_header("Item glow", TreeNodeFlags::empty()) {
            controller(ui, "Enabled", &esp.item.glow.enabled);
            for (index, name) in settings::ITEM_GROUP_NAMES.iter().enumerate() {
                let target = esp.item.glow.group(index);
                controller(ui, format!("{name} glow"), &target.enabled);
                color(ui, format!("{name} colour"), &target.color);
            }
        }
    }
}

fn draw_skins(ui: &Ui<'_>) {
    if ui.collapsing_header("Skins", TreeNodeFlags::empty()) {
        let changer = &settings::CHANGER;
        let items = crate::features::changer::catalog::WEAPONS;
        let names: Vec<&str> = items.iter().map(|w| w.name).collect();
        let mut selected = changer.selected_weapon.get().clamp(0, names.len().saturating_sub(1) as i32) as usize;
        if ui.combo("Weapon", &mut selected, &names, |name| (*name).into()) {
            changer.selected_weapon.set(selected as i32);
        }
        int(ui, "Paint kit", &changer.paint_kit, 0, 2000);
        num(ui, "Wear", &changer.wear, 0.0, 1.0);
        int(ui, "Seed", &changer.seed, 0, 1000);
        controller(ui, "StatTrak", &changer.stattrak);
        if ui.button("Apply skin") {
            changer.apply_selected();
        }
        ui.same_line();
        if ui.button("Clear skin") {
            changer.clear_selected();
        }
        int(ui, "CT agent", &changer.ct_agent, 0, 6000);
        int(ui, "T agent", &changer.t_agent, 0, 6000);
        if ui.button("Apply agents") {
            changer.apply_agents();
        }
    }
}

fn draw_misc(ui: &Ui<'_>) {
    if ui.collapsing_header("Misc", TreeNodeFlags::empty()) {
        let misc = &settings::MISC;
        if ui.collapsing_header("Removals", TreeNodeFlags::empty()) {
            controller(ui, "Crosshair", &misc.removals.crosshair);
            controller(ui, "Scope", &misc.removals.scope);
            controller(ui, "Skybox fog", &misc.removals.skybox_fog);
            controller(ui, "Overhead", &misc.removals.overhead);
            controller(ui, "Legs", &misc.removals.legs);
            controller(ui, "3D skybox", &misc.removals.skybox_3d);
            controller(ui, "Decals", &misc.removals.decals);
            controller(ui, "Smoke", &misc.removals.smoke);
            num(ui, "Flash alpha", &misc.removals.flash_alpha, 0.0, 255.0);
        }
        if ui.collapsing_header("Camera", TreeNodeFlags::empty()) {
            controller(ui, "Change FOV", &misc.camera.change_fov);
            num(ui, "FOV", &misc.camera.fov, 60.0, 140.0);
            bound(ui, "Thirdperson", &misc.camera.thirdperson);
            num(ui, "Thirdperson distance", &misc.camera.thirdperson_distance, 30.0, 200.0);
            controller(ui, "Change aspect ratio", &misc.camera.change_aspect_ratio);
            num(ui, "Aspect ratio", &misc.camera.aspect_ratio, 0.5, 3.0);
        }
        if ui.collapsing_header("HUD", TreeNodeFlags::empty()) {
            controller(ui, "Crosshair", &misc.hud_crosshair.enabled);
            num(ui, "Crosshair size", &misc.hud_crosshair.size, 0.0, 10.0);
            color(ui, "Crosshair colour", &misc.hud_crosshair.color);
            controller(ui, "Scope overlay", &misc.hud_scope.enabled);
            num(ui, "Scope length", &misc.hud_scope.line_length, 0.0, 300.0);
            num(ui, "Scope gap", &misc.hud_scope.gap, 0.0, 50.0);
            color(ui, "Scope colour", &misc.hud_scope.color);
            controller(ui, "Velocity counter", &misc.hud_velocity.counter);
            controller(ui, "Velocity chart", &misc.hud_velocity.chart);
            color(ui, "Velocity colour", &misc.hud_velocity.color);
        }
        if ui.collapsing_header("World lighting", TreeNodeFlags::empty()) {
            controller(ui, "Dynamic light", &misc.dlight.enabled);
            color(ui, "Light colour", &misc.dlight.color);
            num(ui, "Light radius", &misc.dlight.radius, 50.0, 1000.0);
            num(ui, "Light z offset", &misc.dlight.z_offset, -50.0, 50.0);
        }
        if ui.collapsing_header("Auto-buy", TreeNodeFlags::empty()) {
            controller(ui, "Enabled", &misc.autobuy.enabled);
            int(ui, "Primary weapon", &misc.autobuy.primary_weapon, 0, 5);
            int(ui, "Secondary weapon", &misc.autobuy.secondary_weapon, 0, 4);
            controller(ui, "Armor", &misc.autobuy.armor);
            controller(ui, "Defuser", &misc.autobuy.defuser);
            controller(ui, "Taser", &misc.autobuy.taser);
            flags(ui, "Grenades", &misc.autobuy.grenades, &["molotov", "HE", "smoke", "flash", "decoy"]);
        }
        controller(ui, "Scoreboard weapons", &misc.scoreboard_weapons.enabled);
        color(ui, "Scoreboard weapon colour", &misc.scoreboard_weapons.color);
        controller(ui, "Preserve killfeed", &misc.preserve_killfeed);
        controller(ui, "Reveal radar", &misc.reveal_radar);
        controller(ui, "Disable game logs", &misc.disable_game_logs);
        int(ui, "Menu key", &misc.menu_key, 1, 255);
        controller(ui, "Projectile trajectory", &misc.projectile_trajectory.enabled);
        controller(ui, "Trajectory straight throw", &misc.projectile_trajectory.straight_throw);
        color(ui, "Trajectory held colour", &misc.projectile_trajectory.held_color);
        color(ui, "Trajectory thrown colour", &misc.projectile_trajectory.thrown_color);
    }
}

fn draw_world(ui: &Ui<'_>) {
    if ui.collapsing_header("World", TreeNodeFlags::empty()) {
        let world = &settings::WORLD;
        let scene = &world.scene;
        if ui.collapsing_header("Scene", TreeNodeFlags::empty()) {
            controller(ui, "Skybox", &scene.skybox);
            int(ui, "Selected skybox", &scene.selected_skybox, 0, 15);
            controller(ui, "Custom colour", &scene.custom_color);
            color(ui, "Skybox colour", &scene.skybox_color);
            color(ui, "Cloud colour", &scene.cloud_color);
            color(ui, "Sun colour", &scene.sun_color);
            controller(ui, "Lighting", &scene.lighting);
            color(ui, "Lighting colour", &scene.lighting_color);
            num(ui, "Lighting intensity", &scene.lighting_intensity, 0.0, 3.0);
            controller(ui, "World setting", &scene.world_setting);
            color(ui, "World colour", &scene.world_color);
            controller(ui, "Bloom", &scene.bloom);
            num(ui, "Bloom value", &scene.bloom_value, 0.0, 6.0);
            controller(ui, "Gamma", &scene.gamma);
            num(ui, "Gamma value", &scene.gamma_value, 0.5, 4.0);
            controller(ui, "Depth of field", &scene.dof);
            num(ui, "DOF near blurry", &scene.dof_near_blurry, 0.0, 50.0);
            num(ui, "DOF near crisp", &scene.dof_near_crisp, 0.0, 50.0);
            num(ui, "DOF far crisp", &scene.dof_far_crisp, 50.0, 3000.0);
            num(ui, "DOF far blurry", &scene.dof_far_blurry, 50.0, 3000.0);
            controller(ui, "Ambient", &scene.ambient);
            color(ui, "Ambient colour", &scene.ambient_color);
            num(ui, "Ambient intensity", &scene.ambient_intensity, 0.0, 3.0);
        }
        let weather = &world.weather;
        if ui.collapsing_header("Weather", TreeNodeFlags::empty()) {
            controller(ui, "Enabled", &weather.enabled);
            int(ui, "Kind (0 snow, 1 rain, 2 stars)", &weather.kind, 0, 2);
            color(ui, "Colour", &weather.color);
            controller(ui, "Fog", &weather.fog_enabled);
            num(ui, "Fog density", &weather.fog_density, 0.0, 5.0);
            num(ui, "Fog anisotropy", &weather.fog_anisotropy, 0.0, 1.0);
            num(ui, "Fog draw distance", &weather.fog_draw_distance, 100.0, 20000.0);
            color(ui, "Fog colour", &weather.fog_color);
            controller(ui, "Wetness", &weather.wetness);
            num(ui, "Wetness density", &weather.wetness_density, 0.0, 5.0);
            num(ui, "Wetness speed", &weather.wetness_speed, 0.0, 5.0);
            controller(ui, "Wind", &weather.wind);
            num(ui, "Wind strength", &weather.wind_strength, 0.0, 10.0);
            num(ui, "Wind direction", &weather.wind_direction, 0.0, 360.0);
            num(ui, "Wind turbulence", &weather.wind_turbulence, 0.0, 5.0);
        }
        if ui.collapsing_header("Movement", TreeNodeFlags::empty()) {
            let movement = &settings::MOVEMENT;
            controller(ui, "Bunny hop", &movement.bhop);
            controller(ui, "Air strafe", &movement.airstrafe);
            controller(ui, "Subtick strafer", &movement.subtick_strafer);
            controller(ui, "Test strafer", &movement.test_strafer);
            controller(ui, "Jump bug", &movement.jumpbug);
            controller(ui, "Fast ladder", &movement.fastladder);
            controller(ui, "Edge bug", &movement.edgebug);
            bound(ui, "Slow walk", &movement.slowwalk);
            num(ui, "Slow walk speed", &movement.slowwalk_speed, 1.0, 100.0);
        }
    }
}
