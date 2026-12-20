//! Skin, glove, knife and agent changer with persistence.

pub mod catalog;
pub mod cosmetics;

use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::sync::{Mutex, OnceLock};

use crate::memory;
use crate::schema;
use crate::settings::{self, AppliedSkin};
use crate::systems;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Category {
    Gun,
    Knife,
    Glove,
    Agent,
}

struct Def {
    def_index: i16,
    category: Category,
    model: &'static str,
}

const EXTRA_DEFS: &[Def] = &[
    Def { def_index: 500, category: Category::Knife, model: "weapons/models/knife/knife_bayonet/weapon_knife_bayonet.vmdl" },
    Def { def_index: 505, category: Category::Knife, model: "weapons/models/knife/knife_flip/weapon_knife_flip.vmdl" },
    Def { def_index: 507, category: Category::Knife, model: "weapons/models/knife/knife_karambit/weapon_knife_karambit.vmdl" },
    Def { def_index: 508, category: Category::Knife, model: "weapons/models/knife/knife_m9_bayonet/weapon_knife_m9_bayonet.vmdl" },
    Def { def_index: 509, category: Category::Knife, model: "weapons/models/knife/knife_huntsman/weapon_knife_huntsman.vmdl" },
    Def { def_index: 515, category: Category::Knife, model: "weapons/models/knife/knife_butterfly/weapon_knife_butterfly.vmdl" },
    Def { def_index: 5030, category: Category::Glove, model: "" },
    Def { def_index: 5031, category: Category::Glove, model: "" },
    Def { def_index: 5032, category: Category::Glove, model: "" },
    Def { def_index: 5033, category: Category::Glove, model: "" },
    Def { def_index: 5034, category: Category::Glove, model: "" },
    Def { def_index: 4619, category: Category::Agent, model: "agents/models/ctm_fbi/ctm_fbi_varianta.vmdl" },
    Def { def_index: 4620, category: Category::Agent, model: "agents/models/ctm_fbi/ctm_fbi_variantb.vmdl" },
    Def { def_index: 4621, category: Category::Agent, model: "agents/models/ctm_fbi/ctm_fbi_variantc.vmdl" },
    Def { def_index: 4622, category: Category::Agent, model: "agents/models/ctm_fbi/ctm_fbi_variantd.vmdl" },
    Def { def_index: 4623, category: Category::Agent, model: "agents/models/ctm_sas/ctm_sas_varianta.vmdl" },
    Def { def_index: 4624, category: Category::Agent, model: "agents/models/ctm_sas/ctm_sas_variantb.vmdl" },
    Def { def_index: 4625, category: Category::Agent, model: "agents/models/ctm_sas/ctm_sas_variantc.vmdl" },
    Def { def_index: 4626, category: Category::Agent, model: "agents/models/ctm_gign/ctm_gign_varianta.vmdl" },
    Def { def_index: 4627, category: Category::Agent, model: "agents/models/ctm_gign/ctm_gign_variantb.vmdl" },
    Def { def_index: 4628, category: Category::Agent, model: "agents/models/ctm_gsg9/ctm_gsg9_varianta.vmdl" },
    Def { def_index: 4629, category: Category::Agent, model: "agents/models/ctm_gsg9/ctm_gsg9_variantb.vmdl" },
    Def { def_index: 4630, category: Category::Agent, model: "agents/models/ctm_idf/ctm_idf_varianta.vmdl" },
    Def { def_index: 4631, category: Category::Agent, model: "agents/models/ctm_idf/ctm_idf_variantb.vmdl" },
    Def { def_index: 4632, category: Category::Agent, model: "agents/models/ctm_st6/ctm_st6_varianta.vmdl" },
    Def { def_index: 4633, category: Category::Agent, model: "agents/models/ctm_st6/ctm_st6_variantb.vmdl" },
    Def { def_index: 4634, category: Category::Agent, model: "agents/models/ctm_swat/ctm_swat_varianta.vmdl" },
    Def { def_index: 4711, category: Category::Agent, model: "agents/models/tm_phoenix/tm_phoenix_varianta.vmdl" },
    Def { def_index: 4712, category: Category::Agent, model: "agents/models/tm_phoenix/tm_phoenix_variantb.vmdl" },
    Def { def_index: 4713, category: Category::Agent, model: "agents/models/tm_phoenix/tm_phoenix_variantc.vmdl" },
    Def { def_index: 4714, category: Category::Agent, model: "agents/models/tm_phoenix/tm_phoenix_variantd.vmdl" },
    Def { def_index: 4715, category: Category::Agent, model: "agents/models/tm_pirate/tm_pirate_varianta.vmdl" },
    Def { def_index: 4716, category: Category::Agent, model: "agents/models/tm_pirate/tm_pirate_variantb.vmdl" },
    Def { def_index: 4717, category: Category::Agent, model: "agents/models/tm_pirate/tm_pirate_variantc.vmdl" },
    Def { def_index: 4718, category: Category::Agent, model: "agents/models/tm_professional/tm_professional_varianta.vmdl" },
    Def { def_index: 4719, category: Category::Agent, model: "agents/models/tm_professional/tm_professional_variantb.vmdl" },
    Def { def_index: 4720, category: Category::Agent, model: "agents/models/tm_professional/tm_professional_variantc.vmdl" },
    Def { def_index: 4721, category: Category::Agent, model: "agents/models/tm_separatist/tm_separatist_varianta.vmdl" },
    Def { def_index: 4722, category: Category::Agent, model: "agents/models/tm_separatist/tm_separatist_variantb.vmdl" },
    Def { def_index: 4723, category: Category::Agent, model: "agents/models/tm_jumpsuit/tm_jumpsuit_varianta.vmdl" },
];

