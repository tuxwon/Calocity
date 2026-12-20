use crate::memory::{safe_read, safe_write};

pub const fn fnv1a_hash(text: &str) -> u32 {
    let bytes = text.as_bytes();
    let mut value = 0x811C_9DC5u32;
    let mut index = 0usize;
    while index < bytes.len() {
        value = (value ^ bytes[index] as u32).wrapping_mul(0x0100_0193);
        index += 1;
    }
    value
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union CvarValue {
    i1: bool,
    i16_: i16,
    i32_: i32,
    i64_: i64,
    fl: f32,
    db: f64,
    sz: usize,
}

#[repr(C)]
pub struct ConVar {
    pub name: usize,
    pub default_value: usize,
    pub min_value: usize,
    pub max_value: usize,
    pub description: usize,
    pub kind: i16,
    pub pad_01: [u8; 2],
    pub change_count: u32,
    pub flags: u64,
    pub pad_02: [u8; 0x20],
    pub value: CvarValue,
    pub value_tail: [u8; 0x8],
}

const _: () = assert!(std::mem::offset_of!(ConVar, flags) == 0x30);
const _: () = assert!(std::mem::offset_of!(ConVar, value) == 0x58);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CvarContainer {
    pub cvar: usize,
    pub generation: u16,
    pub next_index: u16,
    pub links: u32,
}

const _: () = assert!(std::mem::size_of::<CvarContainer>() == 0x10);

/// Layout of the game's VEngineCvar007 table; offsets are asserted against the
/// C++ definition.
#[repr(C)]
pub struct EngineCvar {
    pub pad0: [u8; 0x4A],
    pub allocation_count: u16,
    pub pad1: [u8; 0x4],
    pub container: usize,
    pub head: u16,
}

const _: () = assert!(std::mem::offset_of!(EngineCvar, container) == 0x50);
const _: () = assert!(std::mem::offset_of!(EngineCvar, head) == 0x58);

const INVALID_INDEX: u16 = u16::MAX;
const CAPACITY_MASK: u16 = 0x7FFF;

impl EngineCvar {
    fn entry(&self, index: u16) -> Option<CvarContainer> {
        if self.container == 0 {
            return None;
        }
        let address = self.container + index as usize * std::mem::size_of::<CvarContainer>();
        safe_read::<CvarContainer>(address)
    }

    pub fn find(&self, name_hash: u32) -> Option<usize> {
        let capacity = self.allocation_count & CAPACITY_MASK;
        if self.head != INVALID_INDEX && (self.container == 0 || capacity == 0) {
            return None;
        }
        let mut current = self.head;
        let mut visited = 0usize;
        while current != INVALID_INDEX && visited < capacity as usize {
            if current >= capacity {
                return None;
            }
            let entry = self.entry(current)?;
            if entry.cvar != 0 {
                let name_ptr = safe_read::<usize>(entry.cvar)?;
                let name = crate::memory::try_read_string(name_ptr, 256)?;
                if fnv1a_hash(&name) == name_hash {
                    return Some(entry.cvar);
                }
            }
            current = entry.next_index;
            visited += 1;
        }
        None
    }

    pub fn find_by_name(&self, name: &str) -> Option<usize> {
        // Compare the full name, not only its hash, so a hash collision can
        // never hand back the wrong cvar object.
        let capacity = self.allocation_count & CAPACITY_MASK;
        if self.head != INVALID_INDEX && (self.container == 0 || capacity == 0) {
            return None;
        }
        let mut current = self.head;
        let mut visited = 0usize;
        while current != INVALID_INDEX && visited < capacity as usize {
            if current >= capacity {
                return None;
            }
            let entry = self.entry(current)?;
            if entry.cvar != 0 {
                let name_ptr = safe_read::<usize>(entry.cvar)?;
                if let Some(cvar_name) = crate::memory::try_read_string(name_ptr, 256) {
                    if cvar_name == name {
                        return Some(entry.cvar);
                    }
                }
            }
            current = entry.next_index;
            visited += 1;
        }
        None
    }

    pub fn unlock_all(&self) -> bool {
        const FCVAR_DEVELOPMENTONLY: u64 = 1 << 1;
        const FCVAR_HIDDEN: u64 = 1 << 4;
        const FCVAR_REGISTRY_RESTRICTED: u64 = 1 << 10;
        let restriction_mask = FCVAR_DEVELOPMENTONLY | FCVAR_HIDDEN | FCVAR_REGISTRY_RESTRICTED;
        let capacity = self.allocation_count & CAPACITY_MASK;
        if self.head != INVALID_INDEX && (self.container == 0 || capacity == 0) {
            return false;
        }
        let mut current = self.head;
        let mut visited = 0usize;
        while current != INVALID_INDEX && visited < capacity as usize {
            if current >= capacity {
                return false;
            }
            let Some(entry) = self.entry(current) else {
                return false;
            };
            if entry.cvar != 0 {
                let flags_address = entry.cvar + std::mem::offset_of!(ConVar, flags);
                let Some(flags) = safe_read::<u64>(flags_address) else {
                    return false;
                };
                let unlocked = flags & !restriction_mask;
                if unlocked != flags && !safe_write(flags_address, &unlocked) {
                    return false;
                }
            }
            current = entry.next_index;
            visited += 1;
        }
        current == INVALID_INDEX
    }
}
