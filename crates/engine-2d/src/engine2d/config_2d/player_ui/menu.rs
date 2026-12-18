//! Runtime genérico de pantallas UI Menu: abrir/cerrar, foco, clics y scripts.
//!
//! Espejo 2D de la semántica del menú de 3D, con implementación propia:
//! el overlay sale por el render HUD 2D (`hud.rs`) y los scripts por el
//! `ScriptEngine` compartido con perfil de motor 2D.

use std::collections::HashMap;

use rai_engine_core::i18n::TextValue;
use rai_engine_core::ipc::PlayerUiScreenInfo;
use rai_engine_core::player_ui::config::{HasUiHudRect, box_corners};
use rai_engine_core::player_ui::geometry::point_in_polygon;
use rai_engine_core::player_ui::hud_layers::{HudLayerKind, hud_hit_test_order};

use super::PlayerUiButton;
use crate::engine2d::engine::State;
use crate::engine2d::ipc::{EngineEvent, SaveUiScreenSnapshot, send_event};

/// Clave del panel contenedor de la plantilla de inventario
/// (`inventory_panel` en core): fondo pasivo en play, sin click/hover/foco
/// ni scripts, para que un click en su zona vacía no dispare nada ni robe
/// el foco a las casillas. Identificación exacta por key, igual que las
/// firmas de reparación de la plantilla. Solo aplica a la interacción de
/// play (hit-test y navegación del menú); en edición el elemento sigue
/// siendo seleccionable por el hit-test del editor.
pub(crate) const INVENTORY_PANEL_KEY: &str = "inventory_panel";

/// ¿Puede este botón ser objetivo del menú en play (click, hover o foco
/// por teclado)? El panel contenedor nunca lo es.
fn menu_button_is_target(key: &str, visible: bool) -> bool {
    visible && key != INVENTORY_PANEL_KEY
}

/// Normaliza la tecla de apertura: la plantilla histórica abría con TAB;
/// ESC es el toggle actual (TAB ya no abre ni cierra) y los proyectos
/// guardados con TAB migran aquí, sin compatibilidad legacy adicional.
pub fn normalize_open_key(open_key: &str) -> String {
    if open_key.eq_ignore_ascii_case("TAB") {
        "ESC".to_string()
    } else {
        open_key.to_string()
    }
}

/// Como [`normalize_open_key`], pero la pantalla de inventario (por
/// defecto o `Inventory*` creada desde su acordeón) conserva TAB como
/// su tecla de apertura en play.
pub fn normalize_open_key_for_screen(screen_id: &str, screen_name: &str, open_key: &str) -> String {
    let is_inventory = rai_engine_core::editor_defaults::player_ui::is_inventory_menu_screen(
        screen_id,
        screen_name,
    );
    if is_inventory {
        open_key.to_string()
    } else {
        normalize_open_key(open_key)
    }
}

/// Pantalla cuya tecla configurada es `key` (sin importar mayúsculas). Las
/// pantallas deshabilitadas (`enabled=false`) se saltan como si no existieran.
pub fn find_open_key_screen(
    open_keys: &HashMap<String, String>,
    enabled: &HashMap<String, bool>,
    key: &str,
) -> Option<String> {
    open_keys
        .iter()
        .find(|(id, open_key)| {
            open_key.eq_ignore_ascii_case(key) && enabled.get(*id).copied().unwrap_or(true)
        })
        .map(|(id, _)| id.clone())
}

/// Siguiente índice de foco al moverse `delta` entre `keys` (con wrap).
/// Sin foco actual se parte de la primera, igual que el menú de 3D.
pub fn focus_step_index(
    keys_len: usize,
    current: Option<&str>,
    keys: &[String],
    delta: i32,
) -> Option<usize> {
    if keys_len == 0 {
        return None;
    }
    let current = current
        .and_then(|key| keys.iter().position(|candidate| candidate == key))
        .unwrap_or(0) as i32;
    Some((current + delta).rem_euclid(keys_len as i32) as usize)
}

