//! Scene, glow, chams, world rendering and removal hooks.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::features::esp::{chams, glow};
use crate::features::world;
use crate::hooking::Jmp;
use crate::memory;
use crate::signatures;
use crate::systems::entities;

struct Slot {
    lock: OnceLock<Mutex<Jmp>>,
    trampoline: AtomicUsize,
}

impl Slot {
    const fn new() -> Self {
        Self {
            lock: OnceLock::new(),
            trampoline: AtomicUsize::new(0),
        }
    }
    fn install(&self, name: &str, detour: usize) -> bool {
        let target = signatures::resolve(name);
        if target == 0 {
            return false;
        }
        let slot = self.lock.get_or_init(|| Mutex::new(Jmp::new()));
        let mut hook = slot.lock().unwrap_or_else(|e| e.into_inner());
        if !hook.create(target, detour) {
            return false;
        }
        self.trampoline.store(hook.trampoline(), Ordering::Release);
        if !hook.enable() {
            self.trampoline.store(0, Ordering::Release);
            hook.reset();
            return false;
        }
        true
    }
    fn trampoline(&self) -> usize {
        self.trampoline.load(Ordering::Acquire)
    }
}

static IS_GLOWING: Slot = Slot::new();
static GET_GLOW_COLOR: Slot = Slot::new();
static GENERATE_PRIMITIVES: Slot = Slot::new();
static SORT_PRIMITIVES: Slot = Slot::new();
static DRAW_SKYBOX_ARRAY: Slot = Slot::new();
static LIGHT_SCENE_OBJECT: Slot = Slot::new();
static DRAW_SCENE_OBJECT_ARRAY: Slot = Slot::new();
static DRAW_SCENE_OBJECT: Slot = Slot::new();
static SETUP_FOG: Slot = Slot::new();
static SET_SHADER_PARAM: Slot = Slot::new();
static PREPARE_SCENE_MATERIAL: Slot = Slot::new();
static RENDER_SMOKE: Slot = Slot::new();
static RENDER_DECALS: Slot = Slot::new();
static RENDER_SCOPE: Slot = Slot::new();
static RENDER_CROSSHAIR: Slot = Slot::new();
static DRAW_OVERHEAD: Slot = Slot::new();
static DRAW_LEGS: Slot = Slot::new();
static LEVEL_INITIALIZATION: Slot = Slot::new();
static LEVEL_SHUTDOWN: Slot = Slot::new();

unsafe extern "system" fn is_glowing_detour(glow_property: usize) -> bool {
    if glow_property != 0 {
        let owner_entity = memory::safe_read::<usize>(glow_property + 0x18).unwrap_or(0);
        if owner_entity != 0 {
            if let Some(name) = entities::schema_name(owner_entity) {
                let hash = crate::interfaces::fnv1a_hash(&name);
                if glow::player_is_glowing(owner_entity, hash)
                    || glow::item_is_glowing(owner_entity, hash)
                {
                    return true;
                }
            }
        }
    }
    let trampoline = IS_GLOWING.trampoline();
    if trampoline == 0 {
        return false;
    }
    let original: unsafe extern "system" fn(usize) -> bool = unsafe { memory::as_fn(trampoline) };
    unsafe { original(glow_property) }
}

unsafe extern "system" fn get_glow_color_detour(glow_property: usize, color: *mut f32) {
    if glow_property != 0 {
        let owner_entity = memory::safe_read::<usize>(glow_property + 0x18).unwrap_or(0);
        if owner_entity != 0 {
            if let Some(name) = entities::schema_name(owner_entity) {
                let hash = crate::interfaces::fnv1a_hash(&name);
                if glow::player_glow_color(owner_entity, hash, color)
                    || glow::item_glow_color(owner_entity, hash, color)
                {
                    return;
                }
            }
        }
    }
    let trampoline = GET_GLOW_COLOR.trampoline();
    if trampoline != 0 {
        let original: unsafe extern "system" fn(usize, *mut f32) =
            unsafe { memory::as_fn(trampoline) };
        unsafe { original(glow_property, color) }
    }
}

