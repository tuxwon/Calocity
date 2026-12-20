//! Player, viewmodel and item chams through the scene primitive hooks.

use std::sync::{Mutex, OnceLock};

use crate::interfaces::fnv1a_hash;
use crate::memory;
use crate::schema;
use crate::settings;
use crate::systems::materials::{self, CloneType};

pub type OriginalFn = unsafe extern "system" fn(usize, usize, usize, usize);

const PRIMITIVE_SIZE: usize = 0x70;
const MATERIAL_OFFSET: usize = 0x20;
const MATERIAL_COPY_OFFSET: usize = 0x28;
const COLOR_OFFSET: usize = 0x50;
const DRAW_ORDER_OFFSET: usize = 0x58;
const FLAGS_OFFSET: usize = 0x62;
const DRAW_LAST: u16 = 0x8;
const MAX_OVERLAY_MATERIALS: usize = 16;

fn overlay_materials() -> &'static Mutex<Vec<usize>> {
    static OVERLAY: OnceLock<Mutex<Vec<usize>>> = OnceLock::new();
    OVERLAY.get_or_init(|| Mutex::new(Vec::with_capacity(MAX_OVERLAY_MATERIALS)))
}

fn add_overlay_material(material: usize) {
    if material == 0 {
        return;
    }
    let mut list = overlay_materials().lock().unwrap_or_else(|e| e.into_inner());
    if list.contains(&material) || list.len() >= MAX_OVERLAY_MATERIALS {
        return;
    }
    list.push(material);
}

/// Drops overlay material references from the previous level so stale
/// material pointers are never matched against new primitives.
pub fn on_level_init() {
    overlay_materials().lock().unwrap_or_else(|e| e.into_inner()).clear();
}

#[derive(Clone, Copy, Default)]
struct PrimitiveBuffer {
    fixed_data: usize,
    fixed_capacity: i32,
    fixed_count: i32,
    overflow_count: i32,
    reserved: u32,
    overflow_data: usize,
    overflow_capacity: i32,
    overflow_flags: u32,
}

impl PrimitiveBuffer {
    fn count(&self) -> i32 {
        if self.fixed_count < 0
            || self.overflow_count < 0
            || self.fixed_capacity < 0
            || self.overflow_capacity < 0
            || self.fixed_count > self.fixed_capacity
            || self.overflow_count > self.overflow_capacity
            || (self.fixed_count != 0 && self.fixed_data == 0)
            || (self.overflow_count != 0 && self.overflow_data == 0)
        {
            return -1;
        }
        let total = self.fixed_count.saturating_add(self.overflow_count);
        if total > 1 << 20 {
            return -1;
        }
        total
    }
    fn at(&self, index: i32) -> usize {
        if index < 0 || index >= self.count() {
            return 0;
        }
        if index < self.fixed_count {
            self.fixed_data + index as usize * PRIMITIVE_SIZE
        } else {
            self.overflow_data + (index - self.fixed_count) as usize * PRIMITIVE_SIZE
        }
    }
}

fn read_buffer(address: usize) -> Option<PrimitiveBuffer> {
    if address == 0 {
        return None;
    }
    let buffer = memory::safe_read::<PrimitiveBuffer>(address)?;
    (buffer.count() >= 0).then_some(buffer)
}

fn replace_primitive(primitive: usize, material: usize, color: &settings::Color) {
    if primitive == 0 || material == 0 {
        return;
    }
    let c = color.get();
    let packed = (c[0] as u32) | ((c[1] as u32) << 8) | ((c[2] as u32) << 16) | ((c[3] as u32) << 24);
    let _ = memory::safe_write::<usize>(primitive + MATERIAL_OFFSET, &material);
    let _ = memory::safe_write::<usize>(primitive + MATERIAL_COPY_OFFSET, &material);
    let _ = memory::safe_write::<u32>(primitive + COLOR_OFFSET, &packed);
}

fn apply_layer(
    primitive_buffer: usize,
    original: OriginalFn,
    a1: usize,
    scene_object: usize,
    scene_view: usize,
    color: &settings::Color,
    material_id: i32,
) {
    let before = read_buffer(primitive_buffer).map(|b| b.count()).unwrap_or(-1);
    unsafe { original(a1, scene_object, scene_view, primitive_buffer) };
    let after = match read_buffer(primitive_buffer) {
        Some(after) => after,
        None => return,
    };
    let new_count = after.count();
    if before < 0 || before >= new_count {
        return;
    }
    let material = materials::find(material_id);
    if material == 0 {
        return;
    }
    for i in before..new_count {
        replace_primitive(after.at(i), material, color);
    }
}

