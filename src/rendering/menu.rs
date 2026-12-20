//! In-game menu: tabbed two-column panel with checkboxes, sliders, combos,
//! keybinds, colour pickers and text fields bound to the live settings tree.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

use crate::settings::{self, Bool, Bound, Color as SettingColor, Flags, Int, Num, Text};

use super::theme;
use super::xdraw::{self, Color, CornerRadius, DrawList};

const TABS: [&str; 7] = ["Rage", "Legit", "Anti-Aim", "Players", "Skins", "Misc", "World"];
const WIN_W: f32 = 600.0;
const WIN_H: f32 = 470.0;
const NAV_H: f32 = 30.0;
const ROW_H: f32 = 23.0;
const COL_GAP: f32 = 12.0;

const CHAM_NAMES: [&str; 19] = [
    "liquid",
    "metallic",
    "matte",
    "flat",
    "bloom",
    "outlines",
    "glow",
    "electric",
    "distortion",
    "hologram",
    "pearl",
    "liquid ignorez",
    "matte ignorez",
    "flat ignorez",
    "bloom ignorez",
    "outlines ignorez",
    "glow ignorez",
    "distortion ignorez",
    "hologram ignorez",
];

const BOX_NAMES: [&str; 2] = ["full", "cornered"];
const BAR_NAMES: [&str; 3] = ["left", "top", "bottom"];
const DISPLAY_NAMES: [&str; 3] = ["text", "icon", "text + icon"];
const BIND_NAMES: [&str; 4] = ["hold", "hold off", "toggle", "always"];

#[derive(Clone)]
struct ComboPopup {
    id: usize,
    x: f32,
    y: f32,
    w: f32,
    addr: usize,
    options: &'static [&'static str],
}

#[derive(Clone)]
struct ColorPopup {
    id: usize,
    x: f32,
    y: f32,
    addr: usize,
}

struct MenuState {
    x: f32,
    y: f32,
    tab: usize,
    target: usize,
    weapon_group: usize,
    initialized: bool,
    dragging: bool,
    drag_off_x: f32,
    drag_off_y: f32,
    open_combo: Option<ComboPopup>,
    open_color: Option<ColorPopup>,
    waiting: Option<usize>,
    focus_text: Option<usize>,
    drag_slider: Option<usize>,
    prev: Vec<bool>,
}

impl MenuState {
    fn new() -> Self {
        Self {
            x: 120.0,
            y: 100.0,
            tab: 0,
            target: 0,
            weapon_group: 3,
            initialized: false,
            dragging: false,
            drag_off_x: 0.0,
            drag_off_y: 0.0,
            open_combo: None,
            open_color: None,
            waiting: None,
            focus_text: None,
            drag_slider: None,
            prev: vec![false; 256],
        }
    }
}

fn state() -> &'static Mutex<MenuState> {
    static STATE: OnceLock<Mutex<MenuState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(MenuState::new()))
}

static OPEN: AtomicBool = AtomicBool::new(false);

#[inline]
pub fn key_down(vk: i32) -> bool {
    if vk <= 0 || vk > 0xFF {
        return false;
    }
    (unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000) != 0
}

pub fn is_open() -> bool {
    OPEN.load(Ordering::SeqCst)
}

pub fn draw() {
    let menu_key = settings::MISC.menu_key.get();
    if menu_key > 0 {
        let down = key_down(menu_key);
        static KEY_WAS: AtomicBool = AtomicBool::new(false);
        let was = KEY_WAS.swap(down, Ordering::SeqCst);
        if down && !was {
            OPEN.fetch_xor(true, Ordering::SeqCst);
        }
    }
    if !OPEN.load(Ordering::SeqCst) {
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        st.dragging = false;
        st.open_combo = None;
        st.open_color = None;
        st.waiting = None;
        st.focus_text = None;
        st.drag_slider = None;
        return;
    }

    let (sw, sh) = xdraw::viewport_size();
    let (sw, sh) = (sw as f32, sh as f32);
    let (mx, my) = super::context::cursor_client().unwrap_or((-1.0, -1.0));
    let ldown = key_down(0x01);
    let rdown = key_down(0x02);

    let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
    let st = &mut *guard;
    if !st.initialized {
        st.x = ((sw - WIN_W) * 0.5).max(10.0);
        st.y = ((sh - WIN_H) * 0.5).max(10.0);
        st.initialized = true;
    }

    // Newly pressed keys (edge trigger) for bind capture and text input.
    let mut pressed = Vec::new();
    for vk in 1..256usize {
        let down = key_down(vk as i32);
        if down && !st.prev[vk] {
            pressed.push(vk as i32);
        }
        st.prev[vk] = down;
    }
    let left_click = {
        static PREV_LEFT: AtomicBool = AtomicBool::new(false);
        static PREV_RIGHT: AtomicBool = AtomicBool::new(false);
        let prev_left = PREV_LEFT.swap(ldown, Ordering::SeqCst);
        let prev_right = PREV_RIGHT.swap(rdown, Ordering::SeqCst);
        let _ = prev_right;
        ldown && !prev_left
    };

    // Bind capture: the first fresh key becomes the bind, escape cancels.
    if let Some(addr) = st.waiting {
        if let Some(vk) = pressed
            .iter()
            .copied()
            .find(|v| !matches!(v, 0x01 | 0x02))
        {
            if vk == 0x1B {
                st.waiting = None;
            } else {
                let bound = unsafe { &*(addr as *const Bound) };
                bound.key.key.set(vk);
                if bound.key.mode.get() == settings::BIND_ALWAYS {
                    bound.key.mode.set(settings::BIND_HOLD_ON);
                }
                st.waiting = None;
            }
        }
    }

    // Text input for the focused text field.
    if let Some(addr) = st.focus_text {
        let field = unsafe { &*(addr as *const Text) };
        let mut value = field.get();
        let mut changed = false;
        for vk in &pressed {
            match *vk {
                0x08 => {
                    value.pop();
                    changed = true;
                }
                0x1B | 0x0D => {
                    st.focus_text = None;
                }
                0x20 => {
                    if value.len() < 32 {
                        value.push(' ');
                        changed = true;
                    }
                }
                v if (0x30..=0x39).contains(&v) || (0x41..=0x5A).contains(&v) => {
                    if value.len() < 32 {
                        let ch = (v as u8) as char;
                        let ch = if key_down(0x10) {
                            ch.to_ascii_uppercase()
                        } else {
                            ch.to_ascii_lowercase()
                        };
                        value.push(ch);
                        changed = true;
                    }
                }
                _ => {}
            }
        }
        if changed {
            field.set(value);
        }
    }

    // Title-bar dragging.
    if left_click && mx >= st.x && mx <= st.x + WIN_W && my >= st.y && my <= st.y + NAV_H {
        st.dragging = true;
        st.drag_off_x = mx - st.x;
        st.drag_off_y = my - st.y;
    }
    if !ldown {
        st.dragging = false;
        st.drag_slider = None;
    }
    if st.dragging {
        st.x = (mx - st.drag_off_x).clamp(0.0, (sw - WIN_W).max(0.0));
        st.y = (my - st.drag_off_y).clamp(0.0, (sh - 40.0).max(0.0));
    }

    let mut dl = xdraw::get(xdraw::Layer::Top);
    let _scope = theme::FontScope::new();
    let x = st.x;
    let y = st.y;

    dl.rect_filled_rounded(
        x - 1.0,
        y - 1.0,
        WIN_W + 2.0,
        WIN_H + 2.0,
        theme::COL_ACCENT.alpha(90),
        CornerRadius::all(5.0),
        true,
    );
    dl.rect_filled_rounded(
        x,
        y,
        WIN_W,
        WIN_H,
        theme::COL_DARK,
        CornerRadius::all(4.0),
        true,
    );
    dl.rect_rounded(
        x,
        y,
        WIN_W,
        WIN_H,
        theme::COL_BORDER,
        CornerRadius::all(4.0),
        1.0,
        false,
    );
    dl.rect_filled_rounded(
        x + 1.0,
        y + 1.0,
        WIN_W - 2.0,
        NAV_H - 1.0,
        theme::COL_CARD,
        CornerRadius::new(3.0, 3.0, 0.0, 0.0),
        true,
    );
    dl.line(
        x + 1.0,
        y + NAV_H,
        x + WIN_W - 1.0,
        y + NAV_H,
        theme::COL_BORDER,
        1.0,
        false,
    );
    let brand = theme::BRAND;
    let (bw, bh) = xdraw::measure_text(brand);
    dl.text(
        x + 14.0,
        y + (NAV_H - bh) * 0.5,
        brand,
        theme::COL_ACCENT,
    );
    let tab_x0 = x + 14.0 + bw + 22.0;
    let tab_w = ((WIN_W - (tab_x0 - x) - 12.0) / TABS.len() as f32).floor();
    for (i, name) in TABS.iter().enumerate() {
        let tx = tab_x0 + i as f32 * tab_w;
        let hot = mx >= tx && mx < tx + tab_w && my >= y + 1.0 && my <= y + NAV_H - 1.0;
        let selected = st.tab == i;
        if selected {
            dl.rect_filled(tx + 2.0, y + 4.0, tab_w - 4.0, NAV_H - 8.0, theme::COL_ELEVATED);
            dl.line(
                tx + 4.0,
                y + NAV_H - 2.0,
                tx + tab_w - 4.0,
                y + NAV_H - 2.0,
                theme::COL_ACCENT,
                2.0,
                false,
            );
        } else if hot {
            dl.rect_filled(
                tx + 2.0,
                y + 4.0,
                tab_w - 4.0,
                NAV_H - 8.0,
                theme::COL_ELEVATED.alpha(130),
            );
        }
        let (tw, th) = xdraw::measure_text(name);
        let col = if selected {
            theme::COL_TEXT
        } else {
            theme::COL_TEXT_DIM
        };
        dl.text(tx + (tab_w - tw) * 0.5, y + (NAV_H - th) * 0.5, name, col);
        if hot && left_click {
            st.tab = i;
            st.open_combo = None;
            st.open_color = None;
            st.waiting = None;
            st.focus_text = None;
        }
    }

    let body_x = x + 14.0;
    let body_y = y + NAV_H + 10.0;
    let body_w = WIN_W - 28.0;
    let col_w = ((body_w - COL_GAP) * 0.5).floor();
    let tab = st.tab;
    let weapon_group = st.weapon_group;
    let target = st.target;
    let mut ui = Ui {
        dl: &mut dl,
        mx,
        my,
        left_click,
        ldown,
        body_x,
        body_y,
        col_w,
        col: 0,
        cy: [0.0, 0.0],
        id: 1000,
        open_combo: &mut st.open_combo,
        open_color: &mut st.open_color,
        waiting: &mut st.waiting,
        focus_text: &mut st.focus_text,
        drag_slider: &mut st.drag_slider,
    };

    match tab {
        0 => page_rage(&mut ui, weapon_group),
        1 => page_legit(&mut ui, weapon_group),
        2 => page_antiaim(&mut ui),
        3 => page_players(&mut ui, target),
        4 => page_skins(&mut ui),
        5 => page_misc(&mut ui),
        6 => page_world(&mut ui),
        _ => {}
    }

    ui.draw_popups();

    let footer = format!("{} - menu", vk_name(menu_key));
    let (fw, fh) = xdraw::measure_text(&footer);
    dl.text(
        x + WIN_W - fw - 10.0,
        y + WIN_H - fh - 4.0,
        &footer,
        theme::COL_TEXT_DIM.alpha(150),
    );

    // Draw our own cursor, the game hides the system one.
    if mx >= 0.0 {
        dl.triangle_filled(
            mx,
            my,
            mx,
            my + 12.0,
            mx + 9.0,
            my + 8.0,
            Color::WHITE,
            true,
        );
    }
}

