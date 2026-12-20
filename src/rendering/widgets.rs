//! Always-on overlay widgets: watermark and keybind list.

use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};

use crate::math::Vector2;
use crate::memory;
use crate::schema;
use crate::settings;
use crate::systems::local;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

use super::theme;
use super::xdraw;

#[allow(dead_code)]
struct SystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

pub fn draw() {
    let wm = &settings::MISC.watermark;
    if wm.enabled.get() {
        watermark();
    }
    keybinds();
}

fn smooth(slot: &AtomicU32, target: f32, rate: f32) -> f32 {
    let mut current = f32::from_bits(slot.load(Ordering::Relaxed));
    if current == 0.0 {
        current = target;
    }
    current += (target - current) * (rate * xdraw::delta_time()).min(1.0);
    slot.store(current.to_bits(), Ordering::Relaxed);
    current
}

fn watermark() {
    let wm = &settings::MISC.watermark;
    let (sw, _) = xdraw::viewport_size();
    let framerate = xdraw::framerate();
    let local = local::get();
    let mut st = SystemTime {
        year: 0,
        month: 0,
        day_of_week: 0,
        day: 0,
        hour: 0,
        minute: 0,
        second: 0,
        milliseconds: 0,
    };
    unsafe { GetLocalTime(&mut st as *mut SystemTime as *mut _) };
    let time_buf = format!("{:02}:{:02}", st.hour, st.minute);

    static SMOOTHED_FPS: AtomicU32 = AtomicU32::new(0);
    let fps_val = format!("{:.0}", smooth(&SMOOTHED_FPS, framerate, 2.0));

    let mut ping = 0u32;
    if local.is_alive && local.controller != 0 && crate::systems::entities::exists(local.controller) {
        ping = memory::safe_read::<u32>(
            local.controller + schema!("CCSPlayerController", "m_iPing"),
        )
        .unwrap_or(0);
    }
    let ping_val = format!("{ping}");

    let map_name = map_name();
    let has_map = wm.show_map.get() && !map_name.is_empty();

    // Measure the server tickrate from the network client's server tick and
    // the global curtime so the watermark shows the actual server rate.
    static LAST_SERVER_TICK: AtomicI32 = AtomicI32::new(0);
    static LAST_CURTIME: AtomicU32 = AtomicU32::new(0);
    static MEASURED_TICKRATE: AtomicI32 = AtomicI32::new(0);
    let server_tick = network_server_tick();
    let curtime = crate::systems::cur_time();
    let last_tick = LAST_SERVER_TICK.load(Ordering::Relaxed);
    let last_curtime = f32::from_bits(LAST_CURTIME.load(Ordering::Relaxed));
    if local.controller != 0 && server_tick > 0 {
        if last_tick > 0 && curtime - last_curtime >= 2.0 {
            let tick_delta = server_tick - last_tick;
            let time_delta = curtime - last_curtime;
            if tick_delta > 0 && time_delta > 0.5 {
                let rate = (tick_delta as f32 / time_delta).round() as i32;
                if (16..=256).contains(&rate) {
                    MEASURED_TICKRATE.store(rate, Ordering::Relaxed);
                }
            }
            LAST_SERVER_TICK.store(server_tick, Ordering::Relaxed);
            LAST_CURTIME.store(curtime.to_bits(), Ordering::Relaxed);
        } else if last_tick == 0 {
            LAST_SERVER_TICK.store(server_tick, Ordering::Relaxed);
            LAST_CURTIME.store(curtime.to_bits(), Ordering::Relaxed);
        }
    } else if local.controller == 0 {
        LAST_SERVER_TICK.store(0, Ordering::Relaxed);
        LAST_CURTIME.store(0, Ordering::Relaxed);
        MEASURED_TICKRATE.store(0, Ordering::Relaxed);
    }
    let measured_tickrate = MEASURED_TICKRATE.load(Ordering::Relaxed);
    let has_tick = wm.show_tick.get() && local.controller != 0 && measured_tickrate > 0;

    let has_velocity = wm.show_velocity.get() && local.is_alive && local.pawn != 0;
    static SMOOTHED_VELOCITY: AtomicU32 = AtomicU32::new(0);
    let vel_val = if has_velocity {
        let velocity = memory::safe_read::<crate::math::Vector3>(
            local.pawn + schema!("C_BaseEntity", "m_vecAbsVelocity"),
        )
        .unwrap_or_default();
        let speed = Vector2::new(velocity.x, velocity.y).length();
        format!("{:.0}", smooth(&SMOOTHED_VELOCITY, speed, 8.0))
    } else {
        SMOOTHED_VELOCITY.store(0, Ordering::Relaxed);
        String::new()
    };

    let mut segments: Vec<String> = vec![theme::BRAND.to_owned()];
    if wm.show_user.get() {
        segments.push(theme::AUTHOR.to_owned());
    }
    if has_map {
        segments.push(map_name);
    }
    if wm.show_ping.get() {
        segments.push(format!("{ping_val} ms"));
    }
    if has_velocity {
        segments.push(format!("{vel_val} u/s"));
    }
    if wm.show_fps.get() {
        segments.push(format!("{fps_val} fps"));
    }
    if has_tick {
        segments.push(format!("{measured_tickrate} tick"));
    }
    if wm.show_time.get() {
        segments.push(time_buf);
    }

    let w = theme::watermark_width(&segments).min(sw as f32 - 28.0);
    let mut dl = xdraw::get(xdraw::Layer::Middle);
    theme::watermark(&mut dl, sw as f32 - w - 14.0, 14.0, w, &segments);
}

