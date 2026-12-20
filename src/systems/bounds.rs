//! Projected bounding box of an entity's collision hull.

use crate::math::{Vector2, Vector3};
use crate::memory;
use crate::schema;
use crate::systems::view;

#[derive(Clone, Copy, Default)]
pub struct Bounds {
    pub min: Vector2,
    pub max: Vector2,
    pub valid: bool,
}

impl Bounds {
    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }
    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }
    pub fn center(&self) -> Vector2 {
        Vector2::new(
            self.min.x + self.width() * 0.5,
            self.min.y + self.height() * 0.5,
        )
    }
}

pub fn get(entity: usize) -> Bounds {
    let collision =
        memory::safe_read::<usize>(entity + schema!("C_BaseEntity", "m_pCollision")).unwrap_or(0);
    let node = memory::safe_read::<usize>(entity + schema!("C_BaseEntity", "m_pGameSceneNode"))
        .unwrap_or(0);
    if collision == 0 || node == 0 {
        return Bounds::default();
    }
    let Some(origin) =
        memory::safe_read::<Vector3>(node + schema!("CGameSceneNode", "m_vecAbsOrigin"))
    else {
        return Bounds::default();
    };
    let Some(local_mins) =
        memory::safe_read::<Vector3>(collision + schema!("CCollisionProperty", "m_vecMins"))
    else {
        return Bounds::default();
    };
    let Some(local_maxs) =
        memory::safe_read::<Vector3>(collision + schema!("CCollisionProperty", "m_vecMaxs"))
    else {
        return Bounds::default();
    };
    let mins = local_mins + origin;
    let maxs = local_maxs + origin;
    let (sw, sh) = crate::viewport::size();
    let mut result = Bounds {
        min: Vector2::new(f32::MAX, f32::MAX),
        max: Vector2::new(-f32::MAX, -f32::MAX),
        valid: false,
    };
    const EDGE_MARGIN: f32 = 384.0;
    let mut had_valid_projection = false;
    for i in 0..8usize {
        let corner = Vector3::new(
            if i & 1 != 0 { maxs.x } else { mins.x },
            if i & 2 != 0 { maxs.y } else { mins.y },
            if i & 4 != 0 { maxs.z } else { mins.z },
        );
        let proj = view::project_full(&corner);
        if proj.w <= 0.001 || !proj.screen.x.is_finite() || !proj.screen.y.is_finite() {
            continue;
        }
        let sx = proj.screen.x.clamp(-EDGE_MARGIN, sw + EDGE_MARGIN);
        let sy = proj.screen.y.clamp(-EDGE_MARGIN, sh + EDGE_MARGIN);
        result.min.x = result.min.x.min(sx);
        result.min.y = result.min.y.min(sy);
        result.max.x = result.max.x.max(sx);
        result.max.y = result.max.y.max(sy);
        had_valid_projection = true;
    }
    if !had_valid_projection || result.min.x >= result.max.x || result.min.y >= result.max.y {
        return Bounds::default();
    }
    result.valid = true;
    result
}
