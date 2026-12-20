//! World: skybox, scene colours, fog, shader parameters, weather particles,
//! smoke removal and dynamic light.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::addresses;
use crate::features::world::helpers::*;
use crate::hooking::Jmp;
use crate::interfaces::fnv1a_hash;
use crate::math::Vector3;
use crate::memory;
use crate::schema;
use crate::settings;
use crate::systems::{self, cur_time};

mod helpers {
    #[allow(dead_code)]
    pub const SKYBOX_NAMES: [&str; 16] = [
        "Map default", "Vertigo", "Mirage", "Dust 2", "Nuke", "Anubis", "Overpass", "Train",
        "Aztec", "Italy", "Office", "Cloudy", "Rain Night", "Daylight", "Jungle", "Sunset",
    ];
    pub const SKYBOX_PATHS: [&str; 16] = [
        "",
        "materials/skybox/sky_de_vertigo_exr_c70a3937.vtex",
        "materials/skybox/sky_de_mirage_exr_71e5f2a1.vtex",
        "materials/skybox/sky_de_dust2_exr_908a35ba.vtex",
        "materials/skybox/sky_de_nuke_exr_f04e84b2.vtex",
        "materials/skybox/sky_de_annubis_exr_2c5e0b53.vtex",
        "materials/skybox/sky_de_overpass_01_exr_f8534391.vtex",
        "materials/skybox/sky_de_train03_exr_4fdb8a38.vtex",
        "materials/skybox/sky_hr_aztec_02_exr_f84f8de9.vtex",
        "materials/skybox/cs_italy_s2_skybox_sunset_2_exr_e56cedf6.vtex",
        "materials/skybox/sky_cs_office_45_0_exr_d0152542.vtex",
        "materials/skybox/sky_csgo_cloudy01_cube_pfm_f9a0b177.vtex",
        "materials/skybox/sky_rain_night_01_exr_8d775aee.vtex",
        "materials/skybox/sky_cs15_daylight01_hdr_cube_pfm_a4b050d1.vtex",
        "materials/skybox/jungle_cube_pfm_bc16d813.vtex",
        "materials/skybox/tests/src/lightingtest_sky_sunset_light_exr_f7b19a45.vtex",
    ];
    pub const HASH_DOF: u32 = 0x2ACA_B07C;
    pub const HASH_WIND_DIRECTION: u32 = 0x2A41_6C12;
    pub const HASH_WIND_STRENGTH_FREQ: u32 = 0xEB0D_997E;
    pub const HASH_RAIN_EXPOSURE: u32 = 0x374C_1B3C;
    pub const HASH_RAIN_TIMER: u32 = 0x2DBE_E393;
    pub const HASH_RAIN_WETNESS: u32 = 0x0F59_2812;
    pub const HASH_GAMMA: u32 = 0x2447_0A87;
    pub const HASH_GRADIENT_FOG: u32 = 0x4B01_FF63;
    pub const HASH_GRADIENT_FOG_2: u32 = 0x0AA4_9C2A;
    pub const HASH_GRADIENT_FOG_3: u32 = 0xFBF6_448D;
    pub const HASH_ENABLE_GRADIENT_FOG: u32 = 0x6E0F_AD7E;
    pub const HASH_BLOOM: [u32; 5] = [0x565E_AF76, 0xBA98_A9B0, 0x2AE7_2B37, 0xB692_902E, 0x1313_A424];
}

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
struct SkyboxState {
    material_binding: usize,
    original_material: usize,
    descriptor: usize,
    tinted: bool,
    original_color: [f32; 3],
}

fn skybox_materials() -> &'static Mutex<HashMap<usize, usize>> {
    static CACHE: OnceLock<Mutex<HashMap<usize, usize>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn skybox_state() -> &'static Mutex<SkyboxState> {
    static STATE: OnceLock<Mutex<SkyboxState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(SkyboxState::default()))
}

fn loaded_skybox_index() -> &'static Mutex<i32> {
    static INDEX: OnceLock<Mutex<i32>> = OnceLock::new();
    INDEX.get_or_init(|| Mutex::new(-1))
}

fn custom_sky_material() -> &'static AtomicUsize {
    static MATERIAL: AtomicUsize = AtomicUsize::new(0);
    &MATERIAL
}

fn shader_param_storage() -> &'static Mutex<[[f32; 4]; 16]> {
    static STORAGE: OnceLock<Mutex<[[f32; 4]; 16]>> = OnceLock::new();
    STORAGE.get_or_init(|| Mutex::new([[0.0; 4]; 16]))
}

fn store_param(hash: u32, values: [f32; 4]) -> *const f32 {
    let index = (hash as usize) & 15;
    let mut storage = shader_param_storage().lock().unwrap_or_else(|e| e.into_inner());
    storage[index] = values;
    storage[index].as_ptr()
}

