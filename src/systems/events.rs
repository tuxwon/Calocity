//! Game event listeners through the IGameEventManager2 vtable.
//!
//! Each listener is a `{ vtable, debug_id }` pair the engine holds a pointer
//! to; the vtable carries our `fire_event` and `get_debug_id` callbacks. The
//! listener record lives in a boxed entry so its address is stable for the
//! lifetime of the game session.

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

use crate::addresses;
use crate::memory;

pub type Handler = fn(usize);

#[repr(C)]
struct Listener {
    vtable: *const usize,
    debug_id: i32,
}

#[repr(C)]
struct Entry {
    listener: Listener,
    vtable_data: [usize; 3],
    handler: Option<Handler>,
    name: &'static str,
    registered: bool,
}

unsafe impl Send for Entry {}

fn listeners() -> &'static Mutex<Vec<Box<Entry>>> {
    static LISTENERS: OnceLock<Mutex<Vec<Box<Entry>>>> = OnceLock::new();
    LISTENERS.get_or_init(|| Mutex::new(Vec::new()))
}

type FireFn = unsafe extern "system" fn(*mut c_void, *mut c_void) -> *mut c_void;
type DebugIdFn = unsafe extern "system" fn(*mut c_void) -> i32;

unsafe extern "system" fn fire_event(this: *mut c_void, event: *mut c_void) -> *mut c_void {
    if this.is_null() {
        return std::ptr::null_mut();
    }
    let listener = unsafe { &*(this as *const Listener) };
    let handler = {
        let guard = listeners().lock().unwrap_or_else(|e| e.into_inner());
        guard
            .iter()
            .find(|entry| entry.listener.debug_id == listener.debug_id)
            .and_then(|entry| entry.handler)
    };
    if let Some(handler) = handler {
        handler(event as usize);
    }
    std::ptr::null_mut()
}

unsafe extern "system" fn get_debug_id(this: *mut c_void) -> i32 {
    if this.is_null() {
        return 0;
    }
    unsafe { (*(this as *const Listener)).debug_id }
}

type AddListenerFn = unsafe extern "system" fn(
    usize,
    *mut Listener,
    *const u8,
    bool,
) -> bool;

/// Registers a handler for a named game event. The name must be static.
pub fn register_listener(name: &'static str, handler: Handler) -> bool {
    let manager = addresses::globals::get().game_event_manager;
    if manager == 0 || handler as usize == 0 {
        return false;
    }
    let Some(add_listener) = (unsafe { memory::vfunc::<AddListenerFn>(manager, 3) }) else {
        return false;
    };
    let mut event_name = Vec::with_capacity(name.len() + 1);
    event_name.extend_from_slice(name.as_bytes());
    event_name.push(0);

    let debug_id = {
        let guard = listeners().lock().unwrap_or_else(|e| e.into_inner());
        guard.len() as i32 + 1
    };
    let fire: FireFn = fire_event;
    let debug: DebugIdFn = get_debug_id;
    let mut entry = Box::new(Entry {
        listener: Listener {
            vtable: std::ptr::null(),
            debug_id,
        },
        vtable_data: [
            0,
            fire as *const () as usize,
            debug as *const () as usize,
        ],
        handler: Some(handler),
        name,
        registered: false,
    });
    entry.listener.vtable = entry.vtable_data.as_ptr();
    let success = unsafe {
        add_listener(
            manager,
            &mut entry.listener,
            event_name.as_ptr(),
            false,
        )
    };
    if !success {
        return false;
    }
    entry.registered = true;
    listeners()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(entry);
    true
}

/// Registers every feature event listener. Called once after the feature
/// systems are initialized.
pub fn initialize() -> bool {
    crate::features::register_events()
}

type RemoveListenerFn = unsafe extern "system" fn(usize, *mut Listener);

pub fn shutdown() {
    let manager = addresses::globals::get().game_event_manager;
    let remove = if manager != 0 {
        unsafe { memory::vfunc::<RemoveListenerFn>(manager, 5) }
    } else {
        None
    };
    let mut guard = listeners().lock().unwrap_or_else(|e| e.into_inner());
    for entry in guard.iter_mut() {
        if entry.registered {
            if let Some(remove) = remove {
                unsafe { remove(manager, &mut entry.listener) };
            }
            entry.registered = false;
        }
    }
    guard.clear();
}
