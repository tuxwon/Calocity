pub const TICK_INTERVAL: f32 = 0.015625;

pub fn time_to_ticks(time: f32) -> i32 {
    (0.5 + time / TICK_INTERVAL) as i32
}

pub mod bone_ids {
    pub const HEAD: u32 = 7;
    pub const NECK: u32 = 6;
    pub const SPINE_1: u32 = 2;
    pub const SPINE_2: u32 = 3;
    pub const SPINE_3: u32 = 4;
    pub const SPINE_4: u32 = 23;
    pub const PELVIS: u32 = 1;
    pub const LEFT_CLAVICLE: u32 = 8;
    pub const LEFT_SHOULDER: u32 = 9;
    pub const LEFT_ELBOW: u32 = 10;
    pub const LEFT_HAND: u32 = 11;
    pub const RIGHT_CLAVICLE: u32 = 12;
    pub const RIGHT_SHOULDER: u32 = 13;
    pub const RIGHT_ELBOW: u32 = 14;
    pub const RIGHT_HAND: u32 = 15;
    pub const LEFT_HIP: u32 = 17;
    pub const LEFT_KNEE: u32 = 18;
    pub const LEFT_FOOT: u32 = 19;
    pub const RIGHT_HIP: u32 = 20;
    pub const RIGHT_KNEE: u32 = 21;
    pub const RIGHT_FOOT: u32 = 22;
}

pub mod hit_groups {
    pub const GENERIC: u32 = 0;
    pub const HEAD: u32 = 1;
    pub const CHEST: u32 = 2;
    pub const STOMACH: u32 = 3;
    pub const LEFTARM: u32 = 4;
    pub const RIGHTARM: u32 = 5;
    pub const LEFTLEG: u32 = 6;
    pub const RIGHTLEG: u32 = 7;
    pub const NECK: u32 = 8;
    pub const GEAR: u32 = 10;
}

pub mod weapon_type {
    pub const KNIFE: u32 = 0;
    pub const PISTOL: u32 = 1;
    pub const SMG: u32 = 2;
    pub const RIFLE: u32 = 3;
    pub const SHOTGUN: u32 = 4;
    pub const SNIPER: u32 = 5;
    pub const LMG: u32 = 6;
    pub const C4: u32 = 7;
    pub const TASER: u32 = 8;
    pub const GRENADE: u32 = 9;
    pub const EQUIPMENT: u32 = 10;
    pub const HEALTHSHOT: u32 = 11;
}

pub mod command_buttons {
    pub const IN_ATTACK: u64 = 1 << 0;
    pub const IN_JUMP: u64 = 1 << 1;
    pub const IN_DUCK: u64 = 1 << 2;
    pub const IN_FORWARD: u64 = 1 << 3;
    pub const IN_BACK: u64 = 1 << 4;
    pub const IN_USE: u64 = 1 << 5;
    pub const IN_LEFT: u64 = 1 << 7;
    pub const IN_RIGHT: u64 = 1 << 8;
    pub const IN_MOVELEFT: u64 = 1 << 9;
    pub const IN_MOVERIGHT: u64 = 1 << 10;
    pub const IN_SECOND_ATTACK: u64 = 1 << 11;
    pub const IN_RELOAD: u64 = 1 << 13;
    pub const IN_SPRINT: u64 = 1 << 16;
    pub const IN_JOYAUTOSPRINT: u64 = 1 << 17;
    pub const IN_SHOWSCORES: u64 = 1 << 33;
    pub const IN_ZOOM: u64 = 1 << 34;
    pub const IN_LOOKATWEAPON: u64 = 1 << 35;
}

pub mod move_type {
    pub const NONE: u8 = 0;
    pub const OBSOLETE: u8 = 1;
    pub const WALK: u8 = 2;
    pub const FLY: u8 = 3;
    pub const FLY_GRAVITY: u8 = 4;
    pub const VPHYSICS: u8 = 5;
    pub const PUSH: u8 = 6;
    pub const NOCLIP: u8 = 7;
    pub const OBSERVER: u8 = 8;
    pub const LADDER: u8 = 9;
    pub const CUSTOM: u8 = 10;
    pub const LAST: u8 = 11;
}

pub mod entity_flags {
    pub const ON_GROUND: u32 = 1 << 0;
    pub const DUCKING: u32 = 1 << 1;
    pub const WATER_JUMP: u32 = 1 << 3;
    pub const ON_TRAIN: u32 = 1 << 4;
    pub const IN_RAIN: u32 = 1 << 5;
    pub const FROZEN: u32 = 1 << 6;
    pub const AT_CONTROLS: u32 = 1 << 7;
    pub const CLIENT: u32 = 1 << 8;
    pub const FAKE_CLIENT: u32 = 1 << 9;
    pub const IN_WATER: u32 = 1 << 10;
    pub const HIDE_HUD_SCOPE: u32 = 1 << 11;
}

