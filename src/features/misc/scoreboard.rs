//! Scoreboard weapon icons injected into the game's Panorama UI.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::addresses;
use crate::memory;
use crate::schema;
use crate::settings;
use crate::systems::{self, entities, local};

const SETUP_SCRIPT: &str = r###"
(function () {
	if (typeof SClient !== "undefined") {
		SClient = undefined;
	}
	SClient = (function () {
		var handlers = {};
		return {
			register_handler: function (type, callback) { handlers[type] = callback; },
			receive: function (msg) {
				if (msg && handlers[msg.type]) handlers[msg.type](msg);
			}
		};
	})();
	SWeaponManager = (function () {
		function isValid(panel) {
			return panel && panel.IsValid();
		}
		function getScoreboard() {
			var root = $.GetContextPanel();
			if (!isValid(root)) return null;
			var scoreboard = root.id === "Scoreboard" ? root : root.FindChildTraverse("Scoreboard");
			return isValid(scoreboard) ? scoreboard : null;
		}
		function getRow(sb, xuid, account_id) {
			var keys = [xuid, account_id];
			var prefixes = ["player-", "id-", "id-player-", "player_"];
			for (var i = 0; i < keys.length; ++i) {
				if (!keys[i]) continue;
				for (var j = 0; j < prefixes.length; ++j) {
					var row = sb.FindChildTraverse(prefixes[j] + keys[i]);
					if (isValid(row)) return row;
				}
			}
			return null;
		}
		function getSize(w) {
			var t = w.type, p = w.path;
			if (t === 1) {
				if (p.indexOf("usp_silencer") !== -1) return "42px";
				if (p.indexOf("deagle")       !== -1) return "36px";
				if (p.indexOf("revolver")     !== -1) return "32px";
				if (p.indexOf("tec9")         !== -1) return "36px";
				if (p.indexOf("elite")        !== -1) return "32px";
				return "30px";
			}
			if (t === 2 || t === 3 || t === 4 || t === 5 || t === 6)
				return p.indexOf("mac10") !== -1 ? "30px" : "52px";
			if (t === 9) {
				if (p.indexOf("incgrenade")   !== -1 || p.indexOf("smokegrenade") !== -1) return "14px";
				if (p.indexOf("molotov")      !== -1 || p.indexOf("flashbang")    !== -1) return "16px";
				return "14px";
			}
			if (t === 7)  return "16px";
			if (t === 8)  return "22px";
			if (t === 11) return p.indexOf("healthshot") !== -1 ? "18px" : "14px";
			if (t === 0)  return "46px";
			return "16px";
		}
		function updateWeaponIcon(parent, w, active_path) {
			var id   = "wep_" + w.path.replace(/[^a-zA-Z0-9]/g, "_");
			var img  = parent.FindChildTraverse(id);
			if (!isValid(img)) {
				img = $.CreatePanel("Image", parent, id);
			}
			img.style.verticalAlign = "center";
			img.style.margin        = "0px 1px";
			img.scaling    = "stretch-aspect-preserve";
			var finalPath = w.path;
			if (finalPath.indexOf("file://") !== 0) {
				if (finalPath.indexOf("icons/equipment") === -1)
					finalPath = "icons/equipment/" + finalPath;
				if (finalPath.indexOf(".svg") === -1 && finalPath.indexOf(".vsvg") === -1)
					finalPath += ".svg";
				finalPath = "file://{images}/" + finalPath;
			}
			img.SetImage(finalPath);
			var sz           = getSize(w);
			img.style.height = "16px";
			img.style.width  = sz;
			img.style.opacity = (w.path === active_path) ? "1.0" : "0.35";
			img.style.visibility = "visible";
		}
		function updateNow(xuid, account_id, weapons, active_path) {
			var sb = getScoreboard();
			if (!sb) return;
			var row = getRow(sb, xuid, account_id);
			if (!row) return;
			var nameIcons = row.FindChildTraverse("id-sb-name__nameicons");
			if (!isValid(nameIcons)) return;
			var containerId = "custom-weapons-container-" + xuid;
			var container   = nameIcons.FindChildTraverse(containerId);
			if (!weapons || weapons.length === 0) {
				if (isValid(container)) container.style.visibility = "collapse";
				return;
			}
			if (!isValid(container)) {
				container = $.CreatePanel("Panel", nameIcons, containerId);
				container.AddClass("custom-weapons-container");
				container.style.flowChildren     = "right";
				container.style.height           = "20px";
				container.style.width            = "fit-children";
				container.style.padding          = "1px 4px";
				container.style.verticalAlign    = "center";
				container.style.marginLeft       = "3px";
				container.style.backgroundColor  = "rgba(0,0,0,0.35)";
				container.style.borderRadius     = "3px";
				container.style.border           = "1px solid rgba(255,255,255,0.18)";
			}
			// Scoreboard rows cache their paint commands. Keep panel identities stable:
			// deleting children while Panorama is updating that cache can leave native
			// panel references dangling until the next paint pass.
			var children = container.Children();
			for (var i = 0; i < children.length; ++i) {
				if (isValid(children[i])) children[i].style.visibility = "collapse";
			}
			var primary = [], pistols = [], equip = [];
			weapons.forEach(function (w) {
				if (w.type === 2 || w.type === 3 || w.type === 4 || w.type === 5 || w.type === 6)
					primary.push(w);
				else if (w.type === 1)
					pistols.push(w);
				else
					equip.push(w);
			});
			primary.concat(pistols).concat(equip).forEach(function (w) {
				updateWeaponIcon(container, w, active_path);
			});
			container.style.visibility = "visible";
		}
		return {
			update: function (xuid, account_id, weapons, active_path) {
				// RunScript already enters this panel's V8 context. Scheduling each
				// update additionally churns CUIEngine's native async-event queue.
				updateNow(xuid, account_id, weapons, active_path);
			},
			clear: function () {
				var sb = getScoreboard();
				if (!sb) return;
				var containers = sb.FindChildrenWithClassTraverse("custom-weapons-container");
				for (var i = 0; i < containers.length; ++i) {
					if (isValid(containers[i])) containers[i].style.visibility = "collapse";
				}
			}
		};
	})();
	SClient.register_handler("updateWeapons", function (msg) {
		if (msg && msg.content)
			SWeaponManager.update(msg.content.xuid, msg.content.account_id, msg.content.weapons, msg.content.active_path);
	});
	SClient.register_handler("clearWeapons", function (msg) {
		if (msg && msg.content)
			SWeaponManager.update(msg.content.xuid, msg.content.account_id, [], "");
	});
})();
"###;
const STEAM_ID_BASE: u64 = 76561197960265728;

