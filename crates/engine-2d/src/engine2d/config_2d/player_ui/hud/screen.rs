use crate::engine2d::engine::State;
use rai_engine_core::player_ui::game_menu::GameMenuHost;

impl State {
    /// Clave `scope:screen_id` de la pantalla HUD activa (edición o play).
    pub fn player_ui_screen_key(&self) -> Option<String> {
        if self.player_ui_edit_active {
            let scope = self.player_ui_edit_scope.as_deref()?;
            let screen_id = self.player_ui_edit_screen_id.as_deref()?;
            return Some(format!("{scope}:{screen_id}"));
        }
        if self.preview_playing {
            if let Some(id) = self.player_ui_active_menu_screen_id.as_ref() {
                return Some(format!("menu:{id}"));
            }
            let screen_id = self.player_ui_play_screen_id()?;
            return Some(format!("player:{screen_id}"));
        }
        None
    }

    pub fn player_ui_hud_visible(&self) -> bool {
        if self.player_ui_edit_active {
            return true;
        }
        self.preview_playing && !self.player_ui_render_screen_layers().is_empty()
    }

    /// Pantallas realmente activas (edición: la editada; play: jugador activo
    /// + menú abierto). No incluye capas en salida.
    pub(crate) fn player_ui_active_layers(&self) -> Vec<(String, bool)> {
        let overlays = || {
            self.ui_scopes
                .overlay_keys()
                .into_iter()
                .map(|key| (key, false))
        };
        if self.player_ui_edit_active {
            let Some(key) = self.player_ui_screen_key() else {
                return Vec::new();
            };
            // The active belt and life bar show behind the HUD being edited.
            let mut layers: Vec<(String, bool)> = if key.starts_with("player:") {
                overlays().collect()
            } else {
                Vec::new()
            };
            layers.push((key, false));
            return layers;
        }
        if !self.preview_playing {
            return Vec::new();
        }
        let mut layers = Vec::with_capacity(4);
        // The player can hide the HUD, belt and life bar from the game menu.
        if !self.hud_hidden_by_player() {
            if let Some(screen_id) = self.player_ui_play_screen_id() {
                layers.push((format!("player:{screen_id}"), false));
            }
            layers.extend(overlays());
        }
        if let Some(id) = self.player_ui_active_menu_screen_id.as_ref() {
            layers.push((format!("menu:{id}"), true));
        }
        layers
    }

    /// Pantallas a componer en render: activas + capas con animación de
    /// salida todavía en curso (no interactivas; ver 3D homólogo).
    pub(crate) fn player_ui_render_screen_layers(&self) -> Vec<(String, bool)> {
        let active = self.player_ui_active_layers();
        if self.player_ui_edit_active || !self.preview_playing {
            return active;
        }
        let active_keys: std::collections::HashSet<&str> =
            active.iter().map(|(key, _)| key.as_str()).collect();
        let mut extra_player = std::collections::BTreeSet::new();
        let mut extra_menu = std::collections::BTreeSet::new();
        for ((screen, _, _), state) in &self.player_ui_anim_states {
            if !state.is_drawn() || active_keys.contains(screen.as_str()) {
                continue;
            }
            if screen.starts_with("menu:") {
                extra_menu.insert(screen.clone());
            } else {
                extra_player.insert(screen.clone());
            }
        }
        let shown: Vec<(String, bool)> = active
            .iter()
            .filter(|(key, _)| !key.starts_with("menu:"))
            .cloned()
            .collect();
        let active_menu = active
            .iter()
            .find(|(key, _)| key.starts_with("menu:"))
            .cloned();
        let mut layers = shown;
        for key in extra_player {
            layers.push((key, false));
        }
        for key in extra_menu {
            layers.push((key, true));
        }
        if let Some(menu) = active_menu {
            layers.push(menu);
        }
        layers
    }

    /// Elimina del modelo el elemento identificado por `key` (borrado
    /// diferido tras completar su animación de salida).
    pub(crate) fn remove_player_ui_element_by_anim_key(
        &mut self,
        key: &rai_engine_core::player_ui::HudAnimationKey,
    ) {
        let (screen, kind, id) = key;
        use rai_engine_core::player_ui::HudLayerKind;
        match kind {
            HudLayerKind::Text => {
                if let Some(list) = self.player_ui_text_boxes.get_mut(screen) {
                    list.retain(|item| item.id != *id);
                }
            }
            HudLayerKind::Button => {
                if let Some(list) = self.player_ui_buttons.get_mut(screen) {
                    list.retain(|item| item.id != *id);
                }
            }
            HudLayerKind::Image => {
                if let Some(list) = self.player_ui_images.get_mut(screen) {
                    list.retain(|item| item.id != *id);
                }
            }
            HudLayerKind::Object => {
                if let Some(list) = self.player_ui_objects.get_mut(screen) {
                    list.retain(|item| item.id != *id);
                }
            }
            HudLayerKind::TextInput => {
                if let Some(list) = self.player_ui_text_inputs.get_mut(screen) {
                    list.retain(|item| item.id != *id);
                }
            }
            HudLayerKind::Range => {
                if let Some(list) = self.player_ui_ranges.get_mut(screen) {
                    list.retain(|item| item.id != *id);
                }
            }
            HudLayerKind::Select => {
                if let Some(list) = self.player_ui_selects.get_mut(screen) {
                    list.retain(|item| item.id != *id);
                }
            }
            HudLayerKind::Radio => {
                if let Some(list) = self.player_ui_radios.get_mut(screen) {
                    list.retain(|item| item.id != *id);
                }
            }
            HudLayerKind::LifeBar => {
                if let Some(list) = self.player_ui_life_bars.get_mut(screen) {
                    list.retain(|item| item.id != *id);
                }
            }
        }
    }
}