pub mod item_definition_index {
    pub const WEAPON_NONE: u16 = 0;
    pub const WEAPON_DESERT_EAGLE: u16 = 1;
    pub const WEAPON_DUAL_BERETTAS: u16 = 2;
    pub const WEAPON_FIVE_SEVEN: u16 = 3;
    pub const WEAPON_GLOCK_18: u16 = 4;
    pub const WEAPON_AK_47: u16 = 7;
    pub const WEAPON_AUG: u16 = 8;
    pub const WEAPON_AWP: u16 = 9;
    pub const WEAPON_FAMAS: u16 = 10;
    pub const WEAPON_G3SG1: u16 = 11;
    pub const WEAPON_GALIL_AR: u16 = 13;
    pub const WEAPON_M249: u16 = 14;
    pub const WEAPON_M4A4: u16 = 16;
    pub const WEAPON_MAC_10: u16 = 17;
    pub const WEAPON_P90: u16 = 19;
    pub const WEAPON_REPULSOR_DEVICE: u16 = 20;
    pub const WEAPON_MP5_SD: u16 = 23;
    pub const WEAPON_UMP_45: u16 = 24;
    pub const WEAPON_XM1014: u16 = 25;
    pub const WEAPON_PP_BIZON: u16 = 26;
    pub const WEAPON_MAG_7: u16 = 27;
    pub const WEAPON_NEGEV: u16 = 28;
    pub const WEAPON_SAWED_OFF: u16 = 29;
    pub const WEAPON_TEC_9: u16 = 30;
    pub const WEAPON_ZEUS_X27: u16 = 31;
    pub const WEAPON_P2000: u16 = 32;
    pub const WEAPON_MP7: u16 = 33;
    pub const WEAPON_MP9: u16 = 34;
    pub const WEAPON_NOVA: u16 = 35;
    pub const WEAPON_P250: u16 = 36;
    pub const WEAPON_RIOT_SHIELD: u16 = 37;
    pub const WEAPON_SCAR_20: u16 = 38;
    pub const WEAPON_SG_553: u16 = 39;
    pub const WEAPON_SSG_08: u16 = 40;
    pub const WEAPON_KNIFE0: u16 = 41;
    pub const WEAPON_KNIFE1: u16 = 42;
    pub const WEAPON_FLASHBANG: u16 = 43;
    pub const WEAPON_HIGH_EXPLOSIVE_GRENADE: u16 = 44;
    pub const WEAPON_SMOKE_GRENADE: u16 = 45;
    pub const WEAPON_MOLOTOV: u16 = 46;
    pub const WEAPON_DECOY_GRENADE: u16 = 47;
    pub const WEAPON_INCENDIARY_GRENADE: u16 = 48;
    pub const WEAPON_C4_EXPLOSIVE: u16 = 49;
    pub const WEAPON_KEVLAR_VEST: u16 = 50;
    pub const WEAPON_KEVLAR_AND_HELMET: u16 = 51;
    pub const WEAPON_HEAVY_ASSAULT_SUIT: u16 = 52;
    pub const WEAPON_NO_LOCALIZED_NAME0: u16 = 54;
    pub const WEAPON_DEFUSE_KIT: u16 = 55;
    pub const WEAPON_RESCUE_KIT: u16 = 56;
    pub const WEAPON_MEDI_SHOT: u16 = 57;
    pub const WEAPON_MUSIC_KIT: u16 = 58;
    pub const WEAPON_KNIFE2: u16 = 59;
    pub const WEAPON_M4A1_S: u16 = 60;
    pub const WEAPON_USP_S: u16 = 61;
    pub const WEAPON_TRADE_UP_CONTRACT: u16 = 62;
    pub const WEAPON_CZ75_AUTO: u16 = 63;
    pub const WEAPON_R8_REVOLVER: u16 = 64;
    pub const WEAPON_TACTICAL_AWARENESS_GRENADE: u16 = 68;
    pub const WEAPON_BARE_HANDS: u16 = 69;
    pub const WEAPON_BREACH_CHARGE: u16 = 70;
    pub const WEAPON_TABLET: u16 = 72;
    pub const WEAPON_KNIFE3: u16 = 74;
    pub const WEAPON_AXE: u16 = 75;
    pub const WEAPON_HAMMER: u16 = 76;
    pub const WEAPON_WRENCH: u16 = 78;
    pub const WEAPON_SPECTRAL_SHIV: u16 = 80;
    pub const WEAPON_FIRE_BOMB: u16 = 81;
    pub const WEAPON_DIVERSION_DEVICE: u16 = 82;
    pub const WEAPON_FRAG_GRENADE: u16 = 83;
    pub const WEAPON_SNOWBALL: u16 = 84;
    pub const WEAPON_BUMP_MINE: u16 = 85;
    pub const WEAPON_BAYONET: u16 = 500;
    pub const WEAPON_CLASSIC_KNIFE: u16 = 503;
    pub const WEAPON_FLIP_KNIFE: u16 = 505;
    pub const WEAPON_GUT_KNIFE: u16 = 506;
    pub const WEAPON_KARAMBIT: u16 = 507;
    pub const WEAPON_M9_BAYONET: u16 = 508;
    pub const WEAPON_HUNTSMAN_KNIFE: u16 = 509;
    pub const WEAPON_FALCHION_KNIFE: u16 = 512;
    pub const WEAPON_BOWIE_KNIFE: u16 = 514;
    pub const WEAPON_BUTTERFLY_KNIFE: u16 = 515;
    pub const WEAPON_SHADOW_DAGGERS: u16 = 516;
    pub const WEAPON_PARACORD_KNIFE: u16 = 517;
    pub const WEAPON_SURVIVAL_KNIFE: u16 = 518;
    pub const WEAPON_URSUS_KNIFE: u16 = 519;
    pub const WEAPON_NAVAJA_KNIFE: u16 = 520;
    pub const WEAPON_NOMAD_KNIFE: u16 = 521;
    pub const WEAPON_STILETTO_KNIFE: u16 = 522;
    pub const WEAPON_TALON_KNIFE: u16 = 523;
    pub const WEAPON_SKELETON_KNIFE: u16 = 525;
}

