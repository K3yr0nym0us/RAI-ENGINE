use std::collections::HashMap;

use egui::{Id, TextureId};

use super::button::draw_button_widget;
use super::outcome::HudOutcome;
use super::snapshot::{HudRef, HudSnapshot};
use super::widgets::{
    draw_image_widget, draw_object_widget, draw_radio_widget, draw_range_widget,
    draw_select_widget, draw_text_input_widget, draw_text_widget,
};

/// Despacha un elemento del snapshot en el orden ya calculado (capas en
/// orden, z dentro de cada capa). La interacción es por item: solo los de
/// la capa de menú en play sensan clicks/cambios.
///
/// Cada elemento vive en un `Ui` hijo con `max_rect` = su rect pero en la
/// MISMA capa que el raíz, no en un `Area` propio: con Areas, egui guarda
/// un orden de apilado persistente entre frames (el clicado sube con
/// `move_to_top`) y el nuevo orden por z al editar dejaba de reflejarse —
/// lo pintado no seguía al `z_index`. En una sola capa, el orden de
/// registro de esta pasada es el orden de pintado y el de hit-test
/// (el último registrado gana el clic), reproducible cada frame.
pub(super) fn draw_hud_item(
    ui: &mut egui::Ui,
    snapshot: &HudSnapshot,
    reference: HudRef,
    textures: &HashMap<String, TextureId>,
    menu_open: bool,
    outcome: &mut HudOutcome,
) {
    let (rect, tag, id, screen_key, interact) = snapshot.item_rect(reference);
    let area_id = Id::new(format!("hud:{tag}:{screen_key}:{id}"));
    // Panel contenedor pasivo en play: única excepción, conserva su `Area`
    // en `Order::Background` y no interactuable, para que nunca se pinte
    // sobre las casillas `Middle` aunque su z se edite por encima; el
    // fondo sí va sobre la escena y la capa del jugador.
    let passive_container =
        matches!(reference, HudRef::Button(i) if snapshot.buttons[i].passive_container);
    if passive_container {
        egui::Area::new(area_id)
            .fixed_pos(rect.min)
            .order(egui::Order::Background)
            .interactable(false)
            .show(ui.ctx(), |ui| {
                ui.set_min_size(rect.size());
                ui.set_max_size(rect.size());
                draw_hud_widget(
                    ui, snapshot, reference, textures, menu_open, outcome, interact,
                );
            });
        return;
    }
    let mut child = ui.new_child(egui::UiBuilder::new().id(area_id).max_rect(rect));
    // El hijo recorta a su rect por defecto; los contornos de selección y
    // discos de resize se pintan justo fuera del rect (como con el Area,
    // cuyo clip era la pantalla), así que se restaura el clip del padre.
    child.set_clip_rect(ui.clip_rect());
    draw_hud_widget(
        &mut child, snapshot, reference, textures, menu_open, outcome, interact,
    );
}

/// Pinta/sensa un item del snapshot en el `Ui` dado (hijo en la capa raíz,
/// o el `Area` Background del panel pasivo).
fn draw_hud_widget(
    ui: &mut egui::Ui,
    snapshot: &HudSnapshot,
    reference: HudRef,
    textures: &HashMap<String, TextureId>,
    menu_open: bool,
    outcome: &mut HudOutcome,
    interact: bool,
) {
    let common_alpha = match reference {
        HudRef::TextInput(i) => Some(snapshot.text_inputs[i].alpha),
        HudRef::Range(i) => Some(snapshot.ranges[i].alpha),
        HudRef::Select(i) => Some(snapshot.selects[i].alpha),
        HudRef::Radio(i) => Some(snapshot.radios[i].alpha),
        _ => None,
    };
    if let Some(alpha) = common_alpha
        && (alpha - 1.0).abs() > 1e-6
    {
        ui.set_opacity(alpha.clamp(0.0, 1.0));
    }
    match reference {
        HudRef::Text(i) => draw_text_widget(ui, &snapshot.texts[i], interact, outcome),
        HudRef::Button(i) => {
            let btn = &snapshot.buttons[i];
            let texture = btn
                .texture_path
                .as_ref()
                .and_then(|path| textures.get(path).copied());
            draw_button_widget(ui, btn, texture, interact, menu_open, outcome);
        }
        HudRef::Image(i) => {
            let item = &snapshot.images[i];
            let texture = textures.get(&item.path).copied();
            draw_image_widget(ui, item, texture, interact, outcome);
        }
        HudRef::Object(i) => draw_object_widget(ui, &snapshot.objects[i], interact, outcome),
        HudRef::TextInput(i) => {
            draw_text_input_widget(ui, &snapshot.text_inputs[i], interact, outcome)
        }
        HudRef::Range(i) => draw_range_widget(ui, &snapshot.ranges[i], interact, outcome),
        HudRef::Select(i) => draw_select_widget(ui, &snapshot.selects[i], interact, outcome),
        HudRef::Radio(i) => draw_radio_widget(ui, &snapshot.radios[i], interact, outcome),
        HudRef::LifeBar(i) => super::super::life_egui::paint_life_bar(ui, &snapshot.life_bars[i]),
    }
}