#[derive(Clone, PartialEq, Eq)]
struct WeaponEntry {
    name: String,
    kind: i32,
}

#[derive(Clone, Default, PartialEq, Eq)]
struct PlayerState {
    active_name: String,
    weapons: Vec<WeaponEntry>,
}

struct State {
    injected: bool,
    open: bool,
    throttle: i32,
    init_throttle: i32,
    ui_engine: usize,
    panel: usize,
    cache: HashMap<u64, PlayerState>,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(State {
            injected: false,
            open: false,
            throttle: 0,
            init_throttle: 0,
            ui_engine: 0,
            panel: 0,
            cache: HashMap::new(),
        })
    })
}

fn unlocked() -> &'static AtomicBool {
    static FLAG: AtomicBool = AtomicBool::new(false);
    &FLAG
}

pub fn on_level_change() {
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    st.injected = false;
    st.open = false;
    st.throttle = 0;
    st.init_throttle = 0;
    st.ui_engine = 0;
    st.panel = 0;
    st.cache.clear();
}

fn hud_panel() -> usize {
    let base = addresses::globals::get().hud;
    if base == 0 {
        return 0;
    }
    let hud = memory::safe_read::<usize>(base).unwrap_or(0);
    if hud == 0 {
        return 0;
    }
    let panel = memory::safe_read::<usize>(hud + 0x8).unwrap_or(0);
    if panel == 0 {
        return 0;
    }
    let vtable = memory::safe_read::<usize>(panel).unwrap_or(0);
    if vtable != 0 && memory::safe_read::<usize>(vtable).unwrap_or(0) != 0 {
        panel
    } else {
        0
    }
}

fn get_ui_engine(panorama: usize) -> usize {
    let address = memory::get_vfunc(panorama, 13);
    if address == 0 {
        return 0;
    }
    let f: unsafe extern "system" fn(usize) -> usize = unsafe { memory::as_fn(address) };
    unsafe { f(panorama) }
}

