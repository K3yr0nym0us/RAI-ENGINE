use egui::{Color32, FontId, Rect};

use super::INVENTORY_PANEL_KEY;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HudRef {
    Text(usize),
    Button(usize),
    Image(usize),
    Object(usize),
    TextInput(usize),
    Range(usize),
    Select(usize),
    Radio(usize),
    LifeBar(usize),
}

pub(crate) struct TextItem {
    pub(super) id: u32,
    /// Pantalla de origen (`player:…`/`menu:…`): en play con menú se
    /// componen dos capas (jugador debajo, menú encima) y el Id de egui debe
    /// distinguirlas.
    pub(super) screen_key: String,
    /// Interacción de esta capa: solo la capa de menú en play es interactiva.
    pub(super) interact: bool,
    pub(super) rect: Rect,
    pub(super) text: String,
    pub(super) color: Color32,
    pub(super) font_id: FontId,
    /// Marco de edición (cromado del editor, solo en edición): relleno y
    /// borde ya resueltos para el estado (base/seleccionado/editando). Se
    /// pinta en la posición por z de este elemento, como el resto de
    /// widgets, para que lo visible coincida con el hit-test inverso; antes
    /// vivía en el pase NDC previo a egui y quedaba siempre bajo cualquier
    /// Button aunque el z del texto fuera mayor (el «cuadrito» de las
    /// cantidades de la plantilla de inventario).
    pub(super) frame: Option<(Color32, Color32)>,
    pub(super) selected: bool,
    pub(super) handle_radius: f32,
}

/// Interacción efectiva de un botón del snapshot: `(interact,
/// passive_container)`. El panel contenedor es pasivo en toda capa visible
/// en play (con `interact = false` incluso en la capa de menú); en edición
/// no es pasivo y conserva el tratamiento normal de elemento HUD.
pub(super) fn button_interaction(
    key: &str,
    layer_interact: bool,
    edit_active: bool,
) -> (bool, bool) {
    let passive_container = !edit_active && key == INVENTORY_PANEL_KEY;
    (layer_interact && !passive_container, passive_container)
}

/// Datos ya resueltos de un botón para pintar en un frame.
pub(super) struct ButtonDraw {
    pub(super) id: u32,
    /// Pantalla de origen (`player:…`/`menu:…`): ver `TextItem`.
    pub(super) screen_key: String,
    /// Interacción de esta capa: solo la capa de menú en play es interactiva
    /// (y nunca el panel contenedor, ver `INVENTORY_PANEL_KEY`).
    pub(super) interact: bool,
    /// Panel contenedor pasivo en play: su `Area` va en `Order::Background`
    /// no interactuable para que un click no la eleve sobre las casillas.
    pub(super) passive_container: bool,
    /// Clave de script al clicar: `key` o el id si la clave está vacía
    /// (misma regla que el viejo hit-test de menú).
    pub(super) script_key: String,
    pub(super) rect: Rect,
    pub(super) shape_type: String,
    pub(super) corner_radius: f32,
    pub(super) border_weight: f32,
    pub(super) border_color: Color32,
    pub(super) fill_base: Color32,
    pub(super) fill_hover: Option<Color32>,
    pub(super) fill_pressed: Option<Color32>,
    pub(super) text: String,
    pub(super) text_base: Color32,
    pub(super) text_hover: Option<Color32>,
    pub(super) text_pressed: Option<Color32>,
    pub(super) font_id: FontId,
    /// Foco de navegación por teclado/mando (`menu.rs`), sin hit-test.
    pub(super) keyboard_focused: bool,
    /// Value of a game menu setting row, shown beside the label.
    pub(super) value: Option<String>,
    /// The tab of the rows on screen.
    pub(super) selected_tab: bool,
    /// Element of a game menu: animated hover, focus and press feedback.
    pub(super) game_menu: bool,
    /// Flash de activación por teclado del frame anterior.
    pub(super) keyboard_pressed: bool,
    /// Ruta de textura propia (el pase la resuelve a `TextureId`).
    pub(super) texture_path: Option<String>,
    /// Tinte de la textura (blanco; la animación solo le multiplica el alfa).
    /// The texture is the picture of an item, not the face of the button.
    pub(super) icon: bool,
    pub(super) texture_tint: Color32,
    /// Seleccionado en el editor (contorno amarillo).
    pub(super) selected: bool,
    pub(super) handle_radius: f32,
}

pub(super) struct ImageItem {
    pub(super) id: u32,
    pub(super) screen_key: String,
    pub(super) interact: bool,
    pub(super) rect: Rect,
    pub(super) path: String,
    /// Tinte de la imagen (blanco; la animación solo le multiplica el alfa).
    pub(super) tint: Color32,
    pub(super) selected: bool,
    pub(super) handle_radius: f32,
}

pub(super) struct ObjectItem {
    pub(super) id: u32,
    pub(super) screen_key: String,
    pub(super) interact: bool,
    pub(super) rect: Rect,
}

pub(super) struct TextInputItem {
    pub(super) id: u32,
    pub(super) screen_key: String,
    pub(super) interact: bool,
    pub(super) rect: Rect,
    pub(super) alpha: f32,
    pub(super) value: String,
    pub(super) placeholder: String,
    pub(super) max_length: u32,
    pub(super) read_only: bool,
    pub(super) font_id: FontId,
    pub(super) selected: bool,
    pub(super) handle_radius: f32,
}