impl State {
    pub fn sync_ui_menus(&mut self, screens: &[PlayerUiScreenInfo]) {
        let old_active = self.player_ui_active_menu_screen_id.clone();
        let old_script = old_active
            .as_ref()
            .and_then(|id| self.player_ui_menu_screen_scripts.get(id))
            .cloned();

        self.player_ui_menu_screen_names.clear();
        self.player_ui_menu_screen_scripts.clear();
        self.player_ui_menu_screen_open_keys.clear();
        self.player_ui_menu_screen_enabled.clear();
        for screen in screens {
            self.player_ui_menu_screen_names
                .insert(screen.id.clone(), screen.name.clone());
            self.player_ui_menu_screen_scripts
                .insert(screen.id.clone(), screen.script_rhai.clone());
            let open_key =
                normalize_open_key_for_screen(&screen.id, &screen.name, &screen.open_key);
            self.player_ui_menu_screen_open_keys
                .insert(screen.id.clone(), open_key);
            self.player_ui_menu_screen_enabled
                .insert(screen.id.clone(), screen.enabled);
        }

        let Some(active) = old_active else {
            return;
        };
        if !self.player_ui_menu_screen_names.contains_key(&active)
            || !self.ui_menu_screen_enabled(&active)
        {
            self.close_ui_menu();
            return;
        }
        let new_script = self
            .player_ui_menu_screen_scripts
            .get(&active)
            .cloned()
            .unwrap_or_default();
        if old_script.unwrap_or_default() != new_script {
            self.reload_active_ui_menu_script(&active);
            let commands = self.script_engine.run_ui_start();
            self.apply_script_commands(commands);
            self.rebuild_player_ui_overlay();
        }
    }

    pub fn import_ui_menus_from_save(&mut self, screens: &[SaveUiScreenSnapshot]) {
        self.player_ui_active_menu_screen_id = None;
        self.player_ui_menu_focused_key = None;
        self.player_ui_menu_pressed_key = None;
        let infos: Vec<PlayerUiScreenInfo> = screens
            .iter()
            .map(|screen| PlayerUiScreenInfo {
                id: screen.id.clone(),
                name: screen.name.clone(),
                active: screen.active,
                enabled: screen.enabled,
                script_rhai: screen.script_rhai.clone(),
                open_key: screen.open_key.clone(),
            })
            .collect();
        self.sync_ui_menus(&infos);
        // Tras el sync (que reconstruye los mapas desde el save), garantizar
        // la pantalla de inventario por defecto si el save no la trae.
        self.ensure_default_inventory_menu();
    }

    pub fn ui_menu_open(&self) -> bool {
        self.player_ui_active_menu_screen_id.is_some()
    }

    pub fn ui_menu_screen_id(&self) -> Option<&str> {
        self.player_ui_active_menu_screen_id.as_deref()
    }

    pub(crate) fn active_ui_menu_key(&self) -> Option<String> {
        self.player_ui_active_menu_screen_id
            .as_ref()
            .map(|id| format!("menu:{id}"))
    }

    /// ¿La pantalla de menú está habilitada para abrirse? (sin entrada en el
    /// mapa = habilitada, saves anteriores).
    pub fn ui_menu_screen_enabled(&self, screen_id: &str) -> bool {
        self.player_ui_menu_screen_enabled
            .get(screen_id)
            .copied()
            .unwrap_or(true)
    }

