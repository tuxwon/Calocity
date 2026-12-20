//! Weapon and utility icons extracted from the game's VPK archives.
//!
//! The icon SVGs live in `pak01_dir.vpk` under the `vsvg_c`/`vsvg` trees.
//! On initialize the directory tree is walked once, the entries for the
//! weapon schema classes we care about are read from the archive volumes,
//! and the SVG document is carved out of each compiled `vsvg` blob. The SVG
//! is rasterized lazily the first time a feature asks for it.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D11::ID3D11ShaderResourceView;

use crate::interfaces::fnv1a_hash;

#[derive(Clone)]
pub struct Icon {
    pub texture: ID3D11ShaderResourceView,
    pub width: i32,
    pub height: i32,
}

struct State {
    icons: HashMap<(String, u32), Icon>,
    hash_to_name: HashMap<u32, &'static str>,
    pending_svgs: HashMap<String, Vec<u8>>,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(State {
            icons: HashMap::new(),
            hash_to_name: HashMap::new(),
            pending_svgs: HashMap::new(),
        })
    })
}

const ICON_CLASSES: &[(&str, &str)] = &[
    ("C_DEagle", "deagle"),
    ("C_WeaponElite", "elite"),
    ("C_WeaponFiveSeven", "fiveseven"),
    ("C_WeaponGlock", "glock"),
    ("C_WeaponHKP2000", "hkp2000"),
    ("C_WeaponUSPSilencer", "usp_silencer"),
    ("C_WeaponP250", "p250"),
    ("C_WeaponCZ75a", "cz75a"),
    ("C_WeaponTec9", "tec9"),
    ("C_WeaponRevolver", "revolver"),
    ("C_WeaponMAC10", "mac10"),
    ("C_WeaponMP5SD", "mp5sd"),
    ("C_WeaponMP7", "mp7"),
    ("C_WeaponMP9", "mp9"),
    ("C_WeaponBizon", "bizon"),
    ("C_WeaponP90", "p90"),
    ("C_WeaponUMP45", "ump45"),
    ("C_AK47", "ak47"),
    ("C_WeaponM4A1", "m4a1"),
    ("C_WeaponM4A1Silencer", "m4a1_silencer"),
    ("C_WeaponAug", "aug"),
    ("C_WeaponFamas", "famas"),
    ("C_WeaponGalilAR", "galilar"),
    ("C_WeaponSG556", "sg556"),
    ("C_WeaponNOVA", "nova"),
    ("C_WeaponSawedoff", "sawedoff"),
    ("C_WeaponXM1014", "xm1014"),
    ("C_WeaponMag7", "mag7"),
    ("C_WeaponAWP", "awp"),
    ("C_WeaponG3SG1", "g3sg1"),
    ("C_WeaponSCAR20", "scar20"),
    ("C_WeaponSSG08", "ssg08"),
    ("C_WeaponM249", "m249"),
    ("C_WeaponNegev", "negev"),
    ("C_HEGrenade", "hegrenade"),
    ("C_Flashbang", "flashbang"),
    ("C_SmokeGrenade", "smokegrenade"),
    ("C_MolotovGrenade", "molotov"),
    ("C_IncendiaryGrenade", "incgrenade"),
    ("C_DecoyGrenade", "decoy"),
    ("C_HEGrenadeProjectile", "hegrenade"),
    ("C_FlashbangProjectile", "flashbang"),
    ("C_SmokeGrenadeProjectile", "smokegrenade"),
    ("C_MolotovProjectile", "molotov"),
    ("C_DecoyProjectile", "decoy"),
    ("C_WeaponTaser", "taser"),
    ("C_Knife", "knife"),
    ("C_C4", "c4"),
    ("C_Item_Healthshot", "healthshot"),
];

pub fn initialize() -> bool {
    {
        let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
        guard.hash_to_name.clear();
        for (class_name, icon_name) in ICON_CLASSES {
            guard.hash_to_name.insert(fnv1a_hash(class_name), icon_name);
        }
    }
    let Some(directory) = super::game_path::csgo_directory() else {
        return false;
    };
    load_vpk_directory(&directory.join("pak01_dir.vpk"))
}

pub fn shutdown() {
    let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
    guard.icons.clear();
    guard.pending_svgs.clear();
    guard.hash_to_name.clear();
}

pub fn get(name: &str, scale: f32) -> Option<Icon> {
    let key = (name.to_owned(), scale.to_bits());
    {
        let guard = state().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(icon) = guard.icons.get(&key) {
            return Some(icon.clone());
        }
    }
    let svg_data = {
        let guard = state().lock().unwrap_or_else(|e| e.into_inner());
        guard.pending_svgs.get(name).cloned()
    }?;
    let loaded = crate::rendering::xdraw::load_svg(&svg_data, scale)?;
    let icon = Icon {
        texture: loaded.srv,
        width: loaded.width as i32,
        height: loaded.height as i32,
    };
    let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
    guard.icons.insert(key, icon.clone());
    Some(icon)
}

pub fn get_by_hash(schema_hash: u32, scale: f32) -> Option<Icon> {
    let name = {
        let guard = state().lock().unwrap_or_else(|e| e.into_inner());
        *guard.hash_to_name.get(&schema_hash)?
    };
    get(name, scale)
}

fn read_u32(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(offset..offset + 4)?.try_into().ok()?))
}

fn read_u16(data: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(offset..offset + 2)?.try_into().ok()?))
}