fn apply_overlay(
    primitive_buffer: usize,
    original: OriginalFn,
    a1: usize,
    scene_object: usize,
    scene_view: usize,
    color: &settings::Color,
    material_id: i32,
) {
    let material = materials::find(material_id);
    if material == 0 {
        return;
    }
    let before = read_buffer(primitive_buffer).map(|b| b.count()).unwrap_or(-1);
    unsafe { original(a1, scene_object, scene_view, primitive_buffer) };
    let after = match read_buffer(primitive_buffer) {
        Some(after) => after,
        None => return,
    };
    let new_count = after.count();
    if before < 0 || before >= new_count {
        return;
    }
    for i in before..new_count {
        replace_primitive(after.at(i), material, color);
    }
    add_overlay_material(material);
}

fn apply_clone(
    primitive_buffer: usize,
    original: OriginalFn,
    a1: usize,
    scene_object: usize,
    scene_view: usize,
    clone_type: CloneType,
) {
    let before = read_buffer(primitive_buffer).map(|b| b.count()).unwrap_or(-1);
    unsafe { original(a1, scene_object, scene_view, primitive_buffer) };
    let after = match read_buffer(primitive_buffer) {
        Some(after) => after,
        None => return,
    };
    let new_count = after.count();
    if before < 0 || before >= new_count {
        return;
    }
    for i in before..new_count {
        let primitive = after.at(i);
        if primitive == 0 {
            continue;
        }
        let Some(original_material) = memory::safe_read::<usize>(primitive + MATERIAL_OFFSET) else {
            continue;
        };
        if original_material == 0 {
            continue;
        }
        let clone = materials::get_or_create_clone(original_material, clone_type);
        if clone == 0 {
            continue;
        }
        let _ = memory::safe_write::<usize>(primitive + MATERIAL_OFFSET, &clone);
        let _ = memory::safe_write::<usize>(primitive + MATERIAL_COPY_OFFSET, &clone);
    }
}

fn apply_config(
    cfg: &settings::ChamsConfig,
    primitive_buffer: usize,
    original: OriginalFn,
    a1: usize,
    scene_object: usize,
    scene_view: usize,
    force_original: bool,
) {
    if cfg.secondary.enabled.get() {
        apply_layer(
            primitive_buffer,
            original,
            a1,
            scene_object,
            scene_view,
            &cfg.secondary.color,
            cfg.secondary.material.get(),
        );
    }
    if cfg.primary.enabled.get() {
        apply_layer(
            primitive_buffer,
            original,
            a1,
            scene_object,
            scene_view,
            &cfg.primary.color,
            cfg.primary.material.get(),
        );
    }
    if !cfg.primary.enabled.get()
        && !cfg.secondary.enabled.get()
        && (cfg.overlay.enabled.get() || force_original)
    {
        unsafe { original(a1, scene_object, scene_view, primitive_buffer) };
    }
    if cfg.overlay.enabled.get() {
        apply_overlay(
            primitive_buffer,
            original,
            a1,
            scene_object,
            scene_view,
            &cfg.overlay.color,
            cfg.overlay.material.get(),
        );
    }
}

fn clear_scene_flag(scene_object: usize) {
    if scene_object == 0 {
        return;
    }
    if let Some(flags) = memory::safe_read::<u8>(scene_object + 0x78) {
        let _ = memory::safe_write::<u8>(scene_object + 0x78, &(flags & !(1 << 3)));
    }
}

fn is_local_attachment(owner_entity: usize, view_pawn: usize) -> bool {
    if view_pawn == 0 || owner_entity == 0 {
        return false;
    }
    let node = memory::safe_read::<usize>(owner_entity + schema!("C_BaseEntity", "m_pGameSceneNode"))
        .unwrap_or(0);
    if node == 0 {
        return false;
    }
    let parent = memory::safe_read::<usize>(node + schema!("CGameSceneNode", "m_pParent")).unwrap_or(0);
    if parent == 0 {
        return false;
    }
    let parent_owner =
        memory::safe_read::<usize>(parent + schema!("CGameSceneNode", "m_pOwner")).unwrap_or(0);
    parent_owner == view_pawn
}

