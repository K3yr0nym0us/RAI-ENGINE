//! Multiline text box.

/// Text box of `rows` visible lines that fills the available width.
pub fn text_area(ui: &mut egui::Ui, text: &mut String, rows: usize, hint: &str) -> egui::Response {
    ui.add(
        egui::TextEdit::multiline(text)
            .desired_rows(rows)
            .desired_width(f32::INFINITY)
            .hint_text(hint),
    )
}