fn read_cstr(data: &[u8], cursor: &mut usize) -> Option<String> {
    if *cursor >= data.len() {
        return None;
    }
    let start = *cursor;
    let relative_end = data[start..].iter().position(|&b| b == 0)?;
    let end = start + relative_end;
    *cursor = end + 1;
    Some(String::from_utf8_lossy(&data[start..end]).into_owned())
}

fn load_vpk_directory(path: &std::path::Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut header = [0u8; 28];
    if file.read_exact(&mut header).is_err() {
        return false;
    }
    let signature = read_u32(&header, 0).unwrap_or(0);
    let version = read_u32(&header, 4).unwrap_or(0);
    let tree_size = read_u32(&header, 8).unwrap_or(0) as usize;
    if signature != 0x55AA_1234 || version != 2 || tree_size > 512 * 1024 * 1024 {
        return false;
    }
    let mut tree = vec![0u8; tree_size];
    if file.read_exact(&mut tree).is_err() {
        return false;
    }
    let Some(base_dir) = path.parent() else {
        return false;
    };
    let targets: std::collections::HashSet<String> = {
        let guard = state().lock().unwrap_or_else(|e| e.into_inner());
        guard.hash_to_name.values().map(|name| (*name).to_owned()).collect()
    };

    let mut cursor = 0usize;
    while cursor < tree.len() {
        let Some(extension) = read_cstr(&tree, &mut cursor) else {
            break;
        };
        if extension.is_empty() {
            break;
        }
        let is_svg = extension == "vsvg_c" || extension == "vsvg";
        loop {
            let Some(dir_path) = read_cstr(&tree, &mut cursor) else {
                break;
            };
            if dir_path.is_empty() {
                break;
            }
            let is_equipment = is_svg && dir_path.contains("equipment");
            loop {
                let Some(filename) = read_cstr(&tree, &mut cursor) else {
                    break;
                };
                if filename.is_empty() {
                    break;
                }
                let entry = cursor;
                let Some(preload_bytes) = read_u16(&tree, entry + 4) else {
                    break;
                };
                let Some(archive_index) = read_u16(&tree, entry + 6) else {
                    break;
                };
                let Some(entry_offset) = read_u32(&tree, entry + 8) else {
                    break;
                };
                let Some(entry_length) = read_u32(&tree, entry + 12) else {
                    break;
                };
                cursor = entry + 18 + preload_bytes as usize;
                if !is_equipment || !targets.contains(&filename) {
                    continue;
                }
                let archive_path = base_dir.join(format!("pak01_{archive_index:03}.vpk"));
                cache_svg_bytes(&archive_path, &filename, entry_offset, entry_length);
            }
        }
    }
    let guard = state().lock().unwrap_or_else(|e| e.into_inner());
    !guard.pending_svgs.is_empty()
}

fn cache_svg_bytes(
    vpk_path: &std::path::Path,
    icon_name: &str,
    entry_offset: u32,
    entry_length: u32,
) -> bool {
    if entry_length == 0 || entry_length > 64 * 1024 * 1024 {
        return false;
    }
    let Ok(mut archive) = File::open(vpk_path) else {
        return false;
    };
    if archive.seek(SeekFrom::Start(entry_offset as u64)).is_err() {
        return false;
    }
    let mut raw = vec![0u8; entry_length as usize];
    if archive.read_exact(&mut raw).is_err() {
        return false;
    }
    let Some(svg_data) = decompile_vsvg(&raw) else {
        return false;
    };
    let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
    guard.pending_svgs.insert(icon_name.to_owned(), svg_data);
    true
}

/// Pulls the `<svg ...>...</svg>` document out of a compiled vsvg blob by
/// walking its resource blocks to the `DATA` block.
fn decompile_vsvg(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 16 {
        return None;
    }
    let header_version = read_u16(data, 4)?;
    let block_count = read_u32(data, 12)?;
    if header_version != 12 || block_count == 0 || block_count > 64 {
        return None;
    }
    const HEADER_SIZE: usize = 16;
    const BLOCK_ENTRY_SIZE: usize = 12;
    // 'DATA' little-endian: 'D' | 'A'<<8 | 'T'<<16 | 'A'<<24.
    let data_fourcc = u32::from_le_bytes(*b"DATA");
    for i in 0..block_count as usize {
        let entry_pos = HEADER_SIZE + i * BLOCK_ENTRY_SIZE;
        if entry_pos + BLOCK_ENTRY_SIZE > data.len() {
            break;
        }
        let block_type = read_u32(data, entry_pos)?;
        let offset = read_u32(data, entry_pos + 4)? as usize;
        let block_size = read_u32(data, entry_pos + 8)? as usize;
        if block_type != data_fourcc {
            continue;
        }
        let data_start = entry_pos + 4 + offset;
        if data_start.checked_add(block_size)? > data.len() {
            break;
        }
        let block = &data[data_start..data_start + block_size];
        for j in 0..block.len().saturating_sub(4) {
            if &block[j..j + 4] == b"<svg" {
                let mut k = block.len();
                while k > j + 5 {
                    if block[k - 1] == b'>'
                        && block[k - 2] == b'g'
                        && block[k - 3] == b'v'
                        && block[k - 4] == b's'
                    {
                        return Some(block[j..k].to_vec());
                    }
                    k -= 1;
                }
            }
        }
        break;
    }
    None
}

