//! Econ item view editing, model/mesh refresh and viewmodel synchronisation.

use crate::memory;
use crate::schema;
use crate::settings::AppliedSkin;
use crate::systems;

const ATTRIBUTE_NAMES: [&str; 3] = [
    "set item texture prefab",
    "set item texture seed",
    "set item texture wear",
];

pub struct Bindings {
    pub composite: usize,
    pub update: usize,
    pub mesh: usize,
    pub set_attribute: usize,
    pub remove_attribute: usize,
    pub invalidate: usize,
    pub set_model: usize,
    pub update_subclass: usize,
    pub owner_offset: usize,
}

fn bindings() -> &'static Bindings {
    static CACHE: std::sync::OnceLock<Bindings> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        let composite = systems::function("weapon_update_composite_material");
        let instruction = systems::function("weapon_composite_owner");
        let mut owner_offset = 0usize;
        if instruction != 0 {
            let offset = memory::safe_read::<u32>(instruction + 3).unwrap_or(0) as usize;
            let displacement = memory::safe_read::<i32>(instruction + 10).unwrap_or(0);
            if (0x100..=0x2000).contains(&offset)
                && offset & 7 == 0
                && displacement != 0
                && instruction + 14 + displacement as usize == composite
            {
                owner_offset = offset;
            }
        }
        Bindings {
            composite,
            update: systems::function("weapon_update_skin"),
            mesh: systems::function("weapon_set_mesh_group_mask"),
            set_attribute: systems::function("econ_item_view_set_attribute"),
            remove_attribute: systems::function("econ_item_view_remove_attribute"),
            invalidate: systems::function("econ_item_view_invalidate_description"),
            set_model: systems::function("set_player_model"),
            update_subclass: systems::function("weapon_update_subclass"),
            owner_offset,
        }
    })
}

pub fn ready(replace_model: bool) -> bool {
    let b = bindings();
    b.composite != 0
        && b.update != 0
        && b.owner_offset != 0
        && b.mesh != 0
        && b.set_attribute != 0
        && b.remove_attribute != 0
        && b.invalidate != 0
        && (!replace_model || (b.set_model != 0 && b.update_subclass != 0))
}