fn run_script_inner(ui_engine: usize, panel: usize, script: &str) -> bool {
    let engine = ui_engine;
    let vtable = memory::safe_read::<usize>(engine).unwrap_or(0);
    if vtable == 0 {
        return false;
    }
    let function = memory::safe_read::<usize>(vtable + 77 * std::mem::size_of::<usize>())
        .unwrap_or(0);
    if function == 0 {
        return false;
    }
    let begin = addresses::modules::get().panorama;
    let end = begin + memory::get_module_size(begin);
    if function < begin || function >= end {
        return false;
    }
    let Ok(c_script) = std::ffi::CString::new(script) else {
        return false;
    };
    let origin = b"\0";
    let f: unsafe extern "system" fn(usize, usize, *const i8, *const i8, u64) =
        unsafe { memory::as_fn(function) };
    unsafe { f(engine, panel, c_script.as_ptr(), origin.as_ptr() as *const i8, 1) };
    true
}

fn run_script(script: &str) -> bool {
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if st.ui_engine == 0 || st.panel == 0 {
        return false;
    }
    let panorama = addresses::globals::get().panorama;
    if panorama == 0
        || get_ui_engine(panorama) != st.ui_engine
        || hud_panel() != st.panel
    {
        st.injected = false;
        st.ui_engine = 0;
        st.panel = 0;
        st.cache.clear();
        return false;
    }
    run_script_inner(st.ui_engine, st.panel, script)
}

fn try_initialize() {
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if st.injected {
        return;
    }
    let panorama = addresses::globals::get().panorama;
    if panorama == 0 {
        return;
    }
    let ui_engine = get_ui_engine(panorama);
    if ui_engine == 0 {
        return;
    }
    let panel = hud_panel();
    if panel == 0 {
        return;
    }
    st.ui_engine = ui_engine;
    st.panel = panel;
    let engine = ui_engine;
    drop(st);
    if run_script_inner(engine, panel, SETUP_SCRIPT) {
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        st.injected = true;
    }
}

fn read_weapon(weapon: usize) -> Option<WeaponEntry> {
    if weapon == 0 {
        return None;
    }
    let vdata = memory::safe_read::<usize>(
        weapon + schema!("C_BaseEntity", "m_nSubclassID") + 0x8,
    )?;
    if vdata == 0 {
        return None;
    }
    let name_ptr = memory::safe_read::<usize>(
        vdata + schema!("CCSWeaponBaseVData", "m_szName"),
    )?;
    if name_ptr == 0 {
        return None;
    }
    let name = memory::try_read_string(name_ptr, 64)?;
    let name = name.strip_prefix("weapon_")?.to_owned();
    let kind = memory::safe_read::<u32>(
        vdata + schema!("CCSWeaponBaseVData", "m_WeaponType"),
    )?;
    if kind == 0 {
        return None;
    }
    Some(WeaponEntry { name, kind: kind as i32 })
}

fn send_clear(steamid: u64) -> bool {
    let account = steamid.saturating_sub(STEAM_ID_BASE);
    let script = format!(
        "if(typeof(SClient)!=='undefined'){{SClient.receive({{type:\"clearWeapons\",content:{{xuid:\"{steamid}\",account_id:\"{account}\"}}}});}}"
    );
    run_script(&script)
}

