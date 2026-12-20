//! Skeleton bone cache access.

use crate::cstypes::bone_ids;
use crate::memory;
use crate::math::{Quaternion, Vector3};
use crate::schema;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct BoneData {
    pub position: Vector3,
    pub scale: f32,
    pub rotation: Quaternion,
}

const _: () = assert!(std::mem::size_of::<BoneData>() == 32);

const TRACKED_BONES: [u32; 21] = [
    bone_ids::PELVIS,
    bone_ids::SPINE_1,
    bone_ids::SPINE_2,
    bone_ids::SPINE_3,
    bone_ids::SPINE_4,
    bone_ids::NECK,
    bone_ids::HEAD,
    bone_ids::LEFT_CLAVICLE,
    bone_ids::LEFT_SHOULDER,
    bone_ids::LEFT_ELBOW,
    bone_ids::LEFT_HAND,
    bone_ids::RIGHT_CLAVICLE,
    bone_ids::RIGHT_SHOULDER,
    bone_ids::RIGHT_ELBOW,
    bone_ids::RIGHT_HAND,
    bone_ids::LEFT_HIP,
    bone_ids::LEFT_KNEE,
    bone_ids::LEFT_FOOT,
    bone_ids::RIGHT_HIP,
    bone_ids::RIGHT_KNEE,
    bone_ids::RIGHT_FOOT,
];

/// Returns `(bone_cache_ptr, bone_count)` for an entity, or `(0, 0)`.
pub fn bone_cache(entity: usize, out_count: Option<&mut i32>) -> (usize, i32) {
    let model_state = schema!("CSkeletonInstance", "m_modelState");
    let node = memory::safe_read::<usize>(entity + schema!("C_BaseEntity", "m_pGameSceneNode"))
        .unwrap_or(0);
    if node == 0 {
        return (0, 0);
    }
    let cache = memory::safe_read::<usize>(node + model_state + 0x80).unwrap_or(0);
    let count = memory::safe_read::<i32>(node + model_state + 0x8c).unwrap_or(0);
    if let Some(out) = out_count {
        *out = count;
    }
    (cache, count)
}

pub fn get_skeleton(entity: usize) -> [BoneData; 27] {
    let mut skeleton = [BoneData::default(); 27];
    let mut count = 0i32;
    let (cache, _) = bone_cache(entity, Some(&mut count));
    if cache == 0 || count <= 0 {
        return skeleton;
    }
    for bone_id in TRACKED_BONES {
        if bone_id as i32 >= count || bone_id >= 27 {
            continue;
        }
        let offset = cache + bone_id as usize * std::mem::size_of::<BoneData>();
        let Some(bone) = memory::safe_read::<BoneData>(offset) else {
            continue;
        };
        skeleton[bone_id as usize].position = bone.position;
        skeleton[bone_id as usize].rotation = bone.rotation;
        skeleton[bone_id as usize].scale = bone.scale;
    }
    skeleton
}
