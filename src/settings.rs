//! Runtime settings, mirroring `core/settings.hpp`.
//!
//! Every leaf is an atomic or a small lock so the menu thread and the game
//! threads can touch the same tree without data races.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

// ---------------------------------------------------------------------------
// Leaf types
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct Bool(AtomicBool);

impl Bool {
    pub const fn new(value: bool) -> Self {
        Self(AtomicBool::new(value))
    }
    pub fn get(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
    pub fn set(&self, value: bool) {
        self.0.store(value, Ordering::Relaxed);
    }
    pub fn toggle(&self) -> bool {
        !self.0.fetch_xor(true, Ordering::Relaxed)
    }
}

#[derive(Debug)]
pub struct Num(AtomicU32);

impl Num {
    pub const fn new(value: f32) -> Self {
        Self(AtomicU32::new(value.to_bits()))
    }
    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
    pub fn set(&self, value: f32) {
        self.0.store(value.to_bits(), Ordering::Relaxed);
    }
}

#[derive(Debug)]
pub struct Int(AtomicI32);

impl Int {
    pub const fn new(value: i32) -> Self {
        Self(AtomicI32::new(value))
    }
    pub fn get(&self) -> i32 {
        self.0.load(Ordering::Relaxed)
    }
    pub fn set(&self, value: i32) {
        self.0.store(value, Ordering::Relaxed);
    }
    pub fn add(&self, delta: i32) {
        self.0.fetch_add(delta, Ordering::Relaxed);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
    pub fn floats(self) -> [f32; 4] {
        [
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            self.a as f32 / 255.0,
        ]
    }
    pub fn packed(self) -> u32 {
        (self.r as u32) << 24 | (self.g as u32) << 16 | (self.b as u32) << 8 | self.a as u32
    }
}

#[derive(Debug)]
pub struct Color(AtomicU32);

impl Color {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self(AtomicU32::new(
            (r as u32) << 24 | (g as u32) << 16 | (b as u32) << 8 | a as u32,
        ))
    }
    pub fn get(&self) -> [u8; 4] {
        let packed = self.0.load(Ordering::Relaxed);
        [
            (packed >> 24) as u8,
            (packed >> 16) as u8,
            (packed >> 8) as u8,
            packed as u8,
        ]
    }
    pub fn set(&self, r: u8, g: u8, b: u8, a: u8) {
        self.0.store(
            (r as u32) << 24 | (g as u32) << 16 | (b as u32) << 8 | a as u32,
            Ordering::Relaxed,
        );
    }
    pub fn set_rgba(&self, value: [u8; 4]) {
        self.set(value[0], value[1], value[2], value[3]);
    }
    pub fn floats(&self) -> [f32; 4] {
        let c = self.get();
        [
            c[0] as f32 / 255.0,
            c[1] as f32 / 255.0,
            c[2] as f32 / 255.0,
            c[3] as f32 / 255.0,
        ]
    }
    pub fn rgba(&self) -> Rgba {
        let c = self.get();
        Rgba::new(c[0], c[1], c[2], c[3])
    }
}

#[derive(Debug)]
pub struct Text(Mutex<String>);

impl Text {
    pub fn new(value: &str) -> Self {
        Self(Mutex::new(value.to_owned()))
    }
    pub fn get(&self) -> String {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn set(&self, value: String) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = value;
    }
}

/// Up to 32 booleans packed into one word (hitboxes, info flags, grenades).
#[derive(Debug)]
pub struct Flags(AtomicU32);

impl Flags {
    pub const fn from_bits(bits: u32) -> Self {
        Self(AtomicU32::new(bits))
    }
    pub const fn from_array<const N: usize>(values: [bool; N]) -> Self {
        let mut bits = 0u32;
        let mut i = 0usize;
        while i < N {
            if values[i] {
                bits |= 1 << i;
            }
            i += 1;
        }
        Self(AtomicU32::new(bits))
    }
    pub fn get(&self, index: usize) -> bool {
        index < 32 && self.0.load(Ordering::Relaxed) & (1 << index) != 0
    }
    pub fn set(&self, index: usize, value: bool) {
        if index >= 32 {
            return;
        }
        let mask = 1u32 << index;
        let _ = self
            .0
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |bits| {
                Some(if value { bits | mask } else { bits & !mask })
            });
    }
    pub fn bits(&self) -> u32 {
        self.0.load(Ordering::Relaxed)
    }
}

pub const BIND_HOLD_ON: i32 = 0;
pub const BIND_HOLD_OFF: i32 = 1;
pub const BIND_TOGGLE: i32 = 2;
pub const BIND_ALWAYS: i32 = 3;

/// A setting plus an optional key binding: key in `0..=255`, mode in
/// `BIND_HOLD_ON..=BIND_ALWAYS`. Key `0` with `BIND_ALWAYS` means "no bind".
#[derive(Debug)]
pub struct Key {
    pub key: Int,
    pub mode: Int,
}

impl Key {
    pub const fn always(value: bool) -> Self {
        Self {
            key: Int::new(0),
            mode: Int::new(BIND_ALWAYS),
        }
        .with_value(value)
    }
    pub const fn hold(key: i32) -> Self {
        Self {
            key: Int::new(key),
            mode: Int::new(BIND_HOLD_ON),
        }
        .with_value(false)
    }
    pub const fn toggle(key: i32, value: bool) -> Self {
        Self {
            key: Int::new(key),
            mode: Int::new(BIND_TOGGLE),
        }
        .with_value(value)
    }
    const fn with_value(self, value: bool) -> Self {
        // `Bool` is appended by `Bound` below; this constructor only exists so
        // `always/ hold/ toggle` stay const. See `Bound`.
        let _ = value;
        self
    }
    pub fn set(&self, key: i32, mode: i32) {
        self.key.set(key);
        self.mode.set(mode);
    }

    pub fn mode(&self) -> i32 {
        self.mode.get()
    }

    pub fn key(&self) -> i32 {
        self.key.get()
    }
}

/// A key-bound boolean setting. `value` is the enabled state the menu edits;
/// the bind resolves the effective state in the hook each frame.
#[derive(Debug)]
pub struct Bound {
    pub value: Bool,
    pub key: Key,
}

impl Bound {
    pub const fn always(value: bool) -> Self {
        Self {
            value: Bool::new(value),
            key: Key::always(value),
        }
    }
    pub const fn hold(value: bool, key: i32) -> Self {
        Self {
            value: Bool::new(value),
            key: Key::hold(key),
        }
    }
    pub const fn toggle(value: bool, key: i32) -> Self {
        Self {
            value: Bool::new(value),
            key: Key::toggle(key, value),
        }
    }
    pub fn get(&self) -> bool {
        self.value.get()
    }
    pub fn set(&self, value: bool) {
        self.value.set(value);
    }

    /// True when the bound feature is currently switched on.
    pub fn is_active(&self) -> bool {
        self.value.get()
    }
}

/// Applies every key-bound setting for the current frame. Hold bindings mirror
/// the key state; toggle bindings flip once per key press.
pub fn process_binds() {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    fn down(vk: i32) -> bool {
        vk > 0 && vk < 256 && unsafe { GetAsyncKeyState(vk) as u16 & 0x8000 != 0 }
    }
    fn apply(bound: &Bound, down: &dyn Fn(i32) -> bool) {
        let key = bound.key.key();
        match bound.key.mode() {
            BIND_HOLD_ON => bound.value.set(key > 0 && down(key)),
            BIND_HOLD_OFF => bound.value.set(key <= 0 || !down(key)),
            BIND_TOGGLE => {
                if key <= 0 {
                    return;
                }
                // Edge detection per bound: the previous key state lives in a
                // small table keyed by the bound's stable address.
                static PREV: Mutex<Vec<(usize, bool)>> = Mutex::new(Vec::new());
                let address = bound as *const Bound as usize;
                let pressed = down(key);
                let mut table = PREV.lock().unwrap_or_else(|e| e.into_inner());
                let was = match table.iter_mut().find(|(id, _)| *id == address) {
                    Some((_, state)) => {
                        let previous = *state;
                        *state = pressed;
                        previous
                    }
                    None => {
                        table.push((address, pressed));
                        false
                    }
                };
                if pressed && !was {
                    bound.value.toggle();
                }
            }
            _ => {}
        }
    }
    let combat = &*COMBAT;
    for group in combat.ragebot.groups.iter() {
        apply(&group.min_damage_override, &down);
        apply(&group.hitchance_override, &down);
    }
    for group in combat.legitbot.groups.iter() {
        apply(&group.aimbot, &down);
        apply(&group.triggerbot, &down);
    }
    apply(&combat.antiaim.manual_left, &down);
    apply(&combat.antiaim.manual_right, &down);
    apply(&combat.quickpeek.enabled, &down);
    apply(&combat.duckpeek.enabled, &down);
    apply(&(*MISC).camera.thirdperson, &down);
    let movement = &*MOVEMENT;
    apply(&movement.edgejump, &down);
    apply(&movement.edgestop, &down);
    apply(&movement.slowwalk, &down);
}