fn find_def(def_index: i16) -> Option<Def> {
    if let Some(def) = EXTRA_DEFS.iter().find(|d| d.def_index == def_index) {
        return Some(Def { def_index, category: def.category, model: def.model });
    }
    if let Some(item) = catalog::WEAPONS.iter().find(|w| w.def_index == def_index) {
        return Some(Def {
            def_index,
            category: if item.is_knife {
                Category::Knife
            } else if item.is_glove {
                Category::Glove
            } else {
                Category::Gun
            },
            model: "",
        });
    }
    if (1..=70).contains(&def_index) {
        return Some(Def { def_index, category: Category::Gun, model: "" });
    }
    None
}

fn list() -> &'static Mutex<HashMap<u32, cosmetics::Tracked>> {
    static LIST: OnceLock<Mutex<HashMap<u32, cosmetics::Tracked>>> = OnceLock::new();
    LIST.get_or_init(|| Mutex::new(HashMap::new()))
}

fn tracked_pawn() -> &'static Mutex<usize> {
    static PAWN: OnceLock<Mutex<usize>> = OnceLock::new();
    PAWN.get_or_init(|| Mutex::new(0))
}

/// Knives keep their own tracked map. Sharing `list` with guns made the knife
/// pass clear gun state every frame.
fn knife_list() -> &'static Mutex<HashMap<u32, cosmetics::Tracked>> {
    static KNIVES: OnceLock<Mutex<HashMap<u32, cosmetics::Tracked>>> = OnceLock::new();
    KNIVES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn clear_tracked() {
    list().lock().unwrap_or_else(|e| e.into_inner()).clear();
    knife_list().lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn set_model(entity: usize, model: &str) {
    if model.is_empty() {
        return;
    }
    let address = systems::function("set_player_model");
    if address == 0 {
        return;
    }
    let Ok(c) = CString::new(model) else {
        return;
    };
    let f: unsafe extern "system" fn(usize, *const i8) = unsafe { memory::as_fn(address) };
    unsafe { f(entity, c.as_ptr()) };
}

fn save_path() -> std::path::PathBuf {
    std::env::temp_dir().join("calocity_changer.txt")
}

pub fn load() {
    let Ok(text) = std::fs::read_to_string(save_path()) else {
        return;
    };
    let mut skins = HashMap::new();
    let mut agents = (0i16, 0i16);
    for line in text.lines() {
        let parts: Vec<&str> = line.split(',').collect();
        match parts.first().copied() {
            Some("skin") if parts.len() >= 6 => {
                if let (Ok(def), Ok(paint), Ok(wear), Ok(seed), Ok(stattrak)) = (
                    parts[1].parse::<i16>(),
                    parts[2].parse::<i32>(),
                    parts[3].parse::<f32>(),
                    parts[4].parse::<i32>(),
                    parts[5].parse::<bool>(),
                ) {
                    skins.insert(
                        def,
                        AppliedSkin {
                            paint_kit_id: paint,
                            wear: wear.clamp(0.0, 1.0),
                            seed,
                            stattrak,
                        },
                    );
                }
            }
            Some("agents") if parts.len() >= 3 => {
                if let (Ok(ct), Ok(t)) = (parts[1].parse::<i16>(), parts[2].parse::<i16>()) {
                    agents = (ct, t);
                }
            }
            _ => {}
        }
    }
    if !skins.is_empty() {
        if let Ok(mut map) = settings::CHANGER.skins.lock() {
            *map = skins;
        }
    }
    if agents != (0, 0) {
        if let Ok(mut pair) = settings::CHANGER.agents.lock() {
            *pair = agents;
        }
        settings::CHANGER.ct_agent.set(agents.0 as i32);
        settings::CHANGER.t_agent.set(agents.1 as i32);
    }
}

pub fn save() {
    let mut out = String::new();
    if let Ok(skins) = settings::CHANGER.skins.lock() {
        for (def, skin) in skins.iter() {
            out.push_str(&format!(
                "skin,{},{},{},{},{}\n",
                def, skin.paint_kit_id, skin.wear, skin.seed, skin.stattrak
            ));
        }
    }
    if let Ok(agents) = settings::CHANGER.agents.lock() {
        out.push_str(&format!("agents,{},{}\n", agents.0, agents.1));
    }
    let _ = std::fs::write(save_path(), out);
}

/// Applies the stored skins through the economy item system when a level loads.
pub fn on_level_init() {
    static LOADED: OnceLock<()> = OnceLock::new();
    if LOADED.get().is_none() {
        load();
        let _ = LOADED.set(());
    }
    clear_tracked();
    *tracked_pawn().lock().unwrap_or_else(|e| e.into_inner()) = 0;
    gloves_reset();
    agents_reset();
}

pub fn on_frame_stage() {
    let local = systems::local::get();
    if !local.is_alive || local.pawn == 0 || local.controller == 0 {
        clear_tracked();
        *tracked_pawn().lock().unwrap_or_else(|e| e.into_inner()) = 0;
        gloves_reset();
        agents_reset();
        return;
    }
    if systems::local::is_in_cinematic() {
        return;
    }
    let pawn = local.pawn;
    {
        let mut tracked = tracked_pawn().lock().unwrap_or_else(|e| e.into_inner());
        if *tracked != pawn {
            clear_tracked();
            *tracked = pawn;
        }
    }
    guns::on_frame_stage(pawns::Local { pawn, controller: local.controller });
    knives::on_frame_stage(local.controller, pawn);
    gloves::on_frame_stage(pawn, local.controller, local.team);
    agents::on_frame_stage(pawn, local.team);
}

mod pawns {
    pub struct Local {
        pub pawn: usize,
        pub controller: usize,
    }
}

fn account_of(controller: usize) -> u32 {
    memory::safe_read::<u64>(
        controller + schema!("CBasePlayerController", "m_steamID"),
    )
    .unwrap_or(0) as u32
}

fn weapon_list(pawn: usize) -> Vec<u32> {
    let services = memory::safe_read::<usize>(
        pawn + schema!("C_BasePlayerPawn", "m_pWeaponServices"),
    )
    .unwrap_or(0);
    if services == 0 {
        return Vec::new();
    }
    let list = services + schema!("CPlayer_WeaponServices", "m_hMyWeapons");
    let count = memory::safe_read::<i32>(list).unwrap_or(0);
    let data = memory::safe_read::<usize>(list + 8).unwrap_or(0);
    if data == 0 || count <= 0 || count > 64 {
        return Vec::new();
    }
    (0..count as usize)
        .filter_map(|i| memory::safe_read::<u32>(data + i * 4))
        .collect()
}

/// Writes a paint kit onto an econ item view (kept for the public helper).
pub fn apply_skin(item_view: usize, skin: AppliedSkin) -> bool {
    if item_view == 0 || !cosmetics::ready(false) {
        return false;
    }
    cosmetics::set_attribute(item_view, "set item texture prefab", skin.paint_kit_id as f32)
        && cosmetics::set_attribute(item_view, "set item texture seed", skin.seed as f32)
        && cosmetics::set_attribute(item_view, "set item texture wear", skin.wear)
}

mod guns {
    use super::*;

    pub fn on_frame_stage(local: pawns::Local) {
        let account = account_of(local.controller);
        let handles = weapon_list(local.pawn);
        let selections = settings::CHANGER
            .skins
            .lock()
            .map(|map| map.clone())
            .unwrap_or_default();
        let mut owned = HashSet::new();
        let mut list = list().lock().unwrap_or_else(|e| e.into_inner());
        for handle in handles {
            let weapon = cosmetics::owned_weapon(local.pawn, handle);
            if weapon == 0 {
                continue;
            }
            let iv = weapon
                + schema!("C_EconEntity", "m_AttributeManager")
                + schema!("C_AttributeContainer", "m_Item");
            let index = memory::safe_read::<u16>(
                iv + schema!("C_EconItemView", "m_iItemDefinitionIndex"),
            )
            .unwrap_or(0) as i16;
            let Some(def) = find_def(index) else {
                continue;
            };
            if def.category != Category::Gun {
                continue;
            }
            owned.insert(handle);
            if let Some(cached) = list.get(&handle) {
                if cached.weapon != weapon {
                    list.remove(&handle);
                }
            }
            let Some(skin) = selections.get(&index).copied() else {
                if let Some(cached) = list.get(&handle) {
                    if cached.captured && cached.applied.is_some() && cosmetics::ready(false) {
                        let original = cached.saved.clone();
                        if cosmetics::write(weapon, iv, &original.item)
                            && cosmetics::refresh(
                                weapon,
                                iv,
                                local.pawn,
                                original.item.definition,
                                false,
                                &original.model,
                                Some(original.subclass),
                            )
                        {
                            list.remove(&handle);
                        }
                    }
                }
                continue;
            };
            if !cosmetics::ready(false)
                || memory::safe_read::<usize>(
                    weapon + schema!("C_BaseEntity", "m_pGameSceneNode"),
                )
                .unwrap_or(0)
                == 0
            {
                continue;
            }
            let entry = list.entry(handle).or_insert_with(|| cosmetics::Tracked {
                weapon,
                ..Default::default()
            });
            if !cosmetics::prepare(weapon, iv, entry) {
                continue;
            }
            let expected = cosmetics::desired(index as u16, handle, account, &skin);
            let current = cosmetics::read(weapon, iv);
            if entry.applied != Some(skin) || current != Some(expected) {
                if !cosmetics::write(weapon, iv, &expected)
                    || !cosmetics::refresh(
                        weapon,
                        iv,
                        local.pawn,
                        index as u16,
                        false,
                        "",
                        None,
                    )
                {
                    continue;
                }
                entry.applied = Some(skin);
            }
            cosmetics::sync_view_model(local.pawn, weapon, index as u16, false, "");
        }
        list.retain(|handle, _| owned.contains(handle));
    }
}

mod knives {
    use super::*;

    pub fn on_frame_stage(controller: usize, pawn: usize) {
        let account = account_of(controller);
        let handles = weapon_list(pawn);
        let selections = settings::CHANGER
            .skins
            .lock()
            .map(|map| map.clone())
            .unwrap_or_default();
        let mut selected: Option<(i16, AppliedSkin)> = None;
        for (index, skin) in selections.iter() {
            if matches!(find_def(*index), Some(def) if def.category == Category::Knife) {
                selected = Some((*index, *skin));
                break;
            }
        }
        let mut list = knife_list().lock().unwrap_or_else(|e| e.into_inner());
        for handle in handles {
            let weapon = cosmetics::owned_weapon(pawn, handle);
            if weapon == 0 {
                continue;
            }
            let iv = weapon
                + schema!("C_EconEntity", "m_AttributeManager")
                + schema!("C_AttributeContainer", "m_Item");
            let index = memory::safe_read::<u16>(
                iv + schema!("C_EconItemView", "m_iItemDefinitionIndex"),
            )
            .unwrap_or(0) as i16;
            let Some(def) = find_def(index) else {
                continue;
            };
            if def.category != Category::Knife {
                continue;
            }
            if let Some(cached) = list.get(&handle) {
                if cached.weapon != weapon {
                    list.remove(&handle);
                }
            }
            let Some((selected_index, skin)) = selected else {
                if let Some(cached) = list.get(&handle).cloned() {
                    if cached.applied.is_some() {
                        let original = cached.saved.clone();
                        if cosmetics::write(weapon, iv, &original.item)
                            && cosmetics::refresh(
                                weapon,
                                iv,
                                pawn,
                                original.item.definition,
                                false,
                                &original.model,
                                Some(original.subclass),
                            )
                        {
                            list.remove(&handle);
                        }
                    }
                }
                return;
            };
            let Some(selected_def) = find_def(selected_index) else {
                return;
            };
            if selected_def.model.is_empty()
                || !cosmetics::ready(true)
                || memory::safe_read::<usize>(
                    weapon + schema!("C_BaseEntity", "m_pGameSceneNode"),
                )
                .unwrap_or(0)
                == 0
            {
                return;
            }
            let entry = list.entry(handle).or_insert_with(|| cosmetics::Tracked {
                weapon,
                ..Default::default()
            });
            if !cosmetics::prepare(weapon, iv, entry) {
                return;
            }
            if entry.saved.model.is_empty() {
                entry.saved.model = def.model.to_owned();
            }
            if entry.saved.model.is_empty() {
                return;
            }
            let expected =
                cosmetics::desired(selected_index as u16, handle, account, &skin);
            let current = cosmetics::read(weapon, iv);
            let token = cosmetics::subclass_token(selected_index as u16);
            let current_token = memory::safe_read::<u32>(
                weapon + schema!("C_BaseEntity", "m_nSubclassID"),
            )
            .unwrap_or(0);
            if entry.applied != Some(skin) || current != Some(expected) || token != current_token
            {
                if !cosmetics::write(weapon, iv, &expected)
                    || !cosmetics::refresh(
                        weapon,
                        iv,
                        pawn,
                        selected_index as u16,
                        false,
                        selected_def.model,
                        Some(token),
                    )
                {
                    return;
                }
                entry.applied = Some(skin);
            }
            cosmetics::sync_view_model(
                pawn,
                weapon,
                selected_index as u16,
                false,
                selected_def.model,
            );
            return;
        }
        list.clear();
    }
}

mod gloves {
    use super::*;

    const FAUX_ITEM_ID: u64 = 0xf000_0000_0000_0010;
    const ATTR_NAMES: [&str; 3] = [
        "set item texture prefab",
        "set item texture seed",
        "set item texture wear",
    ];

    #[derive(Default)]
    struct Original {
        captured: bool,
        def_index: u16,
        item_id: u64,
        id_high: u32,
        id_low: u32,
        account: u32,
        restore_material: bool,
        initialized: bool,
        disallow_soc: bool,
        attributes: [cosmetics::AttributeState; 3],
    }

    #[derive(Default)]
    struct State {
        tracked_pawn: usize,
        overridden: bool,
        original: Original,
    }

    fn state() -> &'static Mutex<State> {
        static STATE: OnceLock<Mutex<State>> = OnceLock::new();
        STATE.get_or_init(|| Mutex::new(State::default()))
    }

    pub fn reset() {
        let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
        *state = State::default();
    }

    fn refresh(pawn: usize, iv: usize, team: i32) {
        cosmetics::invalidate(iv);
        let _ = memory::safe_write::<bool>(
            pawn + schema!("C_CSPlayerPawn", "m_bNeedToReApplyGloves"),
            &true,
        );
        let vfunc = memory::get_vfunc(pawn, 10);
        if vfunc != 0 {
            let f: unsafe extern "system" fn(usize, i32) = unsafe { memory::as_fn(vfunc) };
            unsafe { f(pawn, 1) };
        }
        let set_bodygroup = systems::function("set_bodygroup");
        if set_bodygroup != 0 {
            let f: unsafe extern "system" fn(usize, i32, u32) = unsafe { memory::as_fn(set_bodygroup) };
            unsafe {
                f(pawn, 0, 1);
                f(pawn, if team == 2 { 0 } else { 1 }, 1);
            }
        }
    }

    fn apply(pawn: usize, iv: usize, team: i32, def_index: u16, skin: &AppliedSkin, account: u32) {
        if !cosmetics::ready(false) {
            return;
        }
        let _ = memory::safe_write::<u16>(
            iv + schema!("C_EconItemView", "m_iItemDefinitionIndex"),
            &def_index,
        );
        let _ = memory::safe_write::<u64>(
            iv + schema!("C_EconItemView", "m_iItemID"),
            &FAUX_ITEM_ID,
        );
        let _ = memory::safe_write::<u32>(
            iv + schema!("C_EconItemView", "m_iItemIDHigh"),
            &((FAUX_ITEM_ID >> 32) as u32),
        );
        let _ = memory::safe_write::<u32>(
            iv + schema!("C_EconItemView", "m_iItemIDLow"),
            &(FAUX_ITEM_ID as u32),
        );
        let _ = memory::safe_write::<u32>(
            iv + schema!("C_EconItemView", "m_iAccountID"),
            &account,
        );
        let _ = memory::safe_write::<bool>(
            iv + schema!("C_EconItemView", "m_bRestoreCustomMaterialAfterPrecache"),
            &true,
        );
        let _ = memory::safe_write::<bool>(
            iv + schema!("C_EconItemView", "m_bInitialized"),
            &true,
        );
        let _ = memory::safe_write::<bool>(
            iv + schema!("C_EconItemView", "m_bDisallowSOC"),
            &true,
        );
        cosmetics::set_attribute(iv, ATTR_NAMES[0], skin.paint_kit_id as f32);
        cosmetics::set_attribute(iv, ATTR_NAMES[1], skin.seed as f32);
        cosmetics::set_attribute(iv, ATTR_NAMES[2], skin.wear);
        if let Ok(mut state) = state().lock() {
            state.overridden = true;
        }
        refresh(pawn, iv, team);
    }

    fn restore(pawn: usize, iv: usize, team: i32) {
        let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
        if !state.original.captured {
            return;
        }
        let original = &state.original;
        for (slot, name) in ATTR_NAMES.iter().enumerate() {
            if original.attributes[slot].present {
                cosmetics::set_attribute(iv, name, original.attributes[slot].value);
            } else {
                cosmetics::remove_attribute(iv, (slot + 6) as i32);
            }
        }
        let _ = memory::safe_write::<u16>(
            iv + schema!("C_EconItemView", "m_iItemDefinitionIndex"),
            &original.def_index,
        );
        let _ = memory::safe_write::<u64>(
            iv + schema!("C_EconItemView", "m_iItemID"),
            &original.item_id,
        );
        let _ = memory::safe_write::<u32>(
            iv + schema!("C_EconItemView", "m_iItemIDHigh"),
            &original.id_high,
        );
        let _ = memory::safe_write::<u32>(
            iv + schema!("C_EconItemView", "m_iItemIDLow"),
            &original.id_low,
        );
        let _ = memory::safe_write::<u32>(
            iv + schema!("C_EconItemView", "m_iAccountID"),
            &original.account,
        );
        let _ = memory::safe_write::<bool>(
            iv + schema!("C_EconItemView", "m_bRestoreCustomMaterialAfterPrecache"),
            &original.restore_material,
        );
        let _ = memory::safe_write::<bool>(
            iv + schema!("C_EconItemView", "m_bInitialized"),
            &original.initialized,
        );
        let _ = memory::safe_write::<bool>(
            iv + schema!("C_EconItemView", "m_bDisallowSOC"),
            &original.disallow_soc,
        );
        refresh(pawn, iv, team);
        *state = State { tracked_pawn: state.tracked_pawn, ..Default::default() };
    }

    pub fn on_frame_stage(pawn: usize, controller: usize, team: i32) {
        if team != 2 && team != 3 {
            return;
        }
        let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
        if state.tracked_pawn != pawn {
            *state = State::default();
            state.tracked_pawn = pawn;
        }
        let selected = settings::CHANGER
            .skins
            .lock()
            .map(|map| {
                map.iter()
                    .find(|(index, _)| {
                        matches!(find_def(**index), Some(def) if def.category == Category::Glove)
                    })
                    .map(|(index, skin)| (*index, *skin))
            })
            .unwrap_or(None);
        let iv = pawn + schema!("C_CSPlayerPawn", "m_EconGloves");
        let Some((def_index, skin)) = selected else {
            if state.overridden {
                drop(state);
                restore(pawn, iv, team);
            }
            return;
        };
        if !state.original.captured {
            let Some(attributes) = cosmetics::read_paint_attributes(iv) else {
                return;
            };
            let original = Original {
                captured: true,
                def_index: memory::safe_read::<u16>(
                    iv + schema!("C_EconItemView", "m_iItemDefinitionIndex"),
                )
                .unwrap_or(0),
                item_id: memory::safe_read::<u64>(
                    iv + schema!("C_EconItemView", "m_iItemID"),
                )
                .unwrap_or(0),
                id_high: memory::safe_read::<u32>(
                    iv + schema!("C_EconItemView", "m_iItemIDHigh"),
                )
                .unwrap_or(0),
                id_low: memory::safe_read::<u32>(
                    iv + schema!("C_EconItemView", "m_iItemIDLow"),
                )
                .unwrap_or(0),
                account: memory::safe_read::<u32>(
                    iv + schema!("C_EconItemView", "m_iAccountID"),
                )
                .unwrap_or(0),
                restore_material: memory::safe_read::<bool>(
                    iv + schema!("C_EconItemView", "m_bRestoreCustomMaterialAfterPrecache"),
                )
                .unwrap_or(false),
                initialized: memory::safe_read::<bool>(
                    iv + schema!("C_EconItemView", "m_bInitialized"),
                )
                .unwrap_or(false),
                disallow_soc: memory::safe_read::<bool>(
                    iv + schema!("C_EconItemView", "m_bDisallowSOC"),
                )
                .unwrap_or(false),
                attributes,
            };
            state.original = original;
        }
        let current_def = memory::safe_read::<u16>(
            iv + schema!("C_EconItemView", "m_iItemDefinitionIndex"),
        )
        .unwrap_or(0);
        let current_id = memory::safe_read::<u64>(
            iv + schema!("C_EconItemView", "m_iItemID"),
        )
        .unwrap_or(0);
        let needs_reapply = memory::safe_read::<bool>(
            pawn + schema!("C_CSPlayerPawn", "m_bNeedToReApplyGloves"),
        )
        .unwrap_or(false);
        let expected = [
            skin.paint_kit_id as f32,
            skin.seed as f32,
            skin.wear,
        ];
        let matches = cosmetics::read_paint_attributes(iv)
            .map(|attrs| {
                (0..3).all(|i| {
                    attrs[i].present
                        && attrs[i].value.to_bits() == expected[i].to_bits()
                })
            })
            .unwrap_or(false);
        if current_def == def_index as u16 && current_id == FAUX_ITEM_ID && matches && !needs_reapply
        {
            return;
        }
        let account = account_of(controller);
        drop(state);
        apply(pawn, iv, team, def_index as u16, &skin, account);
    }
}

