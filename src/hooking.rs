use std::ffi::c_void;
use std::sync::Mutex;

use crate::logging::console;
use crate::security::prologues;

mod mh {
    use std::ffi::c_void;
    extern "C" {
        pub fn MH_Initialize() -> i32;
        pub fn MH_CreateHook(
            target: *mut c_void,
            detour: *mut c_void,
            original: *mut *mut c_void,
        ) -> i32;
        pub fn MH_EnableHook(target: *mut c_void) -> i32;
        pub fn MH_DisableHook(target: *mut c_void) -> i32;
        pub fn MH_RemoveHook(target: *mut c_void) -> i32;
    }
}

const MH_OK: i32 = 0;
const MH_ERROR_ALREADY_INITIALIZED: i32 = 1;
const MH_ERROR_NOT_CREATED: i32 = 4;
const MH_ERROR_ALREADY_ENABLED: i32 = 5;
const MH_ERROR_DISABLED: i32 = 7;

fn ensure_initialized() -> bool {
    use std::sync::atomic::{AtomicI32, Ordering};
    static STATE: AtomicI32 = AtomicI32::new(0);
    let mut current = STATE.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire);
    if current.is_err() {
        while STATE.load(Ordering::Acquire) == 1 {
            std::thread::yield_now();
        }
        return STATE.load(Ordering::Acquire) == 2;
    }
    let status = unsafe { mh::MH_Initialize() };
    let ready = status == MH_OK || status == MH_ERROR_ALREADY_INITIALIZED;
    STATE.store(if ready { 2 } else { -1 }, Ordering::Release);
    current = Ok(0);
    let _ = current;
    ready
}

pub struct Jmp {
    target: usize,
    hook: usize,
    trampoline: usize,
    original_bytes: [u8; 32],
    original_length: usize,
    enabled: bool,
}

impl Default for Jmp {
    fn default() -> Self {
        Self::new()
    }
}

impl Jmp {
    pub const fn new() -> Self {
        Self {
            target: 0,
            hook: 0,
            trampoline: 0,
            original_bytes: [0; 32],
            original_length: 0,
            enabled: false,
        }
    }

    pub fn create(&mut self, target: usize, hook_function: usize) -> bool {
        if self.is_valid() {
            return true;
        }
        if target == 0 || hook_function == 0 || !ensure_initialized() {
            return false;
        }
        let mut trampoline: *mut c_void = std::ptr::null_mut();
        let status = unsafe {
            mh::MH_CreateHook(
                target as *mut c_void,
                hook_function as *mut c_void,
                &mut trampoline,
            )
        };
        if status != MH_OK || trampoline.is_null() {
            console::print(format_args!(
                "MinHook create failed: status {status} at {target:X}"
            ));
            return false;
        }
        self.target = target;
        self.hook = hook_function;
        self.trampoline = trampoline as usize;
        self.enabled = false;
        self.original_length = self.original_bytes.len();
        unsafe {
            std::ptr::copy_nonoverlapping(
                target as *const u8,
                self.original_bytes.as_mut_ptr(),
                self.original_length,
            );
        }
        true
    }

    pub fn enable(&mut self) -> bool {
        if !self.is_valid() {
            return false;
        }
        if self.enabled {
            return true;
        }
        let status = unsafe { mh::MH_EnableHook(self.target as *mut c_void) };
        if status != MH_OK && status != MH_ERROR_ALREADY_ENABLED {
            console::print(format_args!(
                "MinHook enable failed: status {status} at {:X}",
                self.target
            ));
            return false;
        }
        self.enabled = true;
        true
    }

    pub fn disable(&mut self) -> bool {
        if !self.is_valid() {
            return false;
        }
        if !self.enabled {
            return true;
        }
        let status = unsafe { mh::MH_DisableHook(self.target as *mut c_void) };
        if status != MH_OK && status != MH_ERROR_DISABLED {
            return false;
        }
        self.enabled = false;
        true
    }

    pub fn reset(&mut self) {
        if !self.is_valid() {
            return;
        }
        let status = unsafe { mh::MH_RemoveHook(self.target as *mut c_void) };
        if status != MH_OK && status != MH_ERROR_NOT_CREATED {
            console::print(format_args!(
                "MinHook remove failed: status {status} at {:X}",
                self.target
            ));
        }
        *self = Self::new();
    }

    pub fn is_valid(&self) -> bool {
        self.target != 0 && self.trampoline != 0
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn trampoline(&self) -> usize {
        self.trampoline
    }

    pub fn original_bytes(&self) -> &[u8] {
        &self.original_bytes[..self.original_length]
    }

    pub fn original_length(&self) -> usize {
        self.original_length
    }
}

pub mod manager {
    use super::*;

    pub struct Entry {
        pub hook: &'static Mutex<Jmp>,
        pub detour: usize,
        pub name: &'static str,
        pub address: usize,
    }

