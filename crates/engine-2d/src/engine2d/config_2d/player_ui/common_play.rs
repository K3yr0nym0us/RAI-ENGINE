//! Interacción en play de los elementos comunes (menú 2D).
//!
//! Reutiliza el sistema de foco/click del menú (`menu.rs`): el host ya
//! despacha ratón/teclado al menú con `ui_menu_open()` en play. Aquí se
//! intercepta primero lo que pertenece a un elemento común (tecleo de un
//! text input enfocado, arrastre de un range) y el resto cae al flujo de
//! botones. Espejo 2D de la semántica de 3D, con implementación propia.

use rai_engine_core::i18n::TextValue;
use rai_engine_core::player_ui::config::HasUiHudRect;

use super::common_render::option_row_rect;
use crate::engine2d::engine::State;

/// Decisión pura ante una tecla con un text input enfocado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextKeyAction {
    /// ENTER/ESC: soltar el foco.
    ReleaseFocus,
    /// BACKSPACE: borrar el último carácter.
    Backspace,
    /// Insertar este texto (ya validado: no vacío y sin controles).
    Insert(String),
    /// Consumir sin editar (tecla de control sin texto).
    Consume,
    /// No consumir: la tecla sigue su curso.
    Pass,
}

/// Clasifica una tecla de tecleo (misma tabla que el flujo de 3D).
pub fn text_key_action(key: &str, text: Option<&str>) -> TextKeyAction {
    match key {
        "ENTER" | "ESC" => TextKeyAction::ReleaseFocus,
        "BACKSPACE" => TextKeyAction::Backspace,
        _ => match text {
            Some(insert) if !insert.is_empty() && insert.chars().all(|c| !c.is_control()) => {
                TextKeyAction::Insert(insert.to_string())
            }
            _ if key.len() == 1 || matches!(key, "SPACE" | "TAB") => TextKeyAction::Consume,
            _ => TextKeyAction::Pass,
        },
    }
}

/// Fila de un radio group bajo una Y NDC (filas de arriba abajo).
pub fn radio_index_from_pointer(
    rect: rai_engine_core::player_ui::UiHudRect,
    option_count: usize,
    ndc_y: f32,
) -> usize {
    let rows = option_count.max(1) as f32;
    let row_h = rect.height / rows;
    if row_h <= 0.0 {
        return 0;
    }
    (((rect.center_y + rect.height * 0.5 - ndc_y) / row_h) as usize)
        .min(option_count.saturating_sub(1))
}

impl State {
    /// `true` si un text input tiene el foco de teclado en play.
    pub fn ui_menu_text_input_focused(&self) -> bool {
        self.player_ui_focused_text_input_id.is_some()
    }

    /// Limpia el foco/transitorios comunes (cerrar menú, salir a edición).
    pub fn clear_ui_common_play_state(&mut self) {
        self.player_ui_open_select_id = None;
        self.player_ui_focused_text_input_id = None;
        self.player_ui_dragged_range_id = None;
    }

    /// Tecla de control del menú con un text input enfocado.
    ///
    /// Devuelve `true` si la consumió el campo (el host no la despacha al
    /// juego ni al menú). `text` es el texto IME/winit de la tecla cuando
    /// aplica (una letra/dígito/símbolo tecleado). BACKSPACE borra el último
    /// carácter; ENTER soltura el foco (submit pendiente de la API Rhai).
    pub fn handle_ui_common_text_key(&mut self, key: &str, text: Option<&str>) -> bool {
        let Some(id) = self.player_ui_focused_text_input_id else {
            return false;
        };
        let Some(menu_key) = self.active_ui_menu_key() else {
            self.player_ui_focused_text_input_id = None;
            return false;
        };
        let Some(list) = self.player_ui_text_inputs.get_mut(&menu_key) else {
            self.player_ui_focused_text_input_id = None;
            return false;
        };
        let Some(input) = list.iter_mut().find(|b| b.id == id) else {
            self.player_ui_focused_text_input_id = None;
            return false;
        };
        if input.read_only {
            return true;
        }
        match text_key_action(key, text) {
            TextKeyAction::ReleaseFocus => {
                self.player_ui_focused_text_input_id = None;
                self.rebuild_player_ui_overlay();
                true
            }
            TextKeyAction::Backspace => {
                if let Some(literal) = input.text.as_literal_mut() {
                    literal.pop();
                }
                self.rebuild_player_ui_overlay();
                true
            }
            TextKeyAction::Insert(insert) => {
                let truncated =
                    input.truncated_to_max_length(&format!("{}{insert}", input.text.source_text()));
                input.text = TextValue::literal(truncated);
                self.rebuild_player_ui_overlay();
                true
            }
            // Tecla de control sin texto (letras con `text=None` en este host):
            // se consume igual para que no llegue al juego mientras se teclea.
            TextKeyAction::Consume => true,
            TextKeyAction::Pass => false,
        }
    }

