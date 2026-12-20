pub mod generated;

pub use generated::TABLE;

use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolveOp {
    Direct,
    RelCall,
    RipRelative,
    AbsolutePtr,
}

#[derive(Clone, Copy, Debug)]
pub struct Signature {
    pub module: &'static str,
    pub pattern: &'static str,
    pub op: ResolveOp,
    pub op_byte_offset: usize,
    pub post_offset: i64,
    pub deref_final: bool,
}

impl Signature {
    pub fn resolve(&self) -> usize {
        crate::memory::resolve_signature(self)
    }
}

pub fn find(name: &str) -> Option<&'static Signature> {
    TABLE
        .iter()
        .find(|(entry, _)| *entry == name)
        .map(|(_, signature)| *signature)
}

/// Table entry including its canonical name, for the resolution cache key.
fn find_entry(name: &str) -> Option<(&'static str, &'static Signature)> {
    TABLE
        .iter()
        .find(|(entry, _)| *entry == name)
        .map(|(entry, signature)| (*entry, *signature))
}

/// Resolved addresses keyed by the canonical signature name. Pattern scans
/// touch every readable page of a module, so a scan must never run on a hot
/// path twice for the same signature.
fn resolved_cache() -> &'static Mutex<Vec<(&'static str, usize)>> {
    static CACHE: OnceLock<Mutex<Vec<(&'static str, usize)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Vec::with_capacity(TABLE.len())))
}

/// Resolves a signature once and returns the cached address afterwards.
/// A failed scan is not cached, so a signature that is looked up before its
/// module is loaded can still resolve later.
pub fn resolve(name: &str) -> usize {
    let Some((key, signature)) = find_entry(name) else {
        return 0;
    };
    if let Some(address) = resolved_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(entry, _)| *entry == key)
        .map(|(_, address)| *address)
    {
        return address;
    }
    let address = signature.resolve();
    if address != 0 {
        let mut cache = resolved_cache().lock().unwrap_or_else(|e| e.into_inner());
        if !cache.iter().any(|(entry, _)| *entry == key) {
            cache.push((key, address));
        }
    }
    address
}