// ---------------------------------------------------------------------------
// Combat
// ---------------------------------------------------------------------------

pub const PITCH_NONE: i32 = 0;
pub const PITCH_DOWN: i32 = 1;
pub const PITCH_UP: i32 = 2;
pub const PITCH_ZERO: i32 = 3;
pub const PITCH_CUSTOM: i32 = 4;
pub const PITCH_JITTER: i32 = 5;

pub const YAW_BACKWARD: i32 = 0;
pub const YAW_FORWARD: i32 = 1;
pub const YAW_LEFT: i32 = 2;
pub const YAW_RIGHT: i32 = 3;

pub const YAW_MOD_NONE: i32 = 0;
pub const YAW_MOD_CENTERED_JITTER: i32 = 1;
pub const YAW_MOD_OFFSET_JITTER: i32 = 2;
pub const YAW_MOD_RANDOM_JITTER: i32 = 3;
pub const YAW_MOD_SPIN: i32 = 4;

pub const SOUND_SHOP_CLICK: i32 = 0;
pub const SOUND_HOME_CLICK: i32 = 1;
pub const SOUND_BELL: i32 = 2;
pub const SOUND_KILLCARD: i32 = 3;
pub const SOUND_BULLET_CASING: i32 = 4;
pub const SOUND_COIN_PICKUP: i32 = 5;
pub const SOUND_ITEM_DROP: i32 = 6;
pub const SOUND_POPCAN: i32 = 7;
pub const SOUND_KEY_PRESS: i32 = 8;
pub const SOUND_CUSTOM: i32 = 9;

pub const MARKER_CLASSIC: i32 = 0;
pub const MARKER_DAMAGE: i32 = 1;
pub const MARKER_BOTH: i32 = 2;

pub const BULLET_IMPACT_OVERLAY: i32 = 0;
pub const BULLET_IMPACT_SPARKS: i32 = 1;
pub const BULLET_IMPACT_BOTH: i32 = 2;

pub struct RageWeaponGroup {
    pub autostop: Bool,
    pub max_fov: Num,
    pub hitchance: Int,
    pub min_damage: Int,
    pub min_damage_override_value: Int,
    pub min_damage_override: Bound,
    pub hitchance_override_value: Int,
    pub hitchance_override: Bound,
    pub pointscale: Num,
    pub dynamic_pointscale: Bool,
    pub hitboxes: Flags,
}

impl RageWeaponGroup {
    const fn new() -> Self {
        Self {
            autostop: Bool::new(true),
            max_fov: Num::new(180.0),
            hitchance: Int::new(60),
            min_damage: Int::new(30),
            min_damage_override_value: Int::new(11),
            min_damage_override: Bound::always(false),
            hitchance_override_value: Int::new(75),
            hitchance_override: Bound::always(false),
            pointscale: Num::new(85.0),
            dynamic_pointscale: Bool::new(true),
            hitboxes: Flags::from_array([true, true, true, true, true, true]),
        }
    }
}

pub const RAGE_GROUP_COUNT: usize = 6;

pub struct Ragebot {
    pub enabled: Bool,
    pub silent: Bool,
    pub double_tap: Bool,
    pub no_spread: Bool,
    pub resolver: Bool,
    pub resolver_order: Int,
    pub groups: [RageWeaponGroup; RAGE_GROUP_COUNT],
}

impl Ragebot {
    const fn new() -> Self {
        let mut groups = [const { RageWeaponGroup::new() }; RAGE_GROUP_COUNT];
        // Default binds: pistol (index 0) and sniper (index 4) hold mouse5/space.
        groups[0].min_damage_override = Bound::hold(false, 0x06); // VK_XBUTTON2
        groups[0].hitchance_override = Bound::hold(false, 0x20); // VK_SPACE
        groups[4].min_damage_override = Bound::hold(false, 0x06);
        groups[4].hitchance_override = Bound::hold(false, 0x20);
        Self {
            enabled: Bool::new(false),
            silent: Bool::new(true),
            double_tap: Bool::new(false),
            no_spread: Bool::new(false),
            resolver: Bool::new(false),
            resolver_order: Int::new(1),
            groups,
        }
    }
    pub fn get_group(&self, weapon_type: u32) -> &RageWeaponGroup {
        let idx = weapon_type.saturating_sub(crate::cstypes::weapon_type::PISTOL) as usize;
        &self.groups[if idx < RAGE_GROUP_COUNT { idx } else { 2 }]
    }
}

pub struct LegitWeaponGroup {
    pub aimbot: Bound,
    pub autostop: Bool,
    pub autoscope: Bool,
    pub fov: Num,
    pub smooth: Int,
    pub hitboxes: Flags,
    pub rcs: Bool,
    pub rcs_min: Int,
    pub rcs_max: Int,
    pub standalone_rcs: Bool,
    pub standalone_rcs_strength: Int,
    pub standalone_rcs_min: Int,
    pub standalone_rcs_max: Int,
    pub triggerbot: Bound,
    pub trigger_delay: Int,
    pub trigger_hitchance: Int,
    pub trigger_head_only: Bool,
    pub give_me_your_seed: Bool,
    pub autowall: Bool,
    pub min_damage: Int,
    pub visualize_fov: Bool,
    pub fov_color: Color,
}

impl LegitWeaponGroup {
    const fn new() -> Self {
        Self {
            aimbot: Bound::hold(false, 0x06),
            autostop: Bool::new(true),
            autoscope: Bool::new(true),
            fov: Num::new(5.0),
            smooth: Int::new(5),
            hitboxes: Flags::from_array([true, false, false, false, false]),
            rcs: Bool::new(true),
            rcs_min: Int::new(95),
            rcs_max: Int::new(105),
            standalone_rcs: Bool::new(false),
            standalone_rcs_strength: Int::new(100),
            standalone_rcs_min: Int::new(95),
            standalone_rcs_max: Int::new(105),
            triggerbot: Bound::hold(false, 0x05), // VK_XBUTTON1
            trigger_delay: Int::new(5),
            trigger_hitchance: Int::new(80),
            trigger_head_only: Bool::new(false),
            give_me_your_seed: Bool::new(false),
            autowall: Bool::new(true),
            min_damage: Int::new(101),
            visualize_fov: Bool::new(true),
            fov_color: Color::new(255, 255, 255, 150),
        }
    }
}

pub struct Legitbot {
    pub enabled: Bool,
    pub groups: [LegitWeaponGroup; RAGE_GROUP_COUNT],
}

impl Legitbot {
    const fn new() -> Self {
        Self {
            enabled: Bool::new(false),
            groups: [const { LegitWeaponGroup::new() }; RAGE_GROUP_COUNT],
        }
    }
    pub fn get_group(&self, weapon_type: u32) -> &LegitWeaponGroup {
        let idx = weapon_type.saturating_sub(crate::cstypes::weapon_type::PISTOL) as usize;
        &self.groups[if idx < RAGE_GROUP_COUNT { idx } else { 2 }]
    }
}

pub struct Antiaim {
    pub enabled: Bool,
    pub pitch: Int,
    pub custom_pitch: Num,
    pub pitch_jitter_min: Num,
    pub pitch_jitter_max: Num,
    pub pitch_jitter_interval: Int,
    pub yaw_base: Int,
    pub yaw_offset: Num,
    pub yaw_modifier: Int,
    pub yaw_jitter_range: Num,
    pub yaw_jitter_interval: Int,
    pub spin_speed: Num,
    pub static_manual: Bool,
    pub auto_yaw_adjust: Bool,
    pub roll_compensation: Num,
    pub manual_left: Bound,
    pub manual_right: Bound,
    pub hide_shots: Bool,
    pub avoid_backstab: Bool,
    pub direction_indicator: Bool,
    pub direction_indicator_color: Color,
    pub direction_indicator_glow: Bool,
    pub direction_indicator_glow_strength: Num,
}

