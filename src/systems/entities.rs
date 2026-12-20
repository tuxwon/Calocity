use std::sync::{Mutex, OnceLock};

use crate::interfaces::fnv1a_hash;
use crate::memory;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EntityType {
    Unknown,
    Player,
    Item,
    Projectile,
}

#[derive(Clone, Copy)]
pub struct Cached {
    pub pointer: usize,
    pub schema_hash: u32,
    pub index: i16,
    pub kind: EntityType,
}

const ITEM_CLASSES: &[&str] = &[
    "C_AK47", "C_WeaponM4A1", "C_WeaponM4A1Silencer", "C_WeaponAWP", "C_WeaponAug",
    "C_WeaponFamas", "C_WeaponGalilAR", "C_WeaponSG556", "C_WeaponG3SG1", "C_WeaponSCAR20",
    "C_WeaponSSG08", "C_WeaponMAC10", "C_WeaponMP5SD", "C_WeaponMP7", "C_WeaponMP9",
    "C_WeaponBizon", "C_WeaponP90", "C_WeaponUMP45", "C_WeaponNOVA", "C_WeaponSawedoff",
    "C_WeaponXM1014", "C_WeaponMag7", "C_WeaponM249", "C_WeaponNegev", "C_DEagle",
    "C_WeaponElite", "C_WeaponFiveSeven", "C_WeaponGlock", "C_WeaponHKP2000",
    "C_WeaponUSPSilencer", "C_WeaponP250", "C_WeaponCZ75a", "C_WeaponTec9", "C_WeaponRevolver",
    "C_WeaponTaser", "C_Knife", "C_C4", "C_Item_Healthshot", "C_HEGrenade", "C_Flashbang",
    "C_SmokeGrenade", "C_MolotovGrenade", "C_IncendiaryGrenade", "C_DecoyGrenade",
];

const PROJECTILE_CLASSES: &[&str] = &[
    "C_HEGrenadeProjectile", "C_FlashbangProjectile", "C_SmokeGrenadeProjectile",
    "C_MolotovProjectile", "C_Inferno", "C_DecoyProjectile",
];

fn classify(schema_hash: u32) -> EntityType {
    if schema_hash == fnv1a_hash("CCSPlayerController") {
        return EntityType::Player;
    }
    if ITEM_CLASSES.iter().any(|name| fnv1a_hash(name) == schema_hash) {
        return EntityType::Item;
    }
    if PROJECTILE_CLASSES
        .iter()
        .any(|name| fnv1a_hash(name) == schema_hash)
    {
        return EntityType::Projectile;
    }
    EntityType::Unknown
}

const MAX_INDEX: i32 = 0x3fff;
const CHUNK_SHIFT: i32 = 9;
const CHUNK_MASK: u32 = 0x1ff;
const ENTRY_STRIDE: usize = 112;
const CHUNK_STRIDE: usize = 8;
const CHUNK_OFFSET: usize = 0x10;

fn cache() -> &'static Mutex<Vec<Cached>> {
    static CACHED: OnceLock<Mutex<Vec<Cached>>> = OnceLock::new();
    CACHED.get_or_init(|| Mutex::new(Vec::with_capacity(128)))
}

fn chunks() -> &'static Mutex<([usize; 32], usize)> {
    static CHUNKS: OnceLock<Mutex<([usize; 32], usize)>> = OnceLock::new();
    CHUNKS.get_or_init(|| Mutex::new(([0; 32], 0)))
}

/// Schema class name behind an entity pointer.
pub fn schema_name(entity: usize) -> Option<String> {
    if entity == 0 {
        return None;
    }
    let identity = memory::safe_read::<usize>(entity + 0x10)?;
    if identity == 0 {
        return None;
    }
    let entity_class = memory::safe_read::<usize>(identity + 0x8)?;
    if entity_class == 0 {
        return None;
    }
    let class_info = memory::safe_read::<usize>(entity_class + 0x58)?;
    if class_info == 0 {
        return None;
    }
    let name_ptr = memory::safe_read::<usize>(class_info + 0x8)?;
    memory::try_read_string(name_ptr, 128)
}

