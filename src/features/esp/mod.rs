//! ESP: player boxes, health/ammo, names, weapons, skeleton and info flags.

pub mod chams;
pub mod glow;

use crate::cstypes::{bone_ids, hit_groups};
use crate::memory;
use crate::schema;
use crate::settings;
use crate::systems::{bones, bounds, entities, hitboxes, local, view};
use crate::math::Vector2;
use crate::rendering::xdraw::{self, Color};
use crate::rendering::theme;

fn read<T: Copy>(address: usize) -> Option<T> {
    memory::safe_read::<T>(address)
}

fn pawn_of(controller: usize) -> usize {
    let handle = read::<u32>(controller + schema!("CBasePlayerController", "m_hPawn")).unwrap_or(0);
    entities::lookup(handle)
}

fn player_name(controller: usize) -> String {
    let pointer =
        read::<usize>(controller + schema!("CCSPlayerController", "m_sSanitizedPlayerName"))
            .unwrap_or(0);
    if pointer == 0 {
        return String::new();
    }
    // try_read_string probes each page so a bad name pointer cannot fault.
    memory::try_read_string(pointer, 63)
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn weapon_name(item_def: u16) -> &'static str {
    match item_def {
        1 => "Deagle",
        2 => "Elite",
        3 => "Fiveseven",
        4 => "Glock",
        7 => "AK-47",
        8 => "AUG",
        9 => "AWP",
        10 => "FAMAS",
        11 => "G3SG1",
        13 => "Galil",
        14 => "M249",
        16 => "M4A4",
        17 => "MAC-10",
        19 => "P90",
        24 => "UMP-45",
        25 => "XM1014",
        26 => "Bizon",
        27 => "Mag-7",
        28 => "Negev",
        29 => "Sawed-Off",
        30 => "Tec-9",
        32 => "P2000",
        33 => "MP7",
        34 => "MP9",
        35 => "Nova",
        36 => "P250",
        38 => "SCAR-20",
        39 => "SG 553",
        40 => "SSG 08",
        60 => "M4A1-S",
        61 => "USP-S",
        63 => "CZ75-Auto",
        64 => "Revolver",
        _ => "",
    }
}

fn team_color(other_team: bool) -> Color {
    if other_team {
        Color::rgba(173, 192, 255, 255)
    } else {
        Color::rgba(225, 225, 225, 255)
    }
}

