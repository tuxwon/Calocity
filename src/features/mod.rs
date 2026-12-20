//! Feature modules. Every gameplay effect is dispatched from here.

pub mod changer;
pub mod combat;
pub mod esp;
pub mod misc;
pub mod movement;
pub mod world;

pub fn register_events() -> bool {
    misc::register_events();
    true
}

pub fn on_present() {
    if !super::rendering::fonts::initialized() {
        // Attempt a lazy init so the UI can recover if the first init failed.
        let _ = super::rendering::fonts::initialize();
        if !super::rendering::fonts::initialized() {
            return;
        }
    }
    super::rendering::xdraw::begin_frame(true);
    esp::draw();
    misc::draw();
    world::draw();
    super::rendering::menu::draw();
    super::rendering::widgets::draw();
}

/// Called on the frame stage where the level becomes active.
pub fn on_level_init() {
    misc::on_level_init();
    world::on_level_init();
    changer::on_level_init();
}
