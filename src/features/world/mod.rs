//! World: skybox/scene colours, weather particles and smoke removal.

use crate::settings;
use crate::systems::cur_time;

/// Applies the scene/removal cvars once per level.
pub fn on_level_init() {
    let scene = &settings::WORLD.scene;
    if scene.bloom.get() {
        crate::systems::cvar_set_f32("mat_autoexposure_min", scene.bloom_value.get());
    }
    if scene.gamma.get() {
        crate::systems::cvar_set_f32("mat_monitorgamma", scene.gamma_value.get());
    }
    if scene.skybox.get() {
        crate::systems::cvar_set_i32("r_skybox_override", scene.selected_skybox.get());
    }
    crate::systems::cvar_set_bool(
        "r_draw3dskybox",
        !settings::MISC.removals.skybox_3d.get(),
    );
}

/// Draws the active weather effect over the scene.
pub fn draw() {
    let weather = &settings::WORLD.weather;
    if !weather.enabled.get() {
        return;
    }
    let (sw, sh) = crate::rendering::xdraw::viewport_size();
    if sw <= 0 || sh <= 0 {
        return;
    }
    let dl = crate::rendering::xdraw::get(crate::rendering::xdraw::Layer::Bottom);
    let colour = crate::rendering::xdraw::Color::rgba(
        weather.color.get()[0],
        weather.color.get()[1],
        weather.color.get()[2],
        weather.color.get()[3],
    );
    let time = cur_time();
    let kind = weather.kind.get();
    let count = 160;
    for i in 0..count {
        let seed = i as f32 * 12.9898;
        let x = (seed.sin() * 43_758.547).fract().abs() * sw as f32;
        let phase = (seed * 1.618).fract();
        let speed = if kind == 1 { 420.0 } else { 60.0 };
        let y = ((phase * sh as f32) + time * speed) % sh as f32;
        let drift = if kind == 1 { -40.0 } else { (time * 20.0 + seed).sin() * 30.0 };
        let size = if kind == 0 { 1.5 } else { 1.0 };
        dl.rect_filled(x + drift, y, size, size * (if kind == 1 { 6.0 } else { 1.0 }), colour);
    }
}
