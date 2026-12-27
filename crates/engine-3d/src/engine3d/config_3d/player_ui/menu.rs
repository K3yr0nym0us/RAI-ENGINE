//! Runtime genérico de pantallas UI Menu: abrir/cerrar, navegación por
//! teclado/mando y scripts. El ratón ya no pasa por aquí: dibujo e
//! interacción del HUD viven en el pase egui (`egui_hud.rs`), que dispara
//! los clicks de script al soltar vía `run_ui_menu_click`.

use rai_engine_core::i18n::TextValue;
use rai_engine_core::ipc::PlayerUiScreenInfo;

use crate::engine3d::config_3d::player_ui::PlayerUiButton;
use crate::engine3d::engine::State;
use crate::engine3d::ipc::{EngineEvent, SaveUiScreenSnapshot, send_event};

/// Normaliza la tecla de apertura al sincronizar menús: la plantilla
/// histórica abría con TAB; ESC es el toggle actual y los proyectos
/// guardados con TAB migran aquí — excepto la pantalla de inventario
/// (por defecto o `Inventory*` creada desde su acordeón), que conserva
/// TAB como su tecla de apertura en play.
pub fn normalize_menu_open_key(screen_id: &str, screen_name: &str, open_key: &str) -> String {
    let is_inventory = rai_engine_core::editor_defaults::player_ui::is_inventory_menu_screen(
        screen_id,
        screen_name,
    );
    if !is_inventory && open_key.eq_ignore_ascii_case("TAB") {
        "ESC".to_string()
    } else {
        open_key.to_string()
    }
}