impl Antiaim {
    const fn new() -> Self {
        Self {
            enabled: Bool::new(true),
            pitch: Int::new(PITCH_DOWN),
            custom_pitch: Num::new(0.0),
            pitch_jitter_min: Num::new(-89.0),
            pitch_jitter_max: Num::new(89.0),
            pitch_jitter_interval: Int::new(2),
            yaw_base: Int::new(YAW_BACKWARD),
            yaw_offset: Num::new(0.0),
            yaw_modifier: Int::new(YAW_MOD_NONE),
            yaw_jitter_range: Num::new(30.0),
            yaw_jitter_interval: Int::new(2),
            spin_speed: Num::new(180.0),
            static_manual: Bool::new(true),
            auto_yaw_adjust: Bool::new(true),
            roll_compensation: Num::new(33.0),
            manual_left: Bound::toggle(false, b'Z' as i32),
            manual_right: Bound::toggle(false, b'C' as i32),
            hide_shots: Bool::new(true),
            avoid_backstab: Bool::new(true),
            direction_indicator: Bool::new(true),
            direction_indicator_color: Color::new(173, 192, 255, 220),
            direction_indicator_glow: Bool::new(true),
            direction_indicator_glow_strength: Num::new(0.55),
        }
    }
}

pub struct QuickPeek {
    pub enabled: Bound,
    pub color: Color,
    pub retrack_color: Color,
}

impl QuickPeek {
    const fn new() -> Self {
        Self {
            enabled: Bound::hold(false, b'V' as i32),
            color: Color::new(173, 192, 255, 255),
            retrack_color: Color::new(255, 171, 234, 255),
        }
    }
}

pub struct DuckPeek {
    pub enabled: Bound,
}

impl DuckPeek {
    const fn new() -> Self {
        Self {
            enabled: Bound::hold(false, 0xA4), // VK_LMENU
        }
    }
}

pub struct Lagcomp {
    pub max_backtrack_ticks: Int,
}

impl Lagcomp {
    const fn new() -> Self {
        Self {
            max_backtrack_ticks: Int::new(12),
        }
    }
}

pub struct Zeusbot {
    pub enabled: Bool,
    pub drop_after: Bool,
    pub max_fov: Num,
}

impl Zeusbot {
    const fn new() -> Self {
        Self {
            enabled: Bool::new(true),
            drop_after: Bool::new(true),
            max_fov: Num::new(180.0),
        }
    }
}

pub struct Autos {
    pub revolver: Bool,
    pub scope: Bool,
}

impl Autos {
    const fn new() -> Self {
        Self {
            revolver: Bool::new(true),
            scope: Bool::new(true),
        }
    }
}

pub struct Knifebot {
    pub enabled: Bool,
    pub max_fov: Num,
}

impl Knifebot {
    const fn new() -> Self {
        Self {
            enabled: Bool::new(true),
            max_fov: Num::new(180.0),
        }
    }
}

pub struct PenCrosshair {
    pub enabled: Bool,
    pub can_penetrate_fill: Color,
    pub can_penetrate_outline: Color,
    pub blocked_fill: Color,
    pub blocked_outline: Color,
    pub glow: Bool,
    pub glow_strength: Num,
}

impl PenCrosshair {
    const fn new() -> Self {
        Self {
            enabled: Bool::new(false),
            can_penetrate_fill: Color::new(173, 192, 255, 120),
            can_penetrate_outline: Color::new(173, 192, 255, 210),
            blocked_fill: Color::new(252, 217, 240, 80),
            blocked_outline: Color::new(252, 217, 240, 160),
            glow: Bool::new(true),
            glow_strength: Num::new(1.0),
        }
    }
}

pub struct Combat {
    pub ragebot: Ragebot,
    pub legitbot: Legitbot,
    pub antiaim: Antiaim,
    pub quickpeek: QuickPeek,
    pub duckpeek: DuckPeek,
    pub lagcomp: Lagcomp,
    pub zeusbot: Zeusbot,
    pub autos: Autos,
    pub knifebot: Knifebot,
    pub penetration_crosshair: PenCrosshair,
}

impl Combat {
    const fn new() -> Self {
        Self {
            ragebot: Ragebot::new(),
            legitbot: Legitbot::new(),
            antiaim: Antiaim::new(),
            quickpeek: QuickPeek::new(),
            duckpeek: DuckPeek::new(),
            lagcomp: Lagcomp::new(),
            zeusbot: Zeusbot::new(),
            autos: Autos::new(),
            knifebot: Knifebot::new(),
            penetration_crosshair: PenCrosshair::new(),
        }
    }
    pub fn ragebot(&self) -> bool {
        self.ragebot.enabled.get()
    }
}

// ---------------------------------------------------------------------------
// ESP
// ---------------------------------------------------------------------------

pub const CHAM_LIQUID: i32 = 0;
pub const CHAM_METALLIC: i32 = 1;
pub const CHAM_MATTE: i32 = 2;
pub const CHAM_FLAT: i32 = 3;
pub const CHAM_BLOOM: i32 = 4;
pub const CHAM_OUTLINES: i32 = 5;
pub const CHAM_GLOW: i32 = 6;
pub const CHAM_ELECTRIC: i32 = 7;
pub const CHAM_DISTORTION: i32 = 8;
pub const CHAM_HOLOGRAM: i32 = 9;
pub const CHAM_PEARL: i32 = 10;
pub const CHAM_LIQUID_IGNOREZ: i32 = 11;
pub const CHAM_MATTE_IGNOREZ: i32 = 12;
pub const CHAM_FLAT_IGNOREZ: i32 = 13;
pub const CHAM_BLOOM_IGNOREZ: i32 = 14;
pub const CHAM_OUTLINES_IGNOREZ: i32 = 15;
pub const CHAM_GLOW_IGNOREZ: i32 = 16;
pub const CHAM_DISTORTION_IGNOREZ: i32 = 17;
pub const CHAM_HOLOGRAM_IGNOREZ: i32 = 18;
pub const CHAM_COUNT: usize = 19;

pub const DISPLAY_TEXT: i32 = 0;
pub const DISPLAY_ICON: i32 = 1;
pub const DISPLAY_TEXT_AND_ICON: i32 = 2;

pub const BOX_FULL: i32 = 0;
pub const BOX_CORNERED: i32 = 1;

pub const BAR_LEFT: i32 = 0;
pub const BAR_TOP: i32 = 1;
pub const BAR_BOTTOM: i32 = 2;

pub const INFO_MONEY: usize = 0;
pub const INFO_ARMOR: usize = 1;
pub const INFO_KIT: usize = 2;
pub const INFO_SCOPED: usize = 3;
pub const INFO_DEFUSING: usize = 4;
pub const INFO_FLASHED: usize = 5;
pub const INFO_PING: usize = 6;
pub const INFO_DISTANCE: usize = 7;

#[derive(Debug)]
pub struct ChamsLayer {
    pub enabled: Bool,
    pub color: Color,
    pub material: Int,
}

impl ChamsLayer {
    const fn off() -> Self {
        Self {
            enabled: Bool::new(false),
            color: Color::new(255, 255, 255, 255),
            material: Int::new(CHAM_MATTE),
        }
    }
    const fn on(color: Color, material: i32) -> Self {
        Self {
            enabled: Bool::new(true),
            color,
            material: Int::new(material),
        }
    }
}

#[derive(Debug)]
pub struct ChamsConfig {
    pub enabled: Bool,
    pub primary: ChamsLayer,
    pub secondary: ChamsLayer,
    pub overlay: ChamsLayer,
}

impl ChamsConfig {
    const fn off() -> Self {
        Self {
            enabled: Bool::new(false),
            primary: ChamsLayer::off(),
            secondary: ChamsLayer::off(),
            overlay: ChamsLayer::off(),
        }
    }
}

pub struct GlowTarget {
    pub enabled: Bool,
    pub color: Color,
}

impl GlowTarget {
    const fn new(enabled: bool, color: Color) -> Self {
        Self {
            enabled: Bool::new(enabled),
            color,
        }
    }
}

pub struct PlayerBox {
    pub enabled: Bool,
    pub style: Int,
    pub outline: Bool,
    pub corner_length: Num,
    pub color: Color,
}

pub struct PlayerSkeleton {
    pub enabled: Bool,
    pub kind: Int,
    pub thickness: Num,
    pub visible_color: Color,
    pub occluded_color: Color,
}

