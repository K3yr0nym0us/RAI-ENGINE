//! Helpers de layout de filas.

use egui::Align;

/// Fila horizontal con los hijos alineados a la parte superior.
///
/// `ui.horizontal()` alinea los hijos al centro del eje transversal: al meter
/// tarjetas de distinta altura, el row crece hacia abajo y cada tarjeta queda
/// más baja que la anterior (efecto escalera). Esta variante conserva el
/// `initial_size` pequeño de `horizontal()` pero fuerza `Align::Min`, así el
/// row solo ocupa la altura real de su contenido.
pub fn top_row<R>(
    ui: &mut egui::Ui,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let initial = egui::vec2(
        ui.available_size_before_wrap().x,
        ui.spacing().interact_size.y,
    );
    ui.allocate_ui_with_layout(
        initial,
        egui::Layout::left_to_right(Align::Min),
        add_contents,
    )
}
