//! Cham materials and runtime clones.
//!
//! Materials are created from embedded KV3 descriptions through the engine's
//! KV3 loader and the materialsystem2 factory, then referenced by the chams
//! hooks. Clones copy a material's key-values and add the translucent or
//! ignore-z flags.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::cstypes::{KeyValues3, Kv3Id, StrongHandle};
use crate::memory;
use crate::signatures;

use super::materials_kv::*;

pub const CHAM_COUNT: usize = 19;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CloneType {
    Translucent,
    Ignorez,
}

static LOADED: [AtomicUsize; CHAM_COUNT] = [const { AtomicUsize::new(0) }; CHAM_COUNT];

fn map() -> &'static Mutex<HashMap<u64, usize>> {
    static MAP: OnceLock<Mutex<HashMap<u64, usize>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn handles() -> &'static Mutex<Vec<StrongHandle>> {
    static HANDLES: OnceLock<Mutex<Vec<StrongHandle>>> = OnceLock::new();
    HANDLES.get_or_init(|| Mutex::new(Vec::new()))
}

/// Loads every cham material once. Slots that already hold a material are
/// kept, so a retry after a partial failure never duplicates StrongHandles.
pub fn initialize() -> bool {
    if LOADED.iter().all(|slot| slot.load(Ordering::Acquire) != 0) {
        return true;
    }
    let liquid = load(LIQUID, "materials/dev/liquid.vmat");
    let metallic = load(METALLIC, "materials/dev/metallic.vmat");
    let matte = load(MATTE, "materials/dev/matte.vmat");
    let flat = load(FLAT, "materials/dev/flat.vmat");
    let bloom = load(BLOOM, "materials/dev/bloom.vmat");
    let outlines = load(OUTLINES, "materials/dev/outlines.vmat");
    let glow = load(GLOW, "materials/dev/glow.vmat");
    let electric = load(ELECTRIC, "materials/dev/electric.vmat");
    let distortion = load(DISTORTION, "materials/dev/distortion.vmat");
    let hologram = load(HOLOGRAM, "materials/dev/hologram.vmat");
    let pearl = load(PEARL, "materials/dev/pearl.vmat");
    let liquid_ignorez = load(LIQUID_IGNOREZ, "materials/dev/liquid_ignorez.vmat");
    let matte_ignorez = load(MATTE_IGNOREZ, "materials/dev/matte_ignorez.vmat");
    let flat_ignorez = load(FLAT_IGNOREZ, "materials/dev/flat_ignorez.vmat");
    let bloom_ignorez = load(BLOOM_IGNOREZ, "materials/dev/bloom_ignorez.vmat");
    let outlines_ignorez = load(OUTLINES_IGNOREZ, "materials/dev/outlines_ignorez.vmat");
    let glow_ignorez = load(GLOW_IGNOREZ, "materials/dev/glow_ignorez.vmat");
    let distortion_ignorez = load(DISTORTION_IGNOREZ, "materials/dev/distortion_ignorez.vmat");
    let hologram_ignorez = load(HOLOGRAM_IGNOREZ, "materials/dev/hologram_ignorez.vmat");

    let fresh = [
        liquid,
        metallic,
        matte,
        flat,
        bloom,
        outlines,
        glow,
        electric,
        distortion,
        hologram,
        pearl,
        liquid_ignorez,
        matte_ignorez,
        flat_ignorez,
        bloom_ignorez,
        outlines_ignorez,
        glow_ignorez,
        distortion_ignorez,
        hologram_ignorez,
    ];
    let mut complete = true;
    for (index, value) in fresh.into_iter().enumerate() {
        if value != 0 {
            LOADED[index].store(value, Ordering::Release);
        } else if LOADED[index].load(Ordering::Acquire) == 0 {
            complete = false;
        }
    }
    // Partial creations stay referenced by `handles` until shutdown so the
    // engine never frees a material still in its registry.
    complete
}

pub fn find(cham_id: i32) -> usize {
    if cham_id < 0 || cham_id as usize >= CHAM_COUNT {
        return 0;
    }
    LOADED[cham_id as usize].load(Ordering::Acquire)
}