pub struct PlayerHealthBar {
    pub enabled: Bool,
    pub position: Int,
    pub outline: Bool,
    pub gradient: Bool,
    pub show_value: Bool,
    pub glow: Bool,
    pub full_color: Color,
    pub low_color: Color,
    pub text_color: Color,
    pub glow_color: Color,
    pub glow_strength: Num,
}

pub struct PlayerAmmoBar {
    pub enabled: Bool,
    pub position: Int,
    pub outline: Bool,
    pub gradient: Bool,
    pub show_value: Bool,
    pub glow: Bool,
    pub full_color: Color,
    pub low_color: Color,
    pub text_color: Color,
    pub glow_color: Color,
    pub glow_strength: Num,
}

pub struct PlayerInfoFlags {
    pub enabled: Bool,
    pub flags: Flags,
    pub money_color: Color,
    pub armor_color: Color,
    pub kit_color: Color,
    pub scoped_color: Color,
    pub defusing_color: Color,
    pub flashed_color: Color,
    pub distance_color: Color,
}

pub struct PlayerName {
    pub enabled: Bool,
    pub color: Color,
}

pub struct PlayerWeapon {
    pub enabled: Bool,
    pub display: Int,
    pub text_color: Color,
    pub icon_color: Color,
}

pub struct PlayerOof {
    pub enabled: Bool,
    pub glow: Bool,
    pub width: Num,
    pub height: Num,
    pub radius_x: Num,
    pub radius_y: Num,
    pub glow_strength: Num,
    pub visible_color: Color,
    pub occluded_color: Color,
}

pub struct PlayerOverlay {
    pub enabled: Bool,
    pub bbox: PlayerBox,
    pub skeleton: PlayerSkeleton,
    pub health_bar: PlayerHealthBar,
    pub ammo_bar: PlayerAmmoBar,
    pub info_flags: PlayerInfoFlags,
    pub name: PlayerName,
    pub weapon: PlayerWeapon,
    pub oof_arrow: PlayerOof,
}

impl PlayerOverlay {
    const fn new(enabled_default: bool) -> Self {
        Self {
            enabled: Bool::new(enabled_default),
            bbox: PlayerBox {
                enabled: Bool::new(false),
                style: Int::new(BOX_CORNERED),
                outline: Bool::new(true),
                corner_length: Num::new(10.0),
                color: Color::new(173, 192, 255, 255),
            },
            skeleton: PlayerSkeleton {
                enabled: Bool::new(false),
                kind: Int::new(0),
                thickness: Num::new(1.5),
                visible_color: Color::new(173, 192, 255, 255),
                occluded_color: Color::new(220, 225, 240, 255),
            },
            health_bar: PlayerHealthBar {
                enabled: Bool::new(true),
                position: Int::new(BAR_LEFT),
                outline: Bool::new(true),
                gradient: Bool::new(true),
                show_value: Bool::new(true),
                glow: Bool::new(true),
                full_color: Color::new(173, 192, 255, 255),
                low_color: Color::new(130, 145, 200, 255),
                text_color: Color::new(255, 255, 255, 255),
                glow_color: Color::new(173, 192, 255, 255),
                glow_strength: Num::new(0.55),
            },
            ammo_bar: PlayerAmmoBar {
                enabled: Bool::new(true),
                position: Int::new(BAR_BOTTOM),
                outline: Bool::new(true),
                gradient: Bool::new(true),
                show_value: Bool::new(false),
                glow: Bool::new(true),
                full_color: Color::new(255, 171, 234, 255),
                low_color: Color::new(255, 210, 244, 255),
                text_color: Color::new(255, 255, 255, 255),
                glow_color: Color::new(173, 192, 255, 255),
                glow_strength: Num::new(0.55),
            },
            info_flags: PlayerInfoFlags {
                enabled: Bool::new(true),
                flags: Flags::from_array([false, false, false, true, true, true, true, false]),
                money_color: Color::new(160, 210, 140, 255),
                armor_color: Color::new(220, 225, 240, 255),
                kit_color: Color::new(173, 192, 255, 255),
                scoped_color: Color::new(220, 225, 240, 255),
                defusing_color: Color::new(173, 192, 255, 255),
                flashed_color: Color::new(240, 230, 170, 255),
                distance_color: Color::new(185, 190, 205, 255),
            },
            name: PlayerName {
                enabled: Bool::new(true),
                color: Color::new(255, 255, 255, 225),
            },
            weapon: PlayerWeapon {
                enabled: Bool::new(true),
                display: Int::new(DISPLAY_TEXT_AND_ICON),
                text_color: Color::new(255, 255, 255, 225),
                icon_color: Color::new(255, 255, 255, 225),
            },
            oof_arrow: PlayerOof {
                enabled: Bool::new(true),
                glow: Bool::new(true),
                width: Num::new(20.0),
                height: Num::new(15.0),
                radius_x: Num::new(200.0),
                radius_y: Num::new(200.0),
                glow_strength: Num::new(1.0),
                visible_color: Color::new(255, 171, 234, 255),
                occluded_color: Color::new(173, 192, 255, 255),
            },
        }
    }
}

pub struct PlayerChams {
    pub enemy: ChamsConfig,
    pub enemy_ragdoll: ChamsConfig,
    pub team: ChamsConfig,
    pub team_ragdoll: ChamsConfig,
    pub local: ChamsConfig,
    pub local_ragdoll: ChamsConfig,
}

impl PlayerChams {
    fn new() -> Self {
        Self {
            enemy: ChamsConfig {
                enabled: Bool::new(true),
                primary: ChamsLayer::on(Color::new(173, 192, 255, 150), CHAM_FLAT),
                secondary: ChamsLayer::on(Color::new(255, 208, 243, 118), CHAM_MATTE_IGNOREZ),
                overlay: ChamsLayer::off(),
            },
            enemy_ragdoll: ChamsConfig::off(),
            team: ChamsConfig::off(),
            team_ragdoll: ChamsConfig::off(),
            local: ChamsConfig {
                enabled: Bool::new(true),
                primary: ChamsLayer::off(),
                secondary: ChamsLayer::off(),
                overlay: ChamsLayer::on(Color::new(173, 192, 255, 175), CHAM_OUTLINES),
            },
            local_ragdoll: ChamsConfig::off(),
        }
    }
}

pub struct PlayerGlow {
    pub enemy: GlowTarget,
    pub enemy_ragdoll: GlowTarget,
    pub team: GlowTarget,
    pub team_ragdoll: GlowTarget,
    pub local: GlowTarget,
    pub local_ragdoll: GlowTarget,
}

impl PlayerGlow {
    fn new() -> Self {
        Self {
            enemy: GlowTarget::new(true, Color::new(173, 192, 255, 40)),
            enemy_ragdoll: GlowTarget::new(false, Color::new(173, 192, 255, 40)),
            team: GlowTarget::new(true, Color::new(225, 225, 225, 40)),
            team_ragdoll: GlowTarget::new(false, Color::new(173, 192, 255, 40)),
            local: GlowTarget::new(false, Color::new(252, 217, 240, 50)),
            local_ragdoll: GlowTarget::new(false, Color::new(173, 192, 255, 40)),
        }
    }
}

pub struct EspPlayer {
    pub overlay: [PlayerOverlay; 2],
    pub chams: PlayerChams,
    pub glow: PlayerGlow,
}

impl EspPlayer {
    fn new() -> Self {
        Self {
            overlay: [PlayerOverlay::new(true), PlayerOverlay::new(false)],
            chams: PlayerChams::new(),
            glow: PlayerGlow::new(),
        }
    }
}

pub struct EspViewmodel {
    pub weapon: ChamsConfig,
    pub arms: ChamsConfig,
}

impl EspViewmodel {
    fn new() -> Self {
        Self {
            weapon: ChamsConfig {
                enabled: Bool::new(true),
                primary: ChamsLayer::off(),
                secondary: ChamsLayer::off(),
                overlay: ChamsLayer::on(Color::new(217, 173, 202, 175), CHAM_GLOW),
            },
            arms: ChamsConfig {
                enabled: Bool::new(true),
                primary: ChamsLayer::on(Color::new(173, 192, 255, 255), CHAM_OUTLINES),
                secondary: ChamsLayer::off(),
                overlay: ChamsLayer::on(Color::new(173, 192, 255, 255), CHAM_OUTLINES),
            },
        }
    }
}

pub struct EspLocalAlpha {
    pub enabled: Bool,
    pub opacity: Num,
    pub only_scoped: Bool,
}

