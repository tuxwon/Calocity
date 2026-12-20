//! Player and item glow through the glow property hooks.

use crate::interfaces::fnv1a_hash;
use crate::memory;
use crate::schema;
use crate::settings;

fn write_color(color: &settings::Color, out: *mut f32) {
    if out.is_null() {
        return;
    }
    let c = color.get();
    let values = [
        c[0] as f32 / 255.0,
        c[1] as f32 / 255.0,
        c[2] as f32 / 255.0,
        c[3] as f32 / 255.0,
    ];
    unsafe {
        for (i, value) in values.iter().enumerate() {
            *out.add(i) = *value;
        }
    }
}

pub fn player_is_glowing(owner_entity: usize, owner_hash: u32) -> bool {
    if owner_hash != fnv1a_hash("C_CSPlayerPawn") {
        return false;
    }
    let cfg = &settings::ESP.player.glow;
    if !cfg.enemy.enabled.get()
        && !cfg.enemy_ragdoll.enabled.get()
        && !cfg.team.enabled.get()
        && !cfg.team_ragdoll.enabled.get()
        && !cfg.local.enabled.get()
        && !cfg.local_ragdoll.enabled.get()
    {
        return false;
    }
    let local = crate::systems::local::get();
    let team = memory::safe_read::<i32>(owner_entity + schema!("C_BaseEntity", "m_iTeamNum"))
        .unwrap_or(0);
    let health = memory::safe_read::<i32>(owner_entity + schema!("C_BaseEntity", "m_iHealth"))
        .unwrap_or(0);
    let is_other_team = local.is_this_other_team(team);
    let is_local = owner_entity == local.view_pawn();
    if health <= 0 {
        if is_local {
            return cfg.local_ragdoll.enabled.get();
        }
        if is_other_team {
            return cfg.enemy_ragdoll.enabled.get();
        }
        return cfg.team_ragdoll.enabled.get();
    }
    if is_local && settings::MISC.camera.thirdperson.is_active() {
        return cfg.local.enabled.get();
    }
    if is_local {
        return false;
    }
    if is_other_team {
        cfg.enemy.enabled.get()
    } else {
        cfg.team.enabled.get()
    }
}

pub fn player_glow_color(owner_entity: usize, owner_hash: u32, out: *mut f32) -> bool {
    if owner_hash != fnv1a_hash("C_CSPlayerPawn") {
        return false;
    }
    let cfg = &settings::ESP.player.glow;
    let local = crate::systems::local::get();
    let team = memory::safe_read::<i32>(owner_entity + schema!("C_BaseEntity", "m_iTeamNum"))
        .unwrap_or(0);
    let health = memory::safe_read::<i32>(owner_entity + schema!("C_BaseEntity", "m_iHealth"))
        .unwrap_or(0);
    let is_other_team = local.is_this_other_team(team);
    let is_local = owner_entity == local.view_pawn();
    let target = if health <= 0 {
        if is_local {
            &cfg.local_ragdoll
        } else if is_other_team {
            &cfg.enemy_ragdoll
        } else {
            &cfg.team_ragdoll
        }
    } else if is_local {
        if settings::MISC.camera.thirdperson.is_active() {
            &cfg.local
        } else {
            return false;
        }
    } else if is_other_team {
        &cfg.enemy
    } else {
        &cfg.team
    };
    if !target.enabled.get() {
        return false;
    }
    write_color(&target.color, out);
    true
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

fn item_eligible(owner_entity: usize, owner_hash: u32) -> Option<(usize, &'static settings::GlowTarget)> {
    let cfg = &settings::ESP.item.glow;
    if !cfg.enabled.get() {
        return None;
    }
    let group = item_group(owner_hash)?;
    if !cfg.is_active(group) {
        return None;
    }
    let owner_handle = memory::safe_read::<u32>(
        owner_entity + schema!("C_BaseEntity", "m_hOwnerEntity"),
    )
    .unwrap_or(0);
    if owner_handle != 0 && owner_handle != u32::MAX {
        return None;
    }
    let node = memory::safe_read::<usize>(owner_entity + schema!("C_BaseEntity", "m_pGameSceneNode"))
        .unwrap_or(0);
    if node != 0 {
        let parent = memory::safe_read::<usize>(node + schema!("CGameSceneNode", "m_pParent"))
            .unwrap_or(0);
        if parent != 0 {
            return None;
        }
    }
    Some((group, cfg.group(group)))
}

pub fn item_is_glowing(owner_entity: usize, owner_hash: u32) -> bool {
    item_eligible(owner_entity, owner_hash)
        .map(|(_, target)| target.enabled.get())
        .unwrap_or(false)
}

pub fn item_glow_color(owner_entity: usize, owner_hash: u32, out: *mut f32) -> bool {
    let Some((_, target)) = item_eligible(owner_entity, owner_hash) else {
        return false;
    };
    if !target.enabled.get() {
        return false;
    }
    write_color(&target.color, out);
    true
}
