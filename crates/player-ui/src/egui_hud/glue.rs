/// Glue compartido engine <-> HUD egui.
///
/// Macros para reducir boilerplate identico entre engine-2d y engine-3d:
/// - `impl_hud_snapshot_source!` implementa `HudSnapshotSource` para el `State`.
/// - `impl_egui_hud_glue!` implementa los metodos de glue (input/render/apply).
///
/// Las macros se expanden en el crate motor, asi pueden acceder a campos/metodos
/// `pub(crate)` del `State` (`player_ui_element_animation`, etc.).
///
/// Uso:
/// ```ignore
/// rai_engine_player_ui::impl_hud_snapshot_source!(State);
/// rai_engine_player_ui::impl_egui_hud_glue!(State, gpu(|s| s.vulkan.clone()));
/// // 3D mantiene clear_ui_common_play_state/ui_menu_text_input_focused aqui:
/// rai_engine_player_ui::impl_egui_hud_glue!(State, gpu(|s| s.vulkan.clone()), extra_common_play);
/// ```
#[macro_export]
macro_rules! impl_hud_snapshot_source {
    ($state:ty) => {
        impl $crate::egui_hud::HudSnapshotSource for $state {
            fn hud_edit_active(&self) -> bool {
                self.player_ui_edit_active
            }
            fn hud_preview_playing(&self) -> bool {
                self.preview_playing
            }
            fn hud_render_screen_layers(&self) -> Vec<(String, bool)> {
                self.player_ui_render_screen_layers()
            }
            fn hud_active_layers(&self) -> Vec<(String, bool)> {
                self.player_ui_active_layers()
            }
            fn hud_effective_marked(
                &self,
            ) -> Vec<rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget> {
                self.player_ui_effective_marked()
            }
            fn hud_group_bbox_rect(&self) -> Option<rai_engine_core::player_ui::config::UiHudRect> {
                self.player_ui_group_bbox_rect()
            }
            fn hud_menu_item(
                &mut self,
                screen_key: &str,
                id: u32,
            ) -> Option<rai_engine_core::player_ui::game_menu::MenuItemView> {
                self.player_ui_menu_item(screen_key, id)
            }
            fn hud_menu_focused_id(&self) -> Option<u32> {
                self.player_ui_menu_focused_id
            }
            fn hud_menu_pressed_id(&self) -> Option<u32> {
                self.player_ui_menu_pressed_id
            }
            fn hud_text_editing_id(&self) -> Option<u32> {
                self.player_ui_text_editing_id
            }
            fn hud_element_animation(
                &mut self,
                key: &str,
                kind: rai_engine_core::player_ui::HudLayerKind,
                id: u32,
                enter: rai_engine_core::player_ui::HudAnimationConfig,
                exit: rai_engine_core::player_ui::HudAnimationConfig,
                edit_active: bool,
            ) -> Option<(rai_engine_core::player_ui::HudAnimationTransform, bool)> {
                self.player_ui_element_animation(key, kind, id, enter, exit, edit_active)
            }
            fn hud_text_boxes(
                &self,
                key: &str,
            ) -> Vec<rai_engine_core::player_ui::config::PlayerUiTextBox> {
                self.player_ui_text_boxes
                    .get(key)
                    .cloned()
                    .unwrap_or_default()
            }
            fn hud_buttons(
                &self,
                key: &str,
            ) -> Vec<rai_engine_core::player_ui::config::PlayerUiButton> {
                self.player_ui_buttons.get(key).cloned().unwrap_or_default()
            }
            fn hud_images(
                &self,
                key: &str,
            ) -> Vec<rai_engine_core::player_ui::config::PlayerUiImage> {
                self.player_ui_images.get(key).cloned().unwrap_or_default()
            }
            fn hud_objects(
                &self,
                key: &str,
            ) -> Vec<rai_engine_core::player_ui::config::PlayerUiObject> {
                self.player_ui_objects.get(key).cloned().unwrap_or_default()
            }
            fn hud_text_inputs(
                &self,
                key: &str,
            ) -> Vec<rai_engine_core::player_ui::config::PlayerUiTextInput> {
                self.player_ui_text_inputs
                    .get(key)
                    .cloned()
                    .unwrap_or_default()
            }
            fn hud_ranges(
                &self,
                key: &str,
            ) -> Vec<rai_engine_core::player_ui::config::PlayerUiRange> {
                self.player_ui_ranges.get(key).cloned().unwrap_or_default()
            }
            fn hud_selects(
                &self,
                key: &str,
            ) -> Vec<rai_engine_core::player_ui::config::PlayerUiSelect> {
                self.player_ui_selects.get(key).cloned().unwrap_or_default()
            }
            fn hud_radios(
                &self,
                key: &str,
            ) -> Vec<rai_engine_core::player_ui::config::PlayerUiRadioGroup> {
                self.player_ui_radios.get(key).cloned().unwrap_or_default()
            }
            fn hud_player_life(&self) -> rai_engine_core::player_ui::PlayerLife {
                self.player_life
            }
            fn hud_life_bars(
                &self,
                key: &str,
            ) -> Vec<rai_engine_core::player_ui::config::PlayerUiLifeBar> {
                self.player_ui_life_bars
                    .get(key)
                    .cloned()
                    .unwrap_or_default()
            }
            fn hud_resolve_text(
                &mut self,
                value: &rai_engine_core::i18n::TextValue,
                what: &str,
            ) -> String {
                match self.i18n.resolve(value) {
                    Ok(resolved) => resolved.display,
                    Err(_) => {
                        self.egui_hud_input.warn_once(
                            format!("text:{what}"),
                            format!("[player-ui] no se pudo resolver texto para {what}"),
                        );
                        String::new()
                    }
                }
            }
            fn hud_font_family(
                &mut self,
                font_path: &str,
                font_name: &str,
                what: &str,
                fonts: &mut Vec<(String, String)>,
            ) -> egui::FontFamily {
                if font_path.trim().is_empty() {
                    return egui::FontFamily::Proportional;
                }
                match self.i18n.ensure_font(font_path, font_name) {
                    Ok(rai_engine_core::text::FontFamily::Custom(alias)) => {
                        fonts.push((font_path.to_owned(), alias.clone()));
                        egui::FontFamily::Name(alias.into())
                    }
                    Ok(_) => egui::FontFamily::Proportional,
                    Err(error) => {
                        self.egui_hud_input.warn_once(
                            format!("font:{font_path}"),
                            format!("[player-ui] no se pudo cargar fuente para {what}: {error}"),
                        );
                        egui::FontFamily::Proportional
                    }
                }
            }
        }
    };
}

