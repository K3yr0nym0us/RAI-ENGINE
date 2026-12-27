//! Orquestación del overlay HUD que queda fuera del pase egui: el caret
//! del editor para cajas de texto en edición, y el polígono/textura
//! de los objetos (elemento NDC que se compone aquí, no en egui: ver la
//! cabecera de `egui_hud.rs`). Todo lo demás (Text, Button, Image y los
//! elementos comunes) se dibuja y se sensa solo en el pase egui.
//!
//! El rebuild sigue existiendo porque lo llaman la edición (drag/resize del
//! editor), los scripts (cambiar texto/visibilidad de un menú) y los
//! comandos de props: ahora solo reconstruye estos vértices NDC, el atlas
//! de la textura de los objetos y limpia las cachés de glifos de HUD.

use crate::engine3d::engine::State;
use crate::text::{FontFamily, TextStyle, hud_button_style, hud_style};
use rai_engine_core::player_ui::game_menu::GameMenuHost;

use rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget as HitTarget;

use super::config::{HasUiHudRect, PlayerUiTextBox};
use super::font::text_caret_line_ndc;
use super::ndc_draw::push_line_segment;

/// Radio NDC de los discos de esquina del editor (antes en `text_render`).
pub const HANDLE_RADIUS: f32 = 0.008;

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

    /// Pantallas realmente activas en este modo (edición: la editada; play:
    /// jugador activo + menú abierto). No incluye capas en animación de
    /// salida: eso lo añade `player_ui_render_screen_layers`.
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

    /// Pantallas a componer en render, en orden de dibujo, con una marca de
    /// «capa de menú abierto» (la única interactiva en play): en edición solo
    /// la pantalla en edición; en play, las pantallas activas más las capas
    /// que aún tienen alguna animación de entrada/salida en curso (p. ej. un
    /// menú recién cerrado mientras termina su animación de salida). Las
    /// capas extra no son interactivas. `player_ui_screen_key` no cambia:
    /// sigue resolviendo la pantalla activa para comandos/edición.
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

    /// Elimina del modelo el elemento identificado por `key` (usado por
    /// borrados diferidos tras completar su animación de salida).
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

    /// Reinicia el runtime de animaciones HUD (entrar/salir de play o de la
    /// edición): en la siguiente pasada los elementos activos entran desde el
    /// estado inicial.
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

    /// Avanza las animaciones de entrada/salida de todos los elementos de las
    /// pantallas activas o que aún tienen estado de salida. Devuelve `true`
    /// si queda alguna animación en curso tras el avance.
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
    /// En edición todo se muestra estable (identidad) salvo el elemento con
    /// un preview puntual de animación activo; en play un elemento oculto
    /// devuelve `None` y uno saliendo se dibuja sin interactuar.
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

    /// Built games only: thin loading bar while distant models stream in (the
    /// editor shows its own viewport pill).
    fn scene_stream_bar(&self) -> Vec<crate::engine3d::gizmo::GizmoVertex> {
        let Some((loaded, total)) = self.scene_stream_progress().filter(|_| !self.embedded) else {
            return Vec::new();
        };
        let mut verts = Vec::with_capacity(12);
        let fraction = loaded as f32 / total.max(1) as f32;
        for (right, color) in [
            (0.3, [0.0, 0.0, 0.0, 0.55]),
            (-0.3 + 0.6 * fraction, [1.0, 1.0, 1.0, 0.85]),
        ] {
            let (left, top, bottom) = (-0.3, -0.92, -0.935);
            for [x, y] in [
                [left, top],
                [right, top],
                [right, bottom],
                [left, top],
                [right, bottom],
                [left, bottom],
            ] {
                verts.push(crate::engine3d::gizmo::GizmoVertex {
                    position: [x, y, 0.0],
                    color,
                });
            }
        }
        verts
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
        // rebuild (dt=0): así un alta, cierre de menú o cambio de visibilidad
        // ya queda en su fase (Entrando/Saliendo) sin un frame de retraso.
        if self.preview_playing {
            let _ = self.advance_player_ui_animations(0.0);
        }
        // Capas de render en orden (jugador debajo, menú encima en play con
        // menú abierto): los objetos del jugador (p. ej. el crosshair) se
        // componen aquí en su pase NDC y no desaparecen bajo el menú; el
        // pase egui los dibuja encima y solo reserva su bbox (sin duplicar).
        let layers = self.player_ui_render_screen_layers();
        if layers.is_empty() {
            // Se reutiliza el buffer en vez de reasignarlo: al salir de play el frame
            // anterior puede seguir leyéndolo y su `Drop` destruiría un VkBuffer en uso.
            let bar = self.scene_stream_bar();
            crate::engine3d::gizmo::write_triangles(
                &self.vulkan,
                &mut self.player_ui_text_overlay_buffer,
                &bar,
            );
            self.player_ui_glyph_instances.clear();
            return;
        }

        let vw = self.size.width.max(1) as f32;
        let vh = self.size.height.max(1) as f32;
        let _ = reset_atlas;
        // Uniform render-time layout transform (authored model -> this
        // viewport): centres/sizes and object vertices scale by (fx, fy),
        // preserving shapes, pitches and gaps at any aspect without ever
        // mutating the persisted model.
        let (fx, fy) = super::config::hud_layout_factors(vw, vh);

        // Objetos de todas las capas, en orden de dibujo (jugador, luego
        // menú) y, dentro de cada capa, ascendente por (`z_index`, id):
        // este pase NDC es el único camino de pintado de los objetos, así
        // que sin el orden el solape entre objetos seguía la lista.
        let mut objects = Vec::new();
        for (key, _is_menu_layer) in &layers {
            let mut layer_objects: Vec<_> =
                self.player_ui_objects.get(key).cloned().unwrap_or_default();
            if !self.player_ui_edit_active {
                layer_objects.retain(|o| {
                    self.player_ui_anim_state(
                        key,
                        rai_engine_core::player_ui::HudLayerKind::Object,
                        o.id,
                    )
                    .is_some_and(|s| s.is_drawn())
                });
            }
            layer_objects.sort_by(|a, b| a.z_index.cmp(&b.z_index).then_with(|| a.id.cmp(&b.id)));
            for mut obj in layer_objects {
                if !self.player_ui_edit_active {
                    let tr = self
                        .player_ui_anim_state(
                            key,
                            rai_engine_core::player_ui::HudLayerKind::Object,
                            obj.id,
                        )
                        .map(|s| s.transform(obj.animation_config(), obj.exit_animation_config()))
                        .unwrap_or(rai_engine_core::player_ui::HudAnimationTransform::IDENTITY);
                    obj.fill_color[3] *= tr.alpha.clamp(0.0, 1.0);
                    rai_engine_core::player_ui::hud_vertices_with_transform(&mut obj.vertices, tr);
                } else if let Some(preview) = self.player_ui_edit_preview.as_ref()
                    && preview.key.0 == *key
                    && preview.key.1 == rai_engine_core::player_ui::HudLayerKind::Object
                    && preview.key.2 == obj.id
                {
                    let tr = preview.transform();
                    obj.fill_color[3] *= tr.alpha.clamp(0.0, 1.0);
                    rai_engine_core::player_ui::hud_vertices_with_transform(&mut obj.vertices, tr);
                }
                // Transformación uniforme de layout del viewport (el modelo
                // autorado nunca se muta).
                for vertex in &mut obj.vertices {
                    vertex[0] *= fx;
                    vertex[1] *= fy;
                }
                objects.push(obj);
            }
        }

        // Vértices NDC que quedan fuera del pase egui: el relleno/contorno
        // de los objetos (siempre). El marco/selección de texto, botón,
        // imagen y comunes los pinta el pase egui en la posición por z de
        // cada elemento, sobre su widget.
        let mut verts = self.scene_stream_bar();
        // Selección efectiva de edición: marcas múltiples (Ctrl+click) o, si
        // no las hay, la selección única heredada (los discos de resize de
        // texto/botón/imagen/comunes los decide el snapshot egui).
        let effective_marked: Vec<HitTarget> = if self.player_ui_edit_active {
            self.player_ui_effective_marked()
        } else {
            Vec::new()
        };
        for obj in &objects {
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
        crate::engine3d::gizmo::write_triangles(
            &self.vulkan,
            &mut self.player_ui_text_overlay_buffer,
            &verts,
        );

        // Siempre reiniciar el atlas: la textura de los objetos se vuelve a
        // empaquetar en cada rebuild y, en preview en vivo, conservar el
        // atlas lo llena rápidamente. (El prompt de interacción usa el
        // mismo atlas y se reconstruye por frame en play.)
        self.player_ui_text_atlas.reset(&self.vulkan);
        self.player_ui_hud_texture_cache.clear();
        self.player_ui_text_cache.clear();
        self.interaction_prompt_cache.clear();
        self.interaction_key_box = None;

        self.player_ui_glyph_instances.clear();
        for obj in &objects {
            super::object::append_object_hud_glyphs(
                std::slice::from_ref(obj),
                &self.vulkan,
                &mut self.player_ui_text_atlas,
                &mut self.player_ui_glyph_instances,
                vw,
                vh,
                &mut self.player_ui_hud_texture_cache,
            );
        }
    }

    /// Avanza las animaciones HUD y reconstruye los objetos NDC mientras
    /// haya alguna en curso (o en el frame en que termina la última).
    pub fn sync_player_ui_hud(&mut self) {
        let now = std::time::Instant::now();
        let dt = now
            .duration_since(self.player_ui_anim_last_tick)
            .as_secs_f32();
        self.player_ui_anim_last_tick = now;
        let was_animating = self
            .player_ui_anim_states
            .values()
            .any(|state| state.is_animating());
        let was_previewing = self.player_ui_edit_preview.is_some();
        let animating = self.advance_player_ui_animations(dt);
        let preview_animating = self.advance_player_ui_edit_preview(dt);
        if was_animating || animating || was_previewing || preview_animating {
            self.rebuild_player_ui_overlay_live();
        }
        if self.player_ui_caret_blink_visible()
            && let Some(edit_id) = self.player_ui_text_editing_id
        {
            rebuild_caret_buffer(self, edit_id);
        }
    }

    /// `true` si algún elemento HUD tiene una animación de entrada/salida en
    /// curso (incluye bucles de entrada y salidas pendientes de completar).
    pub fn player_ui_has_active_animation(&self) -> bool {
        self.player_ui_anim_states
            .values()
            .any(|state| state.is_animating())
    }
}