fn send_player_weapons(controller: usize, items: &[entities::Cached]) {
    if controller == 0 {
        return;
    }
    let Some(steamid) = memory::safe_read::<u64>(
        controller + schema!("CBasePlayerController", "m_steamID"),
    ) else {
        return;
    };
    if steamid < STEAM_ID_BASE {
        return;
    }
    let pawn_handle = memory::safe_read::<u32>(
        controller + schema!("CBasePlayerController", "m_hPawn"),
    )
    .unwrap_or(0);
    if pawn_handle == 0 {
        return;
    }
    let pawn = entities::lookup(pawn_handle);
    let mut current = PlayerState::default();
    if pawn != 0 {
        let health = memory::safe_read::<i32>(pawn + schema!("C_BaseEntity", "m_iHealth"))
            .unwrap_or(0);
        if health > 0 {
            let services = memory::safe_read::<usize>(
                pawn + schema!("C_BasePlayerPawn", "m_pWeaponServices"),
            )
            .unwrap_or(0);
            if services != 0 {
                let handle = memory::safe_read::<u32>(
                    services + schema!("CPlayer_WeaponServices", "m_hActiveWeapon"),
                )
                .unwrap_or(0);
                guard_open();
                let active = if handle != 0 { entities::lookup(handle) } else { 0 };
                if let Some(entry) = read_weapon(active) {
                    current.active_name = entry.name;
                }
            }
            for item in items {
                if item.pointer == 0 {
                    continue;
                }
                let owner = memory::safe_read::<u32>(
                    item.pointer + schema!("C_BaseEntity", "m_hOwnerEntity"),
                )
                .unwrap_or(0);
                if owner == 0 || entities::lookup(owner) != pawn {
                    continue;
                }
                if let Some(entry) = read_weapon(item.pointer) {
                    current.weapons.push(entry);
                }
            }
        }
    }
    {
        let st = state().lock().unwrap_or_else(|e| e.into_inner());
        if st.cache.get(&steamid) == Some(&current) {
            return;
        }
    }
    if current.weapons.is_empty() {
        if send_clear(steamid) {
            state().lock().unwrap_or_else(|e| e.into_inner()).cache.insert(steamid, current);
        }
        return;
    }
    current.weapons.sort_by_key(|w| {
        if (2..=6).contains(&w.kind) {
            0
        } else if w.kind == 1 {
            1
        } else {
            2
        }
    });
    let mut json = String::from("[");
    for (i, weapon) in current.weapons.iter().enumerate() {
        json.push_str(&format!("{{path:\"{}\",type:{}}}", weapon.name, weapon.kind));
        if i + 1 < current.weapons.len() {
            json.push(',');
        }
    }
    json.push(']');
    let account = steamid - STEAM_ID_BASE;
    let script = format!(
        "if(typeof(SClient)!=='undefined'){{SClient.receive({{type:\"updateWeapons\",content:{{xuid:\"{steamid}\",account_id:\"{account}\",weapons:{json},active_path:\"{}\"}}}});}}",
        current.active_name
    );
    if run_script(&script) {
        state().lock().unwrap_or_else(|e| e.into_inner()).cache.insert(steamid, current);
    }
}

fn guard_open() {
    unlocked().store(true, Ordering::Relaxed);
}

fn clear_all() {
    let st = state().lock().unwrap_or_else(|e| e.into_inner());
    if !st.injected {
        return;
    }
    drop(st);
    let _ = run_script("if(typeof(SWeaponManager)!=='undefined'){SWeaponManager.clear();}");
    state().lock().unwrap_or_else(|e| e.into_inner()).cache.clear();
}

fn tab_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    (unsafe { GetAsyncKeyState(0x09) } as u16 & 0x8000) != 0
}

pub fn on_frame_stage() {
    if !settings::MISC.scoreboard_weapons.enabled.get() {
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        let injected = st.injected;
        st.open = false;
        st.cache.clear();
        drop(st);
        if injected {
            clear_all();
            let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
            st.injected = false;
        }
        return;
    }
    let snapshot = local::get();
    if !snapshot.is_valid() {
        return;
    }
    let open = tab_down();
    {
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        if !open {
            let was_open = st.open;
            let injected = st.injected;
            st.open = false;
            drop(st);
            if was_open && injected {
                clear_all();
            }
            return;
        }
        if !st.open {
            st.open = true;
            st.cache.clear();
            st.throttle = 0;
            drop(st);
            try_initialize();
        }
    }
    {
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        if !st.injected {
            st.init_throttle += 1;
            let retry = st.init_throttle % 30 == 0;
            drop(st);
            if retry {
                try_initialize();
            }
            if !state().lock().unwrap_or_else(|e| e.into_inner()).injected {
                return;
            }
        }
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        st.throttle += 1;
        if st.throttle % 8 != 0 {
            return;
        }
        if st.throttle % 64 == 0 {
            st.cache.clear();
        }
    }
    let players = entities::by_type(entities::EntityType::Player);
    let items = entities::by_type(entities::EntityType::Item);
    for player in players {
        if player.pointer != 0 {
            send_player_weapons(player.pointer, &items);
        }
    }
    let _ = systems::cur_time();
}