    /// Pulsación de ratón en play con un elemento común bajo el cursor.
    /// Devuelve `true` si la consumió (el host no despacha al menú de botones).
    pub fn ui_common_mouse_down(&mut self, px: f32, py: f32) -> bool {
        if !self.ui_menu_open() || self.player_ui_edit_active {
            return false;
        }
        let ndc = self.pixel_to_ndc(px, py);
        if let Some(id) = self.ui_common_range_at(ndc) {
            self.player_ui_dragged_range_id = Some(id);
            self.player_ui_focused_text_input_id = None;
            self.ui_common_set_range_from_pointer(id, ndc);
            return true;
        }
        if let Some(id) = self.ui_common_select_at(ndc).0 {
            self.player_ui_open_select_id = Some(id);
            self.player_ui_focused_text_input_id = None;
            self.rebuild_player_ui_overlay();
            return true;
        }
        if let Some(id) = self.ui_common_radio_at(ndc) {
            self.ui_common_select_radio(id, ndc);
            self.player_ui_focused_text_input_id = None;
            return true;
        }
        if let Some(id) = self.ui_common_text_input_at(ndc) {
            self.player_ui_focused_text_input_id = Some(id);
            self.player_ui_open_select_id = None;
            self.rebuild_player_ui_overlay();
            return true;
        }
        // Pulsar fuera de todo elemento común suelta el foco de tecleo (el
        // click sigue su curso normal hacia el menú de botones); al soltarlo
        // se repinta para que desaparezca el caret del campo enfocado.
        if self.player_ui_focused_text_input_id.take().is_some() {
            self.rebuild_player_ui_overlay();
        }
        false
    }

    /// Soltar el ratón: cierra el arrastre de range y elige la opción de un
    /// select abierto. Devuelve `true` si la consumió un elemento común.
    pub fn ui_common_mouse_up(&mut self, px: f32, py: f32) -> bool {
        if !self.ui_menu_open() {
            return false;
        }
        if self.player_ui_dragged_range_id.take().is_some() {
            self.rebuild_player_ui_overlay();
            return true;
        }
        if let Some(select_id) = self.player_ui_open_select_id {
            let ndc = self.pixel_to_ndc(px, py);
            let menu_key = self.active_ui_menu_key().unwrap_or_default();
            let decision = self
                .player_ui_selects
                .get(&menu_key)
                .and_then(|list| list.iter().find(|s| s.id == select_id))
                .map(|select| {
                    select_release_decision(select.ui_hud_rect(), select.options.len(), ndc)
                });
            match decision {
                Some(SelectRelease::Pick(index)) => {
                    self.player_ui_open_select_id = None;
                    if let Some(list) = self.player_ui_selects.get_mut(&menu_key)
                        && let Some(select) = list.iter_mut().find(|s| s.id == select_id)
                    {
                        select.selected = index;
                    }
                    self.rebuild_player_ui_overlay();
                    return true;
                }
                // Click normal sobre la propia caja (abrir al pulsar, soltar
                // en la caja): la lista se queda abierta y consume el soltar.
                Some(SelectRelease::KeepOpen) => return true,
                // Soltar fuera: solo cierra, sin elegir ni consumir el click
                // de botones.
                _ => {
                    self.player_ui_open_select_id = None;
                    self.rebuild_player_ui_overlay();
                    return false;
                }
            }
        }
        false
    }

