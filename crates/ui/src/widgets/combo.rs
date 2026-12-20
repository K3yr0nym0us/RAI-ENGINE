//! Combos de texto, FPS, cadenas y recursos asíncronos.

/// Combo de texto. Devuelve `true` si cambió la selección.
pub fn combo_text(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    options: &[(&'static str, &str)],
    selected: &mut &'static str,
) -> bool {
    let selected_label = options
        .iter()
        .find(|(value, _)| *value == *selected)
        .map(|(_, label)| *label)
        .unwrap_or(*selected);

    let mut changed = false;
    egui::ComboBox::from_id_salt(id)
        .width(width)
        .selected_text(selected_label)
        .show_ui(ui, |ui| {
            for (value, label) in options {
                if ui.selectable_label(*value == *selected, *label).clicked() {
                    *selected = *value;
                    changed = true;
                }
            }
        });
    changed
}

/// Combo numérico con etiqueta por valor (p. ej. `0` → «Sin límites»).
pub fn combo_u32_labeled(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    options: &[(u32, String)],
    selected: &mut u32,
) -> bool {
    let selected_label = options
        .iter()
        .find(|(value, _)| *value == *selected)
        .map(|(_, label)| label.as_str())
        .map_or_else(|| format!("{selected} FPS"), str::to_string);
    let mut changed = false;
    egui::ComboBox::from_id_salt(id)
        .width(width)
        .selected_text(selected_label)
        .show_ui(ui, |ui| {
            for (value, label) in options {
                if ui.selectable_label(*selected == *value, label).clicked() {
                    *selected = *value;
                    changed = true;
                }
            }
        });
    changed
}

/// Combo con opciones dinámicas `(valor, etiqueta)`. Devuelve `true` si cambió.
pub fn combo_string(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    options: &[(String, String)],
    selected: &mut Option<String>,
) -> bool {
    combo_string_impl(ui, id, width, options, selected, false)
}

/// Como [`combo_string`], pero el texto seleccionado se muestra en una sola
/// línea truncada al ancho del combo (`ComboBox::truncate`): nunca envuelve
/// ni crece el alto de la fila. Para selects en filas densas de ancho fijo.
pub fn combo_string_truncated(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    options: &[(String, String)],
    selected: &mut Option<String>,
) -> bool {
    combo_string_impl(ui, id, width, options, selected, true)
}

fn combo_string_impl(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    options: &[(String, String)],
    selected: &mut Option<String>,
    truncate: bool,
) -> bool {
    let selected_label = selected
        .as_ref()
        .and_then(|value| {
            options
                .iter()
                .find(|(path, _)| path == value)
                .map(|(_, label)| label.clone())
        })
        .unwrap_or_else(|| "—".to_string());

    let mut combo = egui::ComboBox::from_id_salt(id).width(width);
    if truncate {
        combo = combo.truncate();
    }
    let mut changed = false;
    combo.selected_text(selected_label).show_ui(ui, |ui| {
        for (value, label) in options {
            let is_selected = selected.as_deref() == Some(value.as_str());
            if ui.selectable_label(is_selected, label).clicked() {
                *selected = Some(value.clone());
                changed = true;
            }
        }
    });
    changed
}

/// Estado de carga de una opción de combo de recursos asíncronos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceState {
    Ready,
    Loading,
    Failed,
}

/// Combo de recursos con estado de carga: los recursos en carga muestran spinner
/// y no se pueden elegir (ni los fallidos), igual que el selector de reemplazo de
/// modelo. Devuelve `true` si cambió la selección.
pub fn combo_resource_string(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    options: &[(String, String, ResourceState)],
    selected: &mut Option<String>,
) -> bool {
    let selected_label = selected
        .as_ref()
        .and_then(|value| {
            options
                .iter()
                .find(|(path, _, _)| path == value)
                .map(|(_, label, _)| label.clone())
        })
        .unwrap_or_else(|| "—".to_string());

    let mut picked: Option<String> = None;
    egui::ComboBox::from_id_salt(id)
        .width(width)
        .selected_text(selected_label)
        .show_ui(ui, |ui| {
            for (value, label, state) in options {
                let ready = *state == ResourceState::Ready;
                let is_selected = selected.as_deref() == Some(value.as_str());
                ui.horizontal(|ui| {
                    if *state == ResourceState::Loading {
                        ui.add(egui::Spinner::new().size(12.0));
                    }
                    let row_width = ui.available_width();
                    // Ocupa todo el ancho de la fila: el click funciona en
                    // cualquier punto de la opción, no solo sobre el texto.
                    let response = ui.add_enabled(
                        ready,
                        egui::Button::selectable(is_selected, label.clone())
                            .frame(false)
                            .min_size(egui::vec2(row_width, 0.0)),
                    );
                    if ready && response.clicked() {
                        picked = Some(value.clone());
                    }
                });
            }
        });
    if let Some(path) = picked {
        *selected = Some(path);
        true
    } else {
        false
    }
}