fn material_name_hash(material: usize) -> u32 {
    if material == 0 {
        return 0;
    }
    let address = memory::get_vfunc(material, 0);
    if address == 0 {
        return 0;
    }
    let f: unsafe extern "system" fn(usize) -> *const i8 = unsafe { memory::as_fn(address) };
    let name = unsafe { f(material) };
    if name.is_null() {
        return 0;
    }
    match unsafe { std::ffi::CStr::from_ptr(name) }.to_str() {
        Ok(text) => fnv1a_hash(text),
        Err(_) => 0,
    }
}

fn is_safe_skybox_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 512
        && path.ends_with(".vtex")
        && !path.bytes().any(|b| b < 0x20 || b == b'"' || b == b'\'')
}

fn load_skybox_material(path: &str) -> usize {
    if !is_safe_skybox_path(path) {
        return 0;
    }
    let mut cache = skybox_materials().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&material) = cache.get(&(fnv1a_hash(path) as usize)) {
        return material;
    }
    let globals = addresses::globals::get();
    if globals.resource_system == 0 {
        return 0;
    }
    let init = systems::function("init_particle_path_buffer");
    let precache = systems::function("resource_system_precache");
    if init == 0 || precache == 0 {
        return 0;
    }
    let init_fn: unsafe extern "system" fn(*mut BufferString, *const i8) =
        unsafe { memory::as_fn(init) };
    let precache_fn: unsafe extern "system" fn(usize, *mut BufferString, *const i8) =
        unsafe { memory::as_fn(precache) };
    let path_c = match std::ffi::CString::new(path) {
        Ok(value) => value,
        Err(_) => return 0,
    };
    let empty = b"\0";
    let mut buffer = BufferString::zeroed();
    unsafe {
        init_fn(&mut buffer, path_c.as_ptr());
        buffer.unknown4 = u32::from_be_bytes(*b"xetv") as usize;
        precache_fn(globals.resource_system, &mut buffer, empty.as_ptr() as *const i8);
        init_fn(&mut buffer, path_c.as_ptr());
        buffer.unknown4 = u32::from_be_bytes(*b"xetv") as usize;
    }
    let vfunc = memory::get_vfunc(globals.resource_system, 79);
    if vfunc == 0 {
        return 0;
    }
    let find_fn: unsafe extern "system" fn(usize, *mut BufferString, i64) -> usize =
        unsafe { memory::as_fn(vfunc) };
    let binding = unsafe { find_fn(globals.resource_system, &mut buffer, 0) };
    let texture = if binding != 0 {
        memory::safe_read::<usize>(binding).unwrap_or(0)
    } else {
        0
    };
    if texture == 0 {
        return 0;
    }
    let source = format!(
        "<!-- kv3 encoding:text:version{{e21c7f3c-8a33-41c5-9977-a76d3a32aa0d}} format:generic:version{{7412167c-06e9-4698-aff2-e63eb59037e7}} -->\n{{\n\tShader = \"sky.vfx\"\n\tg_flBrightnessExposureBias = 0.0\n\tg_flRenderOnlyExposureBias = 0.0\n\tSkyTexture = resource:\"{path}\"\n\tg_tSkyTexture = resource:\"{path}\"\n}}\n"
    );
    let name = format!("velocity_skybox_{:08x}", fnv1a_hash(path));
    let material = crate::systems::materials::load(&source, &name);
    if material != 0 {
        cache.insert(fnv1a_hash(path) as usize, material);
    }
    material
}

/// Applies the scene/removal cvars once per level.
pub fn on_level_init() {
    let scene = &settings::WORLD.scene;
    if scene.bloom.get() {
        systems::cvar_set_f32("mat_autoexposure_min", scene.bloom_value.get());
    }
    if scene.gamma.get() {
        systems::cvar_set_f32("mat_monitorgamma", scene.gamma_value.get());
    }
    if scene.skybox.get() {
        systems::cvar_set_i32("r_skybox_override", scene.selected_skybox.get());
    }
    weather::release();
    reset_skybox_state();
}

fn apply_skybox_3d() {
    static LAST: AtomicUsize = AtomicUsize::new(usize::MAX);
    let wanted = !settings::MISC.removals.skybox_3d.get();
    let encoded = wanted as usize;
    if LAST.load(Ordering::Relaxed) != encoded && systems::cvar_set_bool("r_draw3dskybox", wanted) {
        LAST.store(encoded, Ordering::Relaxed);
    }
}

pub fn reset_skybox_state() {
    custom_sky_material().store(0, Ordering::Release);
    if let Ok(mut index) = loaded_skybox_index().lock() {
        *index = -1;
    }
}

/// Frame-stage work: skybox material loading and weather particle updates.
pub fn on_frame_stage() {
    apply_skybox_3d();
    let local = crate::systems::local::get();
    if local.pawn == 0 || !local.is_alive {
        reset_skybox_state();
    } else {
        let scene = &settings::WORLD.scene;
        if scene.skybox.get() {
            let count = SKYBOX_PATHS.len() as i32;
            let index = scene.selected_skybox.get().clamp(0, count - 1);
            if index != 0 {
                let mut loaded = loaded_skybox_index().lock().unwrap_or_else(|e| e.into_inner());
                if *loaded != index {
                    let material = load_skybox_material(SKYBOX_PATHS[index as usize]);
                    custom_sky_material().store(material, Ordering::Release);
                    *loaded = index;
                }
            } else {
                custom_sky_material().store(0, Ordering::Release);
                *loaded_skybox_index().lock().unwrap_or_else(|e| e.into_inner()) = 0;
            }
        } else {
            custom_sky_material().store(0, Ordering::Release);
        }
    }
    weather::on_frame_stage();
    crate::features::misc::on_frame_stage();
}