pub fn draw() {
    let esp = &settings::ESP;
    let snapshot = local::get();
    if !snapshot.is_valid() {
        return;
    }
    let (sw, sh) = xdraw::viewport_size();
    let _ = (sw, sh);
    for cached in entities::by_type(entities::EntityType::Player) {
        let controller = cached.pointer;
        if controller == snapshot.controller {
            continue;
        }
        let pawn = pawn_of(controller);
        if pawn == 0 || pawn == snapshot.pawn {
            continue;
        }
        let health = read::<i32>(pawn + schema!("C_BaseEntity", "m_iHealth")).unwrap_or(0);
        let life = read::<u8>(pawn + schema!("C_BaseEntity", "m_lifeState")).unwrap_or(1);
        if health <= 0 || life != 0 {
            continue;
        }
        let team = read::<i32>(pawn + schema!("C_BaseEntity", "m_iTeamNum")).unwrap_or(0);
        let enemy = snapshot.is_this_other_team(team);
        let index = if enemy { 0 } else { 1 };
        let overlay = &esp.player.overlay[index];
        if !overlay.enabled.get() {
            continue;
        }
        let bbox = bounds::get(pawn);
        if !bbox.valid {
            continue;
        }
        let dl = xdraw::get(xdraw::Layer::Middle);
        let _scope = theme::FontScope::new();
        let base_color = team_color(enemy);
        if overlay.bbox.enabled.get() {
            draw_box(
                dl,
                &bbox,
                overlay.bbox.style.get(),
                overlay.bbox.corner_length.get(),
                overlay.bbox.outline.get(),
                Color::rgba(
                    overlay.bbox.color.get()[0],
                    overlay.bbox.color.get()[1],
                    overlay.bbox.color.get()[2],
                    255,
                ),
            );
        }
        if overlay.health_bar.enabled.get() {
            draw_health(dl, &bbox, health, &overlay.health_bar, base_color);
        }
        if overlay.name.enabled.get() {
            let name = player_name(controller);
            if !name.is_empty() {
                let (tw, th) = xdraw::measure_text(&name);
                let color = Color::rgba(
                    overlay.name.color.get()[0],
                    overlay.name.color.get()[1],
                    overlay.name.color.get()[2],
                    overlay.name.color.get()[3],
                );
                dl.text(
                    bbox.center().x - tw * 0.5,
                    bbox.min.y - th - 4.0,
                    &name,
                    color,
                );
            }
        }
        if overlay.weapon.enabled.get() {
            let weapon = read::<usize>(pawn + schema!("C_CSPlayerPawn", "m_pWeaponServices"))
                .unwrap_or(0);
            if weapon != 0 {
                let handle = read::<u32>(
                    weapon + schema!("CPlayer_WeaponServices", "m_hActiveWeapon"),
                )
                .unwrap_or(0);
                let entity = entities::lookup(handle);
                if entity != 0 {
                    let def = read::<u16>(
                        entity + schema!("C_EconEntity", "m_AttributeManager") + 0x10,
                    )
                    .unwrap_or(0);
                    let name = weapon_name(def);
                    if !name.is_empty() {
                        let (tw, _) = xdraw::measure_text(name);
                        dl.text(
                            bbox.center().x - tw * 0.5,
                            bbox.max.y + 3.0,
                            name,
                            Color::WHITE,
                        );
                    }
                }
            }
        }
        if overlay.skeleton.enabled.get() {
            let skeleton = bones::get_skeleton(pawn);
            let thickness = overlay.skeleton.thickness.get();
            let color = Color::rgba(
                overlay.skeleton.visible_color.get()[0],
                overlay.skeleton.visible_color.get()[1],
                overlay.skeleton.visible_color.get()[2],
                255,
            );
            let pairs: [(u32, u32); 19] = [
                (bone_ids::PELVIS, bone_ids::SPINE_1),
                (bone_ids::SPINE_1, bone_ids::SPINE_2),
                (bone_ids::SPINE_2, bone_ids::SPINE_3),
                (bone_ids::SPINE_3, bone_ids::NECK),
                (bone_ids::NECK, bone_ids::HEAD),
                (bone_ids::SPINE_4, bone_ids::LEFT_CLAVICLE),
                (bone_ids::LEFT_CLAVICLE, bone_ids::LEFT_SHOULDER),
                (bone_ids::LEFT_SHOULDER, bone_ids::LEFT_ELBOW),
                (bone_ids::LEFT_ELBOW, bone_ids::LEFT_HAND),
                (bone_ids::SPINE_4, bone_ids::RIGHT_CLAVICLE),
                (bone_ids::RIGHT_CLAVICLE, bone_ids::RIGHT_SHOULDER),
                (bone_ids::RIGHT_SHOULDER, bone_ids::RIGHT_ELBOW),
                (bone_ids::RIGHT_ELBOW, bone_ids::RIGHT_HAND),
                (bone_ids::PELVIS, bone_ids::LEFT_HIP),
                (bone_ids::LEFT_HIP, bone_ids::LEFT_KNEE),
                (bone_ids::LEFT_KNEE, bone_ids::LEFT_FOOT),
                (bone_ids::PELVIS, bone_ids::RIGHT_HIP),
                (bone_ids::RIGHT_HIP, bone_ids::RIGHT_KNEE),
                (bone_ids::RIGHT_KNEE, bone_ids::RIGHT_FOOT),
            ];
            for (a, b) in pairs {
                let pa = skeleton.get(a as usize).map(|d| d.position);
                let pb = skeleton.get(b as usize).map(|d| d.position);
                if let (Some(pa), Some(pb)) = (pa, pb) {
                    if pa.length_sqr() < 1.0 || pb.length_sqr() < 1.0 {
                        continue;
                    }
                    let sa = view::project(&pa);
                    let sb = view::project(&pb);
                    if view::projection_valid(&sa) && view::projection_valid(&sb) {
                        dl.line(sa.x, sa.y, sb.x, sb.y, color, thickness, false);
                    }
                }
            }
        }
        if overlay.info_flags.enabled.get() {
            draw_flags(dl, &bbox, controller, pawn, &overlay.info_flags, bbox.center());
        }
    }
    draw_items();
    draw_other();
}

