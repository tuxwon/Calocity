use crate::math::Vector3;
use crate::memory;
use crate::schema;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Filter {
    pub vtable: usize,
    pub mask: usize,
    pub v1: [i64; 2],
    pub skip_handles: [i32; 4],
    pub collisions: [i16; 2],
    pub v2: i16,
    pub layer: u8,
    pub flags: u8,
    pub v5: u8,
    pub v6: u8,
    pub pad0: [u8; 6],
    pub v7: i8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Ray {
    pub mins: Vector3,
    pub maxs: Vector3,
    pub pad0: [u8; 0x10],
    pub kind: u8,
    pub pad1: [u8; 0x7],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct TraceResult {
    pub surface: usize,
    pub hit_entity: usize,
    pub hitbox_data: usize,
    pub pad0: [u8; 0x38],
    pub contents: u32,
    pub pad1: [u8; 0x24],
    pub start_pos: Vector3,
    pub end_pos: Vector3,
    pub normal: Vector3,
    pub position: Vector3,
    pub pad2: [u8; 0x4],
    pub fraction: f32,
    pub pad3: [u8; 0x6],
    pub all_solid: bool,
    pub pad4: [u8; 0x4d],
}

impl Default for TraceResult {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PlayerMovementFilter {
    pub data: [u8; 0x48],
}

impl Default for PlayerMovementFilter {
    fn default() -> Self {
        Self { data: [0; 0x48] }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct BboxCollision {
    pub mins: Vector3,
    pub maxs: Vector3,
}

/// Opaque bullet trace scratch space. The internal offsets are the game's; only
/// the size and the address matter to callers.
#[repr(C, align(8))]
pub struct TraceData {
    pub bytes: [u8; 0x1d60],
}

impl Default for TraceData {
    fn default() -> Self {
        Self { bytes: [0; 0x1d60] }
    }
}

type TraceRayFn = unsafe extern "system" fn(
    usize,
    *mut Ray,
    *const Vector3,
    *const Vector3,
    *const Filter,
    *mut TraceResult,
) -> bool;
type FilterInitFn =
    unsafe extern "system" fn(*mut Filter, usize, usize, u8, i32);
type FilterSetCollisionFn =
    unsafe extern "system" fn(*mut PlayerMovementFilter, usize, usize, i32);
type PlayerBBoxFn = unsafe extern "system" fn(
    usize,
    *mut TraceResult,
    *const Vector3,
    *const Vector3,
    *const BboxCollision,
    *const PlayerMovementFilter,
);
type BulletDataInitFn =
    unsafe extern "system" fn(*mut TraceData, *const Vector3, *const Vector3, *const Filter, i32, bool);

pub const MASK_ALL: usize = 0x1c3003;

fn function(address: usize) -> Option<usize> {
    if address == 0 {
        None
    } else {
        Some(address)
    }
}

pub fn make_filter(skip_entity: usize, mask: usize, layer: u8, kind: i32) -> Option<Filter> {
    let functions = super::functions()?;
    let init: FilterInitFn =
        unsafe { memory::as_fn(function(functions.trace_filter_init)?) };
    let mut filter = unsafe { std::mem::zeroed::<Filter>() };
    unsafe { init(&mut filter, skip_entity, mask, layer, kind) };
    Some(filter)
}

pub fn make_player_movement_filter(
    entity: usize,
    mask: usize,
    collision_group: u8,
) -> Option<PlayerMovementFilter> {
    let functions = super::functions()?;
    let init: FilterSetCollisionFn =
        unsafe { memory::as_fn(function(functions.trace_filter_set_collision)?) };
    let mut filter = PlayerMovementFilter::default();
    unsafe { init(&mut filter, entity, mask, collision_group as i32) };
    Some(filter)
}

pub fn trace(start: &Vector3, end: &Vector3, filter: &Filter) -> TraceResult {
    let mut result = TraceResult::default();
    let Some(functions) = super::functions() else {
        return result;
    };
    let Some(address) = function(functions.trace_ray) else {
        return result;
    };
    let trace_ray: TraceRayFn = unsafe { memory::as_fn(address) };
    let manager = {
        let base = crate::addresses::globals::get().game_trace_manager;
        if base == 0 {
            0
        } else {
            memory::safe_read::<usize>(base).unwrap_or(0)
        }
    };
    if manager == 0 {
        return result;
    }
    let mut ray = Ray::default();
    unsafe { trace_ray(manager, &mut ray, start, end, filter, &mut result) };
    result
}

pub fn trace_skip(
    start: &Vector3,
    end: &Vector3,
    skip_entity: usize,
    mask: usize,
    layer: u8,
) -> TraceResult {
    match make_filter(skip_entity, mask, layer, 7) {
        Some(filter) => trace(start, end, &filter),
        None => TraceResult::default(),
    }
}

pub fn trace_hull(
    start: &Vector3,
    end: &Vector3,
    mins: &Vector3,
    maxs: &Vector3,
    filter: &Filter,
) -> TraceResult {
    let mut result = TraceResult::default();
    let Some(functions) = super::functions() else {
        return result;
    };
    let Some(address) = function(functions.trace_ray) else {
        return result;
    };
    let trace_ray: TraceRayFn = unsafe { memory::as_fn(address) };
    let manager = {
        let base = crate::addresses::globals::get().game_trace_manager;
        if base == 0 {
            0
        } else {
            memory::safe_read::<usize>(base).unwrap_or(0)
        }
    };
    if manager == 0 {
        return result;
    }
    let mut ray = Ray {
        mins: *mins,
        maxs: *maxs,
        kind: 2,
        ..Ray::default()
    };
    unsafe { trace_ray(manager, &mut ray, start, end, filter, &mut result) };
    result
}

pub fn trace_player_bbox(
    start: &Vector3,
    end: &Vector3,
    bbox: &BboxCollision,
    filter: &PlayerMovementFilter,
    movement_services: usize,
) -> TraceResult {
    let mut result = TraceResult::default();
    let Some(functions) = super::functions() else {
        return result;
    };
    let Some(address) = function(functions.trace_player_bbox) else {
        return result;
    };
    if movement_services == 0 {
        return result;
    }
    let trace_bbox: PlayerBBoxFn = unsafe { memory::as_fn(address) };
    unsafe {
        trace_bbox(
            movement_services + 1592,
            &mut result,
            start,
            end,
            bbox,
            filter,
        )
    };
    result
}

pub fn is_visible(
    start: &Vector3,
    end: &Vector3,
    target_entity: usize,
    skip_entity: usize,
    mask: usize,
) -> bool {
    const MAX_PENETRATIONS: usize = 3;
    let mut current_start = *start;
    let mut entity_to_skip = skip_entity;
    for _ in 0..MAX_PENETRATIONS {
        let result = trace_skip(&current_start, end, entity_to_skip, mask, 4);
        if result.hit_entity == target_entity || result.fraction > 0.97 {
            return true;
        }
        if result.hit_entity == 0 {
            break;
        }
        let health =
            memory::safe_read::<i32>(result.hit_entity + schema!("C_BaseEntity", "m_iHealth"))
                .unwrap_or(0);
        if health > 0 && health <= 100 {
            entity_to_skip = result.hit_entity;
            let direction = (*end - current_start).normalized();
            current_start = result.end_pos + direction;
            continue;
        }
        break;
    }
    false
}

pub fn player_trace_mask(local_pawn: usize) -> u64 {
    if local_pawn == 0 {
        return 0;
    }
    let mut mask = memory::safe_read::<usize>(local_pawn + 0xd48).unwrap_or(0) as u64;
    let flags = memory::safe_read::<u32>(local_pawn + schema!("C_BaseEntity", "m_fFlags"))
        .unwrap_or(0);
    if flags & 0x10 != 0 {
        mask |= 0x20;
    }
    mask
}

pub fn setup_trace(
    data: &mut TraceData,
    start: &Vector3,
    delta: &Vector3,
    filter: &Filter,
    penetration_count: i32,
    trace_world: bool,
) {
    let Some(functions) = super::functions() else {
        return;
    };
    let Some(address) = function(functions.trace_bullet_data_init) else {
        return;
    };
    let init: BulletDataInitFn = unsafe { memory::as_fn(address) };
    unsafe { init(data, start, delta, filter, penetration_count, trace_world) };
}