pub const ITEM_GROUP_NAMES: [&str; 6] = ["pistol", "smg", "rifle", "shotgun", "sniper", "utility"];

pub struct ItemOverlayGroup {
    pub display: Int,
    pub max_distance: Num,
    pub text_color: Color,
    pub icon_color: Color,
}

pub struct ItemOverlay {
    pub enabled: Bool,
    pub toggles: Flags,
    pub groups: [ItemOverlayGroup; 6],
}

impl ItemOverlay {
    fn new() -> Self {
        Self {
            enabled: Bool::new(true),
            toggles: Flags::from_array([false, false, false, false, true, true]),
            groups: [
                ItemOverlayGroup {
                    display: Int::new(DISPLAY_ICON),
                    max_distance: Num::new(50.0),
                    text_color: Color::new(255, 255, 255, 225),
                    icon_color: Color::new(255, 255, 255, 225),
                },
                ItemOverlayGroup {
                    display: Int::new(DISPLAY_ICON),
                    max_distance: Num::new(50.0),
                    text_color: Color::new(255, 255, 255, 225),
                    icon_color: Color::new(255, 255, 255, 225),
                },
                ItemOverlayGroup {
                    display: Int::new(DISPLAY_ICON),
                    max_distance: Num::new(50.0),
                    text_color: Color::new(255, 255, 255, 225),
                    icon_color: Color::new(255, 255, 255, 225),
                },
                ItemOverlayGroup {
                    display: Int::new(DISPLAY_ICON),
                    max_distance: Num::new(50.0),
                    text_color: Color::new(255, 255, 255, 225),
                    icon_color: Color::new(255, 255, 255, 225),
                },
                ItemOverlayGroup {
                    display: Int::new(DISPLAY_TEXT_AND_ICON),
                    max_distance: Num::new(100.0),
                    text_color: Color::new(255, 255, 255, 225),
                    icon_color: Color::new(255, 255, 255, 225),
                },
                ItemOverlayGroup {
                    display: Int::new(DISPLAY_TEXT_AND_ICON),
                    max_distance: Num::new(100.0),
                    text_color: Color::new(255, 255, 255, 225),
                    icon_color: Color::new(255, 255, 255, 225),
                },
            ],
        }
    }
    pub fn is_active(&self, group: usize) -> bool {
        group < 6 && self.toggles.get(group)
    }
    pub fn group(&self, group: usize) -> &ItemOverlayGroup {
        &self.groups[if group < 6 { group } else { 2 }]
    }
}

pub struct ItemChams {
    pub enabled: Bool,
    pub toggles: Flags,
    pub groups: [ChamsConfig; 6],
}

impl ItemChams {
    fn new() -> Self {
        let mut groups = [
            ChamsConfig::off(),
            ChamsConfig::off(),
            ChamsConfig::off(),
            ChamsConfig::off(),
            ChamsConfig::off(),
            ChamsConfig::off(),
        ];
        groups[4].primary = ChamsLayer::on(Color::new(173, 192, 255, 255), CHAM_FLAT);
        groups[5].primary = ChamsLayer::on(Color::new(173, 192, 255, 255), CHAM_FLAT);
        Self {
            enabled: Bool::new(true),
            toggles: Flags::from_array([false, false, false, false, true, true]),
            groups,
        }
    }
    pub fn is_active(&self, group: usize) -> bool {
        group < 6 && self.toggles.get(group)
    }
    pub fn group(&self, group: usize) -> &ChamsConfig {
        &self.groups[if group < 6 { group } else { 2 }]
    }
}

pub struct ItemGlow {
    pub enabled: Bool,
    pub toggles: Flags,
    pub groups: [GlowTarget; 6],
}

impl ItemGlow {
    fn new() -> Self {
        Self {
            enabled: Bool::new(true),
            toggles: Flags::from_array([false, false, false, false, true, true]),
            groups: [
                GlowTarget::new(false, Color::new(173, 192, 255, 75)),
                GlowTarget::new(false, Color::new(173, 192, 255, 75)),
                GlowTarget::new(false, Color::new(173, 192, 255, 75)),
                GlowTarget::new(false, Color::new(173, 192, 255, 75)),
                GlowTarget::new(false, Color::new(173, 192, 255, 50)),
                GlowTarget::new(false, Color::new(173, 192, 255, 50)),
            ],
        }
    }
    pub fn is_active(&self, group: usize) -> bool {
        group < 6 && self.toggles.get(group)
    }
    pub fn group(&self, group: usize) -> &GlowTarget {
        &self.groups[if group < 6 { group } else { 2 }]
    }
}

pub struct EspItem {
    pub overlay: ItemOverlay,
    pub chams: ItemChams,
    pub glow: ItemGlow,
}

impl EspItem {
    fn new() -> Self {
        Self {
            overlay: ItemOverlay::new(),
            chams: ItemChams::new(),
            glow: ItemGlow::new(),
        }
    }
}

pub const PROJ_GROUP_NAMES: [&str; 6] = [
    "he grenade",
    "flashbang",
    "smoke",
    "molotov",
    "decoy",
    "inferno",
];

pub struct ProjectileOverlayGroup {
    pub display: Int,
    pub max_distance: Num,
    pub text_color: Color,
    pub icon_color: Color,
}

pub struct ProjectileInfernos {
    pub fill_color: Color,
    pub outline_color: Color,
    pub outline_thickness: Num,
    pub glow: Bool,
    pub glow_strength: Num,
}

pub struct ProjectileIndicatorGroup {
    pub enabled: Bool,
    pub arc_color: Color,
    pub icon_color: Color,
    pub background_color: Color,
    pub glow: Bool,
    pub glow_strength: Num,
}

pub struct ProjectileOverlay {
    pub enabled: Bool,
    pub toggles: Flags,
    pub groups: [ProjectileOverlayGroup; 5],
    pub infernos: ProjectileInfernos,
    pub indicator_groups: [ProjectileIndicatorGroup; 3],
    pub indicator_visible: Flags,
}

const fn projectile_group() -> ProjectileOverlayGroup {
    ProjectileOverlayGroup {
        display: Int::new(DISPLAY_TEXT_AND_ICON),
        max_distance: Num::new(100.0),
        text_color: Color::new(255, 255, 255, 225),
        icon_color: Color::new(255, 255, 255, 225),
    }
}

const fn indicator_group() -> ProjectileIndicatorGroup {
    ProjectileIndicatorGroup {
        enabled: Bool::new(true),
        arc_color: Color::new(173, 192, 255, 225),
        icon_color: Color::new(255, 255, 255, 225),
        background_color: Color::new(0, 0, 0, 175),
        glow: Bool::new(true),
        glow_strength: Num::new(1.0),
    }
}

impl ProjectileOverlay {
    fn new() -> Self {
        let mut indicators = [const { indicator_group() }; 3];
        indicators[2].arc_color = Color::new(255, 171, 234, 225);
        Self {
            enabled: Bool::new(true),
            toggles: Flags::from_array([true, true, true, true, true, true]),
            groups: [const { projectile_group() }; 5],
            infernos: ProjectileInfernos {
                fill_color: Color::new(173, 192, 255, 50),
                outline_color: Color::new(255, 171, 234, 150),
                outline_thickness: Num::new(1.5),
                glow: Bool::new(true),
                glow_strength: Num::new(0.55),
            },
            indicator_groups: indicators,
            indicator_visible: Flags::from_bits(0),
        }
    }
    pub fn is_active(&self, group: usize) -> bool {
        group < 6 && self.toggles.get(group)
    }
    pub fn group(&self, group: usize) -> &ProjectileOverlayGroup {
        &self.groups[if group < 5 { group } else { 0 }]
    }
    pub fn indicator(&self, group: usize) -> &ProjectileIndicatorGroup {
        &self.indicator_groups[if group < 3 { group } else { 0 }]
    }
}

pub struct EspProjectile {
    pub overlay: ProjectileOverlay,
}

impl EspProjectile {
    fn new() -> Self {
        Self {
            overlay: ProjectileOverlay::new(),
        }
    }
}

pub struct EspOther {
    pub bomb_timer: Bool,
    pub spectator_list: Bool,
}

pub struct Esp {
    pub player: EspPlayer,
    pub viewmodel: EspViewmodel,
    pub local_alpha: EspLocalAlpha,
    pub item: EspItem,
    pub projectile: EspProjectile,
    pub other: EspOther,
}