pub fn on_draw_skybox_array_pre(mesh_array: usize, mesh_count: i32) {
    let mut state = skybox_state().lock().unwrap_or_else(|e| e.into_inner());
    *state = SkyboxState::default();
    if mesh_array == 0 || mesh_count <= 0 || crate::systems::local::get().pawn == 0 {
        return;
    }
    let scene = &settings::WORLD.scene;
    let custom_material = custom_sky_material().load(Ordering::Acquire);
    let replace_material = scene.skybox.get() && custom_material != 0;
    if !replace_material && !scene.custom_color.get() {
        return;
    }
    let record = mesh_array + (mesh_count as usize * 0x70) - 0x58;
    let descriptor = memory::safe_read::<usize>(record).unwrap_or(0);
    if descriptor == 0 {
        return;
    }
    state.descriptor = descriptor;
    if replace_material {
        let binding = memory::safe_read::<usize>(descriptor + 0xD0).unwrap_or(0);
        if binding != 0 {
            if let Some(original) = memory::safe_read::<usize>(binding) {
                if original != 0
                    && memory::safe_write::<usize>(binding, &custom_material)
                {
                    state.material_binding = binding;
                    state.original_material = original;
                }
            }
        }
    }
    if scene.custom_color.get() {
        if let Some(original) = memory::safe_read::<[f32; 3]>(descriptor + 0xE8) {
            let c = scene.skybox_color.get();
            let replacement = [
                c[0] as f32 / 255.0,
                c[1] as f32 / 255.0,
                c[2] as f32 / 255.0,
            ];
            if memory::safe_write::<[f32; 3]>(descriptor + 0xE8, &replacement) {
                state.original_color = original;
                state.tinted = true;
            }
        }
    }
}

pub fn on_draw_skybox_array_post() {
    let mut state = skybox_state().lock().unwrap_or_else(|e| e.into_inner());
    if state.material_binding != 0 && state.original_material != 0 {
        let _ = memory::safe_write::<usize>(state.material_binding, &state.original_material);
    }
    if state.tinted && state.descriptor != 0 {
        let _ = memory::safe_write::<[f32; 3]>(state.descriptor + 0xE8, &state.original_color);
    }
    *state = SkyboxState::default();
}

pub fn on_light_scene_object_pre(object: usize) {
    if object == 0 || !settings::WORLD.scene.lighting.get() {
        return;
    }
    dlight::apply_scene_color(object);
    let scene = &settings::WORLD.scene;
    let c = scene.lighting_color.get();
    let intensity = scene.lighting_intensity.get();
    let color = [
        c[0] as f32 / 255.0 * intensity,
        c[1] as f32 / 255.0 * intensity,
        c[2] as f32 / 255.0 * intensity,
    ];
    let _ = memory::safe_write::<[f32; 3]>(object + 0xE4, &color);
}

pub fn on_draw_scene_object_array(object_array: usize) {
    let scene = &settings::WORLD.scene;
    if object_array == 0 || !scene.world_setting.get() {
        return;
    }
    let object_data = memory::safe_read::<usize>(object_array + 0x8).unwrap_or(0);
    if object_data == 0 {
        return;
    }
    let queue = memory::safe_read::<usize>(addresses::globals::get().light_data_queue).unwrap_or(0);
    if queue == 0 {
        return;
    }
    let base = memory::safe_read::<usize>(queue + 0x18).unwrap_or(0);
    if base == 0 {
        return;
    }
    let count = memory::safe_read::<i32>(object_data + 0x4).unwrap_or(0);
    let index = memory::safe_read::<i32>(object_data + 0x30).unwrap_or(0);
    if count <= 0 || count > (1 << 20) || index < 0 || index > (1 << 22) {
        return;
    }
    let c = scene.world_color.get();
    let rgb = (c[0] as u32) | ((c[1] as u32) << 8) | ((c[2] as u32) << 16);
    for i in 0..count {
        let address = base + ((index as usize + i as usize) << 5);
        let Some(current) = memory::safe_read::<u32>(address) else {
            continue;
        };
        let packed = rgb | (current & 0xFF00_0000);
        let _ = memory::safe_write::<u32>(address, &packed);
    }
}