unsafe extern "system" fn generate_primitives_detour(
    thisptr: usize,
    scene_object: usize,
    scene_view: usize,
    primitive_buffer: usize,
) {
    let trampoline = GENERATE_PRIMITIVES.trampoline();
    if trampoline == 0 {
        return;
    }
    let original: chams::OriginalFn = unsafe { memory::as_fn(trampoline) };
    if scene_object != 0 {
        let owner_handle = memory::safe_read::<u32>(scene_object + 0xc0).unwrap_or(0);
        if owner_handle != 0 {
            let owner_entity = entities::lookup(owner_handle);
            if owner_entity != 0 {
                if let Some(name) = entities::schema_name(owner_entity) {
                    let hash = crate::interfaces::fnv1a_hash(&name);
                    if hash != 0
                        && (chams::on_generate_primitives(
                            owner_entity,
                            hash,
                            scene_object,
                            primitive_buffer,
                            original,
                            thisptr,
                            scene_view,
                        ) || chams::on_item_generate_primitives(
                            owner_entity,
                            hash,
                            scene_object,
                            primitive_buffer,
                            original,
                            thisptr,
                            scene_view,
                        ))
                    {
                        return;
                    }
                }
            }
        }
    }
    unsafe { original(thisptr, scene_object, scene_view, primitive_buffer) };
}

unsafe extern "system" fn sort_primitives_detour(
    thisptr: usize,
    a2: usize,
    entries: usize,
    count: u32,
) {
    let trampoline = SORT_PRIMITIVES.trampoline();
    if trampoline != 0 {
        let original: unsafe extern "system" fn(usize, usize, usize, u32) =
            unsafe { memory::as_fn(trampoline) };
        unsafe { original(thisptr, a2, entries, count) };
    }
    chams::on_sort_primitives(entries, count);
}

unsafe extern "system" fn draw_skybox_array_detour(
    thisptr: usize,
    a2: usize,
    mesh_array: usize,
    mesh_count: i32,
    a5: usize,
    a6: usize,
    a7: usize,
    a8: usize,
) {
    world::on_draw_skybox_array_pre(mesh_array, mesh_count);
    let trampoline = DRAW_SKYBOX_ARRAY.trampoline();
    if trampoline != 0 {
        let original: unsafe extern "system" fn(
            usize,
            usize,
            usize,
            i32,
            usize,
            usize,
            usize,
            usize,
        ) = unsafe { memory::as_fn(trampoline) };
        unsafe { original(thisptr, a2, mesh_array, mesh_count, a5, a6, a7, a8) };
    }
    world::on_draw_skybox_array_post();
}

unsafe extern "system" fn light_scene_object_detour(
    thisptr: usize,
    object: usize,
    a3: usize,
) -> usize {
    world::on_light_scene_object_pre(object);
    let trampoline = LIGHT_SCENE_OBJECT.trampoline();
    if trampoline == 0 {
        return 0;
    }
    let original: unsafe extern "system" fn(usize, usize, usize) -> usize =
        unsafe { memory::as_fn(trampoline) };
    unsafe { original(thisptr, object, a3) }
}

unsafe extern "system" fn draw_scene_object_array_detour(
    thisptr: usize,
    a2: usize,
    object_array: usize,
) {
    let trampoline = DRAW_SCENE_OBJECT_ARRAY.trampoline();
    if trampoline != 0 {
        let original: unsafe extern "system" fn(usize, usize, usize) =
            unsafe { memory::as_fn(trampoline) };
        unsafe { original(thisptr, a2, object_array) };
    }
    world::on_draw_scene_object_array(object_array);
}

unsafe extern "system" fn draw_scene_object_detour(
    a1: usize,
    a2: usize,
    batch: usize,
    batch_count: i32,
    a5: i32,
    a6: usize,
    a7: usize,
    a8: usize,
) -> usize {
    world::on_draw_scene_object(batch, batch_count);
    let trampoline = DRAW_SCENE_OBJECT.trampoline();
    if trampoline == 0 {
        return 0;
    }
    let original: unsafe extern "system" fn(
        usize,
        usize,
        usize,
        i32,
        i32,
        usize,
        usize,
        usize,
    ) -> usize = unsafe { memory::as_fn(trampoline) };
    unsafe { original(a1, a2, batch, batch_count, a5, a6, a7, a8) }
}