impl Esp {
    fn new() -> Self {
        Self {
            player: EspPlayer::new(),
            viewmodel: EspViewmodel::new(),
            local_alpha: EspLocalAlpha {
                enabled: Bool::new(true),
                opacity: Num::new(0.5),
                only_scoped: Bool::new(true),
            },
            item: EspItem::new(),
            projectile: EspProjectile::new(),
            other: EspOther {
                bomb_timer: Bool::new(true),
                spectator_list: Bool::new(true),
            },
        }
    }
}

// ---------------------------------------------------------------------------
// Changer
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct AppliedSkin {
    pub paint_kit_id: i32,
    pub wear: f32,
    pub seed: i32,
    pub stattrak: bool,
}

impl Default for AppliedSkin {
    fn default() -> Self {
        Self {
            paint_kit_id: 0,
            wear: 0.01,
            seed: 0,
            stattrak: false,
        }
    }
}

pub struct Changer {
    pub skins: Mutex<HashMap<i16, AppliedSkin>>,
    pub agents: Mutex<(i16, i16)>,
    pub selected_weapon: Int,
    pub paint_kit: Int,
    pub wear: Num,
    pub seed: Int,
    pub stattrak: Bool,
    pub ct_agent: Int,
    pub t_agent: Int,
}

impl Changer {
    fn new() -> Self {
        Self {
            skins: Mutex::new(HashMap::new()),
            agents: Mutex::new((0, 0)),
            selected_weapon: Int::new(0),
            paint_kit: Int::new(0),
            wear: Num::new(0.01),
            seed: Int::new(0),
            stattrak: Bool::new(false),
            ct_agent: Int::new(0),
            t_agent: Int::new(0),
        }
    }

    /// Stores the current editor values for the selected catalog weapon.
    pub fn apply_selected(&self) {
        let items = crate::features::changer::catalog::WEAPONS;
        let idx = self
            .selected_weapon
            .get()
            .clamp(0, items.len().saturating_sub(1) as i32) as usize;
        let Some(weapon) = items.get(idx) else {
            return;
        };
        if let Ok(mut skins) = self.skins.lock() {
            skins.insert(
                weapon.def_index,
                AppliedSkin {
                    paint_kit_id: self.paint_kit.get(),
                    wear: self.wear.get().clamp(0.0, 1.0),
                    seed: self.seed.get(),
                    stattrak: self.stattrak.get(),
                },
            );
        }
        crate::features::changer::save();
    }

    pub fn clear_selected(&self) {
        let items = crate::features::changer::catalog::WEAPONS;
        let idx = self
            .selected_weapon
            .get()
            .clamp(0, items.len().saturating_sub(1) as i32) as usize;
        if let Some(weapon) = items.get(idx) {
            if let Ok(mut skins) = self.skins.lock() {
                skins.remove(&weapon.def_index);
            }
        }
        crate::features::changer::save();
    }

    pub fn apply_agents(&self) {
        if let Ok(mut agents) = self.agents.lock() {
            *agents = (self.ct_agent.get() as i16, self.t_agent.get() as i16);
        }
        crate::features::changer::save();
    }
}

// ---------------------------------------------------------------------------
// Misc
// ---------------------------------------------------------------------------

pub struct ScoreboardWeapons {
    pub enabled: Bool,
    pub color: Color,
}

pub struct NameChanger {
    pub clantag: Bool,
    pub override_name: Bool,
    pub name: Text,
}

pub struct ProjectileTrajectory {
    pub enabled: Bool,
    pub straight_throw: Bool,
    pub held_color: Color,
    pub thrown_color: Color,
    pub will_deal_damage_held_color: Color,
    pub will_deal_damage_thrown_color: Color,
    pub glow: Bool,
    pub glow_strength: Num,
}

pub struct Impacts {
    pub hit_log: Bool,
    pub hit_log_duration: Num,
    pub miss_log: Bool,
    pub miss_log_duration: Num,
    pub hit_sound: Bool,
    pub hit_sound_type: Int,
    pub hit_sound_volume: Num,
    pub custom_hit_sound: Text,
    pub death_sound: Bool,
    pub death_sound_type: Int,
    pub death_sound_volume: Num,
    pub custom_death_sound: Text,
    pub hit_effect: Bool,
    pub hit_effect_color: Color,
    pub hit_effect_duration: Num,
    pub hit_effect_strength: Num,
    pub death_effect: Bool,
    pub death_effect_color: Color,
    pub bullet_impact_effect: Bool,
    pub bullet_impact_effect_type: Int,
    pub bullet_impact_effect_fill_color: Color,
    pub bullet_impact_effect_edge_color: Color,
    pub bullet_impact_effect_color_spark: Color,
    pub bullet_impact_effect_duration: Num,
    pub bullet_impact_effect_glow: Bool,
    pub bullet_impact_effect_glow_strength: Num,
    pub bullet_tracers: Bool,
    pub bullet_tracer_color: Color,
    pub bullet_tracer_duration: Num,
    pub hit_marker: Bool,
    pub hit_marker_type: Int,
    pub hit_marker_duration: Num,
    pub hit_marker_color: Color,
    pub hit_marker_glow: Bool,
    pub hit_marker_glow_strength: Num,
}

pub struct Removals {
    pub crosshair: Bool,
    pub scope: Bool,
    pub skybox_fog: Bool,
    pub overhead: Bool,
    pub legs: Bool,
    pub skybox_3d: Bool,
    pub recoil: Bool,
    pub decals: Bool,
    pub smoke: Bool,
    pub flash_alpha: Num,
}

pub struct Camera {
    pub change_fov: Bool,
    pub fov: Num,
    pub scoped_fov_override: Bool,
    pub scoped_fov: Num,
    pub thirdperson: Bound,
    pub thirdperson_distance: Num,
    pub thirdperson_hull_size: Num,
    pub change_aspect_ratio: Bool,
    pub aspect_ratio: Num,
}

pub struct ViewmodelAdjust {
    pub enabled: Bool,
    pub offset_x: Num,
    pub offset_y: Num,
    pub offset_z: Num,
    pub fov: Num,
}

pub struct HudCrosshair {
    pub enabled: Bool,
    pub size: Num,
    pub outline: Num,
    pub color: Color,
    pub outline_color: Color,
}

pub struct HudScope {
    pub enabled: Bool,
    pub line_length: Num,
    pub gap: Num,
    pub thickness: Num,
    pub anim_speed: Num,
    pub color: Color,
    pub fade_in: Bool,
    pub glow: Bool,
    pub glow_strength: Num,
}

pub struct HudVelocity {
    pub counter: Bool,
    pub chart: Bool,
    pub color: Color,
    pub bottom_offset: Num,
    pub chart_width: Num,
    pub chart_height: Num,
}

pub struct PostProcess {
    pub chromatic_aberration: Bool,
    pub chromatic_aberration_intensity: Num,
}

pub struct Dlight {
    pub enabled: Bool,
    pub color: Color,
    pub radius: Num,
    pub z_offset: Num,
}

pub struct Autobuy {
    pub enabled: Bool,
    pub primary_weapon: Int,
    pub secondary_weapon: Int,
    pub armor: Bool,
    pub defuser: Bool,
    pub taser: Bool,
    pub grenades: Flags,
}

pub struct Watermark {
    pub enabled: Bool,
    pub show_fps: Bool,
    pub show_ping: Bool,
    pub show_time: Bool,
    pub show_user: Bool,
    pub show_map: Bool,
    pub show_tick: Bool,
    pub show_velocity: Bool,
}

pub const WIDGET_MODERN: i32 = 0;
pub const WIDGET_CLASSIC: i32 = 1;
pub const WIDGET_NEO: i32 = 2;
pub const WIDGET_GLASS: i32 = 3;

pub struct WidgetGlass {
    pub text_color: Color,
    pub icon_color: Color,
    pub per_stat_icon_colors: Bool,
    pub logo_icon_color: Color,
    pub fps_icon_color: Color,
    pub ping_icon_color: Color,
    pub time_icon_color: Color,
    pub vel_icon_color: Color,
    pub warn_text_color: Color,
    pub warn_icon_color: Color,
    pub ping_warn_threshold: Int,
    pub bg_color: Color,
    pub shadow_color: Color,
    pub avatar_ring_color: Color,
    pub blur_strength: Num,
    pub shadow_strength: Num,
    pub shadow_spread: Num,
    pub icon_size: Num,
    pub pill_height: Num,
    pub section_gap: Num,
    pub pad_x: Num,
    pub show_avatar: Bool,
}