// ---------------------------------------------------------------------------
// Pages

fn page_rage(ui: &mut Ui<'_>, weapon_group: usize) {
    let rage = &settings::COMBAT.ragebot;
    ui.section("Ragebot");
    ui.checkbox("Enabled", &rage.enabled);
    ui.checkbox("Silent aim", &rage.silent);
    ui.checkbox("Double tap", &rage.double_tap);
    ui.checkbox("No spread", &rage.no_spread);
    ui.checkbox("Resolver", &rage.resolver);
    ui.combo("Resolver order", &rage.resolver_order, &["default", "smart", "brute"]);
    ui.section("Backtrack");
    ui.int_slider(
        "Max backtrack ticks",
        &settings::COMBAT.lagcomp.max_backtrack_ticks,
        0,
        14,
    );

    ui.col(1);
    ui.section("Weapon group");
    ui.weapon_group(weapon_group);
    let group = &rage.groups[weapon_group.min(settings::RAGE_GROUP_COUNT - 1)];
    ui.checkbox("Autostop", &group.autostop);
    ui.float_slider("Max FOV", &group.max_fov, 0.0, 180.0, 1.0);
    ui.int_slider("Hitchance", &group.hitchance, 0, 100);
    ui.int_slider("Min damage", &group.min_damage, 0, 130);
    ui.float_slider("Pointscale", &group.pointscale, 0.0, 100.0, 1.0);
    ui.checkbox("Dynamic pointscale", &group.dynamic_pointscale);
    ui.keybind("Min damage override", &group.min_damage_override);
    ui.int_slider(
        "Override damage",
        &group.min_damage_override_value,
        0,
        130,
    );
    ui.keybind("Hitchance override", &group.hitchance_override);
    ui.int_slider(
        "Override hitchance",
        &group.hitchance_override_value,
        0,
        100,
    );
    ui.flags("Hitboxes", &group.hitboxes, &["head", "neck", "chest", "stomach", "pelvis", "legs"]);
}

fn page_legit(ui: &mut Ui<'_>, weapon_group: usize) {
    let legit = &settings::COMBAT.legitbot;
    ui.section("Legitbot");
    ui.checkbox("Enabled", &legit.enabled);
    ui.weapon_group(weapon_group);
    let group = &legit.groups[weapon_group.min(settings::RAGE_GROUP_COUNT - 1)];
    ui.keybind("Aimbot", &group.aimbot);
    ui.checkbox("Autostop", &group.autostop);
    ui.checkbox("Autoscope", &group.autoscope);
    ui.float_slider("FOV", &group.fov, 0.0, 30.0, 0.1);
    ui.int_slider("Smooth", &group.smooth, 1, 30);
    ui.flags("Hitboxes", &group.hitboxes, &["head", "neck", "chest", "stomach", "pelvis"]);
    ui.checkbox("Recoil control", &group.rcs);
    ui.int_slider("RCS min", &group.rcs_min, 0, 100);
    ui.int_slider("RCS max", &group.rcs_max, 0, 100);
    ui.checkbox("Standalone RCS", &group.standalone_rcs);
    ui.int_slider("Standalone strength", &group.standalone_rcs_strength, 0, 100);
    ui.int_slider("Standalone min", &group.standalone_rcs_min, 0, 100);
    ui.int_slider("Standalone max", &group.standalone_rcs_max, 0, 100);

    ui.col(1);
    ui.section("Triggerbot");
    ui.keybind("Triggerbot", &group.triggerbot);
    ui.int_slider("Trigger delay", &group.trigger_delay, 0, 500);
    ui.int_slider("Trigger hitchance", &group.trigger_hitchance, 0, 100);
    ui.checkbox("Trigger head only", &group.trigger_head_only);
    ui.checkbox("Trigger seed mode", &group.give_me_your_seed);
    ui.checkbox("Autowall", &group.autowall);
    ui.int_slider("Min damage", &group.min_damage, 0, 130);
    ui.section("Visualise");
    ui.checkbox("Visualise FOV", &group.visualize_fov);
    ui.color("FOV colour", &group.fov_color);
}