/// Integer tick plus fractional part, matching the game's tick-fraction math.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TickFraction {
    pub tick: i32,
    pub frac: f32,
}

impl TickFraction {
    fn split(value: f32) -> (f32, f32) {
        let integer = value.trunc();
        let mut frac = value - integer;
        let mut integer = integer;
        if frac < 0.0 {
            frac += 1.0;
            if frac < 1.0 {
                integer -= 1.0;
            } else {
                frac = 0.0;
            }
        }
        (integer, frac)
    }

    fn to_tick(value: f32) -> i32 {
        if (-2147483600.0..2147483600.0).contains(&value) {
            value as i32
        } else {
            0
        }
    }

    pub fn from_value(value: f32) -> Self {
        let (integer, fractional) = Self::split(value);
        let mut out = Self {
            tick: Self::to_tick(integer),
            frac: fractional,
        };
        if out.frac < 0.0 || out.frac >= 1.0 {
            out.normalize();
        }
        out
    }

    pub fn subtract_value(self, value: f32) -> Self {
        self.subtract(Self::from_value(value))
    }

    pub fn normalize(&mut self) {
        let (integer, fractional) = Self::split(self.frac);
        let extra = Self::to_tick(integer);
        if fractional < 0.0 || fractional >= 1.0 {
            let mut inner = Self::default();
            inner.normalize_raw(fractional);
            self.tick += inner.tick;
            self.frac = inner.frac;
        } else {
            self.tick += extra;
            self.frac = fractional;
        }
    }

    pub fn subtract(self, other: Self) -> Self {
        let mut out = Self {
            frac: self.frac - other.frac,
            tick: self.tick - other.tick,
        };
        if out.frac < 0.0 {
            out.frac += 1.0;
            if out.frac < 1.0 {
                out.tick -= 1;
            } else {
                out.frac = 0.0;
            }
        }
        if out.frac < 0.0 || out.frac >= 1.0 {
            out.normalize();
        }
        out
    }

    fn normalize_raw(&mut self, value: f32) {
        let (integer, fractional) = Self::split(value);
        self.tick += Self::to_tick(integer);
        self.frac = fractional;
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct StrongHandle {
    pub binding: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct KeyValues3 {
    pub metadata: u64,
    pub payload: u64,
}

const _: () = assert!(std::mem::size_of::<KeyValues3>() == 0x10);

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Kv3Id {
    pub format: *const u8,
    pub guid_low: usize,
    pub guid_high: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct EventHash {
    pub hash: usize,
    pub string: *const u8,
}