fn read_c_string(address: usize, max: usize) -> Option<String> {
    memory::try_read_string(address, max)
}

fn get_texture_path(entry: usize) -> Option<String> {
    let handle = memory::safe_read::<usize>(entry + 0x10)?;
    if handle == 0 {
        return None;
    }
    let resource = memory::safe_read::<usize>(handle + 0x08)?;
    if resource == 0 {
        return None;
    }
    let text_ptr = memory::safe_read::<usize>(resource)?;
    if text_ptr == 0 {
        return None;
    }
    read_c_string(text_ptr, 512)
}

fn should_skip(name: &str) -> bool {
    name == "shader" || name.starts_with("F_")
}

fn emit_kv(src_mat: usize, header_extra: &str) -> String {
    let kv_count = memory::safe_read::<i32>(src_mat + 0x18).unwrap_or(0);
    let kv_array = memory::safe_read::<usize>(src_mat + 0x20).unwrap_or(0);
    let mut kv = String::from(
        "<!-- kv3 encoding:text:version{e21c7f3c-8a33-41c5-9977-a76d3a32aa0d} \
         format:generic:version{7412167c-06e9-4698-aff2-e63eb59037e7} -->\n\
         {\n\
         shader = \"csgo_complex.vfx\"\n\
         F_TRANSLUCENT = 1\n",
    );
    kv.push_str(header_extra);
    kv.push_str(
        "F_ALPHA_TEST = 0\n\
         F_ADDITIVE_BLEND = 0\n",
    );
    if kv_count <= 0 || kv_array == 0 {
        kv.push_str("}\n");
        return kv;
    }
    for i in 0..kv_count {
        let entry = kv_array + i as usize * 0x40;
        let Some(name_ptr) = memory::safe_read::<usize>(entry + 0x28) else {
            continue;
        };
        if name_ptr == 0 {
            continue;
        }
        let Some(name) = read_c_string(name_ptr, 256) else {
            continue;
        };
        if name.is_empty() || should_skip(&name) {
            continue;
        }
        let texture_slot = memory::safe_read::<usize>(entry + 0x10).unwrap_or(0);
        if texture_slot != 0 {
            if let Some(path) = get_texture_path(entry) {
                if !path.is_empty() {
                    kv.push_str(&format!("{name} = resource:\"{path}\"\n"));
                }
            }
            continue;
        }
        if name.starts_with("g_b") || name.starts_with("g_n") {
            let value = memory::safe_read::<f32>(entry).unwrap_or(0.0) as i32;
            if name.starts_with("g_b") {
                kv.push_str(&format!("{name} = {}\n", if value != 0 { 1 } else { 0 }));
            } else {
                kv.push_str(&format!("{name} = {value}\n"));
            }
            continue;
        }
        if name.starts_with("g_fl") || name.starts_with("g_f") {
            let value = memory::safe_read::<f32>(entry).unwrap_or(0.0);
            kv.push_str(&format!("{name} = {value}\n"));
            continue;
        }
        if name.starts_with("g_v") {
            let x = memory::safe_read::<f32>(entry).unwrap_or(0.0);
            let y = memory::safe_read::<f32>(entry + 0x04).unwrap_or(0.0);
            let z = memory::safe_read::<f32>(entry + 0x08).unwrap_or(0.0);
            kv.push_str(&format!("{name} = [{x}, {y}, {z}]\n"));
        }
    }
    kv.push_str("}\n");
    kv
}

pub fn emit_translucent_kv(src_mat: usize) -> String {
    emit_kv(src_mat, "")
}

pub fn emit_ignorez_kv(src_mat: usize) -> String {
    emit_kv(src_mat, "F_DISABLE_Z_BUFFERING = 1\n")
}