fn gloves_reset() {
    gloves::reset();
}

mod agents {
    use super::*;

    #[derive(Default)]
    struct State {
        tracked_pawn: usize,
        tracked_team: i32,
        applied_def: i16,
        applied_handle: usize,
        overridden: bool,
        original_model: String,
    }

    fn agents_state() -> &'static Mutex<State> {
        static STATE: OnceLock<Mutex<State>> = OnceLock::new();
        STATE.get_or_init(|| Mutex::new(State::default()))
    }

    pub fn reset() {
        *agents_state().lock().unwrap_or_else(|e| e.into_inner()) = State::default();
    }

    fn cycle_weapon_owners(pawn: usize) {
        for handle in weapon_list(pawn) {
            let weapon = systems::entities::lookup(handle);
            if weapon == 0 {
                continue;
            }
            let offset = schema!("C_BaseEntity", "m_hOwnerEntity");
            if let Some(saved) = memory::safe_read::<u32>(weapon + offset) {
                let _ = memory::safe_write::<u32>(weapon + offset, &0xffff_ffff);
                let _ = memory::safe_write::<u32>(weapon + offset, &saved);
            }
        }
    }

    pub fn on_frame_stage(pawn: usize, team: i32) {
        let selected_def_index = {
            let agents = settings::CHANGER
                .agents
                .lock()
                .map(|pair| *pair)
                .unwrap_or((0, 0));
            if team == 3 {
                agents.0
            } else if team == 2 {
                agents.1
            } else {
                0
            }
        };
        let selected = if selected_def_index != 0 {
            find_def(selected_def_index).filter(|def| def.category == Category::Agent)
        } else {
            None
        };
        let node = memory::safe_read::<usize>(
            pawn + schema!("C_BaseEntity", "m_pGameSceneNode"),
        )
        .unwrap_or(0);
        if node == 0 {
            return;
        }
        let model_state = node + schema!("CSkeletonInstance", "m_modelState");
        let mut state = agents_state().lock().unwrap_or_else(|e| e.into_inner());
        if state.tracked_pawn != pawn {
            *state = State { tracked_pawn: pawn, ..Default::default() };
        }
        let Some(selected) = selected else {
            if state.overridden && !state.original_model.is_empty() {
                let model = state.original_model.clone();
                drop(state);
                set_model(pawn, &model);
                cycle_weapon_owners(pawn);
                *agents_state().lock().unwrap_or_else(|e| e.into_inner()) = State::default();
            }
            return;
        };
        if selected.model.is_empty() {
            return;
        }
        if !state.overridden && state.original_model.is_empty() {
            let name_ptr = memory::safe_read::<usize>(
                model_state + schema!("CModelState", "m_ModelName"),
            )
            .unwrap_or(0);
            if name_ptr != 0 {
                state.original_model =
                    memory::try_read_string(name_ptr, 512).unwrap_or_default();
            }
        }
        let current_handle = memory::safe_read::<usize>(
            model_state + schema!("CModelState", "m_hModel"),
        )
        .unwrap_or(0);
        if state.overridden
            && state.applied_def == selected.def_index
            && state.tracked_team == team
            && state.applied_handle != 0
            && current_handle == state.applied_handle
        {
            return;
        }
        if state.overridden && state.tracked_team != team {
            state.original_model.clear();
            state.overridden = false;
            let name_ptr = memory::safe_read::<usize>(
                model_state + schema!("CModelState", "m_ModelName"),
            )
            .unwrap_or(0);
            if name_ptr != 0 {
                state.original_model =
                    memory::try_read_string(name_ptr, 512).unwrap_or_default();
            }
        }
        drop(state);
        set_model(pawn, selected.model);
        let collision = pawn + schema!("C_BaseModelEntity", "m_Collision");
        let _ = memory::safe_write::<crate::math::Vector3>(
            collision + schema!("CCollisionProperty", "m_vecMins"),
            &crate::math::Vector3::new(-16.0, -16.0, 0.0),
        );
        let _ = memory::safe_write::<crate::math::Vector3>(
            collision + schema!("CCollisionProperty", "m_vecMaxs"),
            &crate::math::Vector3::new(16.0, 16.0, 72.0),
        );
        cycle_weapon_owners(pawn);
        let mut state = agents_state().lock().unwrap_or_else(|e| e.into_inner());
        state.applied_handle = memory::safe_read::<usize>(
            model_state + schema!("CModelState", "m_hModel"),
        )
        .unwrap_or(0);
        state.applied_def = selected.def_index;
        state.tracked_team = team;
        state.overridden = true;
    }
}

fn agents_reset() {
    agents::reset();
}
