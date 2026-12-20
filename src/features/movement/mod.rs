//! Movement features. Each feature edits the live command in place.

pub mod airstrafe;
pub mod bhop;
pub mod edgebug;
pub mod edgejump;
pub mod edgestop;
pub mod fastladder;
pub mod jumpbug;
pub mod moonwalk;
pub mod slowwalk;
pub mod strafe_math;
pub mod subtick_strafer;
pub mod test_strafer;

use crate::math::Vector3;
use crate::memory;
use crate::schema;

/// Runs every movement feature in the same order as the original CreateMove.
pub fn on_create_move(cmd: *mut crate::proto::Usercmd, movement_buttons: usize) {
    if cmd.is_null() {
        return;
    }
    airstrafe::store_angles();
    slowwalk::on_create_move(cmd);
    edgebug::on_create_move(cmd);
    edgejump::on_create_move(cmd);
    edgestop::on_create_move(cmd);
    jumpbug::on_create_move(cmd);
    bhop::before_prediction(cmd);
    fastladder::on_create_move(cmd);
    subtick_strafer::on_create_move(cmd);
    test_strafer::on_create_move(cmd);
    let _ = movement_buttons;
}

/// Runs the features that need the predicted command.
pub fn after_prediction(cmd: *mut crate::proto::Usercmd) {
    if cmd.is_null() {
        return;
    }
    if crate::systems::prediction::command_active() {
        jumpbug::on_create_move(cmd);
    }
    bhop::on_create_move(cmd);
    airstrafe::on_create_move(cmd);
}

pub(crate) fn move_type(pawn: usize) -> u8 {
    if pawn == 0 {
        return 0;
    }
    memory::safe_read::<u8>(pawn + schema!("C_BaseEntity", "m_nActualMoveType")).unwrap_or(0)
}

pub(crate) fn movement_services(pawn: usize) -> usize {
    if pawn == 0 {
        return 0;
    }
    memory::safe_read::<usize>(pawn + schema!("C_BasePlayerPawn", "m_pMovementServices")).unwrap_or(0)
}

pub(crate) struct CollisionHull {
    pub mins: Vector3,
    pub maxs: Vector3,
    pub origin: Vector3,
    pub mask: usize,
}

/// Reads the pawn hull and trace mask used by the landing and edge traces.
pub(crate) fn collision_hull(pawn: usize, movement: usize) -> CollisionHull {
    let collision = pawn + schema!("C_BaseModelEntity", "m_Collision");
    let mins = memory::safe_read::<Vector3>(collision + schema!("CCollisionProperty", "m_vecMins"))
        .unwrap_or_default();
    let maxs = memory::safe_read::<Vector3>(collision + schema!("CCollisionProperty", "m_vecMaxs"))
        .unwrap_or_default();
    let mut mask = 0usize;
    if movement != 0 {
        let owner = memory::safe_read::<usize>(movement + 56).unwrap_or(0);
        if owner != 0 {
            mask = memory::safe_read::<usize>(owner + 0xd48).unwrap_or(0);
            let flags = memory::safe_read::<u32>(owner + 0x3f8).unwrap_or(0);
            if flags & 0x10 != 0 {
                mask |= 0x20;
            }
        }
    }
    let node = memory::safe_read::<usize>(pawn + schema!("C_BaseEntity", "m_pGameSceneNode"))
        .unwrap_or(0);
    let origin = if node != 0 {
        memory::safe_read::<Vector3>(node + schema!("CGameSceneNode", "m_vecAbsOrigin"))
            .unwrap_or_default()
    } else {
        Vector3::default()
    };
    CollisionHull {
        mins,
        maxs,
        origin,
        mask,
    }
}


/// The dedicated subtick strafer is not active yet, so airstrafe owns the tick.
pub(crate) fn test_strafer_handled() -> bool {
    test_strafer::handled_this_tick()
}