/// Bomb timer and spectator list panels.
fn draw_other() {
    let other = &settings::ESP.other;
    if !other.bomb_timer.get() && !other.spectator_list.get() {
        return;
    }
    let snapshot = local::get();
    if !snapshot.is_valid() || !entities::exists(snapshot.view_controller()) {
        return;
    }
    let dl = xdraw::get(xdraw::Layer::Middle);
    let _scope = theme::FontScope::new();
    if other.bomb_timer.get() {
        draw_bomb(dl, &snapshot);
    }
    if other.spectator_list.get() {
        draw_spectators(dl, &snapshot);
    }
}

fn draw_bomb(dl: &mut xdraw::DrawList, snapshot: &local::Snapshot) {
    let globals = crate::addresses::globals::get();
    let planted = read::<usize>(globals.planted_c4).unwrap_or(0);
    if planted == 0 || crate::systems::global_vars() == 0 {
        return;
    }
    let current_time = crate::systems::cur_time();
    let blow_time = read::<f32>(planted + schema!("C_PlantedC4", "m_flC4Blow")).unwrap_or(0.0);
    let defused = read::<bool>(planted + schema!("C_PlantedC4", "m_bBombDefused")).unwrap_or(false);
    if defused {
        return;
    }
    let has_exploded = read::<bool>(planted + schema!("C_PlantedC4", "m_bHasExploded")).unwrap_or(false);
    let time_remaining = blow_time - current_time;
    let is_exploding = has_exploded || time_remaining <= 0.0;
    if is_exploding && time_remaining < -2.0 {
        return;
    }
    let site = read::<i32>(planted + schema!("C_PlantedC4", "m_nBombSite")).unwrap_or(0);
    let being_defused = read::<bool>(planted + schema!("C_PlantedC4", "m_bBeingDefused")).unwrap_or(false);
    let view_pawn = snapshot.view_pawn();
    let mut damage = 0.0f32;
    if view_pawn != 0 {
        let c4_node = read::<usize>(planted + schema!("C_BaseEntity", "m_pGameSceneNode")).unwrap_or(0);
        let pawn_node = read::<usize>(view_pawn + schema!("C_BaseEntity", "m_pGameSceneNode")).unwrap_or(0);
        if c4_node != 0 && pawn_node != 0 {
            let c4_origin = read::<crate::math::Vector3>(
                c4_node + schema!("CGameSceneNode", "m_vecAbsOrigin"),
            )
            .unwrap_or_default();
            let pawn_origin = read::<crate::math::Vector3>(
                pawn_node + schema!("CGameSceneNode", "m_vecAbsOrigin"),
            )
            .unwrap_or_default();
            let distance = (c4_origin - pawn_origin).length();
            let sigma = 2275.0f32 / 3.0;
            damage = 650.0 * (-(distance * distance) / (2.0 * sigma * sigma)).exp();
            let armor = read::<i32>(view_pawn + schema!("C_CSPlayerPawn", "m_ArmorValue")).unwrap_or(0);
            if armor > 0 {
                let armor_absorbed = damage * 0.5;
                let mut armor_cost = (damage - armor_absorbed) * 0.5;
                if armor_cost > armor as f32 {
                    armor_cost = armor as f32 * 2.0;
                    damage -= armor_cost;
                } else {
                    damage = armor_absorbed;
                }
            }
            damage = damage.floor();
        }
    }
    let damage = damage as i32;
    let health = if view_pawn != 0 {
        read::<i32>(view_pawn + schema!("C_BaseEntity", "m_iHealth")).unwrap_or(0)
    } else {
        0
    };
    let lethal = damage >= health;
    let danger = Color::rgba(232, 126, 146, 255);
    let mut damage_row = theme::Row::new("Damage", format!("-{damage} HP{}", if lethal { " (lethal)" } else { "" }));
    if lethal {
        damage_row.value_color = danger;
    }
    let (label, value_col) = if is_exploding {
        ("Exploding", danger)
    } else if being_defused {
        ("Defusing", theme::COL_ACCENT)
    } else {
        ("Explosion", theme::COL_ACCENT)
    };
    let mut timer_row = theme::Row::new(label, format!("{:.1}s", time_remaining.max(0.0)));
    timer_row.value_color = value_col;
    let rows = [damage_row, timer_row];
    let title = if site == 0 { "Bomb A" } else { "Bomb B" };
    let (sw, _) = xdraw::viewport_size();
    let width = theme::list_width(title, &rows, 210.0, 420.0);
    theme::list_panel(
        dl,
        ((sw as f32 - width) * 0.5).floor(),
        175.0,
        width,
        title,
        &rows,
        1.0,
    );
}