pub struct WidgetsCfg {
    pub style: Int,
    pub glass: WidgetGlass,
}

pub struct Misc {
    pub scoreboard_weapons: ScoreboardWeapons,
    pub name_changer: NameChanger,
    pub projectile_trajectory: ProjectileTrajectory,
    pub impacts: Impacts,
    pub removals: Removals,
    pub camera: Camera,
    pub viewmodel_adjust: ViewmodelAdjust,
    pub hud_crosshair: HudCrosshair,
    pub hud_scope: HudScope,
    pub hud_velocity: HudVelocity,
    pub post_process: PostProcess,
    pub dlight: Dlight,
    pub autobuy: Autobuy,
    pub preserve_killfeed: Bool,
    pub reveal_radar: Bool,
    pub disable_game_logs: Bool,
    pub menu_key: Int,
    pub watermark: Watermark,
    pub widgets: WidgetsCfg,
}

impl Misc {
    fn new() -> Self {
        Self {
            scoreboard_weapons: ScoreboardWeapons {
                enabled: Bool::new(false),
                color: Color::new(255, 255, 0, 255),
            },
            name_changer: NameChanger {
                clantag: Bool::new(false),
                override_name: Bool::new(false),
                name: Text::new("Player"),
            },
            projectile_trajectory: ProjectileTrajectory {
                enabled: Bool::new(true),
                straight_throw: Bool::new(true),
                held_color: Color::new(173, 192, 255, 255),
                thrown_color: Color::new(220, 225, 240, 255),
                will_deal_damage_held_color: Color::new(252, 217, 240, 255),
                will_deal_damage_thrown_color: Color::new(252, 217, 240, 255),
                glow: Bool::new(true),
                glow_strength: Num::new(1.0),
            },
            impacts: Impacts {
                hit_log: Bool::new(true),
                hit_log_duration: Num::new(3.5),
                miss_log: Bool::new(true),
                miss_log_duration: Num::new(4.5),
                hit_sound: Bool::new(true),
                hit_sound_type: Int::new(SOUND_KILLCARD),
                hit_sound_volume: Num::new(25.0),
                custom_hit_sound: Text::new("hit.wav"),
                death_sound: Bool::new(true),
                death_sound_type: Int::new(SOUND_BELL),
                death_sound_volume: Num::new(20.0),
                custom_death_sound: Text::new("kill.wav"),
                hit_effect: Bool::new(true),
                hit_effect_color: Color::new(173, 192, 255, 255),
                hit_effect_duration: Num::new(0.75),
                hit_effect_strength: Num::new(60.0),
                death_effect: Bool::new(true),
                death_effect_color: Color::new(173, 192, 255, 255),
                bullet_impact_effect: Bool::new(true),
                bullet_impact_effect_type: Int::new(BULLET_IMPACT_OVERLAY),
                bullet_impact_effect_fill_color: Color::new(173, 192, 255, 85),
                bullet_impact_effect_edge_color: Color::new(173, 192, 255, 255),
                bullet_impact_effect_color_spark: Color::new(173, 192, 255, 255),
                bullet_impact_effect_duration: Num::new(2.5),
                bullet_impact_effect_glow: Bool::new(true),
                bullet_impact_effect_glow_strength: Num::new(1.0),
                bullet_tracers: Bool::new(false),
                bullet_tracer_color: Color::new(173, 192, 255, 255),
                bullet_tracer_duration: Num::new(0.5),
                hit_marker: Bool::new(true),
                hit_marker_type: Int::new(MARKER_CLASSIC),
                hit_marker_duration: Num::new(2.5),
                hit_marker_color: Color::new(255, 255, 255, 255),
                hit_marker_glow: Bool::new(true),
                hit_marker_glow_strength: Num::new(1.0),
            },
            removals: Removals {
                crosshair: Bool::new(true),
                scope: Bool::new(true),
                skybox_fog: Bool::new(true),
                overhead: Bool::new(true),
                legs: Bool::new(true),
                skybox_3d: Bool::new(true),
                recoil: Bool::new(true),
                decals: Bool::new(true),
                smoke: Bool::new(true),
                flash_alpha: Num::new(25.0),
            },
            camera: Camera {
                change_fov: Bool::new(true),
                fov: Num::new(115.0),
                scoped_fov_override: Bool::new(false),
                scoped_fov: Num::new(40.0),
                thirdperson: Bound::toggle(true, 0x04), // VK_MBUTTON
                thirdperson_distance: Num::new(85.0),
                thirdperson_hull_size: Num::new(12.0),
                change_aspect_ratio: Bool::new(false),
                aspect_ratio: Num::new(1.333),
            },
            viewmodel_adjust: ViewmodelAdjust {
                enabled: Bool::new(false),
                offset_x: Num::new(0.0),
                offset_y: Num::new(0.0),
                offset_z: Num::new(0.0),
                fov: Num::new(68.0),
            },
            hud_crosshair: HudCrosshair {
                enabled: Bool::new(true),
                size: Num::new(1.0),
                outline: Num::new(1.0),
                color: Color::new(173, 192, 255, 255),
                outline_color: Color::new(15, 15, 25, 200),
            },
            hud_scope: HudScope {
                enabled: Bool::new(true),
                line_length: Num::new(125.0),
                gap: Num::new(8.0),
                thickness: Num::new(0.5),
                anim_speed: Num::new(10.0),
                color: Color::new(173, 192, 255, 255),
                fade_in: Bool::new(true),
                glow: Bool::new(true),
                glow_strength: Num::new(1.0),
            },
            hud_velocity: HudVelocity {
                counter: Bool::new(false),
                chart: Bool::new(false),
                color: Color::new(173, 192, 255, 255),
                bottom_offset: Num::new(80.0),
                chart_width: Num::new(200.0),
                chart_height: Num::new(44.0),
            },
            post_process: PostProcess {
                chromatic_aberration: Bool::new(false),
                chromatic_aberration_intensity: Num::new(0.003),
            },
            dlight: Dlight {
                enabled: Bool::new(false),
                color: Color::new(255, 255, 255, 255),
                radius: Num::new(300.0),
                z_offset: Num::new(2.0),
            },
            autobuy: Autobuy {
                enabled: Bool::new(true),
                primary_weapon: Int::new(3),
                secondary_weapon: Int::new(3),
                armor: Bool::new(true),
                defuser: Bool::new(true),
                taser: Bool::new(true),
                grenades: Flags::from_array([true, true, true, false, false]),
            },
            preserve_killfeed: Bool::new(true),
            reveal_radar: Bool::new(true),
            disable_game_logs: Bool::new(true),
            menu_key: Int::new(0x2D), // VK_INSERT
            watermark: Watermark {
                enabled: Bool::new(true),
                show_fps: Bool::new(true),
                show_ping: Bool::new(true),
                show_time: Bool::new(true),
                show_user: Bool::new(true),
                show_map: Bool::new(true),
                show_tick: Bool::new(true),
                show_velocity: Bool::new(true),
            },
            widgets: WidgetsCfg {
                style: Int::new(WIDGET_MODERN),
                glass: WidgetGlass {
                    text_color: Color::new(235, 238, 248, 255),
                    icon_color: Color::new(173, 192, 255, 255),
                    per_stat_icon_colors: Bool::new(false),
                    logo_icon_color: Color::new(173, 192, 255, 255),
                    fps_icon_color: Color::new(173, 192, 255, 255),
                    ping_icon_color: Color::new(173, 192, 255, 255),
                    time_icon_color: Color::new(173, 192, 255, 255),
                    vel_icon_color: Color::new(173, 192, 255, 255),
                    warn_text_color: Color::new(255, 92, 92, 255),
                    warn_icon_color: Color::new(255, 92, 92, 255),
                    ping_warn_threshold: Int::new(80),
                    bg_color: Color::new(12, 14, 20, 155),
                    shadow_color: Color::new(0, 0, 0, 255),
                    avatar_ring_color: Color::new(255, 255, 255, 40),
                    blur_strength: Num::new(1.0),
                    shadow_strength: Num::new(1.4),
                    shadow_spread: Num::new(1.2),
                    icon_size: Num::new(15.0),
                    pill_height: Num::new(32.0),
                    section_gap: Num::new(16.0),
                    pad_x: Num::new(14.0),
                    show_avatar: Bool::new(true),
                },
            },
        }
    }
}

