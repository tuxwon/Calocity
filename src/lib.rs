#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]
#![allow(clippy::all)]

use std::ffi::c_void;

pub mod addresses;
pub mod cstypes;
pub mod diag;
pub mod features;
pub mod hooking;
pub mod hooks;
pub mod interfaces;
pub mod logging;
pub mod math;
pub mod memory;
pub mod movement_prediction;
pub mod proto;
pub mod rendering;
pub mod security;
pub mod settings;
pub mod signatures;
pub mod subtick;
pub mod systems;
pub mod threadpool;
pub mod viewport;

use windows_sys::Win32::Foundation::HMODULE;

fn own_module_handle() -> HMODULE {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleExA, GetModuleHandleA};
    const FROM_ADDRESS: u32 = 0x0000_0004;
    const UNCHANGED_REFCOUNT: u32 = 0x0000_0002;
    let mut handle: HMODULE = std::ptr::null_mut();
    let marker = own_module_handle as *const u8;
    let result = unsafe {
        GetModuleHandleExA(
            FROM_ADDRESS | UNCHANGED_REFCOUNT,
            marker,
            &mut handle,
            
        )
    };
    if result == 0 {
        return unsafe { GetModuleHandleA(std::ptr::null()) };
    }
    handle
}

fn initialize() {
    diag::initialize();
    diag::install_crash_handlers();
    let module = own_module_handle() as usize;
    let module_size = memory::get_module_size(module);
    diag::set_module(module, module_size);
    security::regions::add_module(module);

    if !logging::console::initialize() {
        log!(diag::Level::Error, "failed to initialize console logging");
        return;
    }
    diag::set_phase("module addresses");
    if !addresses::modules::initialize() {
        log!(diag::Level::Error, "failed to initialize module addresses");
        return;
    }
    diag::set_phase("global addresses");
    if !addresses::globals::initialize() {
        log!(diag::Level::Error, "failed to initialize global addresses");
        return;
    }
    diag::set_phase("function addresses");
    if !addresses::functions::initialize() {
        log!(diag::Level::Error, "failed to initialize function addresses");
        return;
    }
    diag::set_phase("initialized");
    diag::set_phase("systems");
    if !systems::initialize() {
        log!(diag::Level::Error, "failed to initialize systems");
        return;
    }
    diag::set_phase("events");
    if !features::register_events() {
        log!(diag::Level::Error, "failed to register game event listeners");
    }
    diag::set_phase("present hook");
    if !hooks::initialize() {
        log!(diag::Level::Error, "failed to initialize the Present hook");
        return;
    }
    if !threadpool::initialize() {
        log!(diag::Level::Error, "failed to initialize thread pool");
        return;
    }
    if let Some(cvar) = addresses::globals::cvar() {
        if !cvar.unlock_all() {
            log!(diag::Level::Error, "failed to unlock hidden cvars");
            return;
        }
    }
    log!(diag::Level::Info, "calocity initialized");
}

extern "system" fn init_thread(_parameter: *mut c_void) -> u32 {
    initialize();
    1
}

extern "C" fn on_load() {
    use windows_sys::Win32::System::Threading::CreateThread;
    let thread = unsafe {
        CreateThread(
            std::ptr::null(),
            0,
            Some(init_thread),
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
        )
    };
    if thread.is_null() {
        diag::initialize();
        log!(diag::Level::Error, "failed to create initialization thread");
        return;
    }
    unsafe { windows_sys::Win32::Foundation::CloseHandle(thread) };
}

#[used]
#[link_section = ".CRT$XCU"]
static CALOCITY_INIT: extern "C" fn() = on_load;