pub fn on_draw_scene_object(batch: usize, batch_count: i32) {
    if batch == 0 || batch_count <= 0 || batch_count > (1 << 20) {
        return;
    }
    let scene = &settings::WORLD.scene;
    if !scene.custom_color.get() && !scene.world_setting.get() {
        return;
    }
    let cloud_materials = [
        "materials/effects/clouds_001.vmat",
        "materials/de_vertigo/vertigo_clouds_001.vmat",
        "materials/models/props/de_nuke/hr_nuke/nuke_skydome_001/nuke_clouds_003.vmat",
        "materials/models/props/de_nuke/hr_nuke/nuke_skydome_001/nuke_clouds_002.vmat",
        "materials/models/props/de_nuke/hr_nuke/nuke_skydome_001/nuke_clouds_001.vmat",
    ]
    .map(fnv1a_hash);
    let sun_materials = [
        "materials/sun/overlay.vmat",
        "materials/effects/glows/sun_glow_001.vmat",
        "materials/effects/glows/sun_disc_glow_001.vmat",
        "materials/effects/glows/sun_disc_glow_003.vmat",
        "materials/effects/glows/sun_disc_glow_004.vmat",
        "materials/de_train/hr_train_s2/effects/sun_disc_glow_01_clouded.vmat",
    ]
    .map(fnv1a_hash);
    let pack = |c: &settings::Color| -> u32 {
        let v = c.get();
        (v[0] as u32) | ((v[1] as u32) << 8) | ((v[2] as u32) << 16) | ((v[3] as u32) << 24)
    };
    for i in 0..batch_count as usize {
        let mesh = batch + i * 0x70;
        let material = memory::safe_read::<usize>(mesh + 0x20).unwrap_or(0);
        if material == 0 {
            continue;
        }
        let hash = material_name_hash(material);
        if hash == 0 {
            continue;
        }
        let is_cloud = cloud_materials.contains(&hash);
        let is_sun = sun_materials.contains(&hash);
        if (is_cloud || is_sun) && scene.custom_color.get() {
            let color = if is_cloud { &scene.cloud_color } else { &scene.sun_color };
            let _ = memory::safe_write::<u32>(mesh + 0x50, &pack(color));
        } else if !is_cloud && !is_sun && scene.world_setting.get() {
            let _ = memory::safe_write::<u32>(mesh + 0x50, &pack(&scene.world_color));
        }
    }
}

pub fn on_setup_fog(output: usize, mode: *mut i32) -> bool {
    let fog = &settings::WORLD.weather;
    if !fog.fog_enabled.get() || output == 0 || mode.is_null() {
        return false;
    }
    let set_f = systems::function("set_shader_param");
    let set_i = systems::function("set_shader_param_i");
    if set_f == 0 || set_i == 0 {
        return false;
    }
    let set_f: unsafe extern "system" fn(usize, u32, *const [f32; 4]) -> usize =
        unsafe { memory::as_fn(set_f) };
    let set_i: unsafe extern "system" fn(usize, u32, i32) -> usize =
        unsafe { memory::as_fn(set_i) };
    let falloff = 0.5 + fog.fog_anisotropy.get() * 8.0;
    let color = fog.fog_color.get();
    let params = [0.0, 0.0, fog.fog_draw_distance.get(), 0.0];
    let params_2 = [fog.fog_density.get(), falloff, 0.0, 0.0];
    let params_3 = [
        color[0] as f32 / 255.0,
        color[1] as f32 / 255.0,
        color[2] as f32 / 255.0,
        0.0,
    ];
    unsafe {
        set_f(output, HASH_GRADIENT_FOG, &params);
        set_f(output, HASH_GRADIENT_FOG_2, &params_2);
        set_f(output, HASH_GRADIENT_FOG_3, &params_3);
        set_i(output + 17 * 16, HASH_ENABLE_GRADIENT_FOG, 1);
        *mode = 0;
    }
    true
}

pub fn on_set_shader_param(value: *mut *const f32, hash: u32) {
    if value.is_null() {
        return;
    }
    let scene = &settings::WORLD.scene;
    let weather = &settings::WORLD.weather;
    let replacement = if scene.dof.get() && hash == HASH_DOF {
        Some([
            scene.dof_near_blurry.get(),
            scene.dof_near_crisp.get(),
            scene.dof_far_crisp.get(),
            scene.dof_far_blurry.get(),
        ])
    } else if weather.wind.get() && hash == HASH_WIND_DIRECTION {
        let direction = weather.wind_direction.get() * (std::f32::consts::PI / 180.0);
        Some([direction.cos(), direction.sin(), 0.0, 0.0])
    } else if weather.wind.get() && hash == HASH_WIND_STRENGTH_FREQ {
        Some([
            weather.wind_strength.get(),
            weather.wind_turbulence.get(),
            weather.wind_strength.get(),
            weather.wind_turbulence.get(),
        ])
    } else if scene.bloom.get() && HASH_BLOOM.contains(&hash) {
        let t = scene.bloom_value.get();
        let v = match hash {
            x if x == HASH_BLOOM[0] => 0.3 + t * 1.2,
            x if x == HASH_BLOOM[1] => 1.5 - t * 1.2,
            x if x == HASH_BLOOM[2] => 0.5 + t * 1.5,
            x if x == HASH_BLOOM[3] => 0.2 + t * 0.6,
            _ => 0.1 + t * 0.4,
        };
        Some([v; 4])
    } else if scene.gamma.get() && hash == HASH_GAMMA {
        Some([scene.gamma_value.get(); 4])
    } else if weather.wetness.get() && hash == HASH_RAIN_EXPOSURE {
        Some([1.0; 4])
    } else if weather.wetness.get() && hash == HASH_RAIN_WETNESS {
        Some([weather.wetness_density.get(); 4])
    } else if weather.wetness.get() && hash == HASH_RAIN_TIMER {
        let seconds = crate::hooks::ticks() as f32 * 0.001;
        Some([seconds * weather.wetness_speed.get(); 4])
    } else {
        None
    };
    if let Some(values) = replacement {
        let ptr = store_param(hash, values);
        unsafe {
            *value = ptr;
        }
    }
}