#[derive(Clone, Copy, Default, PartialEq)]
pub struct AttributeState {
    pub value: f32,
    pub present: bool,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Values {
    pub definition: u16,
    pub item_id: u64,
    pub id_high: u32,
    pub id_low: u32,
    pub account: u32,
    pub initialized: bool,
    pub restore_material: bool,
    pub disallow_soc: bool,
    pub paint: i32,
    pub seed: i32,
    pub stattrak: i32,
    pub wear: f32,
    pub attributes: [AttributeState; 3],
}

#[derive(Clone, Default)]
pub struct Original {
    pub item: Values,
    pub subclass: u32,
    pub model: String,
}

#[derive(Clone, Default)]
pub struct Tracked {
    pub weapon: usize,
    pub observed_node: usize,
    pub observed_model: usize,
    pub captured: bool,
    pub saved: Original,
    pub applied: Option<AppliedSkin>,
}

pub fn desired(definition: u16, handle: u32, account: u32, skin: &AppliedSkin) -> Values {
    let item_id = 0xf000_0000_0000_0000u64 | handle as u64;
    Values {
        definition,
        item_id,
        id_high: (item_id >> 32) as u32,
        id_low: item_id as u32,
        account,
        initialized: true,
        restore_material: true,
        disallow_soc: false,
        paint: skin.paint_kit_id,
        seed: skin.seed,
        stattrak: if skin.stattrak { 0 } else { -1 },
        wear: skin.wear,
        attributes: [
            AttributeState { value: skin.paint_kit_id as f32, present: true },
            AttributeState { value: skin.seed as f32, present: true },
            AttributeState { value: skin.wear, present: true },
        ],
    }
}

pub fn mesh_mask(definition: u16, legacy: bool) -> u64 {
    (if legacy { 2u64 } else { 1u64 })
        | if definition == 60 || definition == 61 { 16 } else { 0 }
}

fn loaded_model_node(entity: usize) -> (usize, usize) {
    let node = memory::safe_read::<usize>(
        entity + schema!("C_BaseEntity", "m_pGameSceneNode"),
    )
    .unwrap_or(0);
    if node == 0 {
        return (0, 0);
    }
    let model_state = node + schema!("CSkeletonInstance", "m_modelState");
    let handle = memory::safe_read::<usize>(
        model_state + schema!("CModelState", "m_hModel"),
    )
    .unwrap_or(0);
    let model = if handle != 0 {
        memory::safe_read::<usize>(handle).unwrap_or(0)
    } else {
        0
    };
    (node, model)
}

fn loaded_model(entity: usize) -> usize {
    loaded_model_node(entity).1
}

fn reference_handle(entity: usize) -> Option<u32> {
    let identity = memory::safe_read::<usize>(
        entity + schema!("CEntityInstance", "m_pEntity"),
    )?;
    if identity == 0 {
        return None;
    }
    let flags = memory::safe_read::<u32>(
        identity + schema!("CEntityIdentity", "m_flags"),
    )
    .unwrap_or(0xffff_ffff);
    if flags & (0x2 | 0x4 | 0x8 | 0x10 | 0x200 | 0x400) != 0 {
        return None;
    }
    let raw = memory::safe_read::<u32>(identity + 0x10).unwrap_or(0xffff_ffff);
    if raw == 0xffff_ffff {
        return None;
    }
    Some((raw & 0x7fff) | (((raw >> 15).wrapping_sub(flags & 1)) << 15))
}

fn initialized(weapon: usize, iv: usize) -> bool {
    weapon != 0
        && iv != 0
        && memory::safe_read::<bool>(
            iv + schema!("C_EconItemView", "m_bInitialized"),
        )
        .unwrap_or(false)
        && loaded_model(weapon) != 0
}

pub fn model_name(entity: usize) -> String {
    let node = match memory::safe_read::<usize>(
        entity + schema!("C_BaseEntity", "m_pGameSceneNode"),
    ) {
        Some(value) if value != 0 => value,
        _ => return String::new(),
    };
    let pointer = memory::safe_read::<usize>(
        node + schema!("CSkeletonInstance", "m_modelState")
            + schema!("CModelState", "m_ModelName"),
    )
    .unwrap_or(0);
    if pointer == 0 {
        return String::new();
    }
    memory::try_read_string(pointer, 512).unwrap_or_default()
}

fn set_mesh(entity: usize, mask: u64) {
    let node = memory::safe_read::<usize>(
        entity + schema!("C_BaseEntity", "m_pGameSceneNode"),
    )
    .unwrap_or(0);
    if node == 0 {
        return;
    }
    let current = memory::safe_read::<u64>(
        node + schema!("CSkeletonInstance", "m_modelState")
            + schema!("CModelState", "m_MeshGroupMask"),
    )
    .unwrap_or(0);
    let address = bindings().mesh;
    if current != mask && address != 0 {
        let f: unsafe extern "system" fn(usize, u64) = unsafe { memory::as_fn(address) };
        unsafe { f(node, mask) };
    }
}

fn call_model(address: usize, entity: usize, model: &str) {
    if address == 0 || model.is_empty() {
        return;
    }
    let Ok(c_model) = std::ffi::CString::new(model) else {
        return;
    };
    let f: unsafe extern "system" fn(usize, *const i8) = unsafe { memory::as_fn(address) };
    unsafe { f(entity, c_model.as_ptr()) };
}

fn hud_weapon(pawn: usize, weapon: usize) -> usize {
    let Some(weapon_handle) = reference_handle(weapon) else {
        return 0;
    };
    let arms_handle = memory::safe_read::<u32>(
        pawn + schema!("C_CSPlayerPawn", "m_hHudModelArms"),
    )
    .unwrap_or(0);
    let arms = systems::entities::lookup(arms_handle);
    if arms == 0 {
        return 0;
    }
    let node = memory::safe_read::<usize>(
        arms + schema!("C_BaseEntity", "m_pGameSceneNode"),
    )
    .unwrap_or(0);
    if node == 0 {
        return 0;
    }
    let mut child = memory::safe_read::<usize>(node + schema!("CGameSceneNode", "m_pChild"))
        .unwrap_or(0);
    for _ in 0..128 {
        if child == 0 {
            break;
        }
        let entity = memory::safe_read::<usize>(
            child + schema!("CGameSceneNode", "m_pOwner"),
        )
        .unwrap_or(0);
        if entity != 0 {
            let owner = memory::safe_read::<u32>(
                entity + schema!("C_BaseEntity", "m_hOwnerEntity"),
            )
            .unwrap_or(0);
            if owner == weapon_handle && systems::entities::lookup(owner) == weapon {
                return entity;
            }
        }
        let next = memory::safe_read::<usize>(
            child + schema!("CGameSceneNode", "m_pNextSibling"),
        )
        .unwrap_or(0);
        if next == child {
            break;
        }
        child = next;
    }
    0
}

pub fn owned_weapon(pawn: usize, handle: u32) -> usize {
    if pawn == 0 || handle == 0 || handle == 0xffff_ffff {
        return 0;
    }
    let weapon = systems::entities::lookup(handle);
    if weapon == 0 || reference_handle(weapon) != Some(handle) {
        return 0;
    }
    let owner = memory::safe_read::<u32>(
        weapon + schema!("C_BaseEntity", "m_hOwnerEntity"),
    )
    .unwrap_or(0xffff_ffff);
    if systems::entities::lookup(owner) == pawn {
        weapon
    } else {
        0
    }
}

pub fn prepare(weapon: usize, iv: usize, state: &mut Tracked) -> bool {
    if state.weapon != weapon || !initialized(weapon, iv) {
        state.observed_node = 0;
        state.observed_model = 0;
        return false;
    }
    let (node, model) = loaded_model_node(weapon);
    if state.observed_node != node || state.observed_model != model {
        state.observed_node = node;
        state.observed_model = model;
        return false;
    }
    if !state.captured {
        if !capture(weapon, iv, &mut state.saved) {
            return false;
        }
        state.captured = true;
    }
    true
}

pub fn read(weapon: usize, iv: usize) -> Option<Values> {
    if weapon == 0 || iv == 0 {
        return None;
    }
    let mut v = Values::default();
    v.definition = memory::safe_read::<u16>(
        iv + schema!("C_EconItemView", "m_iItemDefinitionIndex"),
    )?;
    v.item_id = memory::safe_read::<u64>(
        iv + schema!("C_EconItemView", "m_iItemID"),
    )?;
    v.id_high = memory::safe_read::<u32>(
        iv + schema!("C_EconItemView", "m_iItemIDHigh"),
    )?;
    v.id_low = memory::safe_read::<u32>(
        iv + schema!("C_EconItemView", "m_iItemIDLow"),
    )?;
    v.account = memory::safe_read::<u32>(
        iv + schema!("C_EconItemView", "m_iAccountID"),
    )?;
    v.initialized = memory::safe_read::<bool>(
        iv + schema!("C_EconItemView", "m_bInitialized"),
    )?;
    v.restore_material = memory::safe_read::<bool>(
        iv + schema!("C_EconItemView", "m_bRestoreCustomMaterialAfterPrecache"),
    )?;
    v.disallow_soc = memory::safe_read::<bool>(
        iv + schema!("C_EconItemView", "m_bDisallowSOC"),
    )?;
    v.paint = memory::safe_read::<i32>(
        weapon + schema!("C_EconEntity", "m_nFallbackPaintKit"),
    )?;
    v.seed = memory::safe_read::<i32>(
        weapon + schema!("C_EconEntity", "m_nFallbackSeed"),
    )?;
    v.wear = memory::safe_read::<f32>(
        weapon + schema!("C_EconEntity", "m_flFallbackWear"),
    )?;
    v.stattrak = memory::safe_read::<i32>(
        weapon + schema!("C_EconEntity", "m_nFallbackStatTrak"),
    )?;
    let count = memory::safe_read::<i32>(iv + 0x210)?;
    let data = memory::safe_read::<usize>(iv + 0x218)?;
    if count < 0 || count > 16384 || (count != 0 && data == 0) {
        return None;
    }
    for i in 0..count as usize {
        let entry = data + i * 0x48;
        let index = memory::safe_read::<u16>(entry + 0x30)?;
        let value = memory::safe_read::<f32>(entry + 0x34)?;
        if (6..=8).contains(&index) {
            v.attributes[(index - 6) as usize] = AttributeState { value, present: true };
        }
    }
    Some(v)
}

pub fn capture(weapon: usize, iv: usize, out: &mut Original) -> bool {
    if !initialized(weapon, iv) {
        return false;
    }
    let Some(item) = read(weapon, iv) else {
        return false;
    };
    out.item = item;
    out.subclass = memory::safe_read::<u32>(
        weapon + schema!("C_BaseEntity", "m_nSubclassID"),
    )
    .unwrap_or(0);
    out.model = model_name(weapon);
    true
}

pub fn write(weapon: usize, iv: usize, v: &Values) -> bool {
    if !ready(false)
        || !initialized(weapon, iv)
        || !v.wear.is_finite()
        || !(0.0..=1.0).contains(&v.wear)
        || read(weapon, iv).is_none()
    {
        return false;
    }
    let _ = memory::safe_write::<u16>(
        iv + schema!("C_EconItemView", "m_iItemDefinitionIndex"),
        &v.definition,
    );
    let _ = memory::safe_write::<u64>(
        iv + schema!("C_EconItemView", "m_iItemID"),
        &v.item_id,
    );
    let _ = memory::safe_write::<u32>(
        iv + schema!("C_EconItemView", "m_iItemIDHigh"),
        &v.id_high,
    );
    let _ = memory::safe_write::<u32>(
        iv + schema!("C_EconItemView", "m_iItemIDLow"),
        &v.id_low,
    );
    let _ = memory::safe_write::<u32>(
        iv + schema!("C_EconItemView", "m_iAccountID"),
        &v.account,
    );
    let _ = memory::safe_write::<bool>(
        iv + schema!("C_EconItemView", "m_bInitialized"),
        &v.initialized,
    );
    let _ = memory::safe_write::<bool>(
        iv + schema!("C_EconItemView", "m_bRestoreCustomMaterialAfterPrecache"),
        &v.restore_material,
    );
    let _ = memory::safe_write::<bool>(
        iv + schema!("C_EconItemView", "m_bDisallowSOC"),
        &v.disallow_soc,
    );
    let _ = memory::safe_write::<i32>(
        weapon + schema!("C_EconEntity", "m_nFallbackPaintKit"),
        &v.paint,
    );
    let _ = memory::safe_write::<i32>(
        weapon + schema!("C_EconEntity", "m_nFallbackSeed"),
        &v.seed,
    );
    let _ = memory::safe_write::<f32>(
        weapon + schema!("C_EconEntity", "m_flFallbackWear"),
        &v.wear,
    );
    let _ = memory::safe_write::<i32>(
        weapon + schema!("C_EconEntity", "m_nFallbackStatTrak"),
        &v.stattrak,
    );
    let b = bindings();
    let set_attr: unsafe extern "system" fn(usize, *const i8, f32) =
        unsafe { memory::as_fn(b.set_attribute) };
    let remove_attr: unsafe extern "system" fn(usize, i32) =
        unsafe { memory::as_fn(b.remove_attribute) };
    for (i, attr) in v.attributes.iter().enumerate() {
        if attr.present {
            let Ok(name) = std::ffi::CString::new(ATTRIBUTE_NAMES[i]) else {
                continue;
            };
            unsafe { set_attr(iv, name.as_ptr(), attr.value) };
        } else {
            unsafe { remove_attr(iv, (i + 6) as i32) };
        }
    }
    true
}

pub fn sync_view_model(
    pawn: usize,
    weapon: usize,
    definition: u16,
    legacy: bool,
    model: &str,
) {
    if loaded_model(weapon) == 0 {
        return;
    }
    let mask = mesh_mask(definition, legacy);
    set_mesh(weapon, mask);
    let hud = hud_weapon(pawn, weapon);
    if hud == 0 || loaded_model(hud) == 0 {
        return;
    }
    if !model.is_empty() && model_name(hud) != model {
        call_model(bindings().set_model, hud, model);
    }
    if loaded_model(hud) == 0 {
        return;
    }
    set_mesh(hud, mask);
}

pub fn refresh(
    weapon: usize,
    iv: usize,
    pawn: usize,
    definition: u16,
    legacy: bool,
    model: &str,
    subclass: Option<u32>,
) -> bool {
    if !ready(subclass.is_some() || !model.is_empty()) || !initialized(weapon, iv) {
        return false;
    }
    let b = bindings();
    if let Some(token) = subclass {
        let _ = memory::safe_write::<u32>(
            weapon + schema!("C_BaseEntity", "m_nSubclassID"),
            &token,
        );
        let f: unsafe extern "system" fn(usize) = unsafe { memory::as_fn(b.update_subclass) };
        unsafe { f(weapon) };
    }
    if !model.is_empty() && model_name(weapon) != model {
        call_model(b.set_model, weapon, model);
    }
    if loaded_model(weapon) == 0 {
        return false;
    }
    set_mesh(weapon, mesh_mask(definition, legacy));
    sync_view_model(pawn, weapon, definition, legacy, model);
    unsafe {
        let composite: unsafe extern "system" fn(usize, bool) =
            memory::as_fn(b.composite);
        composite(weapon + b.owner_offset, true);
        let update: unsafe extern "system" fn(usize, bool) = memory::as_fn(b.update);
        update(weapon, true);
        let invalidate: unsafe extern "system" fn(usize) = memory::as_fn(b.invalidate);
        invalidate(iv);
    }
    true
}

pub fn subclass_token(definition: u16) -> u32 {
    let text = definition.to_string();
    let p = text.as_bytes();
    let n = p.len();
    let mut h = 0x3141_5926u32 ^ n as u32;
    let mut i = 0;
    let mut remaining = n;
    while remaining >= 4 {
        let k = u32::from_le_bytes([p[i], p[i + 1], p[i + 2], p[i + 3]]);
        h = h.rotate_left(0).wrapping_mul(0x5bd1_e995);
        h ^= k.wrapping_mul(0x5bd1_e995);
        i += 4;
        remaining -= 4;
    }
    if remaining == 3 {
        h ^= (p[i + 2] as u32) << 16;
    }
    if remaining >= 2 {
        h ^= (p[i + 1] as u32) << 8;
    }
    if remaining >= 1 {
        h ^= p[i] as u32;
        h = h.wrapping_mul(0x5bd1_e995);
    }
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^ (h >> 15)
}

/// Reads the three paint attributes from an econ item view (gloves use these).
pub fn read_paint_attributes(iv: usize) -> Option<[AttributeState; 3]> {
    let count = memory::safe_read::<i32>(iv + 0x210)?;
    let data = memory::safe_read::<usize>(iv + 0x218)?;
    if count < 0 || count > 16384 || (count != 0 && data == 0) {
        return None;
    }
    let mut attributes = [AttributeState::default(); 3];
    for i in 0..count as usize {
        let entry = data + i * 0x48;
        let definition = memory::safe_read::<u16>(entry + 0x30)?;
        for (slot, wanted) in [6u16, 7, 8].iter().enumerate() {
            if definition == *wanted && !attributes[slot].present {
                let value = memory::safe_read::<f32>(entry + 0x34)?;
                attributes[slot] = AttributeState { value, present: true };
                break;
            }
        }
    }
    Some(attributes)
}

pub fn set_attribute(iv: usize, name: &str, value: f32) -> bool {
    let address = bindings().set_attribute;
    if address == 0 {
        return false;
    }
    let Ok(c_name) = std::ffi::CString::new(name) else {
        return false;
    };
    let f: unsafe extern "system" fn(usize, *const i8, f32) = unsafe { memory::as_fn(address) };
    unsafe { f(iv, c_name.as_ptr(), value) };
    true
}

pub fn remove_attribute(iv: usize, index: i32) -> bool {
    let address = bindings().remove_attribute;
    if address == 0 {
        return false;
    }
    let f: unsafe extern "system" fn(usize, i32) = unsafe { memory::as_fn(address) };
    unsafe { f(iv, index) };
    true
}

pub fn invalidate(iv: usize) {
    let address = bindings().invalidate;
    if address == 0 {
        return;
    }
    let f: unsafe extern "system" fn(usize) = unsafe { memory::as_fn(address) };
    unsafe { f(iv) };
}