// ---------------------------------------------------------------------------
// Movement
// ---------------------------------------------------------------------------

pub struct Movement {
    pub bhop: Bool,
    pub airstrafe: Bool,
    pub subtick_strafer: Bool,
    pub airstrafe_fully_directional: Bool,
    pub jumpbug: Bool,
    pub fastladder: Bool,
    pub edgejump: Bound,
    pub edgestop: Bound,
    pub edgebug: Bool,
    pub edgebug_mode: Int,
    pub edgebug_passes: Int,
    pub edgebug_include_jump_steps: Bool,
    pub slowwalk: Bound,
    pub slowwalk_speed: Num,
    pub test_strafer: Bool,
    pub velocity_debug: Bool,
    pub velocity_debug_reset_on_land: Bool,
    pub moonwalk: Bool,
}

impl Movement {
    const fn new() -> Self {
        Self {
            bhop: Bool::new(true),
            airstrafe: Bool::new(true),
            subtick_strafer: Bool::new(false),
            airstrafe_fully_directional: Bool::new(true),
            jumpbug: Bool::new(true),
            fastladder: Bool::new(true),
            edgejump: Bound::hold(false, b'E' as i32),
            edgestop: Bound::hold(false, b'N' as i32),
            edgebug: Bool::new(false),
            edgebug_mode: Int::new(1),
            edgebug_passes: Int::new(1),
            edgebug_include_jump_steps: Bool::new(false),
            slowwalk: Bound::hold(false, b'P' as i32),
            slowwalk_speed: Num::new(33.0),
            test_strafer: Bool::new(false),
            velocity_debug: Bool::new(false),
            velocity_debug_reset_on_land: Bool::new(true),
            moonwalk: Bool::new(false),
        }
    }
    // Compatibility accessors used by the movement features.
    pub fn bhop(&self) -> bool {
        self.bhop.get()
    }
    pub fn airstrafe(&self) -> bool {
        self.airstrafe.get()
    }
    pub fn airstrafe_fully_directional(&self) -> bool {
        self.airstrafe_fully_directional.get()
    }
    pub fn jumpbug(&self) -> bool {
        self.jumpbug.get()
    }
    pub fn fastladder(&self) -> bool {
        self.fastladder.get()
    }
    pub fn edgejump(&self) -> bool {
        self.edgejump.get()
    }
    pub fn edgestop(&self) -> bool {
        self.edgestop.get()
    }
    pub fn edgebug(&self) -> bool {
        self.edgebug.get()
    }
    pub fn edgebug_include_jump_steps(&self) -> bool {
        self.edgebug_include_jump_steps.get()
    }
    pub fn slowwalk(&self) -> bool {
        self.slowwalk.get()
    }
    pub fn edgebug_mode(&self) -> i32 {
        self.edgebug_mode.get().clamp(0, 4)
    }
    pub fn edgebug_passes(&self) -> i32 {
        self.edgebug_passes.get().clamp(1, 5)
    }
    pub fn slowwalk_speed(&self) -> f32 {
        self.slowwalk_speed.get()
    }
}

// ---------------------------------------------------------------------------
// World
// ---------------------------------------------------------------------------

pub const WEATHER_SNOW: i32 = 0;
pub const WEATHER_RAIN: i32 = 1;
pub const WEATHER_STARS: i32 = 2;

pub struct Weather {
    pub enabled: Bool,
    pub kind: Int,
    pub color: Color,
    pub fog_enabled: Bool,
    pub fog_density: Num,
    pub fog_anisotropy: Num,
    pub fog_draw_distance: Num,
    pub fog_color: Color,
    pub wetness: Bool,
    pub wetness_density: Num,
    pub wetness_speed: Num,
    pub wind: Bool,
    pub wind_strength: Num,
    pub wind_direction: Num,
    pub wind_turbulence: Num,
}

impl Weather {
    const fn new() -> Self {
        Self {
            enabled: Bool::new(true),
            kind: Int::new(WEATHER_SNOW),
            color: Color::new(117, 120, 142, 144),
            fog_enabled: Bool::new(true),
            fog_density: Num::new(0.5),
            fog_anisotropy: Num::new(0.5),
            fog_draw_distance: Num::new(8000.0),
            fog_color: Color::new(160, 175, 210, 255),
            wetness: Bool::new(false),
            wetness_density: Num::new(1.8),
            wetness_speed: Num::new(0.8),
            wind: Bool::new(true),
            wind_strength: Num::new(3.0),
            wind_direction: Num::new(0.0),
            wind_turbulence: Num::new(1.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3Setting {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub struct Scene {
    pub skybox: Bool,
    pub selected_skybox: Int,
    pub custom_color: Bool,
    pub skybox_color: Color,
    pub cloud_color: Color,
    pub sun_color: Color,
    pub lighting: Bool,
    pub lighting_color: Color,
    pub lighting_intensity: Num,
    pub lighting_rotation: Mutex<Vec3Setting>,
    pub world_setting: Bool,
    pub world_color: Color,
    pub bloom: Bool,
    pub bloom_value: Num,
    pub gamma: Bool,
    pub gamma_value: Num,
    pub dof: Bool,
    pub dof_near_blurry: Num,
    pub dof_near_crisp: Num,
    pub dof_far_crisp: Num,
    pub dof_far_blurry: Num,
    pub ambient: Bool,
    pub ambient_color: Color,
    pub ambient_intensity: Num,
}

impl Scene {
    fn new() -> Self {
        Self {
            skybox: Bool::new(true),
            selected_skybox: Int::new(0),
            custom_color: Bool::new(true),
            skybox_color: Color::new(249, 103, 206, 255),
            cloud_color: Color::new(173, 192, 255, 0),
            sun_color: Color::new(173, 192, 255, 0),
            lighting: Bool::new(true),
            lighting_color: Color::new(173, 192, 255, 255),
            lighting_intensity: Num::new(0.85),
            lighting_rotation: Mutex::new(Vec3Setting {
                x: -0.9,
                y: 0.3,
                z: 0.2,
            }),
            world_setting: Bool::new(true),
            world_color: Color::new(115, 125, 160, 255),
            bloom: Bool::new(true),
            bloom_value: Num::new(2.0),
            gamma: Bool::new(true),
            gamma_value: Num::new(2.2),
            dof: Bool::new(true),
            dof_near_blurry: Num::new(0.0),
            dof_near_crisp: Num::new(5.0),
            dof_far_crisp: Num::new(600.0),
            dof_far_blurry: Num::new(1400.0),
            ambient: Bool::new(true),
            ambient_color: Color::new(233, 145, 255, 255),
            ambient_intensity: Num::new(1.1),
        }
    }
}

pub struct World {
    pub weather: Weather,
    pub scene: Scene,
}

impl World {
    fn new() -> Self {
        Self {
            weather: Weather::new(),
            scene: Scene::new(),
        }
    }
}

// ---------------------------------------------------------------------------
// Global access
// ---------------------------------------------------------------------------

pub static COMBAT: std::sync::LazyLock<Combat> = std::sync::LazyLock::new(Combat::new);
pub static ESP: std::sync::LazyLock<Esp> = std::sync::LazyLock::new(Esp::new);
pub static CHANGER: std::sync::LazyLock<Changer> = std::sync::LazyLock::new(Changer::new);
pub static MISC: std::sync::LazyLock<Misc> = std::sync::LazyLock::new(Misc::new);
pub static MOVEMENT: std::sync::LazyLock<Movement> = std::sync::LazyLock::new(Movement::new);
pub static WORLD: std::sync::LazyLock<World> = std::sync::LazyLock::new(World::new);

pub struct Settings {
    pub combat: &'static Combat,
    pub esp: &'static Esp,
    pub changer: &'static Changer,
    pub misc: &'static Misc,
    pub movement: &'static Movement,
    pub world: &'static World,
}

static SETTINGS: OnceLock<Settings> = OnceLock::new();

pub fn get() -> &'static Settings {
    SETTINGS.get_or_init(|| Settings {
        combat: &COMBAT,
        esp: &ESP,
        changer: &CHANGER,
        misc: &MISC,
        movement: &MOVEMENT,
        world: &WORLD,
    })
}

/// Keeps the manual-left/manual-right pair mutually exclusive, matching
/// `settings::finalize_binds`.
pub fn finalize_binds() {
    let aa = &COMBAT.antiaim;
    if aa.manual_left.get() && aa.manual_right.get() {
        aa.manual_right.set(false);
    }
}