pub fn on_prepare_scene_material(material: usize) {
    if !settings::MISC.removals.skybox_fog.get() || material == 0 {
        return;
    }
    let count = memory::safe_read::<i32>(material + 0x18).unwrap_or(0);
    let array = memory::safe_read::<usize>(material + 0x20).unwrap_or(0);
    if count <= 0 || count > 1024 || array == 0 {
        return;
    }
    for i in 0..count as usize {
        let parameter = array + i * 0x40;
        let Some(name_ptr) = memory::safe_read::<usize>(parameter + 0x28) else {
            continue;
        };
        if name_ptr == 0 {
            continue;
        }
        let Some(name) = memory::try_read_string(name_ptr, 128) else {
            continue;
        };
        if name == "g_flBrightnessExposureBias" || name == "g_flRenderOnlyExposureBias" {
            let _ = memory::safe_write::<f32>(parameter, &-6.0);
        }
    }
}

pub mod smoke {
    use super::*;

    static TOKEN: AtomicUsize = AtomicUsize::new(0);
    static BUF: AtomicUsize = AtomicUsize::new(0);
    static MAP_HOOK: OnceLock<Mutex<Jmp>> = OnceLock::new();
    static UNMAP_HOOK: OnceLock<Mutex<Jmp>> = OnceLock::new();
    static MAP_TRAMP: AtomicUsize = AtomicUsize::new(0);
    static UNMAP_TRAMP: AtomicUsize = AtomicUsize::new(0);

    type MapFn = unsafe extern "system" fn(usize, usize, *mut usize) -> usize;
    type UnmapFn = unsafe extern "system" fn(usize, usize, usize);

    unsafe extern "system" fn map_detour(thisptr: usize, size: usize, out: *mut usize) -> usize {
        let tramp = MAP_TRAMP.load(Ordering::Acquire);
        if tramp == 0 {
            return 0;
        }
        let original: MapFn = unsafe { memory::as_fn(tramp) };
        let result = unsafe { original(thisptr, size, out) };
        let buffer = if !out.is_null() {
            unsafe { *out }
        } else {
            0
        };
        on_map(result, size, buffer);
        result
    }

    unsafe extern "system" fn unmap_detour(thisptr: usize, ctx: usize, size: usize) {
        on_unmap(ctx);
        let tramp = UNMAP_TRAMP.load(Ordering::Acquire);
        if tramp != 0 {
            let original: UnmapFn = unsafe { memory::as_fn(tramp) };
            unsafe { original(thisptr, ctx, size) };
        }
    }

    pub fn on_map(token: usize, size: usize, buffer: usize) {
        if size != 2480 || token == 0 || buffer == 0 {
            return;
        }
        TOKEN.store(token, Ordering::Release);
        BUF.store(buffer, Ordering::Release);
    }

    pub fn on_unmap(token: usize) {
        let buffer = BUF.load(Ordering::Acquire);
        if buffer == 0 || token != TOKEN.load(Ordering::Acquire) {
            return;
        }
        if settings::MISC.removals.smoke.get() {
            let count = memory::safe_read::<u32>(buffer + 2464).unwrap_or(0);
            if count > 0 && count <= 16 {
                for i in 0..count as usize {
                    let opacity = buffer + 1280 + 16 * i;
                    let _ = memory::safe_write::<f32>(opacity, &0.0);
                }
            }
        }
        BUF.store(0, Ordering::Release);
        TOKEN.store(0, Ordering::Release);
    }

    fn install_dynamic_hooks(a2: usize) {
        if MAP_HOOK.get().is_some() || a2 == 0 {
            return;
        }
        let map_target = memory::get_vfunc(a2, 32);
        let unmap_target = memory::get_vfunc(a2, 33);
        if map_target == 0 || unmap_target == 0 {
            return;
        }
        let map_slot = MAP_HOOK.get_or_init(|| Mutex::new(Jmp::new()));
        let mut map = map_slot.lock().unwrap_or_else(|e| e.into_inner());
        if map.create(map_target, map_detour as *const () as usize) && map.enable() {
            MAP_TRAMP.store(map.trampoline(), Ordering::Release);
        }
        drop(map);
        let unmap_slot = UNMAP_HOOK.get_or_init(|| Mutex::new(Jmp::new()));
        let mut unmap = unmap_slot.lock().unwrap_or_else(|e| e.into_inner());
        if unmap.create(unmap_target, unmap_detour as *const () as usize) && unmap.enable() {
            UNMAP_TRAMP.store(unmap.trampoline(), Ordering::Release);
        }
    }