fn network_server_tick() -> i32 {
    let net = crate::addresses::globals::get().network_client_service;
    if net == 0 {
        return 0;
    }
    // INetworkClientService::GetTickState is slot 23; the returned object has
    // the server tick at offset 892.
    let tick_state: usize = unsafe {
        let vtable = *(net as *const *const usize);
        if vtable.is_null() {
            return 0;
        }
        let func = *vtable.add(23);
        if func == 0 {
            return 0;
        }
        let f: unsafe extern "system" fn(usize) -> usize = std::mem::transmute(func);
        f(net)
    };
    if tick_state == 0 {
        return 0;
    }
    memory::safe_read::<i32>(tick_state + 892).unwrap_or(0)
}

fn map_name() -> String {
    static MAP: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    let cached = MAP.lock().map(|m| m.clone()).unwrap_or_default();
    if !cached.is_empty() {
        return cached;
    }
    let Some(path) = crate::systems::game_path::csgo_directory() else {
        return String::new();
    };
    let Some(gameinfo) = read_gameinfo(path) else {
        return String::new();
    };
    let name = gameinfo
        .trim_start_matches("maps/")
        .trim_end_matches(".vpk")
        .to_owned();
    if let Ok(mut guard) = MAP.lock() {
        *guard = name.clone();
    }
    name
}

fn read_gameinfo(csgo: &std::path::Path) -> Option<String> {
    let dir = csgo.join("resource");
    let entries = std::fs::read_dir(&dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !file_name.starts_with("gameinfo") || !file_name.ends_with(".gi") {
            continue;
        }
        if let Ok(bytes) = std::fs::read(&path) {
            let text = String::from_utf8_lossy(&bytes);
            let mut lines = text.lines();
            while let Some(line) = lines.next() {
                if line.contains("\"game\"") || line.contains("maps/") {
                    if let Some(start) = line.find("maps/") {
                        let rest = &line[start..];
                        if let Some(end) = rest.find('"') {
                            return Some(rest[..end].to_owned());
                        }
                    }
                }
            }
        }
    }
    None
}

fn keybinds() {
    // The keybind list is built from the bound settings that are active.
    let entries = collect_active_binds();
    if entries.is_empty() {
        return;
    }
    let (_, sh) = xdraw::viewport_size();
    let rows: Vec<theme::Row> = entries
        .iter()
        .map(|(name, mode)| {
            let mode_text = match *mode {
                settings::BIND_HOLD_ON => "hold",
                settings::BIND_HOLD_OFF => "hold off",
                settings::BIND_TOGGLE => "toggle",
                _ => "",
            };
            theme::Row::new(*name, mode_text)
        })
        .collect();
    let _scope = theme::FontScope::new();
    let w = theme::list_width("Keybinds", &rows, 170.0, 300.0);
    let h = theme::list_height(rows.len());
    let y = (sh as f32 - h) * 0.5;
    let mut dl = xdraw::get(xdraw::Layer::Middle);
    theme::list_panel(&mut dl, 14.0, y, w, "Keybinds", &rows, 1.0);
}

fn collect_active_binds() -> Vec<(&'static str, i32)> {
    let mut out = Vec::new();
    let mut add = |name: &'static str, b: &settings::Bound| {
        if b.is_active() {
            out.push((name, b.key.mode()));
        }
    };
    let combat = &*settings::COMBAT;
    for (i, g) in combat.ragebot.groups.iter().enumerate() {
        let label = match i {
            0 => "Pistol damage",
            1 => "Heavy pistol damage",
            2 => "SMG damage",
            3 => "Rifle damage",
            4 => "Shotgun damage",
            _ => "Sniper damage",
        };
        add(label, &g.min_damage_override);
        add("Hitchance override", &g.hitchance_override);
    }
    add("Anti-aim left", &combat.antiaim.manual_left);
    add("Anti-aim right", &combat.antiaim.manual_right);
    add("Quick peek", &combat.quickpeek.enabled);
    add("Duck peek", &combat.duckpeek.enabled);
    for (i, g) in combat.legitbot.groups.iter().enumerate() {
        let label = match i {
            0 => "Legit aimbot pistol",
            1 => "Legit aimbot heavy",
            2 => "Legit aimbot SMG",
            3 => "Legit aimbot rifle",
            4 => "Legit aimbot shotgun",
            _ => "Legit aimbot sniper",
        };
        add(label, &g.aimbot);
        add("Triggerbot", &g.triggerbot);
    }
    let mv = &*settings::MOVEMENT;
    add("Slow walk", &mv.slowwalk);
    add("Edge jump", &mv.edgejump);
    add("Edge stop", &mv.edgestop);
    out
}
