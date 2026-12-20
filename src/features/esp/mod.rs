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
    let mut bytes = [0u8; 64];
    if !read_bytes(pointer, &mut bytes) {
        return String::new();
    }
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_owned()
}

fn read_bytes(address: usize, out: &mut [u8]) -> bool {
    if address == 0 {
        return false;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(address as *const u8, out.as_mut_ptr(), out.len());
    }
    true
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
