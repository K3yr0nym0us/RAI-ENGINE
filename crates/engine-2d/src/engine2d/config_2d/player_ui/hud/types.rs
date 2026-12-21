/// Datos clonados (y animados) de una capa de pantalla a componer en el
/// rebuild: en play con menú, la del jugador va primero (debajo, sin
/// interacción) y la del menú después (encima, interactiva).
pub(super) struct HudScreenLayerData {
    pub(super) is_menu_layer: bool,
    /// Alfa de animación runtime por elemento (`1.0` en edición).
    pub(super) anim_alpha:
        std::collections::HashMap<(super::super::hud_layers::HudLayerKind, u32), f32>,
    pub(super) text_boxes: Vec<super::super::config::PlayerUiTextBox>,
    pub(super) buttons: Vec<super::super::config::PlayerUiButton>,
    pub(super) images: Vec<super::super::config::PlayerUiImage>,
    pub(super) objects: Vec<super::super::config::PlayerUiObject>,
    pub(super) text_inputs: Vec<super::super::config::PlayerUiTextInput>,
    pub(super) ranges: Vec<super::super::config::PlayerUiRange>,
    pub(super) selects: Vec<super::super::config::PlayerUiSelect>,
    pub(super) radios: Vec<super::super::config::PlayerUiRadioGroup>,
    pub(super) life_bars: Vec<super::super::config::PlayerUiLifeBar>,
    pub(super) draw_order: Vec<rai_engine_core::player_ui::HudLayerRef>,
}

pub(super) struct PreparedHudDraw {
    pub(super) layers: Vec<HudScreenLayerData>,
    pub(super) vw: f32,
    pub(super) vh: f32,
    pub(super) fx: f32,
    pub(super) fy: f32,
    pub(super) edit_active: bool,
    pub(super) show_common_layers: bool,
}
