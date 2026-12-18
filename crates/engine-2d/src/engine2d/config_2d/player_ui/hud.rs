//! Orquestación del overlay HUD (texto, botones, imágenes y objetos poligonales).

use crate::engine2d::engine::State;
use crate::engine2d::gizmo;

use rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget as HitTarget;

use super::button_render;
use super::image_render;
use super::text_render;

/// Datos clonados (y animados) de una capa de pantalla a componer en el
/// rebuild: en play con menú, la del jugador va primero (debajo, sin
/// interacción) y la del menú después (encima, interactiva).
struct HudScreenLayerData {
    is_menu_layer: bool,
    /// Alfa de animación runtime por elemento (`1.0` en edición).
    anim_alpha: std::collections::HashMap<(super::hud_layers::HudLayerKind, u32), f32>,
    text_boxes: Vec<super::config::PlayerUiTextBox>,
    buttons: Vec<super::config::PlayerUiButton>,
    images: Vec<super::config::PlayerUiImage>,
    objects: Vec<super::config::PlayerUiObject>,
    text_inputs: Vec<super::config::PlayerUiTextInput>,
    ranges: Vec<super::config::PlayerUiRange>,
    selects: Vec<super::config::PlayerUiSelect>,
    radios: Vec<super::config::PlayerUiRadioGroup>,
    life_bars: Vec<super::config::PlayerUiLifeBar>,
    draw_order: Vec<rai_engine_core::player_ui::HudLayerRef>,
}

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
        if self.player_ui_edit_active {
            return self
                .player_ui_screen_key()
                .map(|key| vec![(key, false)])
                .unwrap_or_default();
        }
        if self.preview_playing
            && let Some(id) = self.player_ui_active_menu_screen_id.as_ref()
        {
            let mut layers = Vec::with_capacity(2);
            if let Some(screen_id) = self.player_ui_play_screen_id() {
                layers.push((format!("player:{screen_id}"), false));
            }
            layers.push((format!("menu:{id}"), true));
            return layers;
        }
        self.player_ui_screen_key()
            .map(|key| vec![(key, false)])
            .unwrap_or_default()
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
        let active_player = active
            .iter()
            .find(|(key, _)| key.starts_with("player:"))
            .cloned();
        let active_menu = active
            .iter()
            .find(|(key, _)| key.starts_with("menu:"))
            .cloned();
        let mut layers = Vec::new();
        if let Some(player) = active_player {
            layers.push(player);
        }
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

    /// Reinicia el runtime de animaciones HUD (entrar/salir de play o edición).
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

    /// Rebuild completo: resetea atlas y caché de texturas (alta/baja/edición de texto).
    pub fn rebuild_player_ui_overlay(&mut self) {
        self.rebuild_player_ui_overlay_inner(true);
    }

    /// Preview en vivo durante arrastre: conserva atlas + UV en caché (sin releer PNG cada frame).
    pub fn rebuild_player_ui_overlay_live(&mut self) {
        self.rebuild_player_ui_overlay_inner(false);
    }

    fn rebuild_player_ui_overlay_inner(&mut self, reset_atlas: bool) {
        // Inicializa/actualiza las fases runtime en el mismo instante del
        // rebuild (dt=0): alta, cierre de menú o cambio de visibilidad no
        // esperan un frame para entrar/salir.
        if self.preview_playing {
            let _ = self.advance_player_ui_animations(0.0);
        }
        // Capas de render en orden (jugador debajo, menú encima en play con
        // menú abierto): el cinturón, la vida y el crosshair del jugador no
        // desaparecen bajo el menú. La interacción no cambia: el hit-test de
        // `menu.rs`/`common_play.rs` solo apunta a la pantalla de menú
        // abierta, así que la capa del jugador se dibuja sin recibir clicks.
        let layer_keys = self.player_ui_render_screen_layers();
        if layer_keys.is_empty() {
            self.player_ui_text_overlay_buffer = gizmo::build_from_vertices(&[]);
            self.player_ui_glyph_instances.clear();
            return;
        }

        let vw = self.size.width.max(1) as f32;
        let vh = self.size.height.max(1) as f32;
        // Uniform render-time layout transform (authored model -> this
        // viewport): centres and sizes scale by (fx, fy) on each axis and
        // object vertices too, so shapes, pitches and gaps all scale
        // together at any aspect. The persisted model is never mutated.
        let (fx, fy) = super::config::hud_layout_factors(vw, vh);
        let _ = reset_atlas;

        let edit_active = self.player_ui_edit_active;
        let menu_open = self.player_ui_active_menu_screen_id.is_some();
        let show_common_layers = edit_active
            || menu_open
            || self
                .player_ui_anim_states
                .iter()
                .any(|((_, kind, _), state)| {
                    state.is_drawn()
                        && matches!(
                            kind,
                            rai_engine_core::player_ui::HudLayerKind::TextInput
                                | rai_engine_core::player_ui::HudLayerKind::Range
                                | rai_engine_core::player_ui::HudLayerKind::Select
                                | rai_engine_core::player_ui::HudLayerKind::Radio
                        )
                });

        // Clones por capa (el modelo persistido no se toca). En play se
        // filtran los elementos ocultos y se aplica la transformación de su
        // fase runtime (entrada/salida); en edición todo se ve estable.
        let mut layers: Vec<HudScreenLayerData> = Vec::with_capacity(layer_keys.len());
        for (key, is_menu_layer) in &layer_keys {
            let mut text_boxes = self
                .player_ui_text_boxes
                .get(key)
                .cloned()
                .unwrap_or_default();
            let mut images = self.player_ui_images.get(key).cloned().unwrap_or_default();
            let mut buttons = self.player_ui_buttons.get(key).cloned().unwrap_or_default();
            let mut objects = self.player_ui_objects.get(key).cloned().unwrap_or_default();
            let mut text_inputs = self
                .player_ui_text_inputs
                .get(key)
                .cloned()
                .unwrap_or_default();
            let mut ranges = self.player_ui_ranges.get(key).cloned().unwrap_or_default();
            let mut selects = self.player_ui_selects.get(key).cloned().unwrap_or_default();
            let mut radios = self.player_ui_radios.get(key).cloned().unwrap_or_default();
            let mut life_bars = self
                .player_ui_life_bars
                .get(key)
                .cloned()
                .unwrap_or_default();
            let mut anim_alpha = std::collections::HashMap::new();

            if !edit_active || self.player_ui_edit_preview.is_some() {
                use rai_engine_core::player_ui::{HasUiHudRect, HudLayerKind};
                text_boxes.retain_mut(|b| {
                    let Some((tr, _)) = self.player_ui_element_animation(
                        key,
                        HudLayerKind::Text,
                        b.id,
                        b.animation_config(),
                        b.exit_animation_config(),
                        edit_active,
                    ) else {
                        return false;
                    };
                    if edit_active && tr.is_identity() {
                        return true;
                    }
                    let rect =
                        rai_engine_core::player_ui::hud_rect_with_transform(b.ui_hud_rect(), tr);
                    b.center_x = rect.center_x;
                    b.center_y = rect.center_y;
                    b.width = rect.width;
                    b.height = rect.height;
                    let alpha = tr.alpha.clamp(0.0, 1.0);
                    b.text_color[3] *= alpha;
                    anim_alpha.insert((HudLayerKind::Text, b.id), alpha);
                    true
                });
                buttons.retain_mut(|btn| {
                    let Some((tr, _)) = self.player_ui_element_animation(
                        key,
                        HudLayerKind::Button,
                        btn.id,
                        btn.animation_config(),
                        btn.exit_animation_config(),
                        edit_active,
                    ) else {
                        return false;
                    };
                    if edit_active && tr.is_identity() {
                        return true;
                    }
                    let rect =
                        rai_engine_core::player_ui::hud_rect_with_transform(btn.ui_hud_rect(), tr);
                    btn.center_x = rect.center_x;
                    btn.center_y = rect.center_y;
                    btn.width = rect.width;
                    btn.height = rect.height;
                    let alpha = tr.alpha.clamp(0.0, 1.0);
                    btn.background_color[3] *= alpha;
                    btn.text_color[3] *= alpha;
                    btn.border_color[3] *= alpha;
                    if let Some(color) = &mut btn.hover_background_color {
                        color[3] *= alpha;
                    }
                    if let Some(color) = &mut btn.pressed_background_color {
                        color[3] *= alpha;
                    }
                    if let Some(color) = &mut btn.hover_text_color {
                        color[3] *= alpha;
                    }
                    if let Some(color) = &mut btn.pressed_text_color {
                        color[3] *= alpha;
                    }
                    anim_alpha.insert((HudLayerKind::Button, btn.id), alpha);
                    true
                });
                images.retain_mut(|img| {
                    let Some((tr, _)) = self.player_ui_element_animation(
                        key,
                        HudLayerKind::Image,
                        img.id,
                        img.animation_config(),
                        img.exit_animation_config(),
                        edit_active,
                    ) else {
                        return false;
                    };
                    if edit_active && tr.is_identity() {
                        return true;
                    }
                    let rect =
                        rai_engine_core::player_ui::hud_rect_with_transform(img.ui_hud_rect(), tr);
                    img.center_x = rect.center_x;
                    img.center_y = rect.center_y;
                    img.width = rect.width;
                    img.height = rect.height;
                    anim_alpha.insert((HudLayerKind::Image, img.id), tr.alpha.clamp(0.0, 1.0));
                    true
                });
                objects.retain_mut(|obj| {
                    let Some((tr, _)) = self.player_ui_element_animation(
                        key,
                        HudLayerKind::Object,
                        obj.id,
                        obj.animation_config(),
                        obj.exit_animation_config(),
                        edit_active,
                    ) else {
                        return false;
                    };
                    if edit_active && tr.is_identity() {
                        return true;
                    }
                    rai_engine_core::player_ui::hud_vertices_with_transform(&mut obj.vertices, tr);
                    let alpha = tr.alpha.clamp(0.0, 1.0);
                    obj.fill_color[3] *= alpha;
                    anim_alpha.insert((HudLayerKind::Object, obj.id), alpha);
                    true
                });
                text_inputs.retain_mut(|item| {
                    let Some((tr, _)) = self.player_ui_element_animation(
                        key,
                        HudLayerKind::TextInput,
                        item.id,
                        item.animation_config(),
                        item.exit_animation_config(),
                        edit_active,
                    ) else {
                        return false;
                    };
                    if edit_active && tr.is_identity() {
                        return true;
                    }
                    let rect =
                        rai_engine_core::player_ui::hud_rect_with_transform(item.ui_hud_rect(), tr);
                    item.center_x = rect.center_x;
                    item.center_y = rect.center_y;
                    item.width = rect.width;
                    item.height = rect.height;
                    anim_alpha.insert((HudLayerKind::TextInput, item.id), tr.alpha.clamp(0.0, 1.0));
                    true
                });
                ranges.retain_mut(|item| {
                    let Some((tr, _)) = self.player_ui_element_animation(
                        key,
                        HudLayerKind::Range,
                        item.id,
                        item.animation_config(),
                        item.exit_animation_config(),
                        edit_active,
                    ) else {
                        return false;
                    };
                    if edit_active && tr.is_identity() {
                        return true;
                    }
                    let rect =
                        rai_engine_core::player_ui::hud_rect_with_transform(item.ui_hud_rect(), tr);
                    item.center_x = rect.center_x;
                    item.center_y = rect.center_y;
                    item.width = rect.width;
                    item.height = rect.height;
                    anim_alpha.insert((HudLayerKind::Range, item.id), tr.alpha.clamp(0.0, 1.0));
                    true
                });
                selects.retain_mut(|item| {
                    let Some((tr, _)) = self.player_ui_element_animation(
                        key,
                        HudLayerKind::Select,
                        item.id,
                        item.animation_config(),
                        item.exit_animation_config(),
                        edit_active,
                    ) else {
                        return false;
                    };
                    if edit_active && tr.is_identity() {
                        return true;
                    }
                    let rect =
                        rai_engine_core::player_ui::hud_rect_with_transform(item.ui_hud_rect(), tr);
                    item.center_x = rect.center_x;
                    item.center_y = rect.center_y;
                    item.width = rect.width;
                    item.height = rect.height;
                    anim_alpha.insert((HudLayerKind::Select, item.id), tr.alpha.clamp(0.0, 1.0));
                    true
                });
                radios.retain_mut(|item| {
                    let Some((tr, _)) = self.player_ui_element_animation(
                        key,
                        HudLayerKind::Radio,
                        item.id,
                        item.animation_config(),
                        item.exit_animation_config(),
                        edit_active,
                    ) else {
                        return false;
                    };
                    if edit_active && tr.is_identity() {
                        return true;
                    }
                    let rect =
                        rai_engine_core::player_ui::hud_rect_with_transform(item.ui_hud_rect(), tr);
                    item.center_x = rect.center_x;
                    item.center_y = rect.center_y;
                    item.width = rect.width;
                    item.height = rect.height;
                    anim_alpha.insert((HudLayerKind::Radio, item.id), tr.alpha.clamp(0.0, 1.0));
                    true
                });
                life_bars.retain_mut(|bar| {
                    let Some((tr, _)) = self.player_ui_element_animation(
                        key,
                        HudLayerKind::LifeBar,
                        bar.id,
                        bar.animation_config(),
                        bar.exit_animation_config(),
                        edit_active,
                    ) else {
                        return false;
                    };
                    if edit_active && tr.is_identity() {
                        return true;
                    }
                    let rect =
                        rai_engine_core::player_ui::hud_rect_with_transform(bar.ui_hud_rect(), tr);
                    bar.center_x = rect.center_x;
                    bar.center_y = rect.center_y;
                    bar.width = rect.width;
                    bar.height = rect.height;
                    let alpha = tr.alpha.clamp(0.0, 1.0);
                    bar.background_color[3] *= alpha;
                    bar.fill_color[3] *= alpha;
                    bar.text_color[3] *= alpha;
                    bar.border_color[3] *= alpha;
                    anim_alpha.insert((HudLayerKind::LifeBar, bar.id), alpha);
                    true
                });
            }
            // Authored -> rendered transform on the clones (see `fx`/`fy`).
            for b in &mut text_boxes {
                b.center_x *= fx;
                b.center_y *= fy;
                b.width *= fx;
                b.height *= fy;
            }
            for btn in &mut buttons {
                btn.center_x *= fx;
                btn.center_y *= fy;
                btn.width *= fx;
                btn.height *= fy;
            }
            for img in &mut images {
                img.center_x *= fx;
                img.center_y *= fy;
                img.width *= fx;
                img.height *= fy;
            }
            for obj in &mut objects {
                for vertex in &mut obj.vertices {
                    vertex[0] *= fx;
                    vertex[1] *= fy;
                }
            }
            for element in text_inputs.iter_mut() {
                element.center_x *= fx;
                element.center_y *= fy;
                element.width *= fx;
                element.height *= fy;
            }
            for element in ranges.iter_mut() {
                element.center_x *= fx;
                element.center_y *= fy;
                element.width *= fx;
                element.height *= fy;
            }
            for element in selects.iter_mut() {
                element.center_x *= fx;
                element.center_y *= fy;
                element.width *= fx;
                element.height *= fy;
            }
            for element in radios.iter_mut() {
                element.center_x *= fx;
                element.center_y *= fy;
                element.width *= fx;
                element.height *= fy;
            }
            for element in life_bars.iter_mut() {
                element.center_x *= fx;
                element.center_y *= fy;
                element.width *= fx;
                element.height *= fy;
            }
            let draw_order = super::hud_layers::hud_draw_order_all(
                &text_boxes,
                &buttons,
                &images,
                &objects,
                &text_inputs,
                &ranges,
                &selects,
                &radios,
                &life_bars,
            );
            layers.push(HudScreenLayerData {
                is_menu_layer: *is_menu_layer,
                anim_alpha,
                text_boxes,
                buttons,
                images,
                objects,
                text_inputs,
                ranges,
                selects,
                radios,
                life_bars,
                draw_order,
            });
        }

        // Selección efectiva de edición: marcas múltiples (Ctrl+click) o, si
        // no las hay, la selección única heredada. Los discos de resize solo
        // se dibujan con exactamente una selección.
        let effective_marked: Vec<HitTarget> = if edit_active {
            self.player_ui_effective_marked()
        } else {
            Vec::new()
        };
        let show_handles = effective_marked.len() == 1;
        let marked_text_inputs: Vec<u32> = effective_marked
            .iter()
            .filter_map(|t| match t {
                HitTarget::TextInput(id) => Some(*id),
                _ => None,
            })
            .collect();
        let marked_ranges: Vec<u32> = effective_marked
            .iter()
            .filter_map(|t| match t {
                HitTarget::Range(id) => Some(*id),
                _ => None,
            })
            .collect();
        let marked_selects: Vec<u32> = effective_marked
            .iter()
            .filter_map(|t| match t {
                HitTarget::Select(id) => Some(*id),
                _ => None,
            })
            .collect();
        let marked_radios: Vec<u32> = effective_marked
            .iter()
            .filter_map(|t| match t {
                HitTarget::Radio(id) => Some(*id),
                _ => None,
            })
            .collect();
        let marked_life_bars: Vec<u32> = effective_marked
            .iter()
            .filter_map(|t| match t {
                HitTarget::LifeBar(id) => Some(*id),
                _ => None,
            })
            .collect();

        // Foco/flash de teclado del menú: solo para la capa de menú (y la de
        // edición, como hasta ahora); la del jugador se dibuja sin ellos.
        let menu_focused_key = self.player_ui_menu_focused_key.clone();
        let menu_pressed_key = self.player_ui_menu_pressed_key.clone();
        let layer_focus = |layer: &HudScreenLayerData| {
            if layer.is_menu_layer || edit_active {
                (menu_focused_key.as_deref(), menu_pressed_key.as_deref())
            } else {
                (None, None)
            }
        };

        self.sync_life_bar_readback();

        let mut verts = Vec::new();
        for layer in &layers {
            let (layer_focused_key, layer_pressed_key) = layer_focus(layer);
            // Elementos comunes por capa: en edición se ven con su estado
            // guardado; en play solo cuando hay un menú abierto, también los
            // de la pantalla del jugador (debajo del menú, sin interacción:
            // el foco/arrastre de `common_play` solo busca en el menú).
            let show_common = show_common_layers;
            let open_select_id = if layer.is_menu_layer {
                self.player_ui_open_select_id
            } else {
                None
            };
            for layer_ref in &layer.draw_order {
                match layer_ref.kind {
                    super::hud_layers::HudLayerKind::Object => {
                        let obj = &layer.objects[layer_ref.index];
                        let selected = if effective_marked.contains(&HitTarget::Object(obj.id)) {
                            Some(obj.id)
                        } else {
                            None
                        };
                        super::object::append_object_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(obj),
                            selected,
                        );
                    }
                    super::hud_layers::HudLayerKind::Text if edit_active => {
                        let b = &layer.text_boxes[layer_ref.index];
                        let selected = if effective_marked.contains(&HitTarget::Text(b.id)) {
                            Some(b.id)
                        } else {
                            None
                        };
                        text_render::append_text_box_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(b),
                            selected,
                            self.player_ui_text_editing_id,
                            show_handles,
                        );
                    }
                    super::hud_layers::HudLayerKind::Button => {
                        let btn = &layer.buttons[layer_ref.index];
                        let selected = if effective_marked.contains(&HitTarget::Button(btn.id)) {
                            Some(btn.id)
                        } else {
                            None
                        };
                        button_render::append_button_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(btn),
                            selected,
                            layer_focused_key,
                            layer_pressed_key,
                            edit_active,
                            show_handles,
                        );
                    }
                    super::hud_layers::HudLayerKind::Image if edit_active => {
                        let img = &layer.images[layer_ref.index];
                        let selected = if effective_marked.contains(&HitTarget::Image(img.id)) {
                            Some(img.id)
                        } else {
                            None
                        };
                        image_render::append_image_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(img),
                            selected,
                            show_handles,
                        );
                    }
                    super::hud_layers::HudLayerKind::TextInput if show_common => {
                        let item = &layer.text_inputs[layer_ref.index];
                        let start = verts.len();
                        super::common_render::append_text_input_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(item),
                            &marked_text_inputs,
                            edit_active,
                            show_handles,
                        );
                        let alpha = layer
                            .anim_alpha
                            .get(&(super::hud_layers::HudLayerKind::TextInput, item.id))
                            .copied()
                            .unwrap_or(1.0);
                        scale_gizmo_verts_alpha(&mut verts[start..], alpha);
                    }
                    super::hud_layers::HudLayerKind::Range if show_common => {
                        let item = &layer.ranges[layer_ref.index];
                        let start = verts.len();
                        super::common_render::append_range_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(item),
                            &marked_ranges,
                            edit_active,
                            show_handles,
                        );
                        let alpha = layer
                            .anim_alpha
                            .get(&(super::hud_layers::HudLayerKind::Range, item.id))
                            .copied()
                            .unwrap_or(1.0);
                        scale_gizmo_verts_alpha(&mut verts[start..], alpha);
                    }
                    super::hud_layers::HudLayerKind::Select if show_common => {
                        let item = &layer.selects[layer_ref.index];
                        let start = verts.len();
                        super::common_render::append_select_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(item),
                            &marked_selects,
                            edit_active,
                            open_select_id,
                            show_handles,
                        );
                        let alpha = layer
                            .anim_alpha
                            .get(&(super::hud_layers::HudLayerKind::Select, item.id))
                            .copied()
                            .unwrap_or(1.0);
                        scale_gizmo_verts_alpha(&mut verts[start..], alpha);
                    }
                    super::hud_layers::HudLayerKind::Radio if show_common => {
                        let item = &layer.radios[layer_ref.index];
                        let start = verts.len();
                        super::common_render::append_radio_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(item),
                            &marked_radios,
                            edit_active,
                            show_handles,
                        );
                        let alpha = layer
                            .anim_alpha
                            .get(&(super::hud_layers::HudLayerKind::Radio, item.id))
                            .copied()
                            .unwrap_or(1.0);
                        scale_gizmo_verts_alpha(&mut verts[start..], alpha);
                    }
                    super::hud_layers::HudLayerKind::LifeBar => {
                        let bar = &layer.life_bars[layer_ref.index];
                        super::life_render::append_life_bar_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(bar),
                            &marked_life_bars,
                            edit_active,
                            show_handles,
                        );
                    }
                    _ => {}
                }
            }
            if layer.is_menu_layer
                && let Some(focused) = menu_focused_key.as_deref()
                && let Some(button) = layer
                    .buttons
                    .iter()
                    .find(|button| button.visible && button.key == focused)
            {
                button_render::append_button_hover_outline(&mut verts, button);
            }
            if show_common {
                // Caret del text input enfocado en play (solo capa de menú):
                // al final del texto, con el mismo estilo/rect que el glifo.
                if layer.is_menu_layer
                    && !edit_active
                    && let Some(focused_id) = self.player_ui_focused_text_input_id
                    && let Some(item) = layer
                        .text_inputs
                        .iter()
                        .find(|e| e.id == focused_id && e.visible)
                {
                    use super::config::HasUiHudRect as _;

                    let rect = item.ui_hud_rect();
                    let label_rect = super::config::UiHudRect {
                        width: (rect.width * 0.92).max(0.01),
                        ..rect
                    };
                    if let Ok(family) = self.i18n.ensure_font(&item.font_path, &item.font_name) {
                        let display = self
                            .i18n
                            .resolve(&item.text)
                            .map(|r| r.display)
                            .unwrap_or_default();
                        let (width_px, height_px) = super::font::hud_pixel_size(label_rect, vw, vh);
                        let size_px = item.font_size * super::config::hud_layout_scale(vw, vh);
                        let language = self.i18n.text_shaping_language(&item.text);
                        let mut style = crate::text::hud_button_style(
                            family,
                            width_px,
                            height_px,
                            [1.0, 1.0, 1.0, 1.0],
                            Some(&language),
                            size_px,
                        );
                        style.align = rai_engine_core::text::TextAlign::Left;
                        if let Some(line) = super::font::text_caret_line_ndc(
                            self.i18n.text_system_mut(),
                            &display,
                            display.chars().count(),
                            &style,
                            &label_rect,
                            vw,
                            vh,
                        ) {
                            super::ndc_draw::push_line_segment(
                                &mut verts,
                                [line.x, line.y0, 0.0],
                                [line.x, line.y1, 0.0],
                                [1.0, 1.0, 1.0, 0.95],
                            );
                        }
                    }
                }
            }
            // Barras de vida y comunes ya van en el recorrido unificado de
            // arriba, en su sitio por z (sin gate de menú para las barras).
        }
        // Gizmo de grupo (≥2 marcas): bbox envolvente con discos de esquina
        // sobre todos los elementos, desde las posiciones autoradas vivas
        // (al arrastrar/resize el rebuild en vivo lo mueve con el grupo).
        if edit_active && let Some(bbox) = self.player_ui_group_bbox_rect() {
            let rendered = super::config::UiHudRect {
                center_x: bbox.center_x * fx,
                center_y: bbox.center_y * fy,
                width: bbox.width * fx,
                height: bbox.height * fy,
            };
            let color = [1.0_f32, 0.85, 0.2, 0.95];
            super::ndc_draw::append_rect_outline(&mut verts, rendered, color);
            let (x0, y0, x1, y1) = super::config::box_corners(rendered);
            for (cx, cy) in [(x0, y1), (x1, y1), (x0, y0), (x1, y0)] {
                super::ndc_draw::push_handle_disc(
                    &mut verts,
                    cx,
                    cy,
                    text_render::HANDLE_RADIUS,
                    color,
                );
            }
        }
        self.player_ui_text_overlay_buffer = gizmo::build_from_vertices(&verts);

        // Siempre reiniciar el atlas: el texto rasterizado se vuelve a empaquetar en cada
        // rebuild y, en preview en vivo, conservar el atlas lo llena rápidamente.
        self.player_ui_text_atlas.reset();
        self.player_ui_hud_texture_cache.clear();
        self.player_ui_text_cache.clear();

        'rebuild: for _ in 0..2 {
            self.player_ui_glyph_instances.clear();
            let mut atlas_reset = false;
            for layer in &layers {
                let (layer_focused_key, layer_pressed_key) = layer_focus(layer);
                let show_common = show_common_layers;
                let open_select_id = if layer.is_menu_layer {
                    self.player_ui_open_select_id
                } else {
                    None
                };
                for layer_ref in &layer.draw_order {
                    let ok = match layer_ref.kind {
                        super::hud_layers::HudLayerKind::Text => {
                            let b = &layer.text_boxes[layer_ref.index];
                            text_render::append_text_glyphs(self, std::slice::from_ref(b))
                        }
                        super::hud_layers::HudLayerKind::Button => {
                            let btn = &layer.buttons[layer_ref.index];
                            button_render::append_button_hud_glyphs(
                                &mut self.i18n,
                                std::slice::from_ref(btn),
                                &mut self.player_ui_text_atlas,
                                &mut self.player_ui_glyph_instances,
                                vw,
                                vh,
                                &mut self.player_ui_hud_texture_cache,
                                &mut self.player_ui_text_cache,
                                layer_focused_key,
                                layer_pressed_key,
                                edit_active,
                            )
                        }
                        super::hud_layers::HudLayerKind::Image => {
                            let img = &layer.images[layer_ref.index];
                            let start = self.player_ui_glyph_instances.len();
                            image_render::append_image_hud_glyphs(
                                std::slice::from_ref(img),
                                &mut self.player_ui_text_atlas,
                                &mut self.player_ui_glyph_instances,
                                vw,
                                vh,
                                &mut self.player_ui_hud_texture_cache,
                            );
                            let alpha = layer
                                .anim_alpha
                                .get(&(super::hud_layers::HudLayerKind::Image, img.id))
                                .copied()
                                .unwrap_or(1.0);
                            scale_glyph_instances_alpha(
                                &mut self.player_ui_glyph_instances[start..],
                                alpha,
                            );
                            true
                        }
                        super::hud_layers::HudLayerKind::Object => {
                            let obj = &layer.objects[layer_ref.index];
                            super::object::append_object_hud_glyphs(
                                std::slice::from_ref(obj),
                                &mut self.player_ui_text_atlas,
                                &mut self.player_ui_glyph_instances,
                                vw,
                                vh,
                                &mut self.player_ui_hud_texture_cache,
                            );
                            true
                        }
                        super::hud_layers::HudLayerKind::TextInput => {
                            if !show_common {
                                true
                            } else {
                                let item = &layer.text_inputs[layer_ref.index];
                                let start = self.player_ui_glyph_instances.len();
                                let ok = super::common_render::append_text_input_hud_glyphs(
                                    &mut self.i18n,
                                    std::slice::from_ref(item),
                                    &mut self.player_ui_text_atlas,
                                    &mut self.player_ui_glyph_instances,
                                    vw,
                                    vh,
                                    &mut self.player_ui_text_cache,
                                    &mut self.player_ui_hud_texture_cache,
                                    edit_active,
                                );
                                let alpha = layer
                                    .anim_alpha
                                    .get(&(super::hud_layers::HudLayerKind::TextInput, item.id))
                                    .copied()
                                    .unwrap_or(1.0);
                                scale_glyph_instances_alpha(
                                    &mut self.player_ui_glyph_instances[start..],
                                    alpha,
                                );
                                ok
                            }
                        }
                        // El range no tiene glifos: su pista/thumb viaja en
                        // los vértices gizmo de arriba, en este mismo orden.
                        super::hud_layers::HudLayerKind::Range => true,
                        super::hud_layers::HudLayerKind::Select => {
                            if !show_common {
                                true
                            } else {
                                let item = &layer.selects[layer_ref.index];
                                let start = self.player_ui_glyph_instances.len();
                                let ok = super::common_render::append_select_hud_glyphs(
                                    &mut self.i18n,
                                    std::slice::from_ref(item),
                                    &mut self.player_ui_text_atlas,
                                    &mut self.player_ui_glyph_instances,
                                    vw,
                                    vh,
                                    &mut self.player_ui_text_cache,
                                    &mut self.player_ui_hud_texture_cache,
                                    edit_active,
                                    open_select_id,
                                );
                                let alpha = layer
                                    .anim_alpha
                                    .get(&(super::hud_layers::HudLayerKind::Select, item.id))
                                    .copied()
                                    .unwrap_or(1.0);
                                scale_glyph_instances_alpha(
                                    &mut self.player_ui_glyph_instances[start..],
                                    alpha,
                                );
                                ok
                            }
                        }
                        super::hud_layers::HudLayerKind::Radio => {
                            if !show_common {
                                true
                            } else {
                                let item = &layer.radios[layer_ref.index];
                                let start = self.player_ui_glyph_instances.len();
                                let ok = super::common_render::append_radio_hud_glyphs(
                                    &mut self.i18n,
                                    std::slice::from_ref(item),
                                    &mut self.player_ui_text_atlas,
                                    &mut self.player_ui_glyph_instances,
                                    vw,
                                    vh,
                                    &mut self.player_ui_text_cache,
                                    &mut self.player_ui_hud_texture_cache,
                                    edit_active,
                                );
                                let alpha = layer
                                    .anim_alpha
                                    .get(&(super::hud_layers::HudLayerKind::Radio, item.id))
                                    .copied()
                                    .unwrap_or(1.0);
                                scale_glyph_instances_alpha(
                                    &mut self.player_ui_glyph_instances[start..],
                                    alpha,
                                );
                                ok
                            }
                        }
                        super::hud_layers::HudLayerKind::LifeBar => {
                            let bar = &layer.life_bars[layer_ref.index];
                            super::life_render::append_life_bar_hud_glyphs(
                                &mut self.i18n,
                                std::slice::from_ref(bar),
                                &mut self.player_ui_text_atlas,
                                &mut self.player_ui_glyph_instances,
                                vw,
                                vh,
                                &mut self.player_ui_hud_texture_cache,
                                &mut self.player_ui_text_cache,
                                edit_active,
                            )
                        }
                    };
                    if !ok {
                        atlas_reset = true;
                        break;
                    }
                }
                if atlas_reset {
                    break;
                }
                // Comunes y barras de vida ya van en el recorrido unificado
                // por z de arriba (antes se anexaban siempre encima).
            }
            if !atlas_reset {
                break 'rebuild;
            }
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

/// Multiplica el alfa de los vértices recién añadidos para un elemento común
/// (sus colores base son constantes en el render 2D).
fn scale_gizmo_verts_alpha(verts: &mut [gizmo::GizmoVertex], alpha: f32) {
    let alpha = alpha.clamp(0.0, 1.0);
    if (alpha - 1.0).abs() < 1e-6 {
        return;
    }
    for vert in verts {
        vert.color[3] *= alpha;
    }
}

/// Multiplica el alfa (`flag_pad[1]`) de las instancias de glifo/textura
/// recién añadidas para un elemento común o imagen.
fn scale_glyph_instances_alpha(instances: &mut [crate::engine2d::mesh::InstanceData], alpha: f32) {
    let alpha = alpha.clamp(0.0, 1.0);
    if (alpha - 1.0).abs() < 1e-6 {
        return;
    }
    for instance in instances {
        instance.flag_pad[1] *= alpha;
    }
}
