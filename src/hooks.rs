use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::addresses;
use crate::diag::{self, Level};
use crate::features::{combat, movement};
use crate::hooking::Jmp;
use crate::memory;
use crate::proto;
use crate::signatures;
use crate::systems::{entities, frame_data, input, local, prediction, view};

type PresentFn = unsafe extern "system" fn(*mut c_void, u32, u32) -> i32;
type CreateMoveFn = unsafe extern "system" fn(usize, i32, bool);
type FrameStageFn = unsafe extern "system" fn(usize, i32);
type EntityFn = unsafe extern "system" fn(usize, usize, u32);
type RenderViewFn = unsafe extern "system" fn(usize);
type OverrideViewFn = unsafe extern "system" fn(usize, usize);

static PRESENT: OnceLock<Mutex<Jmp>> = OnceLock::new();
static CREATE_MOVE: OnceLock<Mutex<Jmp>> = OnceLock::new();
static FRAME_STAGE: OnceLock<Mutex<Jmp>> = OnceLock::new();
static ADD_ENTITY: OnceLock<Mutex<Jmp>> = OnceLock::new();
static REMOVE_ENTITY: OnceLock<Mutex<Jmp>> = OnceLock::new();
static RENDER_VIEW: OnceLock<Mutex<Jmp>> = OnceLock::new();
static OVERRIDE_VIEW: OnceLock<Mutex<Jmp>> = OnceLock::new();

static PRESENT_TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);
static CREATE_MOVE_TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);
static FRAME_STAGE_TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);
static ADD_ENTITY_TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);
static REMOVE_ENTITY_TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);
static RENDER_VIEW_TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);
static OVERRIDE_VIEW_TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);

static FRAMES: AtomicU64 = AtomicU64::new(0);
static START: AtomicU64 = AtomicU64::new(0);
static LAST_ENTITY_REFRESH: AtomicU64 = AtomicU64::new(0);
static LAST_LEVEL_RULES: AtomicUsize = AtomicUsize::new(0);
static READY: AtomicBool = AtomicBool::new(false);

pub fn mark_ready() {
    READY.store(true, Ordering::Release);
}

pub fn is_ready() -> bool {
    READY.load(Ordering::Acquire)
}

/// Entity lists are rebuilt at most every two seconds while the game has not
/// delivered any add/remove callbacks yet.
fn entity_refresh_due() -> bool {
    let now = ticks();
    let last = LAST_ENTITY_REFRESH.load(Ordering::Acquire);
    if now.saturating_sub(last) < 250 {
        return false;
    }
    LAST_ENTITY_REFRESH.store(now, Ordering::Release);
    true
}

pub fn ticks() -> u64 {
    use windows_sys::Win32::System::SystemInformation::GetTickCount64;
    unsafe { GetTickCount64() }
}