    /// Movimiento con el ratón pulsado: arrastra el range activo.
    pub fn ui_common_mouse_move_drag(&mut self, px: f32, py: f32) -> bool {
        let Some(id) = self.player_ui_dragged_range_id else {
            return false;
        };
        let ndc = self.pixel_to_ndc(px, py);
        self.ui_common_set_range_from_pointer(id, ndc);
        true
    }

    fn ui_common_set_range_from_pointer(&mut self, id: u32, ndc: [f32; 2]) {
        let Some(menu_key) = self.active_ui_menu_key() else {
            return;
        };
        let Some(list) = self.player_ui_ranges.get_mut(&menu_key) else {
            return;
        };
        let Some(range) = list.iter_mut().find(|r| r.id == id) else {
            return;
        };
        let rect = range.ui_hud_rect();
        range.value = range_value_from_pointer(rect, range.min, range.max, range.step, ndc[0]);
        self.rebuild_player_ui_overlay();
    }

    fn ui_common_select_radio(&mut self, id: u32, ndc: [f32; 2]) {
        let Some(menu_key) = self.active_ui_menu_key() else {
            return;
        };
        let Some(list) = self.player_ui_radios.get_mut(&menu_key) else {
            return;
        };
        let Some(radio) = list.iter_mut().find(|r| r.id == id) else {
            return;
        };
        if radio.ui_hud_rect().height <= 0.0 {
            return;
        }
        let index = radio_index_from_pointer(radio.ui_hud_rect(), radio.options.len(), ndc[1]);
        radio.selected = index;
        self.rebuild_player_ui_overlay();
    }

    fn ui_common_text_input_at(&self, ndc: [f32; 2]) -> Option<u32> {
        let key = self.active_ui_menu_key()?;
        self.player_ui_text_inputs.get(&key).and_then(|list| {
            // Descendente por (z_index, id): el mismo orden con el que se
            // pinta (`hud_draw_order_all` al revés), no el de la lista.
            let mut ordered: Vec<_> = list.iter().filter(|b| b.visible).collect();
            ordered.sort_by_key(|b| std::cmp::Reverse((b.z_index, b.id)));
            ordered
                .into_iter()
                .find(|b| {
                    rai_engine_core::player_ui::point_in_hud_rect(b.ui_hud_rect(), ndc[0], ndc[1])
                })
                .map(|b| b.id)
        })
    }

    fn ui_common_range_at(&self, ndc: [f32; 2]) -> Option<u32> {
        let key = self.active_ui_menu_key()?;
        self.player_ui_ranges.get(&key).and_then(|list| {
            let mut ordered: Vec<_> = list.iter().filter(|b| b.visible).collect();
            ordered.sort_by_key(|b| std::cmp::Reverse((b.z_index, b.id)));
            ordered
                .into_iter()
                .find(|b| {
                    rai_engine_core::player_ui::point_in_hud_rect(b.ui_hud_rect(), ndc[0], ndc[1])
                })
                .map(|b| b.id)
        })
    }

    /// Hit-test de select: la caja cerrada o, si está abierta, sus filas.
    /// Devuelve `(id, fila elegida si la lista estaba abierta)`.
    fn ui_common_select_at(&self, ndc: [f32; 2]) -> (Option<u32>, Option<usize>) {
        let Some(key) = self.active_ui_menu_key() else {
            return (None, None);
        };
        let Some(list) = self.player_ui_selects.get(&key) else {
            return (None, None);
        };
        // Una lista abierta captura antes que cualquier caja cerrada.
        if let Some(open_id) = self.player_ui_open_select_id
            && let Some(select) = list.iter().find(|s| s.id == open_id && s.visible)
            && let Some(index) = select_option_index(select, ndc)
        {
            return (Some(open_id), Some(index));
        }
        let mut ordered: Vec<_> = list.iter().filter(|s| s.visible).collect();
        ordered.sort_by_key(|s| std::cmp::Reverse((s.z_index, s.id)));
        let id = ordered
            .into_iter()
            .find(|s| {
                rai_engine_core::player_ui::point_in_hud_rect(s.ui_hud_rect(), ndc[0], ndc[1])
            })
            .map(|s| s.id);
        (id, None)
    }

