//! Per-entity hitbox descriptors resolved from the render mesh hitbox set.

use crate::math::Vector3;
use crate::memory;

#[derive(Clone, Copy, Default)]
pub struct Hitbox {
    pub index: i32,
    pub bone: i32,
    pub mins: Vector3,
    pub maxs: Vector3,
    pub radius: f32,
    pub shape_type: u8,
    pub translation_only: bool,
    pub hitgroup: i32,
    pub descriptor: usize,
}

#[derive(Clone, Copy)]
pub struct Set {
    pub entries: [Hitbox; 20],
    pub count: i32,
}

impl Default for Set {
    fn default() -> Self {
        Self {
            entries: [Hitbox::default(); 20],
            count: 0,
        }
    }
}

impl Set {
    pub fn as_slice(&self) -> &[Hitbox] {
        &self.entries[..self.count.clamp(0, 20) as usize]
    }
}

fn read_or<T: Copy>(address: usize, fallback: T) -> T {
    memory::safe_read::<T>(address).unwrap_or(fallback)
}

pub fn query(game_scene_node: usize, seh: bool) -> Set {
    let mut result = Set::default();
    if game_scene_node == 0 {
        return result;
    }
    let _ = seh;
    let mut model_handle = read_or::<usize>(game_scene_node + 0x1E0, 0);
    if model_handle == 0 {
        model_handle = read_or::<usize>(game_scene_node + 0x210, 0);
    }
    if model_handle == 0 {
        return result;
    }
    let cmodel = read_or::<usize>(model_handle, 0);
    if cmodel == 0 {
        return result;
    }
    let render_mesh_array = read_or::<usize>(cmodel + 0x78, 0);
    if render_mesh_array == 0 {
        return result;
    }
    let render_meshes = read_or::<usize>(render_mesh_array, 0);
    if render_meshes == 0 {
        return result;
    }
    let mut hitbox_set = 0usize;
    let set_count = read_or::<i32>(render_meshes + 0x174, 0);
    if set_count > 0 && set_count <= 32 {
        let storage_flags = read_or::<u32>(render_meshes + 0x164, 0);
        hitbox_set = if storage_flags & 0x7fff_ffff != 0 {
            read_or::<usize>(render_meshes + 0x168, 0)
        } else {
            render_meshes + 0x168
        };
    }
    if hitbox_set == 0 {
        hitbox_set = read_or::<usize>(render_meshes + 0x150, 0);
    }
    if hitbox_set == 0 {
        return result;
    }
    let count = read_or::<i32>(hitbox_set + 0x28, 0);
    if count <= 0 || count > 20 {
        return result;
    }
    let array_ptr = read_or::<usize>(hitbox_set + 0x30, 0);
    if array_ptr == 0 {
        return result;
    }
    let remap_count = read_or::<i32>(cmodel + 0x220, 0);
    let remap_table = read_or::<usize>(cmodel + 0x228, 0);
    let mesh_a = read_or::<usize>(cmodel + 0x240, 0);
    let mesh_b = read_or::<usize>(cmodel + 0x2F0, 0);
    const HITBOX_STRIDE: usize = 0x70;
    for i in 0..count {
        let base = array_ptr + i as usize * HITBOX_STRIDE;
        let mut bone = -1i32;
        if remap_table != 0 && mesh_a != 0 && mesh_b != 0 && remap_count > 0 {
            let hb_idx = read_or::<u16>(base + 0x48, 0);
            let ofs_a = read_or::<u16>(mesh_a, 0);
            let ofs_b = read_or::<u16>(mesh_b, 0);
            let slot = hb_idx as usize + ofs_a as usize + ofs_b as usize;
            if slot < remap_count as usize {
                bone = read_or::<i16>(remap_table + 2 * slot, -1) as i32;
            }
        }
        if bone < 0 {
            continue;
        }
        let radius = read_or::<f32>(base + 0x30, 0.0);
        if !(0.0..=100.0).contains(&radius) {
            continue;
        }
        let slot = result.count as usize;
        if slot >= result.entries.len() {
            break;
        }
        result.entries[slot] = Hitbox {
            index: i,
            bone,
            mins: read_or::<Vector3>(base + 0x18, Vector3::default()),
            maxs: read_or::<Vector3>(base + 0x24, Vector3::default()),
            radius,
            shape_type: read_or::<u8>(base + 0x3C, 0),
            translation_only: read_or::<u8>(base + 0x3D, 0) != 0,
            hitgroup: read_or::<u8>(base + 0x38, 0) as i32,
            descriptor: base,
        };
        result.count += 1;
    }
    result
}

pub fn hitgroup_from_hitbox(hitbox: i32) -> i32 {
    match hitbox {
        0 => 1,
        1 => 8,
        2 | 3 => 3,
        4 | 5 | 6 => 2,
        7 | 9 | 11 => 7,
        8 | 10 | 12 => 6,
        13 | 15 | 16 => 5,
        14 | 17 | 18 => 4,
        _ => 0,
    }
}

pub fn hitgroup_to_name(hitgroup: i32) -> &'static str {
    const NAMES: [&str; 9] = [
        "body",
        "head",
        "chest",
        "stomach",
        "left arm",
        "right arm",
        "left leg",
        "right leg",
        "neck",
    ];
    if (0..9).contains(&hitgroup) {
        NAMES[hitgroup as usize]
    } else {
        "body"
    }
}