fn draw_spectators(dl: &mut xdraw::DrawList, snapshot: &local::Snapshot) {
    let game_rules = read::<usize>(crate::addresses::globals::get().game_rules).unwrap_or(0);
    if game_rules == 0 {
        return;
    }
    let phase = read::<i32>(game_rules + schema!("C_CSGameRules", "m_gamePhase")).unwrap_or(0);
    if phase >= 4 {
        return;
    }
    let view_pawn = snapshot.view_pawn();
    if view_pawn == 0 {
        return;
    }
    let view_controller = snapshot.view_controller();
    let mut rows: Vec<theme::Row> = Vec::new();
    for cached in entities::by_type(entities::EntityType::Player) {
        let controller = cached.pointer;
        if controller == 0 || controller == view_controller || controller == snapshot.controller {
            continue;
        }
        let alive = read::<bool>(controller + schema!("CCSPlayerController", "m_bPawnIsAlive"))
            .unwrap_or(false);
        if alive {
            continue;
        }
        let obs_handle = read::<u32>(controller + schema!("CCSPlayerController", "m_hObserverPawn"))
            .unwrap_or(0);
        if obs_handle == 0 || obs_handle == u32::MAX {
            continue;
        }
        let obs_pawn = entities::lookup(obs_handle);
        if obs_pawn == 0 {
            continue;
        }
        let services = read::<usize>(obs_pawn + schema!("C_BasePlayerPawn", "m_pObserverServices"))
            .unwrap_or(0);
        if services == 0 || services >> 48 != 0 {
            continue;
        }
        let target_handle = read::<u32>(
            services + schema!("CPlayer_ObserverServices", "m_hObserverTarget"),
        )
        .unwrap_or(0);
        if target_handle == 0 || entities::lookup(target_handle) != view_pawn {
            continue;
        }
        let name_ptr = read::<usize>(controller + schema!("CCSPlayerController", "m_sSanitizedPlayerName"))
            .unwrap_or(0);
        if name_ptr == 0 {
            continue;
        }
        let name = memory::try_read_string(name_ptr, 127)
            .unwrap_or_default()
            .to_lowercase();
        if name.is_empty() {
            continue;
        }
        rows.push(theme::Row::new(name, String::new()));
        if rows.len() >= 32 {
            break;
        }
    }
    if rows.is_empty() {
        return;
    }
    let (sw, sh) = xdraw::viewport_size();
    let width = theme::list_width("Spectators", &rows, 180.0, 360.0);
    let height = theme::list_height(rows.len());
    theme::list_panel(
        dl,
        sw as f32 - width - 14.0,
        ((sh as f32 - height) * 0.5).floor(),
        width,
        "Spectators",
        &rows,
        1.0,
    );
}

