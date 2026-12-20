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

extern "C" {
    static __ImageBase: u8;
}

/// The linker fills `__ImageBase` with this image's load address. The address
/// has a base relocation entry, so it is correct with LoadLibrary and with a
/// manual mapper that applies relocations. Never fall back to the main
/// executable handle: that is CS2, not this DLL.
fn own_module_handle() -> HMODULE {
    std::ptr::addr_of!(__ImageBase) as HMODULE
}

fn initialize() {
    diag::initialize();
    diag::install_crash_handlers();
    let module = own_module_handle() as usize;
    let module_size = memory::get_module_size(module);
    log!(
        diag::Level::Info,
        "manual map TLS status {}, own base 0x{module:X}",
        TLS_STATUS.load(std::sync::atomic::Ordering::Relaxed)
    );
    diag::set_module(module, module_size);
    security::regions::add_module(module);
    log!(
        diag::Level::Info,
        "module base 0x{module:X}, size 0x{module_size:X}, sync imports patched {}",
        PATCHED_SYNC.load(std::sync::atomic::Ordering::Relaxed)
    );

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
    diag::set_phase("thread pool");
    log!(diag::Level::Info, "thread pool: starting");
    if !threadpool::initialize() {
        log!(diag::Level::Error, "failed to initialize thread pool");
        return;
    }
    log!(diag::Level::Info, "thread pool: ready");
    diag::set_phase("cvar unlock");
    log!(diag::Level::Info, "cvar unlock: starting");
    if let Some(cvar) = addresses::globals::cvar() {
        if !cvar.unlock_all() {
            log!(diag::Level::Error, "failed to unlock hidden cvars");
            return;
        }
    }
    hooks::mark_ready();
    log!(diag::Level::Info, "calocity initialized");
}

static PATCHED_SYNC: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static TLS_STATUS: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

#[repr(C, align(16))]
struct FakeLoaderEntry([u8; 0x200]);

fn loader_owns_module(base: usize) -> bool {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleExA;
    const FROM_ADDRESS: u32 = 0x0000_0004;
    const UNCHANGED_REFCOUNT: u32 = 0x0000_0002;
    let mut handle: HMODULE = std::ptr::null_mut();
    let found = unsafe {
        GetModuleHandleExA(
            FROM_ADDRESS | UNCHANGED_REFCOUNT,
            base as *const u8,
            &mut handle,
        )
    };
    found != 0 && !handle.is_null()
}

fn tls_directory(base: usize) -> Option<usize> {
    unsafe {
        if *(base as *const u16) != 0x5A4D {
            return None;
        }
        let nt = base + *(base.wrapping_add(0x3C) as *const i32) as usize;
        if *(nt as *const u32) != 0x0000_4550 {
            return None;
        }
        let optional = nt + 24;
        if *(optional as *const u16) != 0x20b {
            return None;
        }
        let rva = *((optional + 0x70 + 9 * 8) as *const u32) as usize;
        if rva == 0 {
            return None;
        }
        let directory = base + rva;
        let index_slot = *((directory + 16) as *const usize);
        if index_slot == 0 {
            return None;
        }
        Some(directory)
    }
}