type Kv3SetTypeFn = unsafe extern "system" fn(*mut KeyValues3, u32, u32) -> *mut KeyValues3;
type Kv3DestroyFn = unsafe extern "system" fn(*mut KeyValues3, u32);
type Kv3LoadFn = unsafe extern "system" fn(
    *mut KeyValues3,
    *mut c_void,
    *const u8,
    *const Kv3Id,
    *mut c_void,
    u32,
) -> bool;
type MaterialCreateFn = unsafe extern "system" fn(
    *mut c_void,
    *mut StrongHandle,
    *const u8,
    *mut KeyValues3,
    i32,
    bool,
) -> *mut c_void;

fn c_string(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 1);
    out.extend_from_slice(text.as_bytes());
    out.push(0);
    out
}

pub fn load(vmat_data: &str, name: &str) -> usize {
    let kv3_set_type_addr = signatures::resolve("kv3_alloc");
    let kv3_destroy_addr = signatures::resolve("kv3_destroy");
    let kv3_load_addr = memory::get_module_export(
        "tier0.dll:?LoadKV3@@YA_NPEAVKeyValues3@@PEAVCUtlString@@PEBDAEBUKV3ID_t@@2I@Z",
    );
    let material_create_addr = signatures::resolve("material_create");
    if kv3_set_type_addr == 0
        || kv3_destroy_addr == 0
        || kv3_load_addr == 0
        || material_create_addr == 0
    {
        return 0;
    }
    let kv3_set_type: Kv3SetTypeFn = unsafe { memory::as_fn(kv3_set_type_addr) };
    let kv3_destroy: Kv3DestroyFn = unsafe { memory::as_fn(kv3_destroy_addr) };
    let kv3_load: Kv3LoadFn = unsafe { memory::as_fn(kv3_load_addr) };
    let material_create: MaterialCreateFn = unsafe { memory::as_fn(material_create_addr) };

    static FORMAT: &[u8] = b"generic\0";
    let kv3_id = Kv3Id {
        format: FORMAT.as_ptr(),
        guid_low: 0x41B8_1851_8343_427E,
        guid_high: 0xB5F4_47C2_3C0C_DF8C,
    };
    let mut kv3 = KeyValues3::default();
    let set_result = unsafe { kv3_set_type(&mut kv3, 1, 6) };
    if !std::ptr::eq(set_result, &mut kv3) {
        return 0;
    }
    let data = c_string(vmat_data);
    let material_name = c_string(name);
    let mut handle = StrongHandle::default();
    let loaded = unsafe {
        kv3_load(
            &mut kv3,
            std::ptr::null_mut(),
            data.as_ptr(),
            &kv3_id,
            std::ptr::null_mut(),
            0,
        )
    };
    if loaded {
        unsafe {
            material_create(
                std::ptr::null_mut(),
                &mut handle,
                material_name.as_ptr(),
                &mut kv3,
                0,
                true,
            );
        }
    }
    unsafe { kv3_destroy(&mut kv3, 0) };
    if !loaded || handle.binding == 0 {
        return 0;
    }
    let material = memory::safe_read::<usize>(handle.binding).unwrap_or(0);
    if material != 0 {
        handles()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(handle);
    }
    material
}

pub fn get_or_create_clone(src_mat: usize, clone_type: CloneType) -> usize {
    if src_mat == 0 {
        return 0;
    }
    // Address bit 48 is part of canonical user-mode pointers, so the key
    // cannot XOR the clone type into the pointer without collisions.
    let key = (src_mat as u64) << 1 | (clone_type as u64 & 1);
    if let Some(&existing) = map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
    {
        return existing;
    }
    let kv = match clone_type {
        CloneType::Ignorez => emit_ignorez_kv(src_mat),
        CloneType::Translucent => emit_translucent_kv(src_mat),
    };
    let prefix = match clone_type {
        CloneType::Ignorez => "_ignorez",
        CloneType::Translucent => "_clone",
    };
    let name = format!("materials/{prefix}_{src_mat:x}.vmat");
    let material = load(&kv, &name);
    // A failed load is not cached; the next call retries instead of keeping
    // a permanent zero entry for this material.
    if material != 0 {
        map()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, material);
    }
    material
}

pub fn shutdown() {
    map().lock().unwrap_or_else(|e| e.into_inner()).clear();
    handles().lock().unwrap_or_else(|e| e.into_inner()).clear();
}