/// Estilo de una caja de texto: tinte y tamaño persistidos (px a 1080p
/// reescalados por `vh / 1080`, como el botón) dentro del rect existente; la
/// caja no crece con el contenido (su tamaño lo fijan drag/resize). Fallback
/// histórico solo si `font_size` es `0`/no finito en memoria (instancia creada
/// por código sin pasar por el alta): tamaño derivado de la altura del rect
/// vía [`hud_style`] (`0.62·h`); con saves nuevos el campo siempre trae valor.
fn text_box_style(
    b: &PlayerUiTextBox,
    family: FontFamily,
    width_px: u32,
    height_px: u32,
    language: &str,
    vw: f32,
    vh: f32,
) -> TextStyle {
    if b.font_size > 0.0 && b.font_size.is_finite() {
        let font_size_px = b.font_size * super::config::hud_layout_scale(vw, vh);
        hud_button_style(
            family,
            width_px,
            height_px,
            b.text_color,
            Some(language),
            font_size_px,
        )
    } else {
        hud_style(family, width_px, height_px, b.text_color, Some(language))
    }
}

/// Cursor de texto (parpadeante) de la caja en edición del editor: el pase
/// egui no edita cajas en edición (eso es el editor), así que el caret sigue
/// siendo un segmento NDC, con el mismo estilo que los glifos egui de la caja.
fn rebuild_caret_buffer(state: &mut State, edit_id: u32) {
    let Some(b) = state.player_ui_boxes_for_id(edit_id).cloned() else {
        state.player_ui_caret_buffer =
            crate::engine3d::gizmo::build_from_vertices(&state.vulkan, &[]);
        return;
    };
    let Ok(resolved) = state.i18n.resolve(&b.text) else {
        state.player_ui_caret_buffer =
            crate::engine3d::gizmo::build_from_vertices(&state.vulkan, &[]);
        return;
    };
    let Ok(family) = state.i18n.ensure_font(&b.font_path, &b.font_name) else {
        state.player_ui_caret_buffer =
            crate::engine3d::gizmo::build_from_vertices(&state.vulkan, &[]);
        return;
    };
    let vw = state.size.width.max(1) as f32;
    let vh = state.size.height.max(1) as f32;
    let rect = super::config::effective_hud_rect(b.ui_hud_rect(), vw, vh);
    let (width_px, height_px) = super::font::hud_pixel_size(rect, vw, vh);
    let language = state.i18n.text_shaping_language(&b.text);
    // Mismo estilo que los glifos: el caret debe seguir al tamaño persistido.
    let style = text_box_style(&b, family, width_px, height_px, &language, vw, vh);
    let caret = state.player_ui_text_caret;
    let Some(line) = text_caret_line_ndc(
        state.i18n.text_system_mut(),
        &resolved.display,
        caret,
        &style,
        &rect,
        vw,
        vh,
    ) else {
        state.player_ui_caret_buffer =
            crate::engine3d::gizmo::build_from_vertices(&state.vulkan, &[]);
        return;
    };
    let mut verts = Vec::new();
    push_line_segment(
        &mut verts,
        [line.x, line.y0, 0.0],
        [line.x, line.y1, 0.0],
        [1.0, 1.0, 1.0, 0.95],
    );
    state.player_ui_caret_buffer =
        crate::engine3d::gizmo::build_from_vertices(&state.vulkan, &verts);
}