fn page_antiaim(ui: &mut Ui<'_>) {
    let aa = &settings::COMBAT.antiaim;
    ui.section("Anti-aim");
    ui.checkbox("Enabled", &aa.enabled);
    ui.combo("Pitch", &aa.pitch, &["none", "down", "up", "zero", "custom", "jitter"]);
    ui.float_slider("Custom pitch", &aa.custom_pitch, -89.0, 89.0, 1.0);
    ui.float_slider("Pitch jitter min", &aa.pitch_jitter_min, -89.0, 89.0, 1.0);
    ui.float_slider("Pitch jitter max", &aa.pitch_jitter_max, -89.0, 89.0, 1.0);
    ui.int_slider("Pitch jitter interval", &aa.pitch_jitter_interval, 1, 64);
    ui.combo("Yaw base", &aa.yaw_base, &["backward", "forward", "left", "right"]);
    ui.float_slider("Yaw offset", &aa.yaw_offset, -180.0, 180.0, 1.0);
    ui.combo(
        "Yaw modifier",
        &aa.yaw_modifier,
        &["none", "centered jitter", "offset jitter", "random jitter", "spin"],
    );
    ui.float_slider("Yaw jitter range", &aa.yaw_jitter_range, 0.0, 180.0, 1.0);
    ui.int_slider("Yaw jitter interval", &aa.yaw_jitter_interval, 1, 64);
    ui.float_slider("Spin speed", &aa.spin_speed, 0.0, 60.0, 0.5);
    ui.checkbox("Static manual", &aa.static_manual);
    ui.checkbox("Auto yaw adjust", &aa.auto_yaw_adjust);
    ui.float_slider("Roll compensation", &aa.roll_compensation, 0.0, 90.0, 1.0);
    ui.keybind("Manual left", &aa.manual_left);
    ui.keybind("Manual right", &aa.manual_right);
    ui.checkbox("Hide shots", &aa.hide_shots);
    ui.checkbox("Avoid backstab", &aa.avoid_backstab);

    ui.col(1);
    ui.section("Direction indicator");
    ui.checkbox("Indicator", &aa.direction_indicator);
    ui.color("Indicator colour", &aa.direction_indicator_color);
    ui.checkbox("Indicator glow", &aa.direction_indicator_glow);
    ui.float_slider(
        "Glow strength",
        &aa.direction_indicator_glow_strength,
        0.0,
        10.0,
        0.1,
    );

    let qp = &settings::COMBAT.quickpeek;
    ui.section("Peek assistance");
    ui.keybind("Quick peek", &qp.enabled);
    ui.color("Quick peek colour", &qp.color);
    ui.color("Retrack colour", &qp.retrack_color);
    ui.keybind("Duck peek", &settings::COMBAT.duckpeek.enabled);

    let zeus = &settings::COMBAT.zeusbot;
    ui.section("Other bots");
    ui.checkbox("Zeusbot", &zeus.enabled);
    ui.checkbox("Drop after", &zeus.drop_after);
    ui.float_slider("Zeus FOV", &zeus.max_fov, 0.0, 180.0, 1.0);
    ui.checkbox("Auto revolver", &settings::COMBAT.autos.revolver);
    ui.checkbox("Auto scope", &settings::COMBAT.autos.scope);
    ui.checkbox("Knifebot", &settings::COMBAT.knifebot.enabled);
    ui.float_slider("Knifebot FOV", &settings::COMBAT.knifebot.max_fov, 0.0, 180.0, 1.0);

    let pen = &settings::COMBAT.penetration_crosshair;
    ui.section("Penetration crosshair");
    ui.checkbox("Enabled", &pen.enabled);
    ui.color("Can penetrate fill", &pen.can_penetrate_fill);
    ui.color("Can penetrate outline", &pen.can_penetrate_outline);
    ui.color("Blocked fill", &pen.blocked_fill);
    ui.color("Blocked outline", &pen.blocked_outline);
    ui.checkbox("Glow", &pen.glow);
    ui.float_slider("Glow strength", &pen.glow_strength, 0.0, 10.0, 0.1);
}

fn page_players(ui: &mut Ui<'_>, target: usize) {
    let esp = &settings::ESP;
    ui.section("Target");
    let target = ui.segmented(&["enemy", "team"], target);
    let player = &esp.player;
    let overlay = &player.overlay[target.min(1)];
    ui.section("Player overlay");
    ui.checkbox("Enabled", &overlay.enabled);
    ui.checkbox("Bounding box", &overlay.bbox.enabled);
    ui.combo("Box style", &overlay.bbox.style, &BOX_NAMES);
    ui.checkbox("Box outline", &overlay.bbox.outline);
    ui.float_slider("Corner length", &overlay.bbox.corner_length, 0.0, 30.0, 1.0);
    ui.color("Box colour", &overlay.bbox.color);
    ui.checkbox("Skeleton", &overlay.skeleton.enabled);
    ui.float_slider("Skeleton thickness", &overlay.skeleton.thickness, 0.5, 4.0, 0.1);
    ui.color("Skeleton visible", &overlay.skeleton.visible_color);
    ui.color("Skeleton occluded", &overlay.skeleton.occluded_color);
    ui.checkbox("Health bar", &overlay.health_bar.enabled);
    ui.combo("Health position", &overlay.health_bar.position, &BAR_NAMES);
    ui.checkbox("Health value", &overlay.health_bar.show_value);
    ui.checkbox("Health glow", &overlay.health_bar.glow);
    ui.color("Health full", &overlay.health_bar.full_color);
    ui.color("Health low", &overlay.health_bar.low_color);
    ui.checkbox("Ammo bar", &overlay.ammo_bar.enabled);
    ui.combo("Ammo position", &overlay.ammo_bar.position, &BAR_NAMES);
    ui.checkbox("Ammo value", &overlay.ammo_bar.show_value);
    ui.color("Ammo full", &overlay.ammo_bar.full_color);
    ui.color("Ammo low", &overlay.ammo_bar.low_color);

    ui.col(1);
    ui.section("Information");
    ui.checkbox("Info flags", &overlay.info_flags.enabled);
    ui.flags(
        "Flags",
        &overlay.info_flags.flags,
        &["money", "armor", "kit", "scoped", "defusing", "flashed", "ping", "distance"],
    );
    ui.checkbox("Name", &overlay.name.enabled);
    ui.color("Name colour", &overlay.name.color);
    ui.checkbox("Weapon", &overlay.weapon.enabled);
    ui.combo("Weapon display", &overlay.weapon.display, &DISPLAY_NAMES);
    ui.checkbox("Off-screen arrow", &overlay.oof_arrow.enabled);
    ui.checkbox("Arrow glow", &overlay.oof_arrow.glow);
    ui.color("Arrow visible", &overlay.oof_arrow.visible_color);
    ui.color("Arrow occluded", &overlay.oof_arrow.occluded_color);

    let chams = if target == 0 { &player.chams.enemy } else { &player.chams.team };
    ui.section("Chams");
    ui.checkbox("Enabled", &chams.enabled);
    chams_layer(ui, "Primary", &chams.primary);
    chams_layer(ui, "Secondary", &chams.secondary);
    chams_layer(ui, "Overlay", &chams.overlay);
    let glow = if target == 0 { &player.glow.enemy } else { &player.glow.team };
    ui.section("Glow");
    ui.checkbox("Glow", &glow.enabled);
    ui.color("Glow colour", &glow.color);

    ui.section("Local");
    ui.checkbox("Local alpha", &esp.local_alpha.enabled);
    ui.float_slider("Alpha", &esp.local_alpha.opacity, 0.0, 1.0, 0.01);
    ui.checkbox("Only scoped", &esp.local_alpha.only_scoped);
    ui.checkbox("Viewmodel weapon chams", &esp.viewmodel.weapon.enabled);
    ui.checkbox("Viewmodel arm chams", &esp.viewmodel.arms.enabled);
    ui.checkbox("Bomb timer", &esp.other.bomb_timer);
    ui.checkbox("Spectator list", &esp.other.spectator_list);
}