unsafe extern "system" fn setup_fog_detour(output: usize, mode: *mut i32) -> usize {
    if world::on_setup_fog(output, mode) {
        return 0;
    }
    let trampoline = SETUP_FOG.trampoline();
    if trampoline == 0 {
        return 0;
    }
    let original: unsafe extern "system" fn(usize, *mut i32) -> usize =
        unsafe { memory::as_fn(trampoline) };
    unsafe { original(output, mode) }
}

unsafe extern "system" fn set_shader_param_detour(
    map: usize,
    hash: u32,
    value: *mut *const f32,
) -> usize {
    world::on_set_shader_param(value, hash);
    let trampoline = SET_SHADER_PARAM.trampoline();
    if trampoline == 0 {
        return 0;
    }
    let original: unsafe extern "system" fn(usize, u32, *mut *const f32) -> usize =
        unsafe { memory::as_fn(trampoline) };
    unsafe { original(map, hash, value) }
}

unsafe extern "system" fn prepare_scene_material_detour(
    material: usize,
    a2: usize,
    a3: f32,
) -> f32 {
    world::on_prepare_scene_material(material);
    let trampoline = PREPARE_SCENE_MATERIAL.trampoline();
    if trampoline == 0 {
        return a3;
    }
    let original: unsafe extern "system" fn(usize, usize, f32) -> f32 =
        unsafe { memory::as_fn(trampoline) };
    unsafe { original(material, a2, a3) }
}

unsafe extern "system" fn render_smoke_detour(
    a1: usize,
    a2: usize,
    a3: i32,
    a4: i32,
    a5: usize,
    a6: usize,
) {
    if world::smoke::on_render_smoke(a2) {
        return;
    }
    let trampoline = RENDER_SMOKE.trampoline();
    if trampoline != 0 {
        let original: unsafe extern "system" fn(usize, usize, i32, i32, usize, usize) =
            unsafe { memory::as_fn(trampoline) };
        unsafe { original(a1, a2, a3, a4, a5, a6) };
    }
}

unsafe extern "system" fn render_decals_detour(
    render_context: usize,
    render_view: usize,
    pass_flag_a: bool,
    pass_flag_b: bool,
) -> usize {
    if settings_removals_decals() {
        return 0;
    }
    let trampoline = RENDER_DECALS.trampoline();
    if trampoline == 0 {
        return 0;
    }
    let original: unsafe extern "system" fn(usize, usize, bool, bool) -> usize =
        unsafe { memory::as_fn(trampoline) };
    unsafe { original(render_context, render_view, pass_flag_a, pass_flag_b) }
}

fn settings_removals_decals() -> bool {
    crate::settings::MISC.removals.decals.get()
}

unsafe extern "system" fn render_scope_detour(a1: usize, a2: usize) {
    let trampoline = RENDER_SCOPE.trampoline();
    if trampoline != 0 {
        let original: unsafe extern "system" fn(usize, usize) =
            unsafe { memory::as_fn(trampoline) };
        unsafe { original(a1, a2) };
    }
    if crate::settings::MISC.removals.scope.get() && a2 != 0 {
        let _ = memory::safe_write::<u8>(a2 + 4, &0);
    }
}

unsafe extern "system" fn render_crosshair_detour(a1: usize) -> bool {
    if crate::settings::MISC.removals.crosshair.get() {
        return false;
    }
    let trampoline = RENDER_CROSSHAIR.trampoline();
    if trampoline == 0 {
        return false;
    }
    let original: unsafe extern "system" fn(usize) -> bool =
        unsafe { memory::as_fn(trampoline) };
    unsafe { original(a1) }
}

unsafe extern "system" fn draw_overhead_detour(pawn: usize, player_slot: u32) -> bool {
    if crate::settings::MISC.removals.overhead.get()
        && pawn == crate::systems::local::get().pawn
    {
        return false;
    }
    let trampoline = DRAW_OVERHEAD.trampoline();
    if trampoline == 0 {
        return false;
    }
    let original: unsafe extern "system" fn(usize, u32) -> bool =
        unsafe { memory::as_fn(trampoline) };
    unsafe { original(pawn, player_slot) }
}

unsafe extern "system" fn draw_legs_detour(
    a1: usize,
    a2: usize,
    a3: usize,
    a4: usize,
    a5: usize,
) -> usize {
    if crate::settings::MISC.removals.legs.get() {
        return 0;
    }
    let trampoline = DRAW_LEGS.trampoline();
    if trampoline == 0 {
        return 0;
    }
    let original: unsafe extern "system" fn(usize, usize, usize, usize, usize) -> usize =
        unsafe { memory::as_fn(trampoline) };
    unsafe { original(a1, a2, a3, a4, a5) }
}

