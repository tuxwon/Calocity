//! Skin, glove and agent changer.

pub mod catalog;

/// Applies the stored skins through the economy item system when a level loads.
pub fn on_level_init() {
    // The skin map is read by `apply_to_weapon`; nothing to precompute here.
    let _ = &crate::settings::CHANGER;
}

/// Writes a paint kit onto an econ item view.
pub fn apply_skin(attribute_manager: usize, skin: crate::settings::AppliedSkin) -> bool {
    use crate::memory;
    use crate::schema;
    if attribute_manager == 0 {
        return false;
    }
    let set_attribute = crate::systems::function("econ_item_view_set_attribute");
    if set_attribute == 0 {
        return false;
    }
    let item = attribute_manager + schema!("C_EconItemView", "m_Item");
    let call: unsafe extern "system" fn(usize, usize, u32, f32) =
        unsafe { memory::as_fn(set_attribute) };
    // Paint kit attribute index, wear attribute index.
    unsafe { call(item, 6, skin.paint_kit_id as u32, 0.0) };
    unsafe { call(item, 7, 0, skin.wear) };
    if skin.seed != 0 {
        unsafe { call(item, 8, skin.seed as u32, 0.0) };
    }
    let set_int: unsafe extern "system" fn(usize, usize, i32) =
        unsafe { memory::as_fn(set_attribute) };
    let _ = set_int;
    true
}