fn chams_layer(ui: &mut Ui<'_>, name: &'static str, layer: &settings::ChamsLayer) {
    ui.checkbox(name, &layer.enabled);
    ui.combo("Material", &layer.material, &CHAM_NAMES);
    ui.color("Colour", &layer.color);
}

fn page_skins(ui: &mut Ui<'_>) {
    let ch = &settings::CHANGER;
    ui.section("Changer");
    ui.weapon_picker(&ch.selected_weapon);
    ui.section("Weapon finish");
    ui.int_slider("Paint kit", &ch.paint_kit, 0, 2000);
    ui.float_slider("Wear", &ch.wear, 0.0, 1.0, 0.01);
    ui.int_slider("Seed", &ch.seed, 0, 1000);
    ui.checkbox("StatTrak", &ch.stattrak);
    if ui.button("Apply to weapon") {
        ch.apply_selected();
    }
    if ui.button("Clear weapon") {
        ch.clear_selected();
    }

    ui.col(1);
    ui.section("Agents");
    ui.int_slider("CT agent", &ch.ct_agent, 0, 6000);
    ui.int_slider("T agent", &ch.t_agent, 0, 6000);
    if ui.button("Apply agents") {
        ch.apply_agents();
    }

    ui.section("Applied");
    let count = ch.skins.lock().map(|s| s.len()).unwrap_or(0);
    ui.label_value("Weapons with skins", &format!("{count}"));
    if ui.button("Clear all skins") {
        if let Ok(mut skins) = ch.skins.lock() {
            skins.clear();
        }
    }
}

fn page_misc(ui: &mut Ui<'_>) {
    let misc = &settings::MISC;
    ui.section("Watermark");
    ui.checkbox("Enabled", &misc.watermark.enabled);
    ui.checkbox("Show FPS", &misc.watermark.show_fps);
    ui.checkbox("Show ping", &misc.watermark.show_ping);
    ui.checkbox("Show time", &misc.watermark.show_time);
    ui.checkbox("Show user", &misc.watermark.show_user);
    ui.checkbox("Show map", &misc.watermark.show_map);
    ui.checkbox("Show tick", &misc.watermark.show_tick);
    ui.checkbox("Show velocity", &misc.watermark.show_velocity);

    ui.section("Movement");
    let mv = &settings::MOVEMENT;
    ui.checkbox("Bunnyhop", &mv.bhop);
    ui.checkbox("Auto strafe", &mv.airstrafe);
    ui.checkbox("Directional strafe", &mv.airstrafe_fully_directional);
    ui.checkbox("Subtick strafer", &mv.subtick_strafer);
    ui.checkbox("Jump bug", &mv.jumpbug);
    ui.checkbox("Fast ladder", &mv.fastladder);
    ui.keybind("Edge jump", &mv.edgejump);
    ui.keybind("Edge stop", &mv.edgestop);
    ui.checkbox("Edge bug", &mv.edgebug);
    ui.int_slider("Edge bug mode", &mv.edgebug_mode, 0, 2);
    ui.int_slider("Edge bug passes", &mv.edgebug_passes, 1, 8);
    ui.checkbox("Edge bug jump steps", &mv.edgebug_include_jump_steps);
    ui.keybind("Slow walk", &mv.slowwalk);
    ui.float_slider("Slow walk speed", &mv.slowwalk_speed, 0.0, 100.0, 1.0);
    ui.checkbox("Moonwalk", &mv.moonwalk);
    ui.checkbox("Test strafer", &mv.test_strafer);
    ui.checkbox("Velocity debug", &mv.velocity_debug);
    ui.checkbox("Reset velocity on land", &mv.velocity_debug_reset_on_land);

    ui.col(1);
    ui.section("Impacts");
    ui.checkbox("Hit log", &misc.impacts.hit_log);
    ui.checkbox("Miss log", &misc.impacts.miss_log);
    ui.checkbox("Hit marker", &misc.impacts.hit_marker);
    ui.color("Marker colour", &misc.impacts.hit_marker_color);
    ui.checkbox("Bullet impacts", &misc.impacts.bullet_impact_effect);
    ui.float_slider(
        "Impact duration",
        &misc.impacts.bullet_impact_effect_duration,
        0.0,
        10.0,
        0.1,
    );
    ui.color("Impact fill", &misc.impacts.bullet_impact_effect_fill_color);
    ui.color("Impact edge", &misc.impacts.bullet_impact_effect_edge_color);
    ui.checkbox("Bullet tracers", &misc.impacts.bullet_tracers);
    ui.color("Tracer colour", &misc.impacts.bullet_tracer_color);
    ui.checkbox("Hit sound", &misc.impacts.hit_sound);
    ui.float_slider("Hit volume", &misc.impacts.hit_sound_volume, 0.0, 100.0, 1.0);

    ui.section("Removals");
    ui.checkbox("Crosshair", &misc.removals.crosshair);
    ui.checkbox("Scope", &misc.removals.scope);
    ui.checkbox("Skybox fog", &misc.removals.skybox_fog);
    ui.checkbox("Overhead", &misc.removals.overhead);
    ui.checkbox("Legs", &misc.removals.legs);
    ui.checkbox("3D skybox", &misc.removals.skybox_3d);
    ui.checkbox("Recoil", &misc.removals.recoil);
    ui.checkbox("Decals", &misc.removals.decals);
    ui.checkbox("Smoke", &misc.removals.smoke);
    ui.float_slider("Flash alpha", &misc.removals.flash_alpha, 0.0, 100.0, 1.0);

    ui.section("Camera");
    ui.checkbox("Change FOV", &misc.camera.change_fov);
    ui.float_slider("FOV", &misc.camera.fov, 60.0, 140.0, 1.0);
    ui.checkbox("Scoped FOV override", &misc.camera.scoped_fov_override);
    ui.float_slider("Scoped FOV", &misc.camera.scoped_fov, 10.0, 90.0, 1.0);
    ui.keybind("Third person", &misc.camera.thirdperson);
    ui.float_slider("Distance", &misc.camera.thirdperson_distance, 20.0, 300.0, 1.0);
    ui.checkbox("Change aspect ratio", &misc.camera.change_aspect_ratio);
    ui.float_slider("Aspect ratio", &misc.camera.aspect_ratio, 0.5, 3.0, 0.01);

    ui.section("HUD");
    ui.checkbox("Crosshair", &misc.hud_crosshair.enabled);
    ui.float_slider("Crosshair size", &misc.hud_crosshair.size, 0.0, 10.0, 0.1);
    ui.color("Crosshair colour", &misc.hud_crosshair.color);
    ui.checkbox("Scope overlay", &misc.hud_scope.enabled);
    ui.float_slider("Scope length", &misc.hud_scope.line_length, 0.0, 300.0, 1.0);
    ui.float_slider("Scope gap", &misc.hud_scope.gap, 0.0, 50.0, 1.0);
    ui.color("Scope colour", &misc.hud_scope.color);
    ui.checkbox("Velocity counter", &misc.hud_velocity.counter);
    ui.checkbox("Velocity chart", &misc.hud_velocity.chart);
    ui.color("Velocity colour", &misc.hud_velocity.color);

    ui.section("Other");
    ui.checkbox("Dlight", &misc.dlight.enabled);
    ui.color("Dlight colour", &misc.dlight.color);
    ui.float_slider("Dlight radius", &misc.dlight.radius, 0.0, 1000.0, 10.0);
    ui.checkbox("Reveal radar", &misc.reveal_radar);
    ui.checkbox("Preserve killfeed", &misc.preserve_killfeed);
    ui.checkbox("Disable game logs", &misc.disable_game_logs);
    ui.checkbox("Auto buy", &misc.autobuy.enabled);
    ui.checkbox("Auto buy armour", &misc.autobuy.armor);
    ui.checkbox("Auto buy defuser", &misc.autobuy.defuser);
    ui.checkbox("Auto buy taser", &misc.autobuy.taser);
    ui.section("Name changer");
    ui.checkbox("Clan tag", &misc.name_changer.clantag);
    ui.checkbox("Override name", &misc.name_changer.override_name);
    ui.text_field("Name", &misc.name_changer.name);
}