unsafe extern "system" fn level_initialization_detour(a1: usize, new_map: *const i8) -> usize {
    crate::features::combat::extras::on_level_init();
    crate::features::on_level_init();
    world::reset_skybox_state();
    let trampoline = LEVEL_INITIALIZATION.trampoline();
    if trampoline == 0 {
        return 0;
    }
    let original: unsafe extern "system" fn(usize, *const i8) -> usize =
        unsafe { memory::as_fn(trampoline) };
    unsafe { original(a1, new_map) }
}

unsafe extern "system" fn level_shutdown_detour(a1: usize) -> usize {
    crate::features::combat::extras::on_level_init();
    world::dlight::on_level_shutdown();
    world::weather::release();
    let trampoline = LEVEL_SHUTDOWN.trampoline();
    if trampoline == 0 {
        return 0;
    }
    let original: unsafe extern "system" fn(usize) -> usize =
        unsafe { memory::as_fn(trampoline) };
    unsafe { original(a1) }
}

pub fn initialize() {
    IS_GLOWING.install("is_glowing", is_glowing_detour as *const () as usize);
    GET_GLOW_COLOR.install("get_glow_color", get_glow_color_detour as *const () as usize);
    GENERATE_PRIMITIVES.install("generate_primitives", generate_primitives_detour as *const () as usize);
    SORT_PRIMITIVES.install("sort_primitives", sort_primitives_detour as *const () as usize);
    DRAW_SKYBOX_ARRAY.install("draw_skybox_array", draw_skybox_array_detour as *const () as usize);
    LIGHT_SCENE_OBJECT.install("light_scene_object", light_scene_object_detour as *const () as usize);
    DRAW_SCENE_OBJECT_ARRAY.install("draw_scene_object_array", draw_scene_object_array_detour as *const () as usize);
    DRAW_SCENE_OBJECT.install("draw_scene_object", draw_scene_object_detour as *const () as usize);
    SETUP_FOG.install("setup_fog", setup_fog_detour as *const () as usize);
    SET_SHADER_PARAM.install("set_shader_param", set_shader_param_detour as *const () as usize);
    PREPARE_SCENE_MATERIAL.install("prepare_scene_material", prepare_scene_material_detour as *const () as usize);
    RENDER_SMOKE.install("render_smoke", render_smoke_detour as *const () as usize);
    RENDER_DECALS.install("render_decals", render_decals_detour as *const () as usize);
    RENDER_SCOPE.install("render_scope", render_scope_detour as *const () as usize);
    RENDER_CROSSHAIR.install("render_crosshair", render_crosshair_detour as *const () as usize);
    DRAW_OVERHEAD.install("draw_overhead", draw_overhead_detour as *const () as usize);
    DRAW_LEGS.install("draw_legs", draw_legs_detour as *const () as usize);
    LEVEL_INITIALIZATION.install("level_initialization", level_initialization_detour as *const () as usize);
    LEVEL_SHUTDOWN.install("level_shutdown", level_shutdown_detour as *const () as usize);
}

pub fn shutdown() {
    for slot in [
        &IS_GLOWING,
        &GET_GLOW_COLOR,
        &GENERATE_PRIMITIVES,
        &SORT_PRIMITIVES,
        &DRAW_SKYBOX_ARRAY,
        &LIGHT_SCENE_OBJECT,
        &DRAW_SCENE_OBJECT_ARRAY,
        &DRAW_SCENE_OBJECT,
        &SETUP_FOG,
        &SET_SHADER_PARAM,
        &PREPARE_SCENE_MATERIAL,
        &RENDER_SMOKE,
        &RENDER_DECALS,
        &RENDER_SCOPE,
        &RENDER_CROSSHAIR,
        &DRAW_OVERHEAD,
        &DRAW_LEGS,
        &LEVEL_INITIALIZATION,
        &LEVEL_SHUTDOWN,
    ] {
        if let Some(lock) = slot.lock.get() {
            lock.lock().unwrap_or_else(|e| e.into_inner()).reset();
            slot.trampoline.store(0, Ordering::Release);
        }
    }
}