pub fn on_add_entity(entity: usize, handle: u32) {
    if entity == 0 {
        return;
    }
    let index = (handle & 0x7fff) as i32;
    if !(0..=MAX_INDEX).contains(&index) {
        return;
    }
    let Some(name) = schema_name(entity) else {
        return;
    };
    if name.is_empty() {
        return;
    }
    let schema_hash = fnv1a_hash(&name);
    let kind = classify(schema_hash);
    if kind == EntityType::Unknown {
        return;
    }
    let mut cached = cache().lock().unwrap_or_else(|e| e.into_inner());
    if cached.iter().any(|entry| entry.index == index as i16) {
        return;
    }
    cached.push(Cached {
        pointer: entity,
        schema_hash,
        index: index as i16,
        kind,
    });
}

pub fn on_remove_entity(_entity: usize, handle: u32) {
    let index = (handle & 0x7fff) as i16;
    let mut cached = cache().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(position) = cached.iter().position(|entry| entry.index == index) {
        cached.swap_remove(position);
    }
}

static FORCE_CURSOR: Mutex<usize> = Mutex::new(0);

pub fn force_update() {
    // Walk the entity list in small chunks so a cold scan cannot stall the
    // present/game thread for hundreds of milliseconds.
    let mut cursor = FORCE_CURSOR.lock().unwrap_or_else(|e| e.into_inner());
    let start = *cursor;
    if start == 0 {
        cache().lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
    let end = (start + 128).min(2048);
    for index in start..end {
        let entity = get_by_index(index as i32);
        if entity != 0 {
            on_add_entity(entity, index as u32);
        }
    }
    *cursor = if end >= 2048 { 0 } else { end };
}

pub fn exists(entity: usize) -> bool {
    cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|entry| entry.pointer == entity)
}

pub fn get_by_index(index: i32) -> usize {
    let entity_list = super::entity_list();
    if entity_list == 0 || index < 0 {
        return 0;
    }
    let chunk_index = index >> CHUNK_SHIFT;
    if chunk_index as usize >= 32 {
        return 0;
    }
    let mut guard = chunks().lock().unwrap_or_else(|e| e.into_inner());
    if guard.1 != entity_list {
        guard.0 = [0; 32];
        guard.1 = entity_list;
    }
    let (slots, _) = &mut *guard;
    let slot = &mut slots[chunk_index as usize];
    if *slot == 0 {
        *slot = memory::safe_read::<usize>(
            entity_list + chunk_index as usize * CHUNK_STRIDE + CHUNK_OFFSET,
        )
        .unwrap_or(0);
    }
    let list_entry = *slot;
    drop(guard);
    if list_entry == 0 {
        return 0;
    }
    memory::safe_read::<usize>(
        list_entry + (index as usize & CHUNK_MASK as usize) * ENTRY_STRIDE,
    )
    .unwrap_or(0)
}

pub fn lookup(handle: u32) -> usize {
    if handle == 0 || handle == u32::MAX {
        return 0;
    }
    let entity_list = super::entity_list();
    if entity_list == 0 {
        return 0;
    }
    let chunk = (handle & 0x7fff) >> CHUNK_SHIFT;
    let Some(list_entry) = memory::safe_read::<usize>(
        entity_list + chunk as usize * CHUNK_STRIDE + CHUNK_OFFSET,
    ) else {
        return 0;
    };
    if list_entry == 0 || list_entry == usize::MAX {
        return 0;
    }
    let entity = memory::safe_read::<usize>(
        list_entry + (handle as usize & CHUNK_MASK as usize) * ENTRY_STRIDE,
    )
    .unwrap_or(0);
    if entity == 0 || entity == usize::MAX || entity < 0x1_0000 {
        return 0;
    }
    entity
}

pub fn by_type(kind: EntityType) -> Vec<Cached> {
    cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .filter(|entry| entry.kind == kind)
        .copied()
        .collect()
}

pub fn is_empty() -> bool {
    cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_empty()
}

pub fn count() -> usize {
    cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .len()
}