fn page_world(ui: &mut Ui<'_>) {
    let world = &settings::WORLD;
    let scene = &world.scene;
    ui.section("Scene");
    ui.checkbox("Custom skybox", &scene.skybox);
    ui.int_slider("Skybox", &scene.selected_skybox, 0, 8);
    ui.checkbox("Custom skybox colour", &scene.custom_color);
    ui.color("Skybox colour", &scene.skybox_color);
    ui.color("Cloud colour", &scene.cloud_color);
    ui.color("Sun colour", &scene.sun_color);
    ui.checkbox("Lighting", &scene.lighting);
    ui.color("Lighting colour", &scene.lighting_color);
    ui.float_slider("Lighting intensity", &scene.lighting_intensity, 0.0, 5.0, 0.05);
    ui.checkbox("World colour", &scene.world_setting);
    ui.color("World", &scene.world_color);
    ui.checkbox("Bloom", &scene.bloom);
    ui.float_slider("Bloom value", &scene.bloom_value, 0.0, 10.0, 0.1);
    ui.checkbox("Gamma", &scene.gamma);
    ui.float_slider("Gamma value", &scene.gamma_value, 0.5, 4.0, 0.1);
    ui.checkbox("Depth of field", &scene.dof);
    ui.checkbox("Ambient", &scene.ambient);
    ui.color("Ambient colour", &scene.ambient_color);
    ui.float_slider("Ambient intensity", &scene.ambient_intensity, 0.0, 5.0, 0.05);

    ui.col(1);
    let weather = &world.weather;
    ui.section("Weather");
    ui.checkbox("Enabled", &weather.enabled);
    ui.combo(
        "Type",
        &weather.kind,
        &["snow", "rain", "ash", "stars", "embers"],
    );
    ui.color("Colour", &weather.color);
    ui.checkbox("Fog", &weather.fog_enabled);
    ui.float_slider("Fog density", &weather.fog_density, 0.0, 1.0, 0.01);
    ui.float_slider("Fog anisotropy", &weather.fog_anisotropy, 0.0, 1.0, 0.01);
    ui.float_slider(
        "Fog distance",
        &weather.fog_draw_distance,
        0.0,
        10000.0,
        10.0,
    );
    ui.color("Fog colour", &weather.fog_color);
    ui.checkbox("Wetness", &weather.wetness);
    ui.float_slider("Wetness density", &weather.wetness_density, 0.0, 1.0, 0.01);
    ui.float_slider("Wetness speed", &weather.wetness_speed, 0.0, 10.0, 0.1);
    ui.checkbox("Wind", &weather.wind);
    ui.float_slider("Wind strength", &weather.wind_strength, 0.0, 10.0, 0.1);
    ui.float_slider("Wind direction", &weather.wind_direction, 0.0, 360.0, 1.0);
    ui.float_slider("Wind turbulence", &weather.wind_turbulence, 0.0, 10.0, 0.1);
}

// ---------------------------------------------------------------------------
// UI context

struct Ui<'a> {
    dl: &'a mut DrawList,
    mx: f32,
    my: f32,
    left_click: bool,
    ldown: bool,
    body_x: f32,
    body_y: f32,
    col_w: f32,
    col: usize,
    cy: [f32; 2],
    id: usize,
    open_combo: &'a mut Option<ComboPopup>,
    open_color: &'a mut Option<ColorPopup>,
    waiting: &'a mut Option<usize>,
    focus_text: &'a mut Option<usize>,
    drag_slider: &'a mut Option<usize>,
}

impl<'a> Ui<'a> {
    fn next_id(&mut self) -> usize {
        self.id += 1;
        self.id
    }

    fn col(&mut self, col: usize) {
        self.col = col.min(1);
    }

    fn x(&self) -> f32 {
        self.body_x + self.col as f32 * (self.col_w + COL_GAP)
    }

    fn row(&mut self, height: f32) -> (f32, f32) {
        let y = self.body_y + self.cy[self.col];
        self.cy[self.col] += height;
        (self.x(), y)
    }

    fn hover(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        self.mx >= x && self.mx <= x + w && self.my >= y && self.my <= y + h
    }

    fn section(&mut self, title: &str) {
        self.cy[self.col] += 6.0;
        let (x, y) = self.row(20.0);
        let w = self.col_w;
        self.dl
            .line(x, y + 13.0, x + w, y + 13.0, theme::COL_BORDER.alpha(150), 1.0, false);
        let (tw, _) = xdraw::measure_text(title);
        self.dl
            .rect_filled(x, y + 2.0, tw + 8.0, 14.0, theme::COL_CARD);
        self.dl
            .text(x + 4.0, y + 2.0, title, theme::COL_ACCENT);
    }

    fn label(&mut self, text: &str, colour: Color) {
        let (x, y) = self.row(ROW_H);
        let (_, th) = xdraw::measure_text(text);
        self.dl
            .text(x, (y + (20.0 - th) * 0.5).floor(), text, colour);
    }

    fn label_value(&mut self, text: &str, value: &str) {
        let (x, y) = self.row(ROW_H);
        let (_, th) = xdraw::measure_text(text);
        self.dl
            .text(x, (y + (20.0 - th) * 0.5).floor(), text, theme::COL_TEXT);
        let (vw, _) = xdraw::measure_text(value);
        self.dl.text(
            x + self.col_w - vw,
            (y + (20.0 - th) * 0.5).floor(),
            value,
            theme::COL_ACCENT,
        );
    }

    fn checkbox(&mut self, label: &str, value: &Bool) {
        let (x, y) = self.row(ROW_H);
        let w = self.col_w;
        let hot = self.hover(x, y, w, 20.0);
        if hot && self.left_click {
            value.toggle();
        }
        let box_size = 13.0;
        let by = y + 3.0;
        let border = if hot {
            theme::COL_ACCENT.alpha(200)
        } else {
            Color::rgba(73, 64, 83, 255)
        };
        self.dl
            .rect_filled_rounded(x, by, box_size, box_size, theme::COL_DARK, CornerRadius::all(2.0), true);
        self.dl
            .rect_rounded(x, by, box_size, box_size, border, CornerRadius::all(2.0), 1.0, false);
        if value.get() {
            self.dl.rect_filled_rounded(
                x + 3.0,
                by + 3.0,
                box_size - 6.0,
                box_size - 6.0,
                theme::COL_ACCENT,
                CornerRadius::all(1.0),
                true,
            );
        }
        let (_, th) = xdraw::measure_text(label);
        let col = if value.get() {
            theme::COL_TEXT
        } else {
            theme::COL_TEXT_DIM
        };
        self.dl
            .text(x + box_size + 8.0, y + (20.0 - th) * 0.5, label, col);
    }

    fn button(&mut self, label: &str) -> bool {
        let (x, y) = self.row(ROW_H);
        let w = self.col_w;
        let hot = self.hover(x, y, w, 20.0);
        let bg = if hot {
            theme::COL_ELEVATED
        } else {
            theme::COL_CARD
        };
        self.dl.rect_filled_rounded(x, y + 1.0, w, 19.0, bg, CornerRadius::all(2.0), true);
        self.dl.rect_rounded(
            x,
            y + 1.0,
            w,
            19.0,
            if hot { theme::COL_ACCENT.alpha(180) } else { theme::COL_BORDER },
            CornerRadius::all(2.0),
            1.0,
            false,
        );
        let (tw, th) = xdraw::measure_text(label);
        let col = if hot { theme::COL_TEXT } else { theme::COL_TEXT_DIM };
        self.dl
            .text(x + (w - tw) * 0.5, y + 1.0 + (19.0 - th) * 0.5, label, col);
        hot && self.left_click
    }