    pub fn on_render_smoke(a2: usize) -> bool {
        install_dynamic_hooks(a2);
        settings::MISC.removals.smoke.get()
    }
}

pub mod dlight {
    use super::*;

    const LIGHT_KEY: u32 = 0x564C_4954;
    const COLOR_EXPONENT: u32 = 5;
    const LIFETIME: f32 = 5.0;

    #[derive(Default)]
    struct State {
        manager: usize,
        entry: usize,
        scene_object: usize,
        packed_color: u32,
        scene_scale: f32,
    }

    fn state() -> &'static Mutex<State> {
        static STATE: OnceLock<Mutex<State>> = OnceLock::new();
        STATE.get_or_init(|| Mutex::new(State::default()))
    }

    fn valid_ptr(p: usize) -> bool {
        (0x1000_0000..=0x7FFF_FFFF_FFFF).contains(&p)
    }

    fn clear(state: &mut State) {
        state.manager = 0;
        state.entry = 0;
        state.scene_object = 0;
        state.packed_color = 0;
        state.scene_scale = 0.0;
    }

    pub fn on_level_shutdown() {
        let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
        retire(&mut state);
    }

    fn retire(state: &mut State) {
        if valid_ptr(state.manager) && valid_ptr(state.entry) {
            let key = memory::safe_read::<u32>(state.entry + 0x24).unwrap_or(0);
            if key == LIGHT_KEY {
                let alloc = systems::function("dynamic_light_alloc");
                if alloc != 0 {
                    let f: unsafe extern "system" fn(usize, u32, usize) -> usize =
                        unsafe { memory::as_fn(alloc) };
                    unsafe { f(state.manager, LIGHT_KEY, 0) };
                }
            }
        }
        clear(state);
    }

    pub fn on_frame_stage() {
        let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
        let cfg = &settings::MISC.dlight;
        let manager_slot = systems::function("dynamic_light_manager");
        let manager = if manager_slot != 0 {
            memory::safe_read::<usize>(manager_slot).unwrap_or(0)
        } else {
            0
        };
        let alloc = systems::function("dynamic_light_alloc");
        let time = systems::function("dynamic_light_time");
        if !cfg.enabled.get() || !valid_ptr(manager) || alloc == 0 || time == 0 {
            if manager == state.manager {
                retire(&mut state);
            } else {
                clear(&mut state);
            }
            return;
        }
        let local = crate::systems::local::get();
        if local.controller == 0 || local.pawn == 0 || !local.is_alive {
            if manager == state.manager {
                retire(&mut state);
            } else {
                clear(&mut state);
            }
            return;
        }
        let entry_key = if valid_ptr(state.entry) {
            memory::safe_read::<u32>(state.entry + 0x24).unwrap_or(0)
        } else {
            0
        };
        if manager != state.manager || entry_key != LIGHT_KEY {
            state.scene_object = 0;
            state.packed_color = 0;
            state.scene_scale = 0.0;
            let f: unsafe extern "system" fn(usize, u32, usize) -> usize =
                unsafe { memory::as_fn(alloc) };
            state.entry = unsafe { f(manager, LIGHT_KEY, 0) };
            state.manager = manager;
        }
        if !valid_ptr(state.entry) {
            return;
        }
        let node = memory::safe_read::<usize>(
            local.pawn + schema!("C_BaseEntity", "m_pGameSceneNode"),
        )
        .unwrap_or(0);
        let feet = if valid_ptr(node) {
            memory::safe_read::<Vector3>(node + schema!("CGameSceneNode", "m_vecAbsOrigin"))
        } else {
            None
        };
        let Some(feet) = feet else {
            return;
        };
        if !feet.x.is_finite() || !feet.y.is_finite() || !feet.z.is_finite() {
            return;
        }
        let time_fn: unsafe extern "system" fn(*mut f32, usize) -> *mut f32 =
            unsafe { memory::as_fn(time) };
        let mut curtime = 0.0f32;
        unsafe { time_fn(&mut curtime, 0) };
        let color = cfg.color.get();
        let packed = (color[0] as u32)
            | ((color[1] as u32) << 8)
            | ((color[2] as u32) << 16)
            | (COLOR_EXPONENT << 24);
        let radius = cfg.radius.get().max(1.0);
        let origin = Vector3::new(feet.x, feet.y, feet.z + cfg.z_offset.get());
        let ok = memory::safe_write::<Vector3>(state.entry + 0x04, &origin)
            && memory::safe_write::<f32>(state.entry + 0x10, &radius)
            && memory::safe_write::<u32>(state.entry + 0x14, &packed)
            && memory::safe_write::<f32>(state.entry + 0x18, &(curtime + LIFETIME))
            && memory::safe_write::<f32>(state.entry + 0x1C, &0.0);
        if !ok {
            clear(&mut state);
            return;
        }
        state.packed_color = packed;
        state.scene_scale = radius;
        state.scene_object = memory::safe_read::<usize>(state.entry + 0x48).unwrap_or(0);
    }

    pub fn apply_scene_color(object: usize) {
        let state = state().lock().unwrap_or_else(|e| e.into_inner());
        if object == 0 || state.scene_object != object {
            return;
        }
        let packed = state.packed_color;
        let exponent = (packed >> 24) as i8;
        let scale = (2.0f32).powi(exponent as i32) * state.scene_scale * (1.0 / 255.0);
        let color = Vector3::new(
            (packed & 0xFF) as f32 * scale,
            ((packed >> 8) & 0xFF) as f32 * scale,
            ((packed >> 16) & 0xFF) as f32 * scale,
        );
        let _ = memory::safe_write::<Vector3>(object + 0xE4, &color);
    }
}

