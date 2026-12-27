use crate::engine2d::engine::State;
use rai_engine_core::player_ui::game_menu::GameMenuHost;

impl State {
    pub fn reset_player_ui_animations(&mut self) {
        self.player_ui_edit_preview = None;
        let pending = std::mem::take(&mut self.player_ui_pending_remove);
        for key in pending {
            self.remove_player_ui_element_by_anim_key(&key);
        }
        self.player_ui_anim_states.clear();
        let now = std::time::Instant::now();
        self.player_ui_anim_last_tick = now;
        self.player_ui_animation_epoch = now;
    }

    /// Avanza las animaciones de entrada/salida (misma máquina que 3D).
    pub fn advance_player_ui_animations(&mut self, dt: f32) -> bool {
        if !self.preview_playing || self.player_ui_edit_active {
            self.player_ui_anim_states.clear();
            return false;
        }
        let active_player = self.player_ui_play_screen_id();
        let active_menu = self.player_ui_active_menu_screen_id.clone();
        let menu_open = active_menu.is_some();
        let overlays = self.ui_scopes.overlay_keys();
        let mut screens: std::collections::BTreeSet<String> = self
            .player_ui_active_layers()
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        for key in self.player_ui_anim_states.keys() {
            screens.insert(key.0.clone());
        }
        let mut states = std::mem::take(&mut self.player_ui_anim_states);
        let mut visited = std::collections::HashSet::new();
        for screen in screens {
            let Some((scope, id)) = screen.split_once(':') else {
                continue;
            };
            let layer_active = match scope {
                "player" => active_player.as_deref() == Some(id),
                "menu" => active_menu.as_deref() == Some(id),
                "belt" | "life" => overlays.contains(&screen),
                _ => false,
            };
            if let Some(list) = self.player_ui_text_boxes.get(&screen) {
                for b in list {
                    rai_engine_core::player_ui::advance_hud_element_animation(
                        &mut states,
                        &mut visited,
                        (
                            screen.clone(),
                            rai_engine_core::player_ui::HudLayerKind::Text,
                            b.id,
                        ),
                        layer_active,
                        b.animation_config(),
                        b.exit_animation_config(),
                        dt,
                    );
                }
            }
            if let Some(list) = self.player_ui_buttons.get(&screen) {
                for b in list {
                    rai_engine_core::player_ui::advance_hud_element_animation(
                        &mut states,
                        &mut visited,
                        (
                            screen.clone(),
                            rai_engine_core::player_ui::HudLayerKind::Button,
                            b.id,
                        ),
                        layer_active && b.visible,
                        b.animation_config(),
                        b.exit_animation_config(),
                        dt,
                    );
                }
            }
            if let Some(list) = self.player_ui_images.get(&screen) {
                for img in list {
                    rai_engine_core::player_ui::advance_hud_element_animation(
                        &mut states,
                        &mut visited,
                        (
                            screen.clone(),
                            rai_engine_core::player_ui::HudLayerKind::Image,
                            img.id,
                        ),
                        layer_active,
                        img.animation_config(),
                        img.exit_animation_config(),
                        dt,
                    );
                }
            }
            if let Some(list) = self.player_ui_objects.get(&screen) {
                for obj in list {
                    rai_engine_core::player_ui::advance_hud_element_animation(
                        &mut states,
                        &mut visited,
                        (
                            screen.clone(),
                            rai_engine_core::player_ui::HudLayerKind::Object,
                            obj.id,
                        ),
                        layer_active,
                        obj.animation_config(),
                        obj.exit_animation_config(),
                        dt,
                    );
                }
            }
            let common_desired = layer_active && menu_open;
            if let Some(list) = self.player_ui_text_inputs.get(&screen) {
                for item in list {
                    rai_engine_core::player_ui::advance_hud_element_animation(
                        &mut states,
                        &mut visited,
                        (
                            screen.clone(),
                            rai_engine_core::player_ui::HudLayerKind::TextInput,
                            item.id,
                        ),
                        common_desired && item.visible,
                        item.animation_config(),
                        item.exit_animation_config(),
                        dt,
                    );
                }
            }
            if let Some(list) = self.player_ui_ranges.get(&screen) {
                for item in list {
                    rai_engine_core::player_ui::advance_hud_element_animation(
                        &mut states,
                        &mut visited,
                        (
                            screen.clone(),
                            rai_engine_core::player_ui::HudLayerKind::Range,
                            item.id,
                        ),
                        common_desired && item.visible,
                        item.animation_config(),
                        item.exit_animation_config(),
                        dt,
                    );
                }
            }
            if let Some(list) = self.player_ui_selects.get(&screen) {
                for item in list {
                    rai_engine_core::player_ui::advance_hud_element_animation(
                        &mut states,
                        &mut visited,
                        (
                            screen.clone(),
                            rai_engine_core::player_ui::HudLayerKind::Select,
                            item.id,
                        ),
                        common_desired && item.visible,
                        item.animation_config(),
                        item.exit_animation_config(),
                        dt,
                    );
                }
            }
            if let Some(list) = self.player_ui_radios.get(&screen) {
                for item in list {
                    rai_engine_core::player_ui::advance_hud_element_animation(
                        &mut states,
                        &mut visited,
                        (
                            screen.clone(),
                            rai_engine_core::player_ui::HudLayerKind::Radio,
                            item.id,
                        ),
                        common_desired && item.visible,
                        item.animation_config(),
                        item.exit_animation_config(),
                        dt,
                    );
                }
            }
            if let Some(list) = self.player_ui_life_bars.get(&screen) {
                for bar in list {
                    rai_engine_core::player_ui::advance_hud_element_animation(
                        &mut states,
                        &mut visited,
                        (
                            screen.clone(),
                            rai_engine_core::player_ui::HudLayerKind::LifeBar,
                            bar.id,
                        ),
                        layer_active && bar.visible,
                        bar.animation_config(),
                        bar.exit_animation_config(),
                        dt,
                    );
                }
            }
        }
        let animating =
            rai_engine_core::player_ui::finish_hud_animation_pass(&mut states, &visited);
        let finished: Vec<rai_engine_core::player_ui::HudAnimationKey> = self
            .player_ui_pending_remove
            .iter()
            .filter(|key| !states.contains_key(*key))
            .cloned()
            .collect();
        for key in finished {
            self.player_ui_pending_remove.remove(&key);
            self.remove_player_ui_element_by_anim_key(&key);
        }
        self.player_ui_anim_states = states;
        animating
    }

