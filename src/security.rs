use std::sync::{Mutex, OnceLock};

pub mod regions {
    use super::*;

    #[derive(Clone, Copy)]
    pub struct Region {
        pub base: usize,
        pub size: usize,
    }

    fn registry() -> &'static Mutex<Vec<Region>> {
        static REGIONS: OnceLock<Mutex<Vec<Region>>> = OnceLock::new();
        REGIONS.get_or_init(|| Mutex::new(Vec::new()))
    }

    pub fn add(base: usize, size: usize) {
        let mut regions = registry().lock().unwrap_or_else(|e| e.into_inner());
        regions.push(Region { base, size });
    }

    pub fn add_module(module: usize) {
        let size = crate::memory::get_module_size(module);
        if size != 0 {
            add(module, size);
        }
    }

    pub fn contains(address: usize, size: usize) -> bool {
        let end = address.saturating_add(size);
        let regions = registry().lock().unwrap_or_else(|e| e.into_inner());
        regions.iter().any(|region| {
            let region_end = region.base.saturating_add(region.size);
            address < region_end && end > region.base
        })
    }
}

pub mod prologues {
    use super::*;

    #[derive(Clone)]
    pub struct HookInfo {
        pub target: usize,
        pub bytes: Vec<u8>,
    }

    fn registry() -> &'static Mutex<Vec<HookInfo>> {
        static HOOKS: OnceLock<Mutex<Vec<HookInfo>>> = OnceLock::new();
        HOOKS.get_or_init(|| Mutex::new(Vec::new()))
    }

    pub fn add(target: usize, bytes: &[u8], length: usize) {
        let mut hooks = registry().lock().unwrap_or_else(|e| e.into_inner());
        let info = HookInfo {
            target,
            bytes: bytes[..length.min(bytes.len())].to_vec(),
        };
        // Re-hooking the same target replaces its prologue instead of adding
        // a duplicate record that could never be released.
        if let Some(existing) = hooks.iter_mut().find(|hook| hook.target == target) {
            *existing = info;
        } else {
            hooks.push(info);
        }
    }

    pub fn get(address: usize) -> Option<HookInfo> {
        let hooks = registry().lock().unwrap_or_else(|e| e.into_inner());
        hooks
            .iter()
            .find(|hook| {
                address >= hook.target
                    && address < hook.target.saturating_add(hook.bytes.len())
            })
            .cloned()
    }
}