/// Ground-item labels: icon and/or weapon name by distance.
fn draw_items() {
    let overlay = &settings::ESP.item.overlay;
    if !overlay.enabled.get() {
        return;
    }
    let dl = xdraw::get(xdraw::Layer::Middle);
    let eye = crate::features::combat::eye_position(local::get().view_pawn());
    for item in entities::by_type(entities::EntityType::Item) {
        let entity = item.pointer;
        if entity == 0 {
            continue;
        }
        let owner = read::<u32>(entity + schema!("C_BaseEntity", "m_hOwnerEntity")).unwrap_or(0);
        if owner != 0 && owner != u32::MAX {
            continue;
        }
        let node = read::<usize>(entity + schema!("C_BaseEntity", "m_pGameSceneNode"))
            .unwrap_or(0);
        if node == 0 {
            continue;
        }
        if read::<bool>(node + schema!("CGameSceneNode", "m_bDormant")).unwrap_or(false) {
            continue;
        }
        let Some(group) = item_group(item.schema_hash) else {
            continue;
        };
        if !overlay.is_active(group) {
            continue;
        }
        let origin = read::<crate::math::Vector3>(
            node + schema!("CGameSceneNode", "m_vecAbsOrigin"),
        )
        .unwrap_or_default();
        let distance = eye.distance(origin) * 0.01905;
        let cfg = overlay.group(group);
        if distance > cfg.max_distance.get() {
            continue;
        }
        let screen = view::project(&origin);
        if !view::projection_valid(&screen) {
            continue;
        }
        let display = cfg.display.get();
        let show_icon = display == settings::DISPLAY_ICON
            || display == settings::DISPLAY_TEXT_AND_ICON;
        let show_text = display == settings::DISPLAY_TEXT
            || display == settings::DISPLAY_TEXT_AND_ICON;
        let mut y = screen.y;
        if show_icon {
            if let Some(icon) = crate::systems::icons::get_by_hash(item.schema_hash, 0.35) {
                let iw = icon.width as f32;
                let ih = icon.height as f32;
                let ix = (screen.x - iw * 0.5).floor();
                let iy = y.floor();
                let outline = Color::rgba(0, 0, 0, 255);
                dl.image(ix - 1.0, iy, iw, ih, &icon.texture, outline);
                dl.image(ix + 1.0, iy, iw, ih, &icon.texture, outline);
                dl.image(ix, iy - 1.0, iw, ih, &icon.texture, outline);
                dl.image(ix, iy + 1.0, iw, ih, &icon.texture, outline);
                let c = cfg.icon_color.get();
                dl.image(
                    ix,
                    iy,
                    iw,
                    ih,
                    &icon.texture,
                    Color::rgba(c[0], c[1], c[2], c[3]),
                );
                y += ih + 1.0;
            }
        }
        if show_text {
            let name = read::<usize>(entity + schema!("C_BaseEntity", "m_nSubclassID"))
                .and_then(|subclass| {
                    read::<usize>(subclass + 0x8)
                        .and_then(|vdata| read::<usize>(vdata + schema!("CCSWeaponBaseVData", "m_szName")))
                })
                .and_then(|pointer| memory::try_read_string(pointer, 64))
                .map(|name| name.strip_prefix("weapon_").unwrap_or(&name).to_owned())
                .unwrap_or_default();
            if !name.is_empty() {
                let (tw, _) = xdraw::measure_text(&name);
                let c = cfg.text_color.get();
                dl.text(
                    (screen.x - tw * 0.5).floor(),
                    y.floor(),
                    &name,
                    Color::rgba(c[0], c[1], c[2], c[3]),
                );
            }
        }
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
        if names.iter().any(|name| crate::interfaces::fnv1a_hash(name) == schema_hash) {
            return Some(index);
        }
    }
    None
}