impl State {
    pub fn sync_ui_menus(&mut self, screens: &[PlayerUiScreenInfo]) {
        let old_active = self.player_ui_active_menu_screen_id.clone();
        let old_script = old_active
            .as_ref()
            .and_then(|id| self.player_ui_menu_screen_scripts.get(id))
            .cloned();

        let deleted: Vec<String> = self
            .player_ui_menu_screen_names
            .keys()
            .filter(|id| !screens.iter().any(|screen| &screen.id == *id))
            .cloned()
            .collect();
        for id in deleted {
            self.drop_player_ui_elements(&format!("menu:{id}"));
        }
        self.player_ui_menu_screen_names.clear();
        self.player_ui_menu_screen_scripts.clear();
        self.player_ui_menu_screen_open_keys.clear();
        self.player_ui_menu_screen_enabled.clear();
        for screen in screens {
            self.player_ui_menu_screen_names
                .insert(screen.id.clone(), screen.name.clone());
            self.player_ui_menu_screen_scripts
                .insert(screen.id.clone(), screen.script_rhai.clone());
            let open_key = normalize_menu_open_key(&screen.id, &screen.name, &screen.open_key);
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
    /// deshabilitadas (`enabled=false`) se saltan como si no existieran.
    pub fn ui_menu_open_key(&self, key: &str) -> Option<String> {
        self.player_ui_menu_screen_open_keys
            .iter()
            .find(|(id, open_key)| {
                open_key.eq_ignore_ascii_case(key) && self.ui_menu_screen_enabled(id)
            })
            .map(|(id, _)| id.clone())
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

    /// Limpia el `pressed` (flash de activación por teclado) sin disparar
    /// click (pérdida de foco de ventana o soltar sin cursor en ventana).
    pub fn clear_ui_menu_pressed(&mut self) {
        if self.player_ui_menu_pressed_key.take().is_some() {
            self.rebuild_player_ui_overlay();
        }
    }

    pub const RUNTIME_PAUSE_MENU_ID: &'static str = "__runtime_pause__";

    pub fn ensure_runtime_touch_pause_menu(&mut self) {
        let id = Self::RUNTIME_PAUSE_MENU_ID.to_string();
        self.player_ui_menu_screen_names
            .entry(id.clone())
            .or_insert_with(|| "Pause".to_string());
        self.player_ui_menu_screen_scripts
            .entry(id.clone())
            .or_default();
        self.player_ui_menu_screen_open_keys
            .entry(id.clone())
            .or_insert_with(|| "ESC".to_string());
        self.player_ui_menu_screen_enabled
            .entry(id.clone())
            .or_insert(true);

        let menu_key = format!("menu:{id}");
        let mk = |k: &str, label: &str, y_ndc: f32| PlayerUiButton {
            id: 0,
            key: k.to_string(),
            visible: true,
            script_rhai: String::new(),
            shape_type: "rect".to_string(),
            round: 0.0,
            background_color: [0.12, 0.12, 0.16, 0.92],
            texture_path: None,
            transparency_background: 1.0,
            text: TextValue::Literal {
                value: label.to_string(),
            },
            text_color: [1.0, 1.0, 1.0, 1.0],
            transparency_text: 1.0,
            hover_background_color: Some([0.22, 0.22, 0.30, 0.96]),
            pressed_background_color: Some([0.08, 0.08, 0.10, 0.96]),
            hover_text_color: None,
            pressed_text_color: None,
            font_path: String::new(),
            font_name: String::new(),
            font_size: 28.0,
            padding_x: 12.0,
            padding_y: 12.0,
            border_color: [0.7, 0.7, 0.8, 1.0],
            border_weight: 2.0,
            center_x: 0.0,
            center_y: y_ndc,
            width: 0.55,
            height: 0.10,
            source_aspect: 1920.0 / 1080.0,
            z_index: 100,
            locked: false,
            animation: Default::default(),
            animation_duration: 0.0,
            animation_delay: 0.0,
            animation_loop: false,
            exit_animation: Default::default(),
            exit_animation_duration: 0.0,
            exit_animation_delay: 0.0,
            exit_animation_loop: false,
        };
        let buttons = vec![
            mk("__pause_resume", "Resume", 0.34),
            mk("__pause_tex_low", "Texture: Low", 0.46),
            mk("__pause_tex_medium", "Texture: Medium", 0.56),
            mk("__pause_tex_high", "Texture: High", 0.66),
            mk("__pause_tex_ultra", "Texture: Ultra", 0.76),
        ];
        self.player_ui_buttons.insert(menu_key, buttons);
        // Make sure the menu screen entry exists for HUD systems that read screens.
        // (screen list is editor-side; runtime menu uses button maps by menu:{id}).
        let _ = id;
    }

    pub fn toggle_runtime_touch_pause_menu(&mut self) {
        self.ensure_runtime_touch_pause_menu();
        let id = Self::RUNTIME_PAUSE_MENU_ID;
        if self.player_ui_active_menu_screen_id.as_deref() == Some(id) {
            self.close_ui_menu();
        } else {
            // close any other menu first for clarity
            if self.ui_menu_open() {
                self.close_ui_menu();
            }
            self.open_ui_menu(id);
        }
    }

    fn handle_runtime_pause_menu_click(&mut self, key: &str) -> bool {
        if self.player_ui_active_menu_screen_id.as_deref() != Some(Self::RUNTIME_PAUSE_MENU_ID) {
            return false;
        }
        match key {
            "__pause_resume" => {
                self.close_ui_menu();
                true
            }
            "__pause_tex_low" => {
                self.apply_texture_quality_from_pause("low");
                true
            }
            "__pause_tex_medium" => {
                self.apply_texture_quality_from_pause("medium");
                true
            }
            "__pause_tex_high" => {
                self.apply_texture_quality_from_pause("high");
                true
            }
            "__pause_tex_ultra" => {
                self.apply_texture_quality_from_pause("ultra");
                true
            }
            _ => false,
        }
    }

    fn apply_texture_quality_from_pause(&mut self, tier: &str) {
        // Reuse the normal command path so repack/announce behavior stays consistent.
        self.handle_command(crate::engine3d::engine_command::EngineCommand::Only3d(
            crate::engine3d::engine_command::EngineCommand3dOnly::SetGraphicsTextureTier {
                tier: tier.to_string(),
            },
        ));
        log::info!("[pause-menu] calidad de texturas: {tier}");
    }

    /// Dispara el click de script de un elemento del menú abierto (clave del
    /// botón o id de Text/Image/Object), una sola vez. Llamado desde el
    /// pase egui al soltar sobre el widget (`clicked()`).
    pub(crate) fn run_ui_menu_click(&mut self, key: &str) {
        if self.handle_runtime_pause_menu_click(key) {
            return;
        }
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

    /// Clicks a button of the open menu by its key, as the pointer would.
    pub(crate) fn click_ui_menu_button(&mut self, key: &str) -> Result<(), String> {
        if !self.ui_menu_open() {
            return Err("no UI menu is open".into());
        }
        let keys = self.ui_menu_button_keys();
        if !keys.iter().any(|candidate| candidate == key) {
            return Err(format!(
                "the open menu has no button '{key}'; buttons: {}",
                keys.join(", ")
            ));
        }
        self.run_ui_menu_click(key);
        self.rebuild_player_ui_overlay();
        Ok(())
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
        if keys.is_empty() {
            self.player_ui_menu_focused_key = None;
            return;
        }
        let current = self
            .player_ui_menu_focused_key
            .as_ref()
            .and_then(|key| keys.iter().position(|candidate| candidate == key))
            .unwrap_or(0) as i32;
        let next = (current + delta).rem_euclid(keys.len() as i32) as usize;
        self.player_ui_menu_focused_key = Some(keys[next].clone());
        self.rebuild_player_ui_overlay();
    }

    fn activate_focused_ui_menu_button(&mut self) {
        if let Some(key) = self.player_ui_menu_focused_key.clone() {
            // Flash `pressed` de activación por teclado (ENTER/SPACE/mando):
            // lo pinta el pase egui hasta que lo consumen el siguiente
            // cambio de hover de ratón, de foco o un click con ratón.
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
                    .filter(|button| button.visible && !button.key.trim().is_empty())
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
        button.text = rai_engine_core::i18n::TextValue::literal(text);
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn tab_open_key_migrates_to_esc_except_on_inventory_screens() {
        // Pantalla genérica: la migración legacy TAB→ESC sigue vigente.
        assert_eq!(
            normalize_menu_open_key("menu-main", "Settings", "TAB"),
            "ESC"
        );
        assert_eq!(
            normalize_menu_open_key("menu-main", "Settings", "tab"),
            "ESC"
        );
        assert_eq!(
            normalize_menu_open_key("menu-main", "Settings", "ESC"),
            "ESC"
        );
        assert_eq!(normalize_menu_open_key("menu-main", "Settings", "F9"), "F9");
        assert_eq!(normalize_menu_open_key("menu-main", "Settings", ""), "");
        // Inventario por defecto (id reservado) e Inventory* conservan TAB.
        assert_eq!(
            normalize_menu_open_key(
                rai_engine_core::editor_defaults::player_ui::DEFAULT_INVENTORY_MENU_SCREEN_ID,
                "Inventory",
                "TAB"
            ),
            "TAB"
        );
        assert_eq!(normalize_menu_open_key("ui_7", "Inventory", "TAB"), "TAB");
        assert_eq!(normalize_menu_open_key("ui_8", "Inventory 2", "tab"), "tab");
        assert_eq!(normalize_menu_open_key("ui_9", "inventory", "TAB"), "TAB");
        // Una pantalla Inventory con otra tecla conserva la suya.
        assert_eq!(normalize_menu_open_key("ui_7", "Inventory", "ESC"), "ESC");
    }
}