pub fn on_generate_primitives(
    owner_entity: usize,
    owner_hash: u32,
    scene_object: usize,
    primitive_buffer: usize,
    original: OriginalFn,
    a1: usize,
    scene_view: usize,
) -> bool {
    let is_player = owner_hash == fnv1a_hash("C_CSPlayerPawn");
    let is_arms = owner_hash == fnv1a_hash("C_CS2HudModelArms");
    let is_weapon = owner_hash == fnv1a_hash("C_CS2HudModelWeapon");
    let esp = &settings::ESP;
    if !is_player && !is_arms && !is_weapon {
        if !esp.viewmodel.weapon.enabled.get() {
            return false;
        }
        let local = crate::systems::local::get();
        let view_pawn = local.view_pawn();
        if !settings::MISC.camera.thirdperson.is_active()
            || !is_local_attachment(owner_entity, view_pawn)
        {
            return false;
        }
        apply_config(
            &esp.viewmodel.weapon,
            primitive_buffer,
            original,
            a1,
            scene_object,
            scene_view,
            false,
        );
        return true;
    }
    if is_arms || is_weapon {
        let cfg = if is_arms {
            &esp.viewmodel.arms
        } else {
            &esp.viewmodel.weapon
        };
        if !cfg.enabled.get() {
            return false;
        }
        apply_config(cfg, primitive_buffer, original, a1, scene_object, scene_view, false);
        return true;
    }
    let local = crate::systems::local::get();
    let chams = &esp.player.chams;
    let team = memory::safe_read::<i32>(owner_entity + schema!("C_BaseEntity", "m_iTeamNum"))
        .unwrap_or(0);
    let health = memory::safe_read::<i32>(owner_entity + schema!("C_BaseEntity", "m_iHealth"))
        .unwrap_or(0);
    let is_other_team = local.is_this_other_team(team);
    let is_local = owner_entity == local.view_pawn();
    let target = if health <= 0 {
        if is_local {
            &chams.local_ragdoll
        } else if is_other_team {
            &chams.enemy_ragdoll
        } else {
            &chams.team_ragdoll
        }
    } else if is_local {
        &chams.local
    } else if is_other_team {
        &chams.enemy
    } else {
        &chams.team
    };
    if !target.enabled.get()
        || (!target.primary.enabled.get()
            && !target.secondary.enabled.get()
            && !target.overlay.enabled.get())
    {
        return false;
    }
    clear_scene_flag(scene_object);
    if is_local {
        let local_alpha = &esp.local_alpha;
        let scoped = memory::safe_read::<bool>(
            owner_entity + schema!("C_CSPlayerPawn", "m_bIsScoped"),
        )
        .unwrap_or(false);
        let alpha_changed = local_alpha.enabled.get()
            && (!local_alpha.only_scoped.get() || scoped);
        if alpha_changed {
            apply_clone(
                primitive_buffer,
                original,
                a1,
                scene_object,
                scene_view,
                CloneType::Translucent,
            );
            if target.overlay.enabled.get() {
                apply_overlay(
                    primitive_buffer,
                    original,
                    a1,
                    scene_object,
                    scene_view,
                    &target.overlay.color,
                    target.overlay.material.get(),
                );
            }
        } else {
            apply_config(target, primitive_buffer, original, a1, scene_object, scene_view, false);
        }
        return true;
    }
    apply_config(target, primitive_buffer, original, a1, scene_object, scene_view, false);
    true
}