    fn segmented(&mut self, labels: &[&str], current: usize) -> usize {
        let (x, y) = self.row(ROW_H);
        let n = labels.len() as f32;
        let seg_w = (self.col_w / n).floor();
        let mut chosen = current;
        for (i, label) in labels.iter().enumerate() {
            let sx = x + i as f32 * seg_w;
            let hot = self.hover(sx, y + 1.0, seg_w, 19.0);
            let selected = i == current;
            let bg = if selected {
                theme::COL_ACCENT.alpha(70)
            } else if hot {
                theme::COL_ELEVATED
            } else {
                theme::COL_DARK
            };
            self.dl.rect_filled(sx, y + 1.0, seg_w - 2.0, 19.0, bg);
            let (tw, th) = xdraw::measure_text(label);
            let col = if selected {
                theme::COL_TEXT
            } else {
                theme::COL_TEXT_DIM
            };
            self.dl
                .text(sx + (seg_w - tw) * 0.5, y + 1.0 + (19.0 - th) * 0.5, label, col);
            if hot && self.left_click {
                chosen = i;
            }
        }
        chosen
    }

    fn slider_layout(&mut self) -> (f32, f32, f32, f32) {
        let (x, y) = self.row(ROW_H);
        let value_w = 50.0;
        let track_w = 110.0;
        let track_x = x + self.col_w - value_w - track_w;
        (x, y, track_x, track_w)
    }

