pub mod bones;
pub mod bounds;
pub mod entities;
pub mod events;
pub mod frame_data;
pub mod game_path;
pub mod hitboxes;
pub mod icons;
pub mod input;
pub mod legit_input;
pub mod local;
pub mod materials;
pub mod materials_kv;
pub mod prediction;
pub mod schemas;
pub mod tracing;
pub mod view;

use std::sync::{Mutex, OnceLock};

use crate::diag::{self, Level};
use crate::memory;

/// Game functions used every frame. Resolved once so no frame pays for a
/// pattern scan or a signature lookup.
pub struct GameFunctions {
    pub trace_ray: usize,
    pub trace_filter_init: usize,
    pub trace_filter_set_collision: usize,
    pub trace_player_bbox: usize,
    pub trace_bullet_data_init: usize,
}

static FUNCTIONS: OnceLock<GameFunctions> = OnceLock::new();

pub fn functions() -> Option<&'static GameFunctions> {
    FUNCTIONS.get()
}

/// Cached signature resolution. Every hot path goes through here (directly or
/// through a module-level cache) so a pattern is scanned at most once.
pub fn function(name: &str) -> usize {
    crate::signatures::resolve(name)
}

pub fn initialize() -> bool {
    if FUNCTIONS.get().is_some() {
        return true;
    }
    diag::set_phase("systems functions");
    let value = GameFunctions {
        trace_ray: function("trace_ray"),
        trace_filter_init: function("trace_filter_init"),
        trace_filter_set_collision: function("trace_filter_set_collision"),
        trace_player_bbox: function("trace_player_bbox"),
        trace_bullet_data_init: function("trace_bullet_data_init"),
    };
    let ready = value.trace_ray != 0
        && value.trace_filter_init != 0
        && value.trace_filter_set_collision != 0
        && value.trace_player_bbox != 0;
    if !ready {
        diag::write(Level::Error, "systems: trace functions not resolved");
        return false;
    }
    // First schema lookup validates the chain end to end.
    diag::set_phase("systems schema probe");
    let probe = schemas::offset("C_BaseEntity", "m_iHealth");
    if probe == 0 {
        diag::write(Level::Error, "systems: schema lookup failed for C_BaseEntity::m_iHealth");
        return false;
    }
    diag::write(
        Level::Info,
        &format!("systems: trace resolved, C_BaseEntity::m_iHealth at 0x{probe:x}"),
    );
    let _ = FUNCTIONS.set(value);
    true
}

pub fn entity_list() -> usize {
    let base = crate::addresses::globals::get().entity_list;
    if base == 0 {
        return 0;
    }
    memory::safe_read::<usize>(base).unwrap_or(0)
}

pub fn global_vars() -> usize {
    let base = crate::addresses::globals::get().global_vars;
    if base == 0 {
        return 0;
    }
    memory::safe_read::<usize>(base).unwrap_or(0)
}

/// Current server tick from the global variables block (offset 0x44 on the
/// tick counter mirrored from the server).
pub fn tick_count() -> i32 {
    let globals = global_vars();
    if globals == 0 {
        return 0;
    }
    memory::safe_read::<i32>(globals + 0x44).unwrap_or(0)
}

pub fn real_time() -> f32 {
    let globals = global_vars();
    if globals == 0 {
        return 0.0;
    }
    memory::safe_read::<f32>(globals + 0x10).unwrap_or(0.0)
}

pub fn cur_time() -> f32 {
    let globals = global_vars();
    if globals == 0 {
        return 0.0;
    }
    memory::safe_read::<f32>(globals + 0x30).unwrap_or(0.0)
}

pub fn interval_per_tick() -> f32 {
    let globals = global_vars();
    if globals == 0 {
        return crate::cstypes::TICK_INTERVAL;
    }
    memory::safe_read::<f32>(globals + 0x4c)
        .filter(|value| *value > 0.0)
        .unwrap_or(crate::cstypes::TICK_INTERVAL)
}

pub fn max_clients() -> i32 {
    let globals = global_vars();
    if globals == 0 {
        return 64;
    }
    memory::safe_read::<i32>(globals + 0x20).unwrap_or(64)
}

struct CvarEntry {
    name: String,
    address: usize,
    checked: u64,
}

const CVAR_MISS_RETRY_MS: u64 = 10_000;

fn cvar_cache() -> &'static Mutex<Vec<CvarEntry>> {
    static CACHE: OnceLock<Mutex<Vec<CvarEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Vec::with_capacity(64)))
}

/// Resolved cvar object for `name`, cached. A failed lookup is cached too, so
/// the expensive table walk runs at most once per retry interval.
pub fn cvar_address(name: &str) -> Option<usize> {
    let now = crate::hooks::ticks();
    {
        let cache = cvar_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = cache.iter().find(|entry| entry.name == name) {
            if entry.address != 0 {
                return Some(entry.address);
            }
            if now.saturating_sub(entry.checked) < CVAR_MISS_RETRY_MS {
                return None;
            }
        }
    }
    let cvar = crate::addresses::globals::cvar()?;
    let address = cvar.find_by_name(name).unwrap_or(0);
    {
        let mut cache = cvar_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = cache.iter_mut().find(|entry| entry.name == name) {
            entry.address = address;
            entry.checked = now;
        } else {
            cache.push(CvarEntry {
                name: name.to_owned(),
                address,
                checked: now,
            });
        }
    }
    (address != 0).then_some(address)
}

fn cvar_value_offset() -> usize {
    std::mem::offset_of!(crate::interfaces::ConVar, value)
}

/// Reads a cvar through the engine table. `None` when the name is unknown or
/// the value cannot be read.
pub fn cvar_f32(name: &str) -> Option<f32> {
    let address = cvar_address(name)?;
    memory::safe_read::<f32>(address + cvar_value_offset())
}

pub fn cvar_i32(name: &str) -> Option<i32> {
    let address = cvar_address(name)?;
    memory::safe_read::<i32>(address + cvar_value_offset())
}

pub fn cvar_bool(name: &str) -> Option<bool> {
    let address = cvar_address(name)?;
    memory::safe_read::<bool>(address + cvar_value_offset())
}

pub fn cvar_set_f32(name: &str, value: f32) -> bool {
    match cvar_address(name) {
        Some(address) => memory::safe_write(address + cvar_value_offset(), &value),
        None => false,
    }
}

pub fn cvar_set_i32(name: &str, value: i32) -> bool {
    match cvar_address(name) {
        Some(address) => memory::safe_write(address + cvar_value_offset(), &value),
        None => false,
    }
}

pub fn cvar_set_bool(name: &str, value: bool) -> bool {
    match cvar_address(name) {
        Some(address) => {
            let current = memory::safe_read::<u8>(address + cvar_value_offset()).unwrap_or(0);
            let updated = (current & !1) | (value as u8);
            memory::safe_write(address + cvar_value_offset(), &updated)
        }
        None => false,
    }
}