fn draw_box(
    dl: &mut xdraw::DrawList,
    bbox: &bounds::Bounds,
    style: i32,
    corner: f32,
    outline: bool,
    color: Color,
) {
    if outline {
        let outline_color = Color::rgba(0, 0, 0, 160);
        if style == settings::BOX_CORNERED {
            corner_box(dl, bbox, corner, outline_color, 1.0);
        } else {
            dl.rect(
                bbox.min.x - 1.0,
                bbox.min.y - 1.0,
                bbox.width() + 2.0,
                bbox.height() + 2.0,
                outline_color,
                1.0,
                false,
            );
        }
    }
    if style == settings::BOX_CORNERED {
        corner_box(dl, bbox, corner, color, 1.0);
    } else {
        dl.rect(
            bbox.min.x,
            bbox.min.y,
            bbox.width(),
            bbox.height(),
            color,
            1.0,
            false,
        );
    }
}

fn corner_box(dl: &mut xdraw::DrawList, bbox: &bounds::Bounds, length: f32, color: Color, t: f32) {
    let length = length.clamp(2.0, bbox.width() * 0.5).clamp(2.0, bbox.height() * 0.5);
    let (x0, y0) = (bbox.min.x, bbox.min.y);
    let (x1, y1) = (bbox.max.x, bbox.max.y);
    // Top left.
    dl.line(x0, y0, x0 + length, y0, color, t, false);
    dl.line(x0, y0, x0, y0 + length, color, t, false);
    // Top right.
    dl.line(x1, y0, x1 - length, y0, color, t, false);
    dl.line(x1, y0, x1, y0 + length, color, t, false);
    // Bottom left.
    dl.line(x0, y1, x0 + length, y1, color, t, false);
    dl.line(x0, y1, x0, y1 - length, color, t, false);
    // Bottom right.
    dl.line(x1, y1, x1 - length, y1, color, t, false);
    dl.line(x1, y1, x1, y1 - length, color, t, false);
}

fn draw_health(
    dl: &mut xdraw::DrawList,
    bbox: &bounds::Bounds,
    health: i32,
    cfg: &settings::PlayerHealthBar,
    fallback: Color,
) {
    let fraction = (health as f32 / 100.0).clamp(0.0, 1.0);
    let full = Color::rgba(cfg.full_color.get()[0], cfg.full_color.get()[1], cfg.full_color.get()[2], 255);
    let low = Color::rgba(cfg.low_color.get()[0], cfg.low_color.get()[1], cfg.low_color.get()[2], 255);
    let color = if fraction > 0.5 { full } else { low };
    let position = cfg.position.get();
    let thickness = 3.0;
    let (x, y, w, h) = match position {
        settings::BAR_TOP => (bbox.min.x, bbox.min.y - 6.0, bbox.width(), thickness),
        settings::BAR_BOTTOM => (bbox.min.x, bbox.max.y + 3.0, bbox.width(), thickness),
        _ => (bbox.min.x - 6.0, bbox.min.y, thickness, bbox.height()),
    };
    if cfg.outline.get() {
        dl.rect(x - 1.0, y - 1.0, w + 2.0, h + 2.0, Color::rgba(0, 0, 0, 170), 1.0, false);
    }
    dl.rect_filled(x, y, w, h, Color::rgba(20, 20, 24, 180));
    if position == settings::BAR_TOP || position == settings::BAR_BOTTOM {
        dl.rect_filled(x, y, w * fraction, h, color);
    } else {
        let filled = h * fraction;
        dl.rect_filled(x, y + h - filled, w, filled, color);
    }
    if cfg.show_value.get() {
        let text = format!("{health}");
        let (tw, th) = xdraw::measure_text(&text);
        let tx = if position == settings::BAR_LEFT {
            x - tw - 3.0
        } else {
            x + w * 0.5 - tw * 0.5
        };
        let ty = if position == settings::BAR_LEFT {
            bbox.center().y - th * 0.5
        } else {
            y - th - 1.0
        };
        dl.text(tx, ty, &text, fallback);
    }
}