    fn ui_common_radio_at(&self, ndc: [f32; 2]) -> Option<u32> {
        let key = self.active_ui_menu_key()?;
        self.player_ui_radios.get(&key).and_then(|list| {
            let mut ordered: Vec<_> = list.iter().filter(|b| b.visible).collect();
            ordered.sort_by_key(|b| std::cmp::Reverse((b.z_index, b.id)));
            ordered
                .into_iter()
                .find(|b| {
                    rai_engine_core::player_ui::point_in_hud_rect(b.ui_hud_rect(), ndc[0], ndc[1])
                })
                .map(|b| b.id)
        })
    }
}

/// Valor de un range para una X NDC del puntero (sin `State`): el track
/// útil va del `6%` al `94%` del ancho (mismo inset que pinta el thumb en
/// `common_render`), fuera de él se clampea a los extremos y el resultado
/// se cuantiza por `step`. Es la decisión pura del arrastre en vivo.
pub fn range_value_from_pointer(
    rect: rai_engine_core::player_ui::UiHudRect,
    min: f32,
    max: f32,
    step: f32,
    ndc_x: f32,
) -> f32 {
    let inset_x = rect.width * 0.06;
    let track_min = rect.center_x - rect.width * 0.5 + inset_x;
    let track_max = rect.center_x + rect.width * 0.5 - inset_x;
    let frac = if track_max > track_min {
        ((ndc_x - track_min) / (track_max - track_min)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let raw = min + frac * (max - min);
    rai_engine_core::player_ui::quantize_range_value(raw, min, max, step)
}

/// Qué ocurre al soltar el ratón con un select abierto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectRelease {
    /// Soltar sobre una fila: elige esa opción y cierra.
    Pick(usize),
    /// Soltar sobre la propia caja: la lista se queda abierta (click normal).
    KeepOpen,
    /// Soltar fuera: cierra sin elegir.
    Close,
}

/// Decisión pura de soltar (sin `State`): fila > caja > fuera.
pub fn select_release_decision(
    box_rect: rai_engine_core::player_ui::UiHudRect,
    option_count: usize,
    ndc: [f32; 2],
) -> SelectRelease {
    for index in 0..option_count {
        let row = option_row_rect(box_rect, index + 1, box_rect.height);
        if rai_engine_core::player_ui::point_in_hud_rect(row, ndc[0], ndc[1]) {
            return SelectRelease::Pick(index);
        }
    }
    if rai_engine_core::player_ui::point_in_hud_rect(box_rect, ndc[0], ndc[1]) {
        return SelectRelease::KeepOpen;
    }
    SelectRelease::Close
}

/// Índice de la fila bajo `ndc` en la lista abierta de un select.
fn select_option_index(
    select: &rai_engine_core::player_ui::PlayerUiSelect,
    ndc: [f32; 2],
) -> Option<usize> {
    let rect = select.ui_hud_rect();
    select
        .options
        .iter()
        .enumerate()
        .find(|(index, _)| {
            let row = option_row_rect(rect, index + 1, rect.height);
            rai_engine_core::player_ui::point_in_hud_rect(row, ndc[0], ndc[1])
        })
        .map(|(index, _)| index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rai_engine_core::player_ui::UiHudRect;

    fn test_rect() -> UiHudRect {
        UiHudRect {
            center_x: 0.0,
            center_y: 0.0,
            width: 0.4,
            height: 0.1,
        }
    }

    #[test]
    fn release_inside_own_box_keeps_open_row_picks_outside_closes() {
        let rect = test_rect();
        // Click normal: soltar sobre la caja no cierra ni elige.
        assert_eq!(
            select_release_decision(rect, 2, [0.0, 0.0]),
            SelectRelease::KeepOpen
        );
        // Soltar sobre la primera fila de la lista (debajo de la caja): elige.
        assert_eq!(
            select_release_decision(rect, 2, [0.0, -0.20]),
            SelectRelease::Pick(0)
        );
        assert_eq!(
            select_release_decision(rect, 3, [0.0, -0.30]),
            SelectRelease::Pick(1)
        );
        // Fuera de caja y lista: cierra sin elegir.
        assert_eq!(
            select_release_decision(rect, 2, [0.9, 0.9]),
            SelectRelease::Close
        );
    }

    #[test]
    fn range_pointer_maps_track_edges_center_and_outside() {
        // Rect de prueba: ancho 0.4 centrado en 0 → track útil [-0.176, 0.176].
        let rect = test_rect();
        let at = |x: f32| range_value_from_pointer(rect, 0.0, 100.0, 1.0, x);
        assert_eq!(at(-0.176), 0.0);
        assert_eq!(at(0.176), 100.0);
        assert_eq!(at(0.0), 50.0);
        // Fuera del track: clampea a los extremos, nunca se sale del rango.
        assert_eq!(at(-1.0), 0.0);
        assert_eq!(at(1.0), 100.0);
        // defecto 0/100/1: un arrastre corto ya cambia el valor (no es el paso).
        assert_ne!(at(-0.176 + 0.01), 0.0);
        // Degenerado: sin ancho útil cae al mínimo cuantizado.
        let degenerate = UiHudRect {
            center_x: 0.0,
            center_y: 0.0,
            width: 0.0,
            height: 0.1,
        };
        assert_eq!(
            range_value_from_pointer(degenerate, 0.0, 100.0, 1.0, 0.5),
            0.0
        );
    }

    #[test]
    fn range_pointer_quantizes_by_step() {
        let rect = test_rect();
        // Fracción 0.26 del track: crudo 26 → paso 10 salta a 30; paso 1 deja 26.
        let x = -0.176 + 0.352 * 0.26;
        assert_eq!(range_value_from_pointer(rect, 0.0, 100.0, 10.0, x), 30.0);
        assert_eq!(range_value_from_pointer(rect, 0.0, 100.0, 1.0, x), 26.0);
        // Paso <= 0: continuo (crudo sin redondear).
        let continuous = range_value_from_pointer(rect, 0.0, 100.0, 0.0, x);
        assert!((continuous - 26.0).abs() < 0.01, "continuo: {continuous}");
    }

    #[test]
    fn radio_index_maps_rows_top_to_bottom_and_clamps() {
        // Alto 0.3 centrado en 0 con 3 filas: filas en [0,0.15), [-0.15,0), [-0.3,-0.15).
        let rect = UiHudRect {
            center_x: 0.0,
            center_y: 0.0,
            width: 0.4,
            height: 0.3,
        };
        assert_eq!(radio_index_from_pointer(rect, 3, 0.14), 0);
        assert_eq!(radio_index_from_pointer(rect, 3, 0.0), 1);
        assert_eq!(radio_index_from_pointer(rect, 3, -0.14), 2);
        // Fuera por arriba/abajo: clampea a la primera/última fila.
        assert_eq!(radio_index_from_pointer(rect, 3, 1.0), 0);
        assert_eq!(radio_index_from_pointer(rect, 3, -1.0), 2);
        // Sin opciones: índice 0 (nunca fuera de rango).
        assert_eq!(radio_index_from_pointer(rect, 0, 0.0), 0);
    }

    #[test]
    fn text_key_action_covers_editing_and_control_keys() {
        assert_eq!(text_key_action("ENTER", None), TextKeyAction::ReleaseFocus);
        assert_eq!(text_key_action("ESC", None), TextKeyAction::ReleaseFocus);
        assert_eq!(text_key_action("BACKSPACE", None), TextKeyAction::Backspace);
        assert_eq!(
            text_key_action("A", Some("a")),
            TextKeyAction::Insert("a".to_string())
        );
        // Texto IME con control embebido no se inserta.
        assert_eq!(text_key_action("A", Some("\u{1}")), TextKeyAction::Consume);
        // Letra sin texto (host sin `text`): se consume para no teclear al juego.
        assert_eq!(text_key_action("B", None), TextKeyAction::Consume);
        assert_eq!(text_key_action("SPACE", None), TextKeyAction::Consume);
        assert_eq!(text_key_action("TAB", None), TextKeyAction::Consume);
        // Función sin texto: pasa (p. ej. el hotkey del menú si no hay foco).
        assert_eq!(text_key_action("F9", None), TextKeyAction::Pass);
    }
}
