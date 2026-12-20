//! Schema field offsets.
//!
//! The schema system returns a type scope per module, then a class info record
//! per class name. Fields live in a flat array: name pointer at +0, offset at
//! +0x10, stride 0x20, count at class_info + 0x24, array at class_info + 0x30.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::interfaces::fnv1a_hash;
use crate::memory;

const TYPE_SCOPE_INDEX: usize = 13;
const FIND_CLASS_INDEX: usize = 2;
const CLASS_FIELD_COUNT: usize = 0x24;
const CLASS_FIELD_ARRAY: usize = 0x30;
const FIELD_STRIDE: usize = 0x20;
const FIELD_OFFSET: usize = 0x10;
const MAX_FIELDS: u16 = 4096;

type GetTypeScopeFn = unsafe extern "system" fn(usize, *const u8, *const u8) -> usize;
type FindClassFn = unsafe extern "system" fn(usize, *mut usize, *const u8);

type Cache = HashMap<(String, String), usize>;

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Untrusted names go over the wire as C strings; a missing terminator would
/// walk off the page, so the read is bounded.
fn c_name(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 1);
    out.extend_from_slice(text.as_bytes());
    out.push(0);
    out
}

fn type_scope() -> usize {
    let schema_system = crate::addresses::globals::get().schema_system;
    if schema_system == 0 {
        return 0;
    }
    let Some(get_type_scope) = (unsafe {
        memory::vfunc::<GetTypeScopeFn>(schema_system, TYPE_SCOPE_INDEX)
    }) else {
        return 0;
    };
    let module = c_name("client.dll");
    unsafe { get_type_scope(schema_system, module.as_ptr(), std::ptr::null()) }
}

fn class_info(scope: usize, class_name: &str) -> usize {
    let Some(find_class) = (unsafe { memory::vfunc::<FindClassFn>(scope, FIND_CLASS_INDEX) }) else {
        return 0;
    };
    let mut info = 0usize;
    let name = c_name(class_name);
    unsafe { find_class(scope, &mut info, name.as_ptr()) };
    info
}

pub fn lookup(class_name: &str, field_hash: u32) -> u32 {
    let scope = type_scope();
    if scope == 0 {
        return 0;
    }
    let info = class_info(scope, class_name);
    if info == 0 {
        return 0;
    }
    let Some(fields) = memory::safe_read::<usize>(info + CLASS_FIELD_ARRAY) else {
        return 0;
    };
    let Some(count) = memory::safe_read::<u16>(info + CLASS_FIELD_COUNT) else {
        return 0;
    };
    if fields == 0 || count == 0 || count > MAX_FIELDS {
        return 0;
    }
    for index in 0..count as usize {
        let field = fields + index * FIELD_STRIDE;
        let Some(name_ptr) = memory::safe_read::<usize>(field) else {
            continue;
        };
        if name_ptr == 0 {
            continue;
        }
        let Some(field_name) = memory::try_read_string(name_ptr, 128) else {
            continue;
        };
        if fnv1a_hash(&field_name) == field_hash {
            return memory::safe_read::<u32>(field + FIELD_OFFSET).unwrap_or(0);
        }
    }
    0
}

/// Cached offset for a class/field pair. Returns 0 when the field is missing.
/// A zero result is never cached, so a lookup made before the schema system is
/// ready is retried on the next call.
pub fn offset(class_name: &str, field_name: &str) -> usize {
    let key = (class_name.to_string(), field_name.to_string());
    if let Some(value) = cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
    {
        return *value;
    }
    let scope = type_scope();
    if scope == 0 {
        return 0;
    }
    let value = lookup_with_scope(scope, class_name, fnv1a_hash(field_name)) as usize;
    if value != 0 {
        cache()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, value);
    }
    value
}

fn lookup_with_scope(scope: usize, class_name: &str, field_hash: u32) -> u32 {
    let info = class_info(scope, class_name);
    if info == 0 {
        return 0;
    }
    let Some(fields) = memory::safe_read::<usize>(info + CLASS_FIELD_ARRAY) else {
        return 0;
    };
    let Some(count) = memory::safe_read::<u16>(info + CLASS_FIELD_COUNT) else {
        return 0;
    };
    if fields == 0 || count == 0 || count > MAX_FIELDS {
        return 0;
    }
    for index in 0..count as usize {
        let field = fields + index * FIELD_STRIDE;
        let Some(name_ptr) = memory::safe_read::<usize>(field) else {
            continue;
        };
        if name_ptr == 0 {
            continue;
        }
        let Some(field_name) = memory::try_read_string(name_ptr, 128) else {
            continue;
        };
        if fnv1a_hash(&field_name) == field_hash {
            return memory::safe_read::<u32>(field + FIELD_OFFSET).unwrap_or(0);
        }
    }
    0
}

/// Per-call-site cache used by [`schema!`]. The first call in the process
/// resolves through the global cache; every later call is one relaxed load.
#[inline]
pub fn cached_offset(slot: &AtomicUsize, class_name: &str, field_name: &str) -> usize {
    let value = slot.load(Ordering::Relaxed);
    if value != 0 {
        return value;
    }
    let resolved = offset(class_name, field_name);
    if resolved != 0 {
        slot.store(resolved, Ordering::Relaxed);
    }
    resolved
}

/// Reads a field through the schema chain. `None` when the offset is unknown.
pub fn read<T: Copy>(entity: usize, class_name: &str, field_name: &str) -> Option<T> {
    let offset = offset(class_name, field_name);
    if entity == 0 || offset == 0 {
        return None;
    }
    memory::safe_read::<T>(entity + offset)
}

#[macro_export]
macro_rules! schema {
    ($class:expr, $field:expr) => {{
        static OFFSET: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        $crate::systems::schemas::cached_offset(&OFFSET, $class, $field)
    }};
}