fn draw_flags(
    dl: &mut xdraw::DrawList,
    bbox: &bounds::Bounds,
    controller: usize,
    pawn: usize,
    cfg: &settings::PlayerInfoFlags,
    center: Vector2,
) {
    let _ = center;
    let flags = &cfg.flags;
    let mut lines: Vec<(String, Color)> = Vec::new();
    if flags.get(settings::INFO_MONEY) {
        let services = read::<usize>(controller + schema!("CCSPlayerController", "m_pInGameMoneyServices"))
            .unwrap_or(0);
        if services != 0 {
            let money = read::<i32>(
                services + schema!("CCSPlayerController_InGameMoneyServices", "m_iAccount"),
            )
            .unwrap_or(0);
            lines.push((
                format!("${money}"),
                Color::rgba(cfg.money_color.get()[0], cfg.money_color.get()[1], cfg.money_color.get()[2], 255),
            ));
        }
    }
    if flags.get(settings::INFO_ARMOR) {
        let armor = read::<i32>(pawn + schema!("C_CSPlayerPawn", "m_ArmorValue")).unwrap_or(0);
        if armor > 0 {
            lines.push((
                format!("{armor} hp"),
                Color::rgba(cfg.armor_color.get()[0], cfg.armor_color.get()[1], cfg.armor_color.get()[2], 255),
            ));
        }
    }
    if flags.get(settings::INFO_SCOPED) {
        let scoped = read::<bool>(pawn + schema!("C_CSPlayerPawn", "m_bIsScoped")).unwrap_or(false);
        if scoped {
            lines.push((
                "scoped".to_owned(),
                Color::rgba(cfg.scoped_color.get()[0], cfg.scoped_color.get()[1], cfg.scoped_color.get()[2], 255),
            ));
        }
    }
    if flags.get(settings::INFO_DISTANCE) {
        let snapshot = local::get();
        let origin = read::<crate::math::Vector3>(
            pawn + schema!("C_BaseEntity", "m_pGameSceneNode"),
        );
        let _ = origin;
        let eye = crate::features::combat::eye_position(snapshot.pawn);
        let player_eye = crate::features::combat::eye_position(pawn);
        let distance = eye.distance(player_eye) * 0.019_05;
        lines.push((
            format!("{distance:.0} m"),
            Color::rgba(cfg.distance_color.get()[0], cfg.distance_color.get()[1], cfg.distance_color.get()[2], 255),
        ));
    }
    let mut y = bbox.min.y;
    for (text, color) in lines {
        dl.text(bbox.max.x + 4.0, y, &text, color);
        y += 11.0;
    }
}

/// Exposed for the hitbox debug overlay used by the penetration crosshair.
pub fn hitbox_center(pawn: usize, group: i32) -> Option<crate::math::Vector3> {
    let node = read::<usize>(pawn + schema!("C_BaseEntity", "m_pGameSceneNode"))?;
    let set = hitboxes::query(node, false);
    let skeleton = bones::get_skeleton(pawn);
    let mut best = None;
    for entry in set.as_slice() {
        if entry.hitgroup != group && group != hit_groups::GENERIC as i32 {
            continue;
        }
        if entry.bone < 0 || entry.bone as usize >= skeleton.len() {
            continue;
        }
        let bone = skeleton[entry.bone as usize];
        if bone.position.length_sqr() > 1.0 {
            best = Some(bone.position);
            break;
        }
    }
    best
}