    /// Estado runtime de animación de un elemento (`None` = oculto/no rastreado).
    pub(crate) fn player_ui_anim_state(
        &self,
        screen_key: &str,
        kind: rai_engine_core::player_ui::HudLayerKind,
        id: u32,
    ) -> Option<rai_engine_core::player_ui::HudElementAnimState> {
        self.player_ui_anim_states
            .get(&(screen_key.to_string(), kind, id))
            .copied()
    }

    /// Configs persistidas (entrada, salida) de un elemento de la pantalla.
    fn player_ui_element_animation_configs(
        &self,
        screen_key: &str,
        kind: rai_engine_core::player_ui::HudLayerKind,
        id: u32,
    ) -> Option<(
        rai_engine_core::player_ui::HudAnimationConfig,
        rai_engine_core::player_ui::HudAnimationConfig,
    )> {
        use rai_engine_core::player_ui::HudLayerKind;
        match kind {
            HudLayerKind::Text => self
                .player_ui_text_boxes
                .get(screen_key)?
                .iter()
                .find(|item| item.id == id)
                .map(|item| (item.animation_config(), item.exit_animation_config())),
            HudLayerKind::Button => self
                .player_ui_buttons
                .get(screen_key)?
                .iter()
                .find(|item| item.id == id)
                .map(|item| (item.animation_config(), item.exit_animation_config())),
            HudLayerKind::Image => self
                .player_ui_images
                .get(screen_key)?
                .iter()
                .find(|item| item.id == id)
                .map(|item| (item.animation_config(), item.exit_animation_config())),
            HudLayerKind::Object => self
                .player_ui_objects
                .get(screen_key)?
                .iter()
                .find(|item| item.id == id)
                .map(|item| (item.animation_config(), item.exit_animation_config())),
            HudLayerKind::TextInput => self
                .player_ui_text_inputs
                .get(screen_key)?
                .iter()
                .find(|item| item.id == id)
                .map(|item| (item.animation_config(), item.exit_animation_config())),
            HudLayerKind::Range => self
                .player_ui_ranges
                .get(screen_key)?
                .iter()
                .find(|item| item.id == id)
                .map(|item| (item.animation_config(), item.exit_animation_config())),
            HudLayerKind::Select => self
                .player_ui_selects
                .get(screen_key)?
                .iter()
                .find(|item| item.id == id)
                .map(|item| (item.animation_config(), item.exit_animation_config())),
            HudLayerKind::Radio => self
                .player_ui_radios
                .get(screen_key)?
                .iter()
                .find(|item| item.id == id)
                .map(|item| (item.animation_config(), item.exit_animation_config())),
            HudLayerKind::LifeBar => self
                .player_ui_life_bars
                .get(screen_key)?
                .iter()
                .find(|item| item.id == id)
                .map(|item| (item.animation_config(), item.exit_animation_config())),
        }
    }