    /// Activa/desactiva las pantallas «Inventory» (id reservado o nombre
    /// `Inventory*`): deshabilitada no abre por su tecla ni por script, y si
    /// estaba abierta se cierra. Las demás pantallas no se tocan.
    pub fn set_inventory_active(&mut self, active: bool) {
        let ids: Vec<String> = self
            .player_ui_menu_screen_names
            .iter()
            .filter(|(id, name)| {
                rai_engine_core::editor_defaults::player_ui::is_inventory_menu_screen(id, name)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in &ids {
            self.player_ui_menu_screen_enabled
                .insert(id.clone(), active);
        }
        if !active
            && let Some(open_id) = self.player_ui_active_menu_screen_id.clone()
            && ids.contains(&open_id)
        {
            self.close_ui_menu();
        }
    }

    pub fn open_ui_menu(&mut self, screen_id: &str) {
        if !self.preview_playing {
            return;
        }
        if !self.ui_menu_screen_enabled(screen_id) {
            log::warn!("[ui-menu] pantalla deshabilitada, no abre: {screen_id}");
            return;
        }
        if !self.player_ui_menu_screen_names.is_empty()
            && !self.player_ui_menu_screen_names.contains_key(screen_id)
        {
            log::warn!("[ui-menu] pantalla desconocida: {screen_id}");
            return;
        }
        if self.player_ui_active_menu_screen_id.as_deref() == Some(screen_id) {
            return;
        }
        self.player_ui_active_menu_screen_id = Some(screen_id.to_string());
        self.player_ui_menu_focused_key = None;
        self.player_ui_menu_pressed_key = None;
        self.clear_ui_common_play_state();
        self.reload_active_ui_menu_script(screen_id);
        self.script_engine.sync_ui_menu_readback(true);
        self.rebuild_player_ui_overlay();
        let commands = self.script_engine.run_ui_start();
        self.apply_script_commands(commands);
        if self.player_ui_active_menu_screen_id.as_deref() != Some(screen_id) {
            return;
        }
        self.focus_first_ui_menu_button();
        self.rebuild_player_ui_overlay();
        send_event(&EngineEvent::UiMenuChanged {
            open: true,
            screen_id: Some(screen_id.to_string()),
        });
        log::info!("[ui-menu] abierto: {screen_id}");
    }

    pub fn close_ui_menu(&mut self) {
        let Some(screen_id) = self.player_ui_active_menu_screen_id.take() else {
            return;
        };
        self.player_ui_menu_focused_key = None;
        self.player_ui_menu_pressed_key = None;
        self.clear_ui_common_play_state();
        self.rebuild_player_ui_overlay();
        self.script_engine.sync_ui_menu_readback(false);
        let commands = self.script_engine.run_ui_close();
        self.script_engine.clear_ui_script();
        self.apply_script_commands(commands);
        send_event(&EngineEvent::UiMenuChanged {
            open: false,
            screen_id: Some(screen_id.clone()),
        });
        log::info!("[ui-menu] cerrado: {screen_id}");
    }

    pub fn toggle_ui_menu(&mut self, screen_id: &str) {
        if self.player_ui_active_menu_screen_id.as_deref() == Some(screen_id) {
            self.close_ui_menu();
        } else {
            self.open_ui_menu(screen_id);
        }
    }

    fn reload_active_ui_menu_script(&mut self, screen_id: &str) {
        let script = self
            .player_ui_menu_screen_scripts
            .get(screen_id)
            .cloned()
            .unwrap_or_default();
        if let Err(error) = self.script_engine.load_ui_script(screen_id, &script) {
            log::warn!("[ui-menu] {error}");
        }
    }

    /// Tecla configurada que abre un menú; devuelve su id. Las pantallas
    /// deshabilitadas se saltan (ver `find_open_key_screen`).
    pub fn ui_menu_open_key(&self, key: &str) -> Option<String> {
        find_open_key_screen(
            &self.player_ui_menu_screen_open_keys,
            &self.player_ui_menu_screen_enabled,
            key,
        )
    }

    fn active_ui_menu_open_key_matches(&self, key: &str) -> bool {
        self.player_ui_active_menu_screen_id
            .as_ref()
            .and_then(|id| self.player_ui_menu_screen_open_keys.get(id))
            .is_some_and(|open_key| open_key.eq_ignore_ascii_case(key))
    }

    /// Procesa una tecla cuando hay un menú abierto (o busca su hotkey).
    /// Devuelve `true` si el menú consumió la tecla.
    pub fn handle_ui_menu_key(&mut self, key: &str) -> bool {
        if self.ui_menu_open() {
            if key == "ESC" || self.active_ui_menu_open_key_matches(key) {
                self.close_ui_menu();
            } else {
                match key {
                    "UP" => self.focus_ui_menu_button(-1),
                    "DOWN" => self.focus_ui_menu_button(1),
                    "ENTER" | "SPACE" => self.activate_focused_ui_menu_button(),
                    _ => {}
                }
            }
            return true;
        }
        if let Some(screen_id) = self.ui_menu_open_key(key) {
            self.open_ui_menu(&screen_id);
            return true;
        }
        false
    }

    /// Pulsación real del ratón (`MouseInput` pressed del host): fija
    /// `pressed` al botón bajo el cursor —el mismo objetivo que resolvería
    /// `menu_hover_at`— y lo mantiene hasta el soltar. Pulsar fuera de todo
    /// botón deja `pressed = None` (y consume un flash de teclado previo).
    /// Mientras está pulsado el host no llama a `menu_hover_at`, así que
    /// arrastrar fuera tampoco cambia el objetivo: sigue el botón original.
    pub fn menu_mouse_down_at(&mut self, px: f32, py: f32) {
        let key = self.ui_menu_target_key(self.pixel_to_ndc(px, py));
        let changed =
            self.player_ui_menu_focused_key != key || self.player_ui_menu_pressed_key != key;
        self.player_ui_menu_focused_key = key.clone();
        self.player_ui_menu_pressed_key = key;
        if changed {
            self.rebuild_player_ui_overlay();
        }
    }

    /// Limpia el `pressed` sin disparar click (pérdida de foco de ventana o
    /// soltar sin cursor conocido en ventana).
    pub fn clear_ui_menu_pressed(&mut self) {
        if self.player_ui_menu_pressed_key.take().is_some() {
            self.rebuild_player_ui_overlay();
        }
    }

    pub fn menu_click_at(&mut self, px: f32, py: f32) {
        let ndc = self.pixel_to_ndc(px, py);
        let key = self.ui_menu_target_key(ndc);
        // El click sigue disparándose al SOLTAR (semántica previa intacta),
        // pero el `pressed` mantenido por ratón se limpia SIEMPRE aquí: sin
        // esto, con el ratón quieto tras soltar quedaría colgado hasta el
        // siguiente movimiento.
        let had_pressed = self.player_ui_menu_pressed_key.take().is_some();
        let Some(key) = key else {
            // Soltar fuera de todo botón: sin click; el foco sigue al cursor.
            if self.player_ui_menu_focused_key.take().is_some() || had_pressed {
                self.rebuild_player_ui_overlay();
            }
            return;
        };
        self.player_ui_menu_focused_key = Some(key.clone());
        self.run_ui_menu_click(&key);
        self.rebuild_player_ui_overlay();
    }

    pub fn menu_hover_at(&mut self, px: f32, py: f32) {
        let ndc = self.pixel_to_ndc(px, py);
        let key = self.ui_menu_target_key(ndc);
        // Un movimiento sin ratón pulsado consume el flash `pressed` de la
        // activación por teclado. Con el ratón pulsado el host ni siquiera
        // llama aquí (el pressed mantenido es de `menu_mouse_down_at`).
        let had_pressed = self.player_ui_menu_pressed_key.take().is_some();
        if self.player_ui_menu_focused_key == key && !had_pressed {
            return;
        }
        self.player_ui_menu_focused_key = key;
        self.rebuild_player_ui_overlay();
    }

    fn run_ui_menu_click(&mut self, key: &str) {
        let commands = self.script_engine.run_ui_click(key);
        self.apply_script_commands(commands);
        let element = self.active_ui_menu_key().and_then(|menu_key| {
            self.player_ui_buttons.get(&menu_key).and_then(|buttons| {
                buttons
                    .iter()
                    .find(|button| button.key == key)
                    .map(|button| (button.id, button.script_rhai.clone()))
            })
        });
        if let Some((id, source)) = element
            && !source.trim().is_empty()
        {
            let commands = self
                .script_engine
                .run_ui_element_script(&format!("{key}#{id}"), &source);
            self.apply_script_commands(commands);
        }
    }

    fn focus_first_ui_menu_button(&mut self) {
        let first = self.ui_menu_button_keys().into_iter().next();
        self.player_ui_menu_focused_key = first;
        self.player_ui_menu_pressed_key = None;
    }

    fn focus_ui_menu_button(&mut self, delta: i32) {
        // Mover el foco consume el flash `pressed` de teclado (ver
        // `activate_focused_ui_menu_button`).
        self.player_ui_menu_pressed_key = None;
        let keys = self.ui_menu_button_keys();
        let Some(next) = focus_step_index(
            keys.len(),
            self.player_ui_menu_focused_key.as_deref(),
            &keys,
            delta,
        ) else {
            self.player_ui_menu_focused_key = None;
            return;
        };
        self.player_ui_menu_focused_key = Some(keys[next].clone());
        self.rebuild_player_ui_overlay();
    }

    fn activate_focused_ui_menu_button(&mut self) {
        if let Some(key) = self.player_ui_menu_focused_key.clone() {
            // Flash `pressed` de activación por teclado (ENTER/SPACE/mando):
            // a diferencia del ratón —mantenido hasta soltar, ver
            // `menu_mouse_down_at`— aquí no hay soltar que lo limpie; lo
            // consumen el siguiente hover, cambio de foco o pulsación.
            self.player_ui_menu_pressed_key = Some(key.clone());
            self.run_ui_menu_click(&key);
            self.rebuild_player_ui_overlay();
        }
    }

    fn ui_menu_button_keys(&self) -> Vec<String> {
        let Some(key) = self.active_ui_menu_key() else {
            return Vec::new();
        };
        self.player_ui_buttons
            .get(&key)
            .map(|buttons| {
                buttons
                    .iter()
                    .filter(|button| {
                        menu_button_is_target(&button.key, button.visible)
                            && !button.key.trim().is_empty()
                    })
                    .map(|button| button.key.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn ui_menu_set_text(&mut self, key: &str, text: &str) {
        let Some(menu_key) = self.active_ui_menu_key() else {
            return;
        };
        let Some(button) = self
            .player_ui_buttons
            .get_mut(&menu_key)
            .and_then(|buttons| buttons.iter_mut().find(|button| button.key == key))
        else {
            return;
        };
        button.text = TextValue::literal(text);
        self.rebuild_player_ui_overlay();
    }

    pub fn ui_menu_set_visible(&mut self, key: &str, visible: bool) {
        let Some(menu_key) = self.active_ui_menu_key() else {
            return;
        };
        let Some(button) = self
            .player_ui_buttons
            .get_mut(&menu_key)
            .and_then(|buttons| buttons.iter_mut().find(|button| button.key == key))
        else {
            return;
        };
        button.visible = visible;
        if !visible && self.player_ui_menu_focused_key.as_deref() == Some(key) {
            self.player_ui_menu_focused_key = None;
        }
        if !visible && self.player_ui_menu_pressed_key.as_deref() == Some(key) {
            self.player_ui_menu_pressed_key = None;
        }
        self.rebuild_player_ui_overlay();
    }

    pub fn ui_menu_set_color(&mut self, key: &str, color: [f32; 4]) {
        let Some(menu_key) = self.active_ui_menu_key() else {
            return;
        };
        let Some(button) = self
            .player_ui_buttons
            .get_mut(&menu_key)
            .and_then(|buttons| buttons.iter_mut().find(|button| button.key == key))
        else {
            return;
        };
        button.background_color = color;
        button.transparency_background = 1.0;
        self.rebuild_player_ui_overlay();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ui_menu_add_button(
        &mut self,
        key: &str,
        text: &str,
        center_x: f32,
        center_y: f32,
        width: f32,
        height: f32,
    ) {
        let Some(menu_key) = self.active_ui_menu_key() else {
            return;
        };
        let width = width.clamp(0.02, 2.0);
        let height = height.clamp(0.01, 2.0);
        {
            let buttons = self.player_ui_buttons.entry(menu_key.clone()).or_default();
            if let Some(existing) = buttons
                .iter_mut()
                .find(|button| button.key == key && !key.trim().is_empty())
            {
                existing.text = TextValue::literal(text);
                existing.center_x = center_x;
                existing.center_y = center_y;
                existing.width = width;
                existing.height = height;
                existing.source_aspect =
                    rai_engine_core::player_ui::config::source_aspect_from_ndc_rect(
                        width,
                        height,
                        rai_engine_core::player_ui::config::HUD_REFERENCE_WIDTH_PX,
                        rai_engine_core::player_ui::config::HUD_REFERENCE_HEIGHT_PX,
                    );
                existing.visible = true;
                let existing_id = existing.id;
                self.player_ui_pending_remove.remove(&(
                    menu_key,
                    rai_engine_core::player_ui::HudLayerKind::Button,
                    existing_id,
                ));
            } else {
                let id = self.player_ui_text_next_id;
                self.player_ui_text_next_id = self.player_ui_text_next_id.saturating_add(1);
                let z_index = buttons
                    .iter()
                    .map(|button| button.z_index)
                    .max()
                    .unwrap_or(0)
                    + 1;
                buttons.push(PlayerUiButton {
                    id,
                    key: key.to_string(),
                    visible: true,
                    script_rhai: String::new(),
                    shape_type: "rect".to_string(),
                    round: 4.0,
                    background_color: [0.09, 0.10, 0.14, 1.0],
                    texture_path: None,
                    transparency_background: 0.94,
                    text: TextValue::literal(text),
                    text_color: [0.96, 0.97, 1.0, 1.0],
                    transparency_text: 1.0,
                    hover_background_color: None,
                    pressed_background_color: None,
                    hover_text_color: None,
                    pressed_text_color: None,
                    font_path: String::new(),
                    font_name: String::new(),
                    font_size: super::config::DEFAULT_BUTTON_FONT_SIZE,
                    padding_x: super::config::DEFAULT_BUTTON_PADDING,
                    padding_y: super::config::DEFAULT_BUTTON_PADDING,
                    border_color: [0.25, 0.52, 0.92, 1.0],
                    border_weight: 1.4,
                    center_x,
                    center_y,
                    width,
                    height,
                    source_aspect: rai_engine_core::player_ui::config::source_aspect_from_ndc_rect(
                        width,
                        height,
                        rai_engine_core::player_ui::config::HUD_REFERENCE_WIDTH_PX,
                        rai_engine_core::player_ui::config::HUD_REFERENCE_HEIGHT_PX,
                    ),
                    z_index,
                    locked: false,
                    animation: rai_engine_core::player_ui::HudElementAnimation::None,
                    animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                    animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
                    animation_loop: false,
                    exit_animation: rai_engine_core::player_ui::HudElementAnimation::None,
                    exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                    exit_animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
                    exit_animation_loop: false,
                });
            }
        }
        self.rebuild_player_ui_overlay();
    }

    pub fn ui_menu_remove_element(&mut self, key: &str) {
        let Some(menu_key) = self.active_ui_menu_key() else {
            return;
        };
        // Si el botón tiene animación de salida en play, se oculta y su
        // eliminación real se aplaza hasta que la salida termine.
        let mut deferred = false;
        if self.preview_playing
            && let Some(button) = self
                .player_ui_buttons
                .get_mut(&menu_key)
                .and_then(|buttons| buttons.iter_mut().find(|b| b.key == key))
            && rai_engine_core::player_ui::animation_config_runs(button.exit_animation_config())
        {
            let id = button.id;
            button.visible = false;
            self.player_ui_pending_remove.insert((
                menu_key.clone(),
                rai_engine_core::player_ui::HudLayerKind::Button,
                id,
            ));
            deferred = true;
        }
        if !deferred && let Some(buttons) = self.player_ui_buttons.get_mut(&menu_key) {
            buttons.retain(|button| button.key != key);
        }
        if self.player_ui_menu_focused_key.as_deref() == Some(key) {
            self.player_ui_menu_focused_key = None;
        }
        if self.player_ui_menu_pressed_key.as_deref() == Some(key) {
            self.player_ui_menu_pressed_key = None;
        }
        self.rebuild_player_ui_overlay();
    }

    fn ui_menu_target_key(&self, ndc: [f32; 2]) -> Option<String> {
        let key = self.active_ui_menu_key()?;
        let text_boxes = self
            .player_ui_text_boxes
            .get(&key)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let buttons = self
            .player_ui_buttons
            .get(&key)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let images = self
            .player_ui_images
            .get(&key)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let objects = self
            .player_ui_objects
            .get(&key)
            .map(Vec::as_slice)
            .unwrap_or_default();

        for layer in hud_hit_test_order(text_boxes, buttons, images, objects) {
            match layer.kind {
                HudLayerKind::Object => {
                    let object = &objects[layer.index];
                    if point_in_polygon(ndc, &object.vertices) {
                        return Some(object.id.to_string());
                    }
                }
                HudLayerKind::Image => {
                    let image = &images[layer.index];
                    if rect_contains(image.ui_hud_rect(), ndc) {
                        return Some(image.id.to_string());
                    }
                }
                HudLayerKind::Button => {
                    let button = &buttons[layer.index];
                    // El panel contenedor se salta siempre: un click en su
                    // zona vacía no resuelve objetivo (ni foco ni script) y
                    // el recorrido sigue hacia los elementos bajo él.
                    if menu_button_is_target(&button.key, button.visible)
                        && rect_contains(button.ui_hud_rect(), ndc)
                    {
                        let key = button.key.trim();
                        return Some(if key.is_empty() {
                            button.id.to_string()
                        } else {
                            key.to_string()
                        });
                    }
                }
                HudLayerKind::Text => {
                    let text = &text_boxes[layer.index];
                    if rect_contains(text.ui_hud_rect(), ndc) {
                        return Some(text.id.to_string());
                    }
                }
                // `hud_hit_test_order` solo produce los cuatro tipos clásicos.
                _ => {}
            }
        }
        None
    }
}

fn rect_contains(rect: rai_engine_core::player_ui::config::UiHudRect, ndc: [f32; 2]) -> bool {
    let (x0, y0, x1, y1) = box_corners(rect);
    ndc[0] >= x0 && ndc[0] <= x1 && ndc[1] >= y0 && ndc[1] <= y1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_open_key_normalizes_to_esc_others_pass_through() {
        assert_eq!(normalize_open_key("TAB"), "ESC");
        assert_eq!(normalize_open_key("tab"), "ESC");
        assert_eq!(normalize_open_key("ESC"), "ESC");
        assert_eq!(normalize_open_key("F9"), "F9");
        assert_eq!(normalize_open_key(""), "");
    }

    #[test]
    fn inventory_screens_keep_tab_other_screens_migrate_to_esc() {
        // Genérica: migración legacy intacta.
        assert_eq!(
            normalize_open_key_for_screen("menu-main", "Settings", "TAB"),
            "ESC"
        );
        assert_eq!(
            normalize_open_key_for_screen("menu-main", "Settings", "ESC"),
            "ESC"
        );
        // Inventario por defecto e Inventory* conservan TAB.
        assert_eq!(
            normalize_open_key_for_screen(
                rai_engine_core::editor_defaults::player_ui::DEFAULT_INVENTORY_MENU_SCREEN_ID,
                "Inventory",
                "TAB"
            ),
            "TAB"
        );
        assert_eq!(
            normalize_open_key_for_screen("ui_7", "Inventory", "TAB"),
            "TAB"
        );
        assert_eq!(
            normalize_open_key_for_screen("ui_8", "Inventory 2", "tab"),
            "tab"
        );
        assert_eq!(
            normalize_open_key_for_screen("ui_7", "Inventory", "ESC"),
            "ESC"
        );
        // Con el inventario en TAB, la búsqueda por tecla lo encuentra a
        // él y ESC sigue abriendo el menú genérico migrado.
        let mut open_keys = HashMap::new();
        open_keys.insert(
            "menu-inventory".to_string(),
            normalize_open_key_for_screen("menu-inventory", "Inventory", "TAB"),
        );
        open_keys.insert(
            "menu-main".to_string(),
            normalize_open_key_for_screen("menu-main", "Settings", "TAB"),
        );
        assert_eq!(
            find_open_key_screen(&open_keys, &HashMap::new(), "TAB").as_deref(),
            Some("menu-inventory")
        );
        assert_eq!(
            find_open_key_screen(&open_keys, &HashMap::new(), "ESC").as_deref(),
            Some("menu-main")
        );
    }

    #[test]
    fn open_key_lookup_matches_the_configured_key_case_insensitively() {
        let mut open_keys = HashMap::new();
        open_keys.insert("menu-main".to_string(), normalize_open_key("TAB"));
        open_keys.insert("menu-alt".to_string(), "F9".to_string());
        // La plantilla vieja (TAB) abre con ESC tras normalizar.
        assert_eq!(
            find_open_key_screen(&open_keys, &HashMap::new(), "ESC").as_deref(),
            Some("menu-main")
        );
        assert_eq!(
            find_open_key_screen(&open_keys, &HashMap::new(), "esc").as_deref(),
            Some("menu-main")
        );
        assert_eq!(
            find_open_key_screen(&open_keys, &HashMap::new(), "f9").as_deref(),
            Some("menu-alt")
        );
        // TAB ya no abre nada.
        assert_eq!(
            find_open_key_screen(&open_keys, &HashMap::new(), "TAB"),
            None
        );
        assert_eq!(
            find_open_key_screen(&open_keys, &HashMap::new(), "ENTER"),
            None
        );
    }

    #[test]
    fn disabled_inventory_screen_is_skipped_by_open_key_lookup() {
        let mut open_keys = HashMap::new();
        open_keys.insert("menu-inventory".to_string(), "TAB".to_string());
        let mut enabled = HashMap::new();
        enabled.insert("menu-inventory".to_string(), false);
        // Deshabilitada: su TAB no abre nada (como si no existiera).
        assert_eq!(find_open_key_screen(&open_keys, &enabled, "TAB"), None);
        // Sin entrada en el mapa = habilitada (saves anteriores).
        assert_eq!(
            find_open_key_screen(&open_keys, &HashMap::new(), "TAB").as_deref(),
            Some("menu-inventory")
        );
    }

    #[test]
    fn menu_screen_save_without_enabled_loads_as_enabled() {
        // Transición: saves anteriores a `enabled` cargan habilitadas.
        let snap: SaveUiScreenSnapshot = serde_json::from_value(serde_json::json!({
            "id": "menu-inventory",
            "name": "Inventory",
            "active": false,
            "scriptRhai": "",
            "openKey": "TAB"
        }))
        .expect("save sin campo enabled");
        assert!(snap.enabled);
    }

    #[test]
    fn inventory_panel_is_never_a_menu_target() {
        // El panel contenedor queda fuera de click/hover/foco en play…
        assert!(!menu_button_is_target(INVENTORY_PANEL_KEY, true));
        assert!(!menu_button_is_target(INVENTORY_PANEL_KEY, false));
        // …incluso con script manual: la pasividad va por key, no por script.
        assert!(menu_button_is_target("slot_1", true));
        assert!(menu_button_is_target("inventory_options", true));
        assert!(!menu_button_is_target("slot_1", false));
    }

    #[test]
    fn focus_step_wraps_around_and_starts_at_first_button() {
        let keys: Vec<String> = ["play", "options", "quit"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let step = |current: Option<&str>, delta: i32| {
            focus_step_index(keys.len(), current, &keys, delta).map(|i| keys[i].as_str())
        };
        assert_eq!(step(Some("play"), 1), Some("options"));
        assert_eq!(step(Some("options"), 1), Some("quit"));
        // Wrap en ambos sentidos.
        assert_eq!(step(Some("quit"), 1), Some("play"));
        assert_eq!(step(Some("play"), -1), Some("quit"));
        // Sin foco previo (o foco que ya no existe) se parte del primero.
        assert_eq!(step(None, 1), Some("options"));
        assert_eq!(step(Some("gone"), -1), Some("quit"));
        // Sin botones no hay foco.
        assert_eq!(focus_step_index(0, None, &[], 1), None);
    }
}
