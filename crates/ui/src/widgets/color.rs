//! Selector de color RGBA.

/// Botón selector de color RGBA sin premultiplicar. Devuelve `true` si cambió.
pub fn color_edit_button_rgba(ui: &mut egui::Ui, color: &mut [f32; 4]) -> bool {
    ui.color_edit_button_rgba_unmultiplied(color).changed()
}
