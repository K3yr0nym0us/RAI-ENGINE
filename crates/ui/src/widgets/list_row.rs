//! Bordered list row: a name plus its icon actions.

use egui::RichText;

/// Row of an item list (UI menus, scatter models): bordered box, truncated
/// name centred in the free width and `add_actions` laid out right to left
/// (the first one added is the rightmost). `actions_width` is the room the
/// actions take from the name.
pub fn list_row(
    ui: &mut egui::Ui,
    name: &str,
    actions_width: f32,
    add_actions: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(8, 6))
        .corner_radius(4)
        .stroke(egui::Stroke::new(1.0, crate::theme::BORDER))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let name_width = (ui.available_width() - actions_width).max(0.0);
                ui.add_sized(
                    [name_width, 18.0],
                    egui::Label::new(RichText::new(name).size(13.0).color(crate::theme::TEXT))
                        .truncate(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    add_actions(ui);
                });
            });
        });
    ui.add_space(2.0);
}