    fn float_slider(&mut self, label: &str, value: &Num, min: f32, max: f32, step: f32) {
        let addr = value as *const Num as usize;
        let (x, y, track_x, track_w) = self.slider_layout();
        let hot = self.hover(track_x - 6.0, y, track_w + 12.0, 20.0);
        if hot && self.left_click {
            *self.drag_slider = Some(addr);
        }
        if *self.drag_slider == Some(addr) && self.ldown {
            let t = ((self.mx - track_x) / track_w).clamp(0.0, 1.0);
            let raw = min + (max - min) * t;
            let snapped = if step > 0.0 { (raw / step).round() * step } else { raw };
            value.set(snapped.clamp(min, max));
        }
        let cur = value.get();
        let t = if max > min {
            ((cur - min) / (max - min)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (_, th) = xdraw::measure_text(label);
        self.dl
            .text(x, y + (20.0 - th) * 0.5, label, theme::COL_TEXT);
        self.dl.rect_filled_rounded(
            track_x,
            y + 8.0,
            track_w,
            4.0,
            Color::rgba(46, 40, 54, 255),
            CornerRadius::all(2.0),
            true,
        );
        self.dl.rect_filled_rounded(
            track_x,
            y + 8.0,
            track_w * t,
            4.0,
            theme::COL_ACCENT,
            CornerRadius::all(2.0),
            true,
        );
        self.dl.circle_filled(
            track_x + track_w * t,
            y + 10.0,
            5.0,
            theme::COL_TEXT,
            0,
            true,
        );
        let text = if step >= 1.0 {
            format!("{cur:.0}")
        } else {
            format!("{cur:.2}")
        };
        let (vw, vh) = xdraw::measure_text(&text);
        self.dl.text(
            x + self.col_w - vw,
            y + (20.0 - vh) * 0.5,
            &text,
            theme::COL_ACCENT,
        );
    }

    fn int_slider(&mut self, label: &str, value: &Int, min: i32, max: i32) {
        let addr = value as *const Int as usize;
        let (x, y, track_x, track_w) = self.slider_layout();
        let hot = self.hover(track_x - 6.0, y, track_w + 12.0, 20.0);
        if hot && self.left_click {
            *self.drag_slider = Some(addr);
        }
        if *self.drag_slider == Some(addr) && self.ldown {
            let t = ((self.mx - track_x) / track_w).clamp(0.0, 1.0);
            value.set(min + ((max - min) as f32 * t).round() as i32);
        }
        let cur = value.get();
        let t = if max > min {
            ((cur - min) as f32 / (max - min) as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (_, th) = xdraw::measure_text(label);
        self.dl
            .text(x, y + (20.0 - th) * 0.5, label, theme::COL_TEXT);
        self.dl.rect_filled_rounded(
            track_x,
            y + 8.0,
            track_w,
            4.0,
            Color::rgba(46, 40, 54, 255),
            CornerRadius::all(2.0),
            true,
        );
        self.dl.rect_filled_rounded(
            track_x,
            y + 8.0,
            track_w * t,
            4.0,
            theme::COL_ACCENT,
            CornerRadius::all(2.0),
            true,
        );
        self.dl.circle_filled(
            track_x + track_w * t,
            y + 10.0,
            5.0,
            theme::COL_TEXT,
            0,
            true,
        );
        let text = format!("{cur}");
        let (vw, vh) = xdraw::measure_text(&text);
        self.dl.text(
            x + self.col_w - vw,
            y + (20.0 - vh) * 0.5,
            &text,
            theme::COL_ACCENT,
        );
    }

    fn combo(&mut self, _label: &str, value: &Int, options: &'static [&'static str]) {
        let label = _label;
        let id = self.next_id();
        let (x, y) = self.row(ROW_H);
        let w = self.col_w;
        let box_w = 132.0;
        let box_x = x + w - box_w;
        let hot = self.hover(box_x, y + 1.0, box_w, 19.0);
        if hot && self.left_click {
            if self.open_combo.as_ref().map(|c| c.id) == Some(id) {
                *self.open_combo = None;
            } else {
                let addr = value as *const Int as usize;
                *self.open_combo = Some(ComboPopup {
                    id,
                    x: box_x,
                    y: y + 21.0,
                    w: box_w,
                    addr,
                    options,
                });
            }
        }
        let (_, th) = xdraw::measure_text(label);
        self.dl
            .text(x, y + (20.0 - th) * 0.5, label, theme::COL_TEXT);
        let bg = if hot {
            theme::COL_ELEVATED
        } else {
            theme::COL_DARK
        };
        self.dl
            .rect_filled_rounded(box_x, y + 1.0, box_w, 19.0, bg, CornerRadius::all(2.0), true);
        self.dl.rect_rounded(
            box_x,
            y + 1.0,
            box_w,
            19.0,
            if hot {
                theme::COL_ACCENT.alpha(180)
            } else {
                theme::COL_BORDER
            },
            CornerRadius::all(2.0),
            1.0,
            false,
        );
        let cur = value
            .get()
            .clamp(0, options.len().saturating_sub(1) as i32) as usize;
        let shown = options.get(cur).copied().unwrap_or("");
        let (_, vh) = xdraw::measure_text(shown);
        self.dl
            .text(box_x + 8.0, y + 1.0 + (19.0 - vh) * 0.5, shown, theme::COL_TEXT);
        let cx = box_x + box_w - 12.0;
        let cy = y + 9.0;
        self.dl
            .triangle_filled(cx - 4.0, cy, cx + 4.0, cy, cx, cy + 5.0, theme::COL_TEXT_DIM, true);
    }

    fn color(&mut self, label: &str, value: &SettingColor) {
        let id = self.next_id();
        let (x, y) = self.row(ROW_H);
        let w = self.col_w;
        let sw = 26.0;
        let sh = 13.0;
        let sx = x + w - sw;
        let sy = y + 3.0;
        let hot = self.hover(sx, sy, sw, sh);
        if hot && self.left_click {
            if self.open_color.as_ref().map(|c| c.id) == Some(id) {
                *self.open_color = None;
            } else {
                *self.open_color = Some(ColorPopup {
                    id,
                    x: sx - 130.0,
                    y: y + 21.0,
                    addr: value as *const SettingColor as usize,
                });
            }
        }
        let (_, th) = xdraw::measure_text(label);
        self.dl
            .text(x, y + (20.0 - th) * 0.5, label, theme::COL_TEXT);
        let rgba = value.get();
        self.dl.rect_filled_rounded(
            sx,
            sy,
            sw,
            sh,
            Color::rgba(rgba[0], rgba[1], rgba[2], 255),
            CornerRadius::all(1.0),
            true,
        );
        self.dl.rect_rounded(
            sx,
            sy,
            sw,
            sh,
            theme::COL_BORDER,
            CornerRadius::all(1.0),
            1.0,
            false,
        );
    }

    fn flags(&mut self, label: &str, value: &Flags, labels: &[&str]) {
        self.label(label, theme::COL_TEXT);
        let (x, y) = self.row(ROW_H);
        let n = labels.len() as f32;
        let seg_w = (self.col_w / n).floor();
        for (i, name) in labels.iter().enumerate() {
            let sx = x + i as f32 * seg_w;
            let hot = self.hover(sx, y + 1.0, seg_w - 1.0, 19.0);
            let on = value.get(i);
            if hot && self.left_click {
                value.set(i, !on);
            }
            let bg = if on {
                theme::COL_ACCENT.alpha(70)
            } else if hot {
                theme::COL_ELEVATED
            } else {
                theme::COL_DARK
            };
            self.dl.rect_filled(sx, y + 1.0, seg_w - 2.0, 19.0, bg);
            let (tw, th) = xdraw::measure_text(name);
            let col = if on {
                theme::COL_TEXT
            } else {
                theme::COL_TEXT_DIM
            };
            self.dl.text(
                sx + (seg_w - 2.0 - tw).max(0.0) * 0.5,
                y + 1.0 + (19.0 - th) * 0.5,
                name,
                col,
            );
        }
    }

    fn keybind(&mut self, label: &str, value: &Bound) {
        let (x, y) = self.row(ROW_H);
        let w = self.col_w;
        let box_w = 96.0;
        let box_x = x + w - box_w;
        let active = value.get();
        let key_hot = self.hover(box_x, y + 1.0, box_w - 34.0, 19.0);
        let mode_hot = self.hover(box_x + box_w - 32.0, y + 1.0, 32.0, 19.0);
        let addr = value as *const Bound as usize;
        if key_hot && self.left_click {
            *self.waiting = if *self.waiting == Some(addr) {
                None
            } else {
                Some(addr)
            };
        }
        if mode_hot && self.left_click {
            let next = match value.key.mode.get() {
                settings::BIND_HOLD_ON => settings::BIND_HOLD_OFF,
                settings::BIND_HOLD_OFF => settings::BIND_TOGGLE,
                settings::BIND_TOGGLE => settings::BIND_ALWAYS,
                _ => settings::BIND_HOLD_ON,
            };
            value.key.mode.set(next);
        }
        let (_, th) = xdraw::measure_text(label);
        let col = if active {
            theme::COL_TEXT
        } else {
            theme::COL_TEXT_DIM
        };
        self.dl
            .text(x, y + (20.0 - th) * 0.5, label, col);
        let waiting = *self.waiting == Some(addr);
        let bg = if waiting {
            theme::COL_ACCENT.alpha(70)
        } else if key_hot {
            theme::COL_ELEVATED
        } else {
            theme::COL_DARK
        };
        self.dl
            .rect_filled_rounded(box_x, y + 1.0, box_w, 19.0, bg, CornerRadius::all(2.0), true);
        self.dl.rect_rounded(
            box_x,
            y + 1.0,
            box_w,
            19.0,
            if waiting || key_hot {
                theme::COL_ACCENT.alpha(180)
            } else {
                theme::COL_BORDER
            },
            CornerRadius::all(2.0),
            1.0,
            false,
        );
        let key = value.key.key.get();
        let key_name = if waiting {
            "...".to_owned()
        } else if value.key.mode.get() == settings::BIND_ALWAYS {
            "always".to_owned()
        } else {
            vk_name(key)
        };
        let (kw, kh) = xdraw::measure_text(&key_name);
        self.dl.text(
            box_x + (box_w - 34.0 - kw).max(0.0) * 0.5,
            y + 1.0 + (19.0 - kh) * 0.5,
            &key_name,
            theme::COL_TEXT,
        );
        let mode_name = BIND_NAMES[value.key.mode.get().clamp(0, 3) as usize];
        let (mw, mh) = xdraw::measure_text(mode_name);
        let mode_col = if mode_hot {
            theme::COL_ACCENT
        } else {
            theme::COL_TEXT_DIM
        };
        self.dl.text(
            box_x + box_w - (32.0 + mw) * 0.5,
            y + 1.0 + (19.0 - mh) * 0.5,
            mode_name,
            mode_col,
        );
    }

    fn text_field(&mut self, label: &str, value: &Text) {
        let (x, y) = self.row(ROW_H);
        let w = self.col_w;
        let box_w = 150.0;
        let box_x = x + w - box_w;
        let hot = self.hover(box_x, y + 1.0, box_w, 19.0);
        if hot && self.left_click {
            *self.focus_text = Some(value as *const Text as usize);
        }
        let (_, th) = xdraw::measure_text(label);
        self.dl
            .text(x, y + (20.0 - th) * 0.5, label, theme::COL_TEXT);
        let focused = *self.focus_text == Some(value as *const Text as usize);
        let bg = if focused {
            theme::COL_ACCENT.alpha(50)
        } else {
            theme::COL_DARK
        };
        self.dl
            .rect_filled_rounded(box_x, y + 1.0, box_w, 19.0, bg, CornerRadius::all(2.0), true);
        self.dl.rect_rounded(
            box_x,
            y + 1.0,
            box_w,
            19.0,
            if focused { theme::COL_ACCENT.alpha(180) } else { theme::COL_BORDER },
            CornerRadius::all(2.0),
            1.0,
            false,
        );
        let mut shown = value.get();
        if focused {
            shown.push('_');
        }
        let (tw, th2) = xdraw::measure_text(&shown);
        self.dl.text(
            box_x + 6.0,
            y + 1.0 + (19.0 - th2) * 0.5,
            &theme::truncate(&shown, box_w - 12.0),
            theme::COL_TEXT,
        );
        let _ = tw;
    }

    fn weapon_group(&mut self, current: usize) {
        let (x, y) = self.row(ROW_H);
        let w = self.col_w;
        let box_w = 132.0;
        let box_x = x + w - box_w;
        let labels = ["Pistol", "Heavy pistol", "SMG", "Rifle", "Shotgun", "Sniper"];
        let hot = self.hover(box_x, y + 1.0, box_w, 19.0);
        let (_, th) = xdraw::measure_text("Weapon group");
        self.dl
            .text(x, y + (20.0 - th) * 0.5, "Weapon group", theme::COL_TEXT);
        let bg = if hot {
            theme::COL_ELEVATED
        } else {
            theme::COL_DARK
        };
        self.dl
            .rect_filled_rounded(box_x, y + 1.0, box_w, 19.0, bg, CornerRadius::all(2.0), true);
        self.dl.rect_rounded(
            box_x,
            y + 1.0,
            box_w,
            19.0,
            theme::COL_BORDER,
            CornerRadius::all(2.0),
            1.0,
            false,
        );
        let name = labels[current.min(labels.len() - 1)];
        let (_, vh) = xdraw::measure_text(name);
        self.dl
            .text(box_x + 8.0, y + 1.0 + (19.0 - vh) * 0.5, name, theme::COL_TEXT);
        self.dl
            .line(box_x + box_w - 20.0, y + 11.0, box_x + box_w - 8.0, y + 11.0, theme::COL_TEXT_DIM, 1.0, false);
    }

    fn weapon_picker(&mut self, current: &Int) {
        ui_weapon_picker(self, current);
    }

    fn draw_popups(&mut self) {
        if let Some(popup) = self.open_combo.as_ref().cloned() {
            let h = popup.options.len() as f32 * 20.0 + 2.0;
            self.dl.rect_filled_rounded(
                popup.x,
                popup.y,
                popup.w,
                h,
                theme::COL_ELEVATED,
                CornerRadius::all(2.0),
                true,
            );
            self.dl.rect_rounded(
                popup.x,
                popup.y,
                popup.w,
                h,
                theme::COL_BORDER,
                CornerRadius::all(2.0),
                1.0,
                false,
            );
            let mut chosen = None;
            for (i, opt) in popup.options.iter().enumerate() {
                let iy = popup.y + 1.0 + i as f32 * 20.0;
                let hot = self.hover(popup.x, iy, popup.w, 20.0);
                let (_, oh) = xdraw::measure_text(opt);
                let selected = unsafe { (*(popup.addr as *const Int)).get() } == i as i32;
                if selected {
                    self.dl
                        .rect_filled(popup.x + 2.0, iy + 1.0, popup.w - 4.0, 18.0, theme::COL_ACCENT.alpha(38));
                } else if hot {
                    self.dl.rect_filled(
                        popup.x + 2.0,
                        iy + 1.0,
                        popup.w - 4.0,
                        18.0,
                        Color::rgba(57, 44, 70, 255),
                    );
                }
                let col = if selected {
                    theme::COL_ACCENT
                } else {
                    theme::COL_TEXT
                };
                self.dl
                    .text(popup.x + 8.0, iy + (20.0 - oh) * 0.5, opt, col);
                if hot && self.left_click {
                    chosen = Some(i);
                }
            }
            if let Some(i) = chosen {
                unsafe { (*(popup.addr as *const Int)).set(i as i32) };
                *self.open_combo = None;
            } else if self.left_click
                && !self.hover(popup.x, popup.y, popup.w, h)
            {
                *self.open_combo = None;
            }
        }

        if let Some(popup) = self.open_color.as_ref().cloned() {
            let h = 4.0 * 22.0 + 30.0;
            self.dl.rect_filled_rounded(
                popup.x,
                popup.y,
                130.0,
                h,
                theme::COL_ELEVATED,
                CornerRadius::all(2.0),
                true,
            );
            self.dl.rect_rounded(
                popup.x,
                popup.y,
                130.0,
                h,
                theme::COL_BORDER,
                CornerRadius::all(2.0),
                1.0,
                false,
            );
            let colour = unsafe { &*(popup.addr as *const SettingColor) };
            let rgba = colour.get();
            let labels = ["R", "G", "B", "A"];
            for ch in 0..4usize {
                let sy = popup.y + 6.0 + ch as f32 * 22.0;
                let sx = popup.x + 18.0;
                let tw = 130.0 - 28.0;
                let hot = self.hover(sx, sy, tw, 16.0);
                let mut next = rgba;
                if hot && self.ldown {
                    next[ch] = (((self.mx - sx) / tw).clamp(0.0, 1.0) * 255.0).round() as u8;
                    colour.set_rgba(next);
                }
                let cur = colour.get()[ch];
                let t = cur as f32 / 255.0;
                self.dl
                    .text(popup.x + 5.0, sy + 2.0, labels[ch], theme::COL_TEXT_DIM);
                self.dl.rect_filled_rounded(
                    sx,
                    sy + 6.0,
                    tw,
                    4.0,
                    Color::rgba(46, 40, 54, 255),
                    CornerRadius::all(2.0),
                    true,
                );
                self.dl.rect_filled_rounded(
                    sx,
                    sy + 6.0,
                    tw * t,
                    4.0,
                    theme::COL_ACCENT,
                    CornerRadius::all(2.0),
                    true,
                );
                self.dl
                    .circle_filled(sx + tw * t, sy + 8.0, 5.0, theme::COL_TEXT, 0, true);
            }
            let preview = Color::rgba(rgba[0], rgba[1], rgba[2], 255);
            self.dl.rect_filled_rounded(
                popup.x + 6.0,
                popup.y + h - 22.0,
                118.0,
                16.0,
                preview,
                CornerRadius::all(2.0),
                true,
            );
            if self.left_click && !self.hover(popup.x, popup.y, 130.0, h) {
                *self.open_color = None;
            }
        }
    }
}

fn ui_weapon_picker(ui: &mut Ui<'_>, current: &Int) {
    let items = crate::features::changer::catalog::WEAPONS;
    let (x, y) = ui.row(ROW_H);
    let w = ui.col_w;
    let box_w = 160.0;
    let box_x = x + w - box_w;
    let hot = ui.hover(box_x, y + 1.0, box_w, 19.0);
    let (_, th) = xdraw::measure_text("Weapon");
    ui.dl
        .text(x, y + (20.0 - th) * 0.5, "Weapon", theme::COL_TEXT);
    let bg = if hot {
        theme::COL_ELEVATED
    } else {
        theme::COL_DARK
    };
    ui.dl
        .rect_filled_rounded(box_x, y + 1.0, box_w, 19.0, bg, CornerRadius::all(2.0), true);
    ui.dl.rect_rounded(
        box_x,
        y + 1.0,
        box_w,
        19.0,
        theme::COL_BORDER,
        CornerRadius::all(2.0),
        1.0,
        false,
    );
    let cur = current.get().clamp(0, items.len().saturating_sub(1) as i32) as usize;
    let name = items[cur].name;
    let (_, vh) = xdraw::measure_text(name);
    ui.dl
        .text(box_x + 8.0, y + 1.0 + (19.0 - vh) * 0.5, name, theme::COL_TEXT);
    let id = ui.next_id();
    let open = ui.open_combo.as_ref().map(|c| c.id) == Some(id);
    if hot && ui.left_click {
        if open {
            *ui.open_combo = None;
        } else {
            let mut options: Vec<&'static str> = Vec::with_capacity(items.len());
            for item in items.iter() {
                options.push(item.name);
            }
            *ui.open_combo = Some(ComboPopup {
                id,
                x: box_x,
                y: y + 21.0,
                w: box_w,
                addr: current as *const Int as usize,
                options: Box::leak(options.into_boxed_slice()),
            });
        }
    }
}

pub fn vk_name(vk: i32) -> String {
    match vk {
        0 => "none".to_owned(),
        0x01 => "mouse1".to_owned(),
        0x02 => "mouse2".to_owned(),
        0x04 => "mouse3".to_owned(),
        0x05 => "mouse4".to_owned(),
        0x06 => "mouse5".to_owned(),
        0x08 => "backspace".to_owned(),
        0x09 => "tab".to_owned(),
        0x0D => "enter".to_owned(),
        0x10 => "shift".to_owned(),
        0x11 => "ctrl".to_owned(),
        0x12 => "alt".to_owned(),
        0x1B => "esc".to_owned(),
        0x20 => "space".to_owned(),
        0x25 => "left".to_owned(),
        0x26 => "up".to_owned(),
        0x27 => "right".to_owned(),
        0x28 => "down".to_owned(),
        0x2D => "insert".to_owned(),
        0x2E => "delete".to_owned(),
        0xA0 => "lshift".to_owned(),
        0xA1 => "rshift".to_owned(),
        0xA2 => "lctrl".to_owned(),
        0xA3 => "rctrl".to_owned(),
        0xA4 => "lalt".to_owned(),
        0xA5 => "ralt".to_owned(),
        v if (0x30..=0x39).contains(&v) => format!("{}", (v as u8) as char),
        v if (0x41..=0x5A).contains(&v) => format!("{}", (v as u8) as char),
        v if (0x70..=0x87).contains(&v) => format!("f{}", v - 0x6F),
        v => format!("vk{v:02X}"),
    }
}