/// Stable-partitions overlay primitives to the end of the sorted list.
pub fn on_sort_primitives(entries: usize, count: u32) {
    if entries == 0 || count == 0 || count > (1 << 20) {
        return;
    }
    let total = count as usize;
    if total <= 1 {
        return;
    }
    // Hold the overlay set once for the whole pass instead of locking per
    // primitive (this runs on every scene sort).
    let overlay_set = overlay_materials().lock().unwrap_or_else(|e| e.into_inner());
    if overlay_set.is_empty() {
        return;
    }
    let mut normal = Vec::with_capacity(total);
    let mut overlay = Vec::new();
    for i in 0..total {
        let primitive = entries + i * PRIMITIVE_SIZE;
        let Some(material) = memory::safe_read::<usize>(primitive + MATERIAL_OFFSET) else {
            return;
        };
        let Some(bytes) = memory::safe_read::<[u8; PRIMITIVE_SIZE]>(primitive) else {
            return;
        };
        if overlay_set.contains(&material) {
            overlay.push(bytes);
        } else {
            normal.push(bytes);
        }
    }
    drop(overlay_set);
    if overlay.is_empty() || overlay.len() == total {
        return;
    }
    normal.extend(overlay);
    for (i, primitive) in normal.iter().enumerate() {
        let _ = memory::safe_write(entries + i * PRIMITIVE_SIZE, primitive);
    }
}

fn item_group(schema_hash: u32) -> Option<usize> {
    const GROUPS: [&[&str]; 6] = [
        &[
            "C_DEagle", "C_WeaponElite", "C_WeaponFiveSeven", "C_WeaponGlock",
            "C_WeaponHKP2000", "C_WeaponUSPSilencer", "C_WeaponP250", "C_WeaponCZ75a",
            "C_WeaponTec9", "C_WeaponRevolver",
        ],
        &[
            "C_WeaponMAC10", "C_WeaponMP5SD", "C_WeaponMP7", "C_WeaponMP9",
            "C_WeaponBizon", "C_WeaponP90", "C_WeaponUMP45",
        ],
        &[
            "C_AK47", "C_WeaponM4A1", "C_WeaponM4A1Silencer", "C_WeaponAug",
            "C_WeaponFamas", "C_WeaponGalilAR", "C_WeaponSG556",
        ],
        &[
            "C_WeaponNOVA", "C_WeaponSawedoff", "C_WeaponXM1014", "C_WeaponMag7",
        ],
        &[
            "C_WeaponAWP", "C_WeaponG3SG1", "C_WeaponSCAR20", "C_WeaponSSG08",
            "C_WeaponM249", "C_WeaponNegev",
        ],
        &[
            "C_HEGrenade", "C_Flashbang", "C_SmokeGrenade", "C_MolotovGrenade",
            "C_IncendiaryGrenade", "C_DecoyGrenade", "C_C4", "C_WeaponTaser",
            "C_Item_Healthshot", "C_Knife",
        ],
    ];
    for (index, names) in GROUPS.iter().enumerate() {
        if names.iter().any(|name| fnv1a_hash(name) == schema_hash) {
            return Some(index);
        }
    }
    None
}

pub fn on_item_generate_primitives(
    owner_entity: usize,
    owner_hash: u32,
    scene_object: usize,
    primitive_buffer: usize,
    original: OriginalFn,
    a1: usize,
    scene_view: usize,
) -> bool {
    let cfg_all = &settings::ESP.item.chams;
    if !cfg_all.enabled.get() {
        return false;
    }
    let Some(group) = item_group(owner_hash) else {
        return false;
    };
    if !cfg_all.is_active(group) {
        return false;
    }
    let owner_handle = memory::safe_read::<u32>(
        owner_entity + schema!("C_BaseEntity", "m_hOwnerEntity"),
    )
    .unwrap_or(0);
    if owner_handle != 0 && owner_handle != u32::MAX {
        return false;
    }
    let node = memory::safe_read::<usize>(owner_entity + schema!("C_BaseEntity", "m_pGameSceneNode"))
        .unwrap_or(0);
    if node != 0 {
        let parent = memory::safe_read::<usize>(node + schema!("CGameSceneNode", "m_pParent"))
            .unwrap_or(0);
        if parent != 0 {
            return false;
        }
    }
    let cfg = cfg_all.group(group);
    if !cfg.enabled.get() || (!cfg.primary.enabled.get() && !cfg.secondary.enabled.get()) {
        return false;
    }
    clear_scene_flag(scene_object);
    if cfg.secondary.enabled.get() {
        apply_layer(
            primitive_buffer,
            original,
            a1,
            scene_object,
            scene_view,
            &cfg.secondary.color,
            cfg.secondary.material.get(),
        );
    }
    if cfg.primary.enabled.get() {
        apply_layer(
            primitive_buffer,
            original,
            a1,
            scene_object,
            scene_view,
            &cfg.primary.color,
            cfg.primary.material.get(),
        );
    }
    true
}
