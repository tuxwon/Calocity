//! Misc: HUD crosshair/scope/velocity, hit markers, bullet impacts, camera
//! overrides and removals.

use std::sync::{Mutex, OnceLock};

use crate::memory;
use crate::settings;
use crate::systems::{cur_time, events, local, view};
use crate::math::{Vector2, Vector3};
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

/// Camera override values applied from the override_view detour.
pub fn apply_camera(view_setup: usize) {
    if view_setup == 0 {
        return;
    }
    let camera = &settings::MISC.camera;
    if camera.change_fov.get() {
        // CViewSetup::fov is at 0x18 in CS2.
        if memory::safe_read::<f32>(view_setup + 0x18).is_some() {
            let mut target = camera.fov.get();
            let snapshot = local::get();
            let scoped = snapshot.pawn != 0
                && memory::safe_read::<bool>(
                    snapshot.pawn + crate::schema!("C_CSPlayerPawn", "m_bIsScoped"),
                )
                .unwrap_or(false);
            if scoped && camera.scoped_fov_override.get() {
                target = camera.scoped_fov.get();
            }
            if camera.change_aspect_ratio.get() {
                if memory::safe_read::<f32>(view_setup + 0x20).is_some() {
                    memory::write(view_setup + 0x20, camera.aspect_ratio.get());
                }
            }
            memory::write(view_setup + 0x18, target);
        }
    }
}

pub fn on_level_init() {
    apply_removals();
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
}
