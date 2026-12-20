//! Item definition catalog for the skin changer menu.

pub struct CatalogWeapon {
    pub name: &'static str,
    pub def_index: i16,
    pub is_knife: bool,
    pub is_glove: bool,
}

const fn weapon(name: &'static str, def_index: i16) -> CatalogWeapon {
    CatalogWeapon {
        name,
        def_index,
        is_knife: false,
        is_glove: false,
    }
}

const fn knife(name: &'static str, def_index: i16) -> CatalogWeapon {
    CatalogWeapon {
        name,
        def_index,
        is_knife: true,
        is_glove: false,
    }
}

const fn glove(name: &'static str, def_index: i16) -> CatalogWeapon {
    CatalogWeapon {
        name,
        def_index,
        is_knife: false,
        is_glove: true,
    }
}

/// Weapon definition indices from the game item schema.
pub const WEAPONS: &[CatalogWeapon] = &[
    weapon("AK-47", 7),
    weapon("M4A4", 16),
    weapon("M4A1-S", 60),
    weapon("AWP", 9),
    weapon("SSG 08", 40),
    weapon("Desert Eagle", 1),
    weapon("USP-S", 61),
    weapon("Glock-18", 4),
    weapon("P250", 36),
    weapon("Five-SeveN", 3),
    weapon("MAC-10", 17),
    weapon("MP9", 34),
    weapon("UMP-45", 24),
    weapon("FAMAS", 10),
    weapon("Galil AR", 13),
    weapon("SG 553", 39),
    weapon("AUG", 8),
    weapon("Nova", 35),
    weapon("XM1014", 25),
    weapon("P90", 19),
    knife("Karambit", 507),
    knife("Bayonet", 500),
    knife("Butterfly knife", 515),
    knife("M9 Bayonet", 508),
    knife("Huntsman knife", 509),
    knife("Flip knife", 505),
    glove("Sport gloves", 5030),
    glove("Specialist gloves", 5034),
    glove("Driver gloves", 5031),
    glove("Moto gloves", 5033),
    glove("Hand wraps", 5032),
];