pub mod weather {
    use super::*;

    const INVALID_EFFECT: i32 = -1;

    #[repr(C)]
    struct ParticleTransform {
        px: f32,
        py: f32,
        pz: f32,
        pw: f32,
        qx: f32,
        qy: f32,
        qz: f32,
        qw: f32,
    }

    struct WeatherState {
        effect_index: i32,
        last_type: i32,
        last_round_start: f32,
    }

    fn state() -> &'static Mutex<WeatherState> {
        static STATE: OnceLock<Mutex<WeatherState>> = OnceLock::new();
        STATE.get_or_init(|| {
            Mutex::new(WeatherState {
                effect_index: INVALID_EFFECT,
                last_type: -1,
                last_round_start: 0.0,
            })
        })
    }

    fn release_particles(state: &mut WeatherState) {
        if state.effect_index == INVALID_EFFECT {
            return;
        }
        let manager = memory::safe_read::<usize>(addresses::globals::get().particle_manager)
            .unwrap_or(0);
        let destroy = systems::function("particle_destroy_effect");
        if manager != 0 && destroy != 0 {
            let f: unsafe extern "system" fn(usize, i32, bool, bool) =
                unsafe { memory::as_fn(destroy) };
            unsafe { f(manager, state.effect_index, true, true) };
        }
        state.effect_index = INVALID_EFFECT;
        state.last_type = -1;
    }

    fn create_particle(state: &mut WeatherState) {
        let manager = memory::safe_read::<usize>(addresses::globals::get().particle_manager)
            .unwrap_or(0);
        if manager == 0 {
            return;
        }
        let kind = settings::WORLD.weather.kind.get();
        let path = match kind {
            settings::WEATHER_SNOW => "particles/embedded/snow.vpcf",
            settings::WEATHER_RAIN => "particles/embedded/rain.vpcf",
            settings::WEATHER_STARS => "particles/embedded/stars.vpcf",
            _ => return,
        };
        let init = systems::function("init_particle_path_buffer_alt");
        let load = systems::function("resource_system_load");
        let create = systems::function("particle_create_effect");
        let resource = addresses::globals::get().resource_system;
        if init == 0 || load == 0 || create == 0 || resource == 0 {
            return;
        }
        let Ok(path_c) = std::ffi::CString::new(path) else {
            return;
        };
        let init_fn: unsafe extern "system" fn(*mut BufferString, *const i8) =
            unsafe { memory::as_fn(init) };
        let load_fn: unsafe extern "system" fn(usize, *mut BufferString, *const i8) =
            unsafe { memory::as_fn(load) };
        let create_fn: unsafe extern "system" fn(
            usize,
            *mut i32,
            *const i8,
            i32,
            usize,
            usize,
            usize,
            i32,
        ) -> *mut i32 = unsafe { memory::as_fn(create) };
        let mut buffer = BufferString::zeroed();
        let empty = b"\0";
        unsafe {
            init_fn(&mut buffer, path_c.as_ptr());
            buffer.unknown4 = u32::from_be_bytes(*b"fcpv") as usize;
            load_fn(resource, &mut buffer, empty.as_ptr() as *const i8);
        }
        let mut effect = INVALID_EFFECT;
        unsafe {
            create_fn(manager, &mut effect, path_c.as_ptr(), 8, 0, 0, 0, 0);
        }
        state.effect_index = effect;
        state.last_type = kind;
    }

    pub fn release() {
        let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
        release_particles(&mut state);
        state.last_round_start = 0.0;
    }

    pub fn on_frame_stage() {
        let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
        if !settings::WORLD.weather.enabled.get() {
            release_particles(&mut state);
            state.last_type = -1;
            return;
        }
        let game_rules = memory::safe_read::<usize>(addresses::globals::get().game_rules)
            .unwrap_or(0);
        if game_rules == 0 {
            release_particles(&mut state);
            return;
        }
        let round_start = memory::safe_read::<f32>(
            game_rules + schema!("C_CSGameRules", "m_fRoundStartTime"),
        )
        .unwrap_or(0.0);
        if round_start != state.last_round_start {
            release_particles(&mut state);
            state.last_round_start = round_start;
        }
        update(&mut state);
    }

    fn update(state: &mut WeatherState) {
        let current_type = settings::WORLD.weather.kind.get();
        if state.effect_index != INVALID_EFFECT && state.last_type != current_type {
            release_particles(state);
        }
        if state.effect_index == INVALID_EFFECT {
            create_particle(state);
            if state.effect_index == INVALID_EFFECT {
                return;
            }
        }
        let manager = memory::safe_read::<usize>(addresses::globals::get().particle_manager)
            .unwrap_or(0);
        let local = crate::systems::local::get();
        let view_pawn = local.view_pawn();
        if view_pawn == 0 || manager == 0 {
            return;
        }
        let node = memory::safe_read::<usize>(
            view_pawn + schema!("C_BaseEntity", "m_pGameSceneNode"),
        )
        .unwrap_or(0);
        if node == 0 {
            return;
        }
        let Some(origin) =
            memory::safe_read::<Vector3>(node + schema!("CGameSceneNode", "m_vecAbsOrigin"))
        else {
            return;
        };
        let weather = &settings::WORLD.weather;
        let set_transform = systems::function("particle_set_transform");
        let set_control = systems::function("particle_set_control_point");
        if weather.kind.get() == settings::WEATHER_RAIN && weather.wind.get() {
            let direction = weather.wind_direction.get() * (std::f32::consts::PI / 180.0);
            let strength = (weather.wind_strength.get() / 5.0).clamp(0.0, 1.0);
            let turbulence = (weather.wind_turbulence.get() / 5.0).clamp(0.0, 1.0);
            let mut vx = strength * direction.cos();
            let mut vy = strength * direction.sin();
            if turbulence > 0.0 {
                let time = crate::hooks::ticks() as f64 * 0.0006;
                let noise_x = (0.60 * (time * 0.90 + 0.3).sin()
                    + 0.30 * (time * 2.30 + 1.7).sin()
                    + 0.15 * (time * 5.10 + 4.2).sin()) as f32;
                let noise_y = (0.60 * (time * 1.10 + 2.0).sin()
                    + 0.30 * (time * 2.70 + 0.5).sin()
                    + 0.15 * (time * 4.60 + 3.1).sin()) as f32;
                vx += turbulence * 0.9 * noise_x;
                vy += turbulence * 0.9 * noise_y;
            }
            let magnitude = (vx * vx + vy * vy).sqrt().min(1.0);
            let tilt = magnitude * 80.0 * (std::f32::consts::PI / 180.0);
            let heading = if vx != 0.0 || vy != 0.0 { vy.atan2(vx) } else { 0.0 };
            let sine = (tilt * 0.5).sin();
            let transform = ParticleTransform {
                px: origin.x,
                py: origin.y,
                pz: origin.z,
                pw: 0.0,
                qx: heading.sin() * sine,
                qy: -heading.cos() * sine,
                qz: 0.0,
                qw: (tilt * 0.5).cos(),
            };
            if set_transform != 0 {
                let f: unsafe extern "system" fn(usize, i32, i32, *const ParticleTransform, i32) -> bool =
                    unsafe { memory::as_fn(set_transform) };
                unsafe { f(manager, state.effect_index, 0, &transform, 0) };
            }
        } else if set_control != 0 {
            let f: unsafe extern "system" fn(usize, i32, i32, *const Vector3, i32) -> bool =
                unsafe { memory::as_fn(set_control) };
            unsafe { f(manager, state.effect_index, 0, &origin, 0) };
        }
        if set_control != 0 {
            let f: unsafe extern "system" fn(usize, i32, i32, *const Vector3, i32) -> bool =
                unsafe { memory::as_fn(set_control) };
            let c = settings::WORLD.weather.color.get();
            let color = Vector3::new(c[0] as f32, c[1] as f32, c[2] as f32);
            unsafe { f(manager, state.effect_index, 1, &color, 0) };
        }
    }
}

/// Draws the active weather effect as a 2D overlay fallback for maps without
/// particle support.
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
    let c = weather.color.get();
    let colour = crate::rendering::xdraw::Color::rgba(c[0], c[1], c[2], c[3]);
    let time = cur_time();
    let kind = weather.kind.get();
    for i in 0..160usize {
        let seed = i as f32 * 12.9898;
        let x = (seed.sin() * 43_758.547).fract().abs() * sw as f32;
        let phase = (seed * 1.618).fract();
        let speed = if kind == 1 { 420.0 } else { 60.0 };
        let y = ((phase * sh as f32) + time * speed) % sh as f32;
        let drift = if kind == 1 { -40.0 } else { (time * 20.0 + seed).sin() * 30.0 };
        let size = if kind == settings::WEATHER_SNOW { 1.5 } else { 1.0 };
        dl.rect_filled(
            x + drift,
            y,
            size,
            size * (if kind == settings::WEATHER_RAIN { 6.0 } else { 1.0 }),
            colour,
        );
    }
}
