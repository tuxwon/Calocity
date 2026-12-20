#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]
#![allow(clippy::all)]

use std::ffi::c_void;

pub mod addresses;
pub mod cstypes;
pub mod diag;
pub mod features;
pub mod hooking;
pub mod game_hooks;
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
    diag::set_phase("settings");
    std::sync::LazyLock::force(&settings::COMBAT);
    std::sync::LazyLock::force(&settings::ESP);
    std::sync::LazyLock::force(&settings::CHANGER);
    std::sync::LazyLock::force(&settings::MISC);
    std::sync::LazyLock::force(&settings::MOVEMENT);
    std::sync::LazyLock::force(&settings::WORLD);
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
    hooks::mark_ready();
    log!(diag::Level::Info, "calocity initialized");
}

fn cstr_eq(ptr: *const u8, expected: &[u8]) -> bool {
    if ptr.is_null() {
        return false;
    }
    unsafe {
        for (index, &byte) in expected.iter().enumerate() {
            let actual = *ptr.add(index);
            if actual != byte && !(actual >= b'A' && actual <= b'Z' && actual + 32 == byte) {
                return false;
            }
        }
        *ptr.add(expected.len()) == 0
    }
}

/// The old windows-0.36 import library (pulled in by the DX11 ImGui renderer)
/// binds WaitOnAddress and the wake helpers to vertdll.dll. That DLL's
/// synchronization path faults when its enclave context is not initialized.
/// Point the three IAT slots at the working KernelBase exports instead.
fn patch_sync_imports() {
    use windows_sys::Win32::System::Memory::{VirtualProtect, PAGE_READWRITE};
    let base = own_module_handle() as usize;
    let kernel_base = memory::get_module_base("kernelbase.dll");
    if base == 0 || kernel_base == 0 {
        return;
    }
    unsafe {
        let nt = base + *((base + 0x3c) as *const u32) as usize;
        if *(nt as *const u32) != 0x0000_4550 {
            return;
        }
        let optional = nt + 24;
        if *(optional as *const u16) != 0x20b {
            return;
        }
        let import_rva = *((optional + 0x78) as *const u32) as usize;
        if import_rva == 0 {
            return;
        }
        let mut descriptor = base + import_rva;
        loop {
            let original_first = *(descriptor as *const u32) as usize;
            let name_rva = *((descriptor + 12) as *const u32) as usize;
            let first_thunk = *((descriptor + 16) as *const u32) as usize;
            if original_first == 0 && name_rva == 0 && first_thunk == 0 {
                break;
            }
            if name_rva != 0 && first_thunk != 0 && cstr_eq((base + name_rva) as *const u8, b"vertdll.dll") {
                let names = base + if original_first != 0 { original_first } else { first_thunk };
                let mut thunk = names;
                let mut slot = base + first_thunk;
                while *(thunk as *const u64) != 0 {
                    let entry = *(thunk as *const u64);
                    if entry & (1u64 << 63) == 0 {
                        let name = ((base + entry as usize) as *const u8).add(2);
                        let export = if cstr_eq(name, b"WaitOnAddress") {
                            Some("WaitOnAddress")
                        } else if cstr_eq(name, b"WakeByAddressAll") {
                            Some("WakeByAddressAll")
                        } else if cstr_eq(name, b"WakeByAddressSingle") {
                            Some("WakeByAddressSingle")
                        } else {
                            None
                        };
                        if let Some(export) = export {
                            let target = memory::get_module_export_with_base(kernel_base, export);
                            if target != 0 {
                                let mut old = 0u32;
                                if VirtualProtect(slot as *const c_void, 8, PAGE_READWRITE, &mut old) != 0 {
                                    *(slot as *mut usize) = target;
                                    let mut ignored = 0u32;
                                    VirtualProtect(slot as *const c_void, 8, old, &mut ignored);
                                }
                            }
                        }
                    }
                    thunk += 8;
                    slot += 8;
                }
            }
            descriptor += 20;
        }
    }
}

extern "system" fn init_thread(_parameter: *mut c_void) -> u32 {
    patch_sync_imports();
    initialize();
    1
}

extern "C" fn on_load() {
    patch_sync_imports();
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