pub(super) struct RangeItem {
    pub(super) id: u32,
    pub(super) screen_key: String,
    pub(super) interact: bool,
    pub(super) rect: Rect,
    pub(super) alpha: f32,
    pub(super) value: f32,
    pub(super) min: f32,
    pub(super) max: f32,
    pub(super) step: f32,
    pub(super) selected: bool,
    pub(super) handle_radius: f32,
}

pub(super) struct SelectItem {
    pub(super) id: u32,
    pub(super) screen_key: String,
    pub(super) interact: bool,
    pub(super) rect: Rect,
    pub(super) alpha: f32,
    pub(super) options: Vec<String>,
    pub(super) selected: usize,
    pub(super) font_id: FontId,
    pub(super) selected_edit: bool,
    pub(super) handle_radius: f32,
}

pub(super) struct RadioItem {
    pub(super) id: u32,
    pub(super) screen_key: String,
    pub(super) interact: bool,
    pub(super) rect: Rect,
    pub(super) alpha: f32,
    pub(super) options: Vec<String>,
    pub(super) selected: usize,
    pub(super) font_id: FontId,
    pub(super) selected_edit: bool,
    pub(super) handle_radius: f32,
}

#[derive(Default)]
pub struct HudSnapshot {
    pub(super) order: Vec<HudRef>,
    pub(super) texts: Vec<TextItem>,
    pub(super) buttons: Vec<ButtonDraw>,
    pub(super) images: Vec<ImageItem>,
    pub(super) objects: Vec<ObjectItem>,
    pub(super) text_inputs: Vec<TextInputItem>,
    pub(super) ranges: Vec<RangeItem>,
    pub(super) selects: Vec<SelectItem>,
    pub(super) radios: Vec<RadioItem>,
    pub(super) life_bars: Vec<super::life::LifeBarDraw>,
    pub(super) fonts: Vec<(String, String)>,
    pub(super) texture_paths: Vec<String>,
    /// Bbox envolvente del grupo (≥2 marcas en edición), en puntos: se
    /// pinta sobre todos los items con discos de esquina de resize.
    pub(super) group_bbox: Option<Rect>,
    pub(super) group_handle_radius: f32,
}

impl HudSnapshot {
    /// `(rect, tipo, id, pantalla de origen, interactivo)`: con dos capas
    /// compuestas (jugador + menú) la pantalla y la interacción viajan por
    /// item, no globales del pase.
    pub(super) fn item_rect(&self, reference: HudRef) -> (Rect, &'static str, u32, &str, bool) {
        match reference {
            HudRef::Text(i) => {
                let item = &self.texts[i];
                (item.rect, "text", item.id, &item.screen_key, item.interact)
            }
            HudRef::Button(i) => {
                let item = &self.buttons[i];
                (
                    item.rect,
                    "button",
                    item.id,
                    &item.screen_key,
                    item.interact,
                )
            }
            HudRef::Image(i) => {
                let item = &self.images[i];
                (item.rect, "image", item.id, &item.screen_key, item.interact)
            }
            HudRef::Object(i) => {
                let item = &self.objects[i];
                (
                    item.rect,
                    "object",
                    item.id,
                    &item.screen_key,
                    item.interact,
                )
            }
            HudRef::TextInput(i) => {
                let item = &self.text_inputs[i];
                (
                    item.rect,
                    "text_input",
                    item.id,
                    &item.screen_key,
                    item.interact,
                )
            }
            HudRef::Range(i) => {
                let item = &self.ranges[i];
                (item.rect, "range", item.id, &item.screen_key, item.interact)
            }
            HudRef::Select(i) => {
                let item = &self.selects[i];
                (
                    item.rect,
                    "select",
                    item.id,
                    &item.screen_key,
                    item.interact,
                )
            }
            HudRef::Radio(i) => {
                let item = &self.radios[i];
                (item.rect, "radio", item.id, &item.screen_key, item.interact)
            }
            HudRef::LifeBar(i) => {
                let item = &self.life_bars[i];
                // La barra solo se pinta: no sensa interacción egui.
                (item.rect, "life_bar", item.id, &item.screen_key, false)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_panel_is_passive_in_play_but_not_in_edit() {
        // (interact, passive_container) por capa y contexto.
        // En la capa de menú el panel no sensa click ni estados…
        assert_eq!(
            button_interaction(INVENTORY_PANEL_KEY, true, false),
            (false, true)
        );
        // …ni en la capa del jugador bajo el menú (play sin interacción).
        assert_eq!(
            button_interaction(INVENTORY_PANEL_KEY, false, false),
            (false, true)
        );
        // En edición no es pasivo: elemento HUD normal y seleccionable.
        assert_eq!(
            button_interaction(INVENTORY_PANEL_KEY, false, true),
            (false, false)
        );
        // Las casillas conservan la interacción de su capa.
        assert_eq!(button_interaction("slot_1", true, false), (true, false));
        assert_eq!(button_interaction("slot_1", false, false), (false, false));
    }
}