/// Finds ntdll!LdrpHandleTlsData, which is not exported. The signature is the
/// one used by current manual mappers for Windows 10 and 11 x64.
fn find_ldrp_handle_tls_data() -> usize {
    unsafe {
        let base = memory::get_module_base("ntdll.dll");
        if base == 0 {
            return 0;
        }
        let nt = base + *(base.wrapping_add(0x3C) as *const i32) as usize;
        if *(nt as *const u32) != 0x0000_4550 {
            return 0;
        }
        let count = *(nt.wrapping_add(6) as *const u16) as usize;
        let optional_size = *(nt.wrapping_add(0x14) as *const u16) as usize;
        let first = nt + 0x18 + optional_size;
        for index in 0..count {
            let header = first + index * 0x28;
            let name = std::slice::from_raw_parts(header as *const u8, 8);
            if !name.starts_with(b".text") {
                continue;
            }
            let virtual_size = *(header.wrapping_add(8) as *const u32) as usize;
            let virtual_address = *(header.wrapping_add(12) as *const u32) as usize;
            if virtual_size < 64 {
                continue;
            }
            let section = std::slice::from_raw_parts(
                base.wrapping_add(virtual_address) as *const u8,
                virtual_size,
            );
            let mut offset = 0usize;
            while offset + 4 + 8 + 24 <= section.len() {
                if section[offset] == 0x44
                    && section[offset + 1] == 0x8D
                    && section[offset + 3] == 0x09
                {
                    let mut matched = false;
                    for gap in 5..=24 {
                        let at = offset + 4 + gap;
                        if at + 8 > section.len() {
                            break;
                        }
                        if section[at] == 0xB2
                            && section[at + 1] == 0x01
                            && section[at + 2] == 0x48
                            && section[at + 3] == 0x8B
                            && section[at + 5] == 0x30
                            && section[at + 6] == 0xE8
                        {
                            matched = true;
                            break;
                        }
                    }
                    if matched {
                        let low = offset.saturating_sub(0x400);
                        for start in (low..offset).rev() {
                            if section[start] == 0xCC
                                && section[start + 1] == 0xCC
                                && section[start + 2] == 0xCC
                            {
                                let mut function = start;
                                while function < offset && section[function] == 0xCC {
                                    function += 1;
                                }
                                if function < offset {
                                    return base.wrapping_add(virtual_address + function);
                                }
                            }
                        }
                    }
                }
                offset += 1;
            }
        }
    }
    0
}

/// A manual mapper runs DllMain but does not add the module to ntdll's TLS
/// list. Rust std uses native thread-local variables, so without this the first
/// std::thread spawn aborts. Registering with LdrpHandleTlsData gives every
/// current and future thread its TLS block.
fn install_manual_map_tls(base: usize) {
    use std::sync::atomic::Ordering;
    if loader_owns_module(base) {
        TLS_STATUS.store(-1, Ordering::Relaxed);
        return;
    }
    let Some(directory) = tls_directory(base) else {
        TLS_STATUS.store(-2, Ordering::Relaxed);
        return;
    };
    unsafe {
        let index_slot = *((directory + 16) as *const usize);
        if *(index_slot as *const u32) != 0 {
            TLS_STATUS.store(1, Ordering::Relaxed);
            return;
        }
        let handler = find_ldrp_handle_tls_data();
        if handler == 0 {
            TLS_STATUS.store(-3, Ordering::Relaxed);
            return;
        }
        let size = memory::get_module_size(base);
        let mut entry = FakeLoaderEntry([0u8; 0x200]);
        *(entry.0.as_mut_ptr().add(0x30) as *mut usize) = base;
        *(entry.0.as_mut_ptr().add(0x40) as *mut u32) = size as u32;
        let register: unsafe extern "system" fn(*mut u8, u32) -> i32 =
            std::mem::transmute(handler);
        let result = register(entry.0.as_mut_ptr(), 1);
        TLS_STATUS.store(if result >= 0 { 2 } else { result }, Ordering::Relaxed);
    }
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
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::System::Memory::{VirtualProtect, PAGE_READWRITE};
    PATCHED_SYNC.store(0, Ordering::Relaxed);
    let base = own_module_handle() as usize;
    let kernel_base = memory::get_module_base("kernelbase.dll");
    if base == 0 || kernel_base == 0 {
        return;
    }
    let mut patched = 0usize;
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
                                    patched += 1;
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
    PATCHED_SYNC.store(patched, Ordering::Relaxed);
}

extern "system" fn init_thread(_parameter: *mut c_void) -> u32 {
    patch_sync_imports();
    initialize();
    1
}

extern "C" fn on_load() {
    install_manual_map_tls(own_module_handle() as usize);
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