    pub fn create(entries: &[Entry]) -> bool {
        for entry in entries {
            if entry.detour == 0 {
                console::print(format_args!("invalid hook entry: {}", entry.name));
                return false;
            }
            if entry.address == 0 {
                console::print(format_args!("failed to hook: {}", entry.name));
                return false;
            }
        }
        let rollback = || {
            for entry in entries {
                entry.hook.lock().unwrap_or_else(|e| e.into_inner()).reset();
            }
        };
        for entry in entries {
            let mut hook = entry.hook.lock().unwrap_or_else(|e| e.into_inner());
            if !hook.create(entry.address, entry.detour) {
                drop(hook);
                console::print(format_args!("failed to create hook: {}", entry.name));
                rollback();
                return false;
            }
            if !hook.enable() {
                drop(hook);
                console::print(format_args!("failed to enable hook: {}", entry.name));
                rollback();
                return false;
            }
            prologues::add(entry.address, hook.original_bytes(), hook.original_length());
        }
        true
    }
}

pub mod allocator {
    use super::*;

    const MAX_DISTANCE: usize = 0x7fff_0000;
    const GRANULARITY: usize = 0x1_0000;

    type NtAllocateVirtualMemory = unsafe extern "system" fn(
        process: *mut c_void,
        base_address: *mut *mut c_void,
        zero_bits: usize,
        region_size: *mut usize,
        allocation_type: u32,
        protect: u32,
    ) -> i32;
    type NtFreeVirtualMemory = unsafe extern "system" fn(
        process: *mut c_void,
        base_address: *mut *mut c_void,
        region_size: *mut usize,
        free_type: u32,
    ) -> i32;

    const MEM_COMMIT: u32 = 0x1000;
    const MEM_RESERVE: u32 = 0x2000;
    const MEM_RELEASE: u32 = 0x8000;
    const PAGE_EXECUTE_READWRITE: u32 = 0x40;

    fn nt_allocate() -> Option<NtAllocateVirtualMemory> {
        let address = crate::memory::get_module_export("ntdll.dll:NtAllocateVirtualMemory");
        if address == 0 {
            return None;
        }
        Some(unsafe { crate::memory::as_fn(address) })
    }

    fn nt_free() -> Option<NtFreeVirtualMemory> {
        let address = crate::memory::get_module_export("ntdll.dll:NtFreeVirtualMemory");
        if address == 0 {
            return None;
        }
        Some(unsafe { crate::memory::as_fn(address) })
    }

    fn try_allocate(
        allocate: NtAllocateVirtualMemory,
        size: usize,
        target: usize,
        requested: usize,
    ) -> usize {
        let mut base = requested as *mut c_void;
        let mut region = size;
        let status = unsafe {
            allocate(
                windows_sys::Win32::System::Threading::GetCurrentProcess(),
                &mut base,
                0,
                &mut region,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_EXECUTE_READWRITE,
            )
        };
        if status < 0 || base.is_null() {
            return 0;
        }
        let actual = base as usize;
        let distance = actual.abs_diff(target);
        if distance <= MAX_DISTANCE {
            return actual;
        }
        if let Some(free) = nt_free() {
            let mut region = size;
            unsafe {
                free(
                    windows_sys::Win32::System::Threading::GetCurrentProcess(),
                    &mut base,
                    &mut region,
                    MEM_RELEASE,
                )
            };
        }
        0
    }

    /// Allocates executable memory within ±2 GB of `near`, so a 5-byte relative
    /// jump can reach it.
    pub fn allocate(size: usize, near: usize) -> usize {
        let Some(allocate_fn) = nt_allocate() else {
            return 0;
        };
        let target = near;
        let min_addr = if target > MAX_DISTANCE {
            target - MAX_DISTANCE
        } else {
            0x1_0000
        };
        let max_addr = target.saturating_add(MAX_DISTANCE);
        let center = target & !0xffff;
        let mut distance = GRANULARITY;
        while distance <= MAX_DISTANCE {
            if center >= min_addr + distance {
                let result = try_allocate(allocate_fn, size, target, center - distance);
                if result != 0 {
                    return result;
                }
            }
            if center <= max_addr.saturating_sub(distance) {
                let result = try_allocate(allocate_fn, size, target, center + distance);
                if result != 0 {
                    return result;
                }
            }
            distance += GRANULARITY;
        }
        0
    }

    pub fn free(address: usize) {
        if address == 0 {
            return;
        }
        let Some(free_fn) = nt_free() else {
            return;
        };
        let mut base = address as *mut c_void;
        let mut region = 0usize;
        unsafe {
            free_fn(
                windows_sys::Win32::System::Threading::GetCurrentProcess(),
                &mut base,
                &mut region,
                MEM_RELEASE,
            )
        };
    }
}