    /// Lanza un preview inmediato (una sola pasada) de la animación de
    /// entrada o salida del elemento en modo edición HUD. Reemplaza cualquier
    /// preview anterior; si la animación elegida es `None`/inválida solo lo
    /// limpia y restaura la edición estable.
    pub fn start_player_ui_edit_animation_preview(
        &mut self,
        element_kind: &str,
        id: u32,
        direction: rai_engine_core::player_ui::HudAnimationDirection,
    ) -> bool {
        if !self.player_ui_edit_active || self.preview_playing {
            self.player_ui_edit_preview = None;
            return false;
        }
        let Some(screen_key) = self.player_ui_screen_key() else {
            self.player_ui_edit_preview = None;
            return false;
        };
        let Some(kind) = rai_engine_core::player_ui::HudLayerKind::from_element_kind(element_kind)
        else {
            self.player_ui_edit_preview = None;
            return false;
        };
        let Some((enter, exit)) = self.player_ui_element_animation_configs(&screen_key, kind, id)
        else {
            self.player_ui_edit_preview = None;
            return false;
        };
        self.player_ui_edit_preview = rai_engine_core::player_ui::HudEditAnimationPreview::new(
            (screen_key, kind, id),
            direction,
            enter,
            exit,
        );
        self.rebuild_player_ui_overlay_live();
        self.player_ui_edit_preview.is_some()
    }

    /// Avanza el preview de edición un frame. Devuelve `true` si sigue activo;
    /// al completar lo descarta para volver a la edición estable.
    pub fn advance_player_ui_edit_preview(&mut self, dt: f32) -> bool {
        if !self.player_ui_edit_active || self.preview_playing {
            self.player_ui_edit_preview = None;
            return false;
        }
        let Some(preview) = self.player_ui_edit_preview.as_mut() else {
            return false;
        };
        if preview.advance(dt) {
            true
        } else {
            self.player_ui_edit_preview = None;
            false
        }
    }

    /// Transformación e interactividad de un elemento en su fase runtime.
    /// En edición solo el elemento con preview puntual de animación sale de
    /// identidad; el resto permanece estable.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn player_ui_element_animation(
        &self,
        screen_key: &str,
        kind: rai_engine_core::player_ui::HudLayerKind,
        id: u32,
        enter: rai_engine_core::player_ui::HudAnimationConfig,
        exit: rai_engine_core::player_ui::HudAnimationConfig,
        edit_active: bool,
    ) -> Option<(rai_engine_core::player_ui::HudAnimationTransform, bool)> {
        if edit_active {
            if let Some(preview) = self.player_ui_edit_preview.as_ref()
                && preview.key.0 == screen_key
                && preview.key.1 == kind
                && preview.key.2 == id
            {
                return Some((preview.transform(), true));
            }
            return Some((
                rai_engine_core::player_ui::HudAnimationTransform::IDENTITY,
                true,
            ));
        }
        let state = self.player_ui_anim_state(screen_key, kind, id)?;
        if self.menu_motion_reduced() && screen_key.starts_with("menu:") {
            return state.is_interactive().then_some((
                rai_engine_core::player_ui::HudAnimationTransform::IDENTITY,
                true,
            ));
        }
        state
            .is_drawn()
            .then(|| (state.transform(enter, exit), state.is_interactive()))
    }

    pub fn apply_player_ui_play_hud(&mut self, entering_play: bool) {
        self.reset_player_ui_animations();
        if entering_play {
            if self.player_ui_play_screen_id().is_some() {
                // Las animaciones HUD arrancan al entrar en play.
                self.rebuild_player_ui_overlay();
            } else {
                log::info!("[player-ui] play sin pantalla Player UI activa con contenido HUD");
            }
        } else if !self.player_ui_edit_active {
            self.rebuild_player_ui_overlay();
        }
    }

    /// `true` si algún elemento HUD tiene una animación de entrada/salida en
    /// curso: el tick reconstruye el overlay para que se vea el movimiento.
    pub fn player_ui_has_active_animation(&self) -> bool {
        self.player_ui_anim_states
            .values()
            .any(|state| state.is_animating())
    }
}