/// Glue de input/render/outcome para el HUD egui del `State`.
///
/// - `gpu(|s| EXPR)` devuelve un `rai_engine_vulkan::SharedGpu` (owned/clone).
/// - `extra_common_play` genera ademas `ui_menu_text_input_focused()` y
///   `clear_ui_common_play_state()` (3D los mantiene en este modulo; 2D los
///   tiene en `common_play.rs` y no debe pasarlo).
#[macro_export]
macro_rules! impl_egui_hud_glue {
    ($state:ty, gpu(|$self_:ident| $gpu:expr)) => {
        $crate::impl_egui_hud_glue!(@impl $state, gpu(|$self_| $gpu),);
    };
    ($state:ty, gpu(|$self_:ident| $gpu:expr), extra_common_play) => {
        $crate::impl_egui_hud_glue!(@impl $state, gpu(|$self_| $gpu), extra_common_play);
    };
    (@impl $state:ty, gpu(|$self_:ident| $gpu:expr), $($extra:ident)?) => {
        impl $state {
            /// `true` cuando el ctx egui del juego debe recibir input: menu UI
            /// abierto en play o edicion HUD.
            pub fn egui_hud_input_active(&self) -> bool {
                self.ui_menu_open() || self.player_ui_edit_active
            }

            /// Reenvia un evento de ventana al HUD egui si el input esta activo.
            pub fn egui_hud_on_window_event(&mut self, event: &winit::event::WindowEvent) {
                if self.egui_hud_input_active() {
                    self.egui_hud_input.on_window_event(event);
                }
            }

            $crate::impl_egui_hud_glue!(@extra $($extra)?);

            fn apply_egui_hud_outcome(
                &mut self,
                outcome: $crate::egui_hud::HudOutcome,
                interact: bool,
            ) {
                self.player_ui_focused_text_input_id = outcome.focused_text_input;
                self.egui_hud_input.focused_widget_id = outcome.focused_widget_id;

                if interact {
                    // Borde de entrada del hover: el foco de menu sigue al cursor.
                    if self.egui_hud_input.hovered_button_id != outcome.hovered_button_id {
                        self.egui_hud_input.hovered_button_id = outcome.hovered_button_id.clone();
                        self.player_ui_menu_focused_id = outcome.hovered_button_id.clone();
                        self.player_ui_menu_pressed_id = None;
                        if outcome.hovered_button_id.is_some() {
                            self.on_ui_menu_hover();
                        }
                    }
                } else {
                    self.egui_hud_input.hovered_button_id = None;
                }

                for text in &outcome.copied_texts {
                    self.egui_hud_input.write_clipboard(text);
                }

                // Cursor desde egui (en edicion manda el editor: no tocar).
                if !self.player_ui_edit_active
                    && let Some(icon) = outcome.cursor_icon
                    && self.egui_hud_input.cursor_icon != Some(icon)
                {
                    self.egui_hud_input.cursor_icon = Some(icon);
                    self.window
                        .set_cursor(winit::window::Cursor::Icon($crate::egui_hud::winit_cursor_icon(icon)));
                }

                for action in outcome.actions {
                    match action {
                        $crate::egui_hud::HudAction::UiClick(target) => {
                            self.player_ui_menu_pressed_id = None;
                            self.run_ui_menu_click(target);
                        }
                        $crate::egui_hud::HudAction::SlotDrop { from, to } => {
                            self.run_ui_menu_drop(from, to);
                        }
                        $crate::egui_hud::HudAction::UiStep { id, direction } => {
                            self.player_ui_menu_pressed_id = None;
                            self.run_ui_menu_step(id, direction);
                        }
                        $crate::egui_hud::HudAction::TextChanged { screen_key, id, value } => {
                            if let Some(list) = self.player_ui_text_inputs.get_mut(&screen_key)
                                && let Some(item) = list.iter_mut().find(|item| item.id == id)
                            {
                                item.text = rai_engine_core::i18n::TextValue::literal(value);
                            }
                        }
                        $crate::egui_hud::HudAction::RangeChanged { screen_key, id, value } => {
                            if let Some(list) = self.player_ui_ranges.get_mut(&screen_key)
                                && let Some(item) = list.iter_mut().find(|item| item.id == id)
                            {
                                item.value = value;
                            }
                        }
                        $crate::egui_hud::HudAction::SelectChanged { screen_key, id, index } => {
                            if let Some(list) = self.player_ui_selects.get_mut(&screen_key)
                                && let Some(item) = list.iter_mut().find(|item| item.id == id)
                            {
                                item.selected = index.min(item.options.len().saturating_sub(1));
                            }
                        }
                        $crate::egui_hud::HudAction::RadioChanged { screen_key, id, index } => {
                            if let Some(list) = self.player_ui_radios.get_mut(&screen_key)
                                && let Some(item) = list.iter_mut().find(|item| item.id == id)
                            {
                                item.selected = index.min(item.options.len().saturating_sub(1));
                            }
                        }
                    }
                }
            }

            /// Pase egui del juego tras grabar la escena en `frame`.
            /// Nunca propaga error: si egui falla se loguea y la escena se presenta sin la capa egui.
            pub fn render_egui_hud(&mut self, frame: &rai_engine_vulkan::FrameTarget) {
                if self.egui_hud_unavailable {
                    self.egui_hud_input.events.clear();
                    self.player_ui_focused_text_input_id = None;
                    return;
                }
                let hud_visible = self.player_ui_hud_visible();
                if self.egui_hud.is_none() {
                    if !hud_visible {
                        self.egui_hud_input.events.clear();
                        return;
                    }
                    let gpu: rai_engine_vulkan::SharedGpu = (|$self_: &Self| $gpu)(&*self);
                    match $crate::egui_hud::EguiHud::new(&gpu) {
                        Ok(hud) => self.egui_hud = Some(hud),
                        Err(error) => {
                            log::error!("[player-ui] HUD egui no disponible: {error}");
                            self.egui_hud_unavailable = true;
                            self.egui_hud_input.events.clear();
                            self.player_ui_focused_text_input_id = None;
                            return;
                        }
                    }
                }

                let ppp = self.window.scale_factor() as f32;
                let ppp = if ppp > 0.0 { ppp } else { 1.0 };
                self.egui_hud_input.ppp = ppp;
                let viewport_pts = egui::vec2(
                    frame.extent.width as f32 / ppp,
                    frame.extent.height as f32 / ppp,
                );
                let edit_active = self.player_ui_edit_active;
                let menu_open = self.ui_menu_open();
                let interact = self.preview_playing && !edit_active && menu_open;
                let snapshot = if hud_visible {
                    $crate::egui_hud::build_hud_snapshot(self, viewport_pts, ppp)
                } else {
                    $crate::egui_hud::HudSnapshot::default()
                };

                let gpu: rai_engine_vulkan::SharedGpu = (|$self_: &Self| $gpu)(&*self);
                let outcome = $crate::egui_hud::render_hud_frame($crate::egui_hud::HudFrameParams {
                    vulkan: &gpu,
                    frame,
                    ppp,
                    hud: self.egui_hud.as_mut().expect("HUD egui creado arriba"),
                    input: &mut self.egui_hud_input,
                    snapshot: &snapshot,
                    menu_open,
                    interact,
                });

                self.apply_egui_hud_outcome(outcome, interact);
            }

            /// Render-only HUD pass for viewport captures: no host input or
            /// outcome side effects, and no pointer so mouse hover is omitted.
            pub fn render_egui_hud_capture(&mut self, frame: &rai_engine_vulkan::FrameTarget) {
                if self.egui_hud_unavailable || !self.player_ui_hud_visible() {
                    return;
                }
                if self.egui_hud.is_none() {
                    let gpu: rai_engine_vulkan::SharedGpu = (|$self_: &Self| $gpu)(&*self);
                    match $crate::egui_hud::EguiHud::new(&gpu) {
                        Ok(hud) => self.egui_hud = Some(hud),
                        Err(error) => {
                            log::error!("[player-ui] HUD egui no disponible: {error}");
                            self.egui_hud_unavailable = true;
                            return;
                        }
                    }
                }
                let ppp = self.window.scale_factor() as f32;
                let ppp = if ppp > 0.0 { ppp } else { 1.0 };
                let viewport_pts = egui::vec2(
                    frame.extent.width as f32 / ppp,
                    frame.extent.height as f32 / ppp,
                );
                let menu_open = self.ui_menu_open();
                let snapshot = $crate::egui_hud::build_hud_snapshot(self, viewport_pts, ppp);
                let mut input = $crate::egui_hud::EguiHudInput::default();
                input.events.push(egui::Event::PointerGone);
                input.ppp = ppp;
                input.focused = false;
                let gpu: rai_engine_vulkan::SharedGpu = (|$self_: &Self| $gpu)(&*self);
                let _ = $crate::egui_hud::render_hud_frame($crate::egui_hud::HudFrameParams {
                    vulkan: &gpu,
                    frame,
                    ppp,
                    hud: self.egui_hud.as_mut().expect("HUD egui creado arriba"),
                    input: &mut input,
                    snapshot: &snapshot,
                    menu_open,
                    interact: false,
                });
            }
        }
    };
    (@extra extra_common_play) => {
        /// `true` si un TextEdit del HUD tiene el foco en play (el host traga
        /// el teclado para que no llegue ni al menu ni al juego).
        pub fn ui_menu_text_input_focused(&self) -> bool {
            self.player_ui_focused_text_input_id.is_some()
        }

        /// Limpia el foco/transitorios comunes (cerrar menu, salir a edicion).
        pub fn clear_ui_common_play_state(&mut self) {
            self.player_ui_focused_text_input_id = None;
            self.egui_hud_input.hovered_button_id = None;
            let focused_widget = self.egui_hud_input.focused_widget_id.take();
            if let (Some(hud), Some(widget_id)) = (self.egui_hud.as_mut(), focused_widget) {
                hud.surrender_focus(widget_id);
            }
        }
    };
    (@extra) => {};
}