fn slot(lock: &'static OnceLock<Mutex<Jmp>>) -> &'static Mutex<Jmp> {
    lock.get_or_init(|| Mutex::new(Jmp::new()))
}

fn install(
    lock: &'static OnceLock<Mutex<Jmp>>,
    trampoline: &AtomicUsize,
    name: &str,
    detour: usize,
) -> bool {
    let target = signatures::resolve(name);
    if target == 0 {
        diag::write(Level::Error, &format!("hook: signature not resolved | {name}"));
        return false;
    }
    let mut hook = slot(lock).lock().unwrap_or_else(|e| e.into_inner());
    if !hook.create(target, detour) {
        diag::write(Level::Error, &format!("hook: failed to create | {name}"));
        return false;
    }
    trampoline.store(hook.trampoline(), Ordering::Release);
    if !hook.enable() {
        trampoline.store(0, Ordering::Release);
        hook.reset();
        diag::write(Level::Error, &format!("hook: failed to enable | {name}"));
        return false;
    }
    diag::write(Level::Info, &format!("hook installed | {name}"));
    true
}

#[repr(C)]
struct ModeDesc {
    width: u32,
    height: u32,
    refresh_numerator: u32,
    refresh_denominator: u32,
    format: u32,
    scanline_ordering: u32,
    scaling: u32,
}

#[repr(C)]
struct SampleDesc {
    count: u32,
    quality: u32,
}

#[repr(C)]
struct SwapChainDesc {
    buffer_desc: ModeDesc,
    sample_desc: SampleDesc,
    buffer_usage: u32,
    buffer_count: u32,
    output_window: *mut c_void,
    windowed: i32,
    swap_effect: u32,
    flags: u32,
}

type GetDescFn = unsafe extern "system" fn(*mut c_void, *mut SwapChainDesc) -> i32;

/// Reads the back-buffer size the projection and drawing use.
fn refresh_viewport(swap_chain: *mut c_void) {
    if swap_chain.is_null() {
        return;
    }
    let vtable = unsafe { *(swap_chain as *const *const usize) };
    if vtable.is_null() {
        return;
    }
    let get_desc = unsafe { *vtable.add(12) };
    if get_desc == 0 {
        return;
    }
    let get_desc: GetDescFn = unsafe { memory::as_fn(get_desc) };
    let mut desc: SwapChainDesc = unsafe { std::mem::zeroed() };
    if unsafe { get_desc(swap_chain, &mut desc) } >= 0 {
        crate::viewport::set(desc.buffer_desc.width, desc.buffer_desc.height);
    }
}

unsafe extern "system" fn present_detour(swap_chain: *mut c_void, sync: u32, flags: u32) -> i32 {
    let trampoline = PRESENT_TRAMPOLINE.load(Ordering::Acquire);
    if trampoline == 0 {
        return 0;
    }
    let original: PresentFn = unsafe { memory::as_fn(trampoline) };
    let frame = FRAMES.fetch_add(1, Ordering::Relaxed) + 1;
    if frame == 1 {
        START.store(ticks(), Ordering::Release);
        diag::write(Level::Info, "present: first frame through the hook");
    } else if frame.is_multiple_of(300) {
        let start = START.load(Ordering::Acquire);
        let elapsed = ticks().saturating_sub(start).max(1);
        diag::write(
            Level::Info,
            &format!(
                "present: {frame} frames, {:.1} fps",
                (frame as f64 * 1000.0) / elapsed as f64
            ),
        );
    }
    if frame % 256 == 1 {
        refresh_viewport(swap_chain);
    }
    crate::rendering::context::on_present(swap_chain);
    unsafe { original(swap_chain, sync, flags) }
}

unsafe extern "system" fn create_move_detour(thisptr: usize, slot_index: i32, active: bool) {
    let trampoline = CREATE_MOVE_TRAMPOLINE.load(Ordering::Acquire);
    if trampoline == 0 {
        return;
    }
    let original: CreateMoveFn = unsafe { memory::as_fn(trampoline) };
    if !is_ready() {
        unsafe { original(thisptr, slot_index, active) };
        return;
    }
    let snapshot = local::get();
    if snapshot.pawn == 0 || snapshot.controller == 0 {
        unsafe { original(thisptr, slot_index, active) };
        return;
    }
    let cmd = input::get_current_cmd(snapshot.controller);
    if !cmd.is_null() && input::is_subtick_overwrite(cmd) {
        input::set_weapon_select(cmd, thisptr);
    }
    unsafe { original(thisptr, slot_index, active) };
    if !snapshot.is_alive || !view::has_camera() {
        return;
    }
    let movement_services = memory::safe_read::<usize>(
        snapshot.pawn + crate::schema!("C_BasePlayerPawn", "m_pMovementServices"),
    )
    .unwrap_or(0);
    if movement_services == 0 {
        return;
    }
    let last_processed = memory::safe_read::<u32>(
        movement_services + crate::schema!("CPlayer_MovementServices", "m_nLastCommandNumberProcessed"),
    )
    .unwrap_or(0);
    if last_processed == 0 {
        return;
    }
    input::update();
    let current = input::get();
    if current.is_null() {
        return;
    }
    let has_base = unsafe { (*current).csgo_user_cmd.has_base() };
    if !has_base {
        return;
    }
    let movement_buttons = unsafe { (*current).buttons.value };
    static FIRST: AtomicUsize = AtomicUsize::new(0);
    if FIRST.swap(1, Ordering::Relaxed) == 0 {
        diag::write(Level::Info, "create_move: first edited command");
    }
    input::desubtick(current);
    prediction::capture_prestate(snapshot.pawn, movement_services);
    prediction::prepare_command(current, &snapshot);
    combat::on_create_move(current);
    movement::on_create_move(current, movement_buttons);
    combat::on_post_movement(current);
    if prediction::start_command(current, &snapshot) {
        crate::features::movement::jumpbug::on_create_move(current);
    }
    crate::features::movement::bhop::on_create_move(current);
    crate::features::movement::airstrafe::on_create_move(current);
    prediction::end_command();
    input::apply(false);
}

unsafe extern "system" fn frame_stage_detour(thisptr: usize, stage: i32) {
    let trampoline = FRAME_STAGE_TRAMPOLINE.load(Ordering::Acquire);
    if trampoline == 0 {
        return;
    }
    if !is_ready() {
        let original: FrameStageFn = unsafe { memory::as_fn(trampoline) };
        unsafe { original(thisptr, stage) };
        return;
    }
    // Run the expensive list walks once per frame, not once per stage.
    if stage == 0 {
        local::update();
        if entities::is_empty() && entity_refresh_due() {
            entities::force_update();
        }
        crate::features::combat::extras::update_records();
        crate::settings::process_binds();
    }
    if stage == 6 {
        crate::features::world::dlight::on_frame_stage();
    }
    if stage == 7 {
        // Stage 7 runs every frame. Run the per-level setup only when the
        // game rules pointer changes (map load or reconnect).
        let game_rules = memory::safe_read::<usize>(addresses::globals::get().game_rules).unwrap_or(0);
        let previous = LAST_LEVEL_RULES.swap(game_rules, Ordering::AcqRel);
        if game_rules != 0 && previous != game_rules {
            crate::features::on_level_init();
        }
    }
    let original: FrameStageFn = unsafe { memory::as_fn(trampoline) };
    unsafe { original(thisptr, stage) };
    if stage == 6 || stage == 7 {
        crate::features::world::on_frame_stage();
        crate::features::changer::on_frame_stage();
        crate::features::combat::extras::autobuy::on_frame_stage();
        crate::features::misc::scoreboard::on_frame_stage();
    }
    if stage == 12 {
        view::update_matrix();
        frame_data::update();
    }
}

unsafe extern "system" fn add_entity_detour(thisptr: usize, entity: usize, handle: u32) {
    if is_ready() {
        entities::on_add_entity(entity, handle);
    }
    let trampoline = ADD_ENTITY_TRAMPOLINE.load(Ordering::Acquire);
    if trampoline != 0 {
        let original: EntityFn = unsafe { memory::as_fn(trampoline) };
        unsafe { original(thisptr, entity, handle) };
    }
}

unsafe extern "system" fn remove_entity_detour(thisptr: usize, entity: usize, handle: u32) {
    if is_ready() {
        entities::on_remove_entity(entity, handle);
    }
    let trampoline = REMOVE_ENTITY_TRAMPOLINE.load(Ordering::Acquire);
    if trampoline != 0 {
        let original: EntityFn = unsafe { memory::as_fn(trampoline) };
        unsafe { original(thisptr, entity, handle) };
    }
}

unsafe extern "system" fn override_view_detour(thisptr: usize, view_setup: usize) {
    let trampoline = OVERRIDE_VIEW_TRAMPOLINE.load(Ordering::Acquire);
    if trampoline != 0 {
        let original: OverrideViewFn = unsafe { memory::as_fn(trampoline) };
        unsafe { original(thisptr, view_setup) };
    }
    if is_ready() {
        crate::features::misc::apply_camera(view_setup);
    }
}

unsafe extern "system" fn render_view_detour(thisptr: usize) {
    let trampoline = RENDER_VIEW_TRAMPOLINE.load(Ordering::Acquire);
    if trampoline != 0 {
        let original: RenderViewFn = unsafe { memory::as_fn(trampoline) };
        unsafe { original(thisptr) };
    }
    if is_ready() {
        view::update(thisptr + 0x10);
        frame_data::update();
    }
}

/// Installs the game hooks. The Present hook is required; the CreateMove and
/// frame stage hooks drive movement and entity tracking.
pub fn initialize() -> bool {
    let target = addresses::functions::get().present;
    if target == 0 {
        diag::write(Level::Error, "swapchain Present not resolved; renderer not installed");
        return false;
    }
    let detour: PresentFn = present_detour;
    let mut hook = slot(&PRESENT).lock().unwrap_or_else(|e| e.into_inner());
    if !hook.create(target, detour as usize) {
        diag::write(Level::Error, "failed to create the Present hook");
        return false;
    }
    PRESENT_TRAMPOLINE.store(hook.trampoline(), Ordering::Release);
    if !hook.enable() {
        PRESENT_TRAMPOLINE.store(0, Ordering::Release);
        hook.reset();
        diag::write(Level::Error, "failed to enable the Present hook");
        return false;
    }
    drop(hook);
    diag::write(Level::Info, "present hook installed");

    install(
        &CREATE_MOVE,
        &CREATE_MOVE_TRAMPOLINE,
        "create_move",
        create_move_detour as *const () as usize,
    );
    install(
        &FRAME_STAGE,
        &FRAME_STAGE_TRAMPOLINE,
        "frame_stage_notify",
        frame_stage_detour as *const () as usize,
    );
    install(
        &ADD_ENTITY,
        &ADD_ENTITY_TRAMPOLINE,
        "add_entity",
        add_entity_detour as *const () as usize,
    );
    install(
        &REMOVE_ENTITY,
        &REMOVE_ENTITY_TRAMPOLINE,
        "remove_entity",
        remove_entity_detour as *const () as usize,
    );
    install(
        &RENDER_VIEW,
        &RENDER_VIEW_TRAMPOLINE,
        "render_view",
        render_view_detour as *const () as usize,
    );
    install(
        &OVERRIDE_VIEW,
        &OVERRIDE_VIEW_TRAMPOLINE,
        "override_view",
        override_view_detour as *const () as usize,
    );
    crate::game_hooks::initialize();
    true
}

pub fn shutdown() {
    crate::game_hooks::shutdown();
    for (lock, trampoline) in [
        (&PRESENT, &PRESENT_TRAMPOLINE),
        (&CREATE_MOVE, &CREATE_MOVE_TRAMPOLINE),
        (&FRAME_STAGE, &FRAME_STAGE_TRAMPOLINE),
        (&ADD_ENTITY, &ADD_ENTITY_TRAMPOLINE),
        (&REMOVE_ENTITY, &REMOVE_ENTITY_TRAMPOLINE),
        (&RENDER_VIEW, &RENDER_VIEW_TRAMPOLINE),
        (&OVERRIDE_VIEW, &OVERRIDE_VIEW_TRAMPOLINE),
    ] {
        if let Some(hook) = lock.get() {
            hook.lock().unwrap_or_else(|e| e.into_inner()).reset();
            trampoline.store(0, Ordering::Release);
        }
    }
}

pub fn frames() -> u64 {
    FRAMES.load(Ordering::Relaxed)
}

/// Keeps the proto module linked even if only hooks use its types.
#[allow(dead_code)]
fn _proto_anchor() -> usize {
    std::mem::size_of::<proto::Usercmd>()
}
