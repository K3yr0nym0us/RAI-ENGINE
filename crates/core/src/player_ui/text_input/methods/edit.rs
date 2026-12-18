//! Alta/baja de cuadros de texto y edición de contenido.
//!
//! Expande los métodos de este grupo dentro del `impl State` del motor.

#[doc(hidden)]
#[macro_export]
macro_rules! __rai_player_ui_text_edit {
    () => {
        pub(crate) fn add_player_ui_text_box(&mut self, font_path: &str) -> Result<u32, String> {
            if !self.player_ui_edit_active {
                return Err("modo edición UI inactivo".into());
            }
            let key = self
                .player_ui_text_key()
                .ok_or_else(|| "contexto de pantalla UI no definido".to_string())?;

            // `font_path` vacío = fuente por defecto del motor (la misma
            // semántica que `ensure_font("")` en el render y en
            // `set_player_ui_hud_element_props`): la caja nace con la fuente
            // del motor, sin nombre registrado. Solo una ruta no vacía debe
            // estar registrada.
            let font_name = if font_path.is_empty() {
                String::new()
            } else {
                self.font_store
                    .get(font_path)
                    .cloned()
                    .ok_or_else(|| format!("fuente no registrada: {font_path}"))?
            };

            let id = self.player_ui_text_next_id;
            self.player_ui_text_next_id = self.player_ui_text_next_id.saturating_add(1);

            let index = self.player_ui_text_boxes.get(&key).map_or(0, |v| v.len());
            let center_y = 0.28_f32 - index as f32 * BOX_STACK_GAP;
            let z_index = rai_engine_core::player_ui::hud_layers::next_z_index_for_screen(
                self.player_ui_text_boxes.get(&key).map(|v| v.as_slice()),
                self.player_ui_buttons.get(&key).map(|v| v.as_slice()),
                self.player_ui_images.get(&key).map(|v| v.as_slice()),
                self.player_ui_objects.get(&key).map(|v| v.as_slice()),
            );

            self.push_undo_player_ui_hud();

            let entry = PlayerUiTextBox {
                id,
                font_path: font_path.to_string(),
                font_name,
                text: rai_engine_core::i18n::TextValue::literal("Texto"),
                // Defaults del alta: blanco puro y el tamaño histórico de la
                // caja por defecto (ver `DEFAULT_TEXT_*` en config), para que
                // una caja nueva se vea igual que antes de existir los campos.
                text_color: rai_engine_core::player_ui::DEFAULT_TEXT_COLOR,
                font_size: rai_engine_core::player_ui::DEFAULT_TEXT_FONT_SIZE,
                center_x: 0.0,
                center_y,
                width: DEFAULT_BOX_W,
                height: DEFAULT_BOX_H,
                // Born from the initial rect at the reference viewport
                // (the default size is a 1080p design, like the templates).
                source_aspect: rai_engine_core::player_ui::source_aspect_from_ndc_rect(
                    DEFAULT_BOX_W,
                    DEFAULT_BOX_H,
                    rai_engine_core::player_ui::HUD_REFERENCE_WIDTH_PX,
                    rai_engine_core::player_ui::HUD_REFERENCE_HEIGHT_PX,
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
            };

            self.player_ui_text_boxes
                .entry(key)
                .or_default()
                .push(entry.clone());

            self.player_ui_selected_text_id = Some(id);
            self.player_ui_selected_button_id = None;
            self.player_ui_selected_image_id = None;
            self.player_ui_selected_object_id = None;
            self.player_ui_marked_elements = vec![PlayerUiHitTarget::Text(id)];
            self.player_ui_text_editing_id = None;
            self.player_ui_text_drag = None;
            self.rebuild_player_ui_overlay();
            // La lista del editor debe ver la caja nueva (como el alta de
            // botón): sin este emit, `hud_elements` queda sin ella y la
            // mini-modal (alta o clic derecho) no la encuentra por (kind,id)
            // y su ventana nativa queda vacía.
            self.emit_player_ui_text_boxes_list();
            Ok(id)
        }

        pub(crate) fn remove_selected_player_ui_text_box(&mut self) -> Option<u32> {
            let id = self.player_ui_selected_text_id?;
            self.remove_player_ui_text_box(id).then_some(id)
        }

        pub(crate) fn remove_player_ui_text_box(&mut self, id: u32) -> bool {
            let Some(key) = self.player_ui_text_key() else {
                return false;
            };
            if !self
                .player_ui_text_boxes
                .get(&key)
                .is_some_and(|list| list.iter().any(|b| b.id == id))
            {
                return false;
            }
            self.push_undo_player_ui_hud();
            let Some(list) = self.player_ui_text_boxes.get_mut(&key) else {
                return false;
            };
            list.retain(|b| b.id != id);
            if self.player_ui_selected_text_id == Some(id) {
                self.player_ui_selected_text_id = None;
            }
            if self.player_ui_text_editing_id == Some(id) {
                self.player_ui_text_editing_id = None;
            }
            self.player_ui_text_drag = None;
            self.player_ui_last_text_click = None;
            self.rebuild_player_ui_overlay();
            // Misma frescura que el alta: la lista del editor no debe
            // conservar una caja borrada (como hace la baja de botón).
            self.emit_player_ui_text_boxes_list();
            log::info!("[player-ui] cuadro de texto eliminado: id={id}");
            true
        }

        /// Teclas en modo edición UI sin edición de caracteres activa (p. ej. Supr → borrar cuadro).
        pub(crate) fn player_ui_edit_key_input(
            &mut self,
            code: winit::keyboard::KeyCode,
            pressed: bool,
            repeat: bool,
        ) -> bool {
            if !self.player_ui_edit_active || !pressed || repeat {
                return false;
            }
            if self.player_ui_text_editing_id.is_some() {
                return false;
            }
            use winit::keyboard::KeyCode;
            match code {
                KeyCode::Escape => {
                    if self.player_ui_object_draw_active() {
                        self.cancel_player_ui_object_draw();
                        return true;
                    }
                    false
                }
                KeyCode::Delete => {
                    if let Some(id) = self.player_ui_selected_object_id {
                        let _ = self.remove_player_ui_object(id);
                        return true;
                    }
                    if let Some(id) = self.player_ui_selected_image_id {
                        if self.remove_player_ui_image(id) {
                            self.player_ui_selected_image_id = None;
                        }
                        return true;
                    }
                    if let Some(id) = self.player_ui_selected_button_id {
                        if self.remove_player_ui_button(id) {
                            self.player_ui_selected_button_id = None;
                        }
                        return true;
                    }
                    self.remove_selected_player_ui_text_box();
                    true
                }
                _ => false,
            }
        }

        /// Fija `source_aspect` al tamaño autorado actual (referencia) para
        /// que resize sin Shift use esa proporción.
        pub(crate) fn commit_player_ui_image_display_aspect(&mut self, id: u32) {
            let Some(images) = self.player_ui_images_mut() else {
                return;
            };
            if let Some(img) = images.iter_mut().find(|i| i.id == id) {
                img.source_aspect = config::source_aspect_from_ndc_rect(
                    img.width,
                    img.height,
                    config::HUD_REFERENCE_WIDTH_PX,
                    config::HUD_REFERENCE_HEIGHT_PX,
                );
            }
        }

        /// Al soltar Shift: guardar la proporción actual y seguir en modo proporcional.
        pub(crate) fn player_ui_on_shift_released(&mut self) {
            if !self.player_ui_edit_active {
                return;
            }
            let Some(PuTextDrag::ImageResize { id, .. }) = self.player_ui_text_drag.clone() else {
                return;
            };
            self.commit_player_ui_image_display_aspect(id);
            self.rebuild_player_ui_overlay_live();
        }

        pub(crate) fn player_ui_text_key_input(
            &mut self,
            code: winit::keyboard::KeyCode,
            pressed: bool,
            repeat: bool,
            text: Option<&str>,
        ) -> bool {
            if !self.player_ui_edit_active {
                return false;
            }
            let Some(edit_id) = self.player_ui_text_editing_id else {
                return false;
            };
            if !pressed {
                return true;
            }
            use winit::keyboard::KeyCode;

            if repeat {
                let nav = matches!(
                    code,
                    KeyCode::Backspace
                        | KeyCode::Delete
                        | KeyCode::ArrowLeft
                        | KeyCode::ArrowRight
                        | KeyCode::Home
                        | KeyCode::End
                );
                if !nav && text.is_none() {
                    return true;
                }
            }

            if code == KeyCode::Backspace {
                self.player_ui_text_delete_before_caret(edit_id);
                return true;
            }

            if code == KeyCode::Delete {
                self.player_ui_text_delete_after_caret(edit_id);
                return true;
            }

            if let Some(s) = text.filter(|t| !t.is_empty()) {
                if s.chars().any(|c| c == '\u{8}' || c == '\u{7f}') {
                    self.player_ui_text_delete_before_caret(edit_id);
                } else {
                    self.player_ui_text_insert_at_caret(edit_id, s);
                }
                return true;
            }

            match code {
                KeyCode::ArrowLeft => {
                    self.player_ui_text_caret = self.player_ui_text_caret.saturating_sub(1);
                    self.player_ui_restart_caret_blink();
                }
                KeyCode::ArrowRight => {
                    if let Some(b) = self.player_ui_boxes_for_id(edit_id) {
                        let max = b.text.source_text().chars().count();
                        if self.player_ui_text_caret < max {
                            self.player_ui_text_caret += 1;
                        }
                    }
                    self.player_ui_restart_caret_blink();
                }
                KeyCode::Home => {
                    self.player_ui_text_caret = 0;
                    self.player_ui_restart_caret_blink();
                }
                KeyCode::End => {
                    if let Some(b) = self.player_ui_boxes_for_id(edit_id) {
                        self.player_ui_text_caret = b.text.source_text().chars().count();
                    }
                    self.player_ui_restart_caret_blink();
                }
                KeyCode::Escape => {
                    self.player_ui_text_editing_id = None;
                    self.player_ui_text_caret = 0;
                    self.rebuild_player_ui_overlay();
                }
                KeyCode::Enter => {}
                _ => {}
            }
            true
        }

        fn player_ui_text_delete_before_caret(&mut self, id: u32) {
            let caret = self.player_ui_text_caret;
            if caret == 0 {
                return;
            }
            let mut updated: Option<rai_engine_core::i18n::TextValue> = None;
            if let Some(boxes) = self.player_ui_boxes_mut() {
                if let Some(b) = Self::find_box_by_id_mut(boxes, id) {
                    let source = b.text.source_text();
                    let start =
                        rai_engine_core::player_ui::text_input::hit_test::char_index_to_byte(
                            source,
                            caret - 1,
                        );
                    let end = rai_engine_core::player_ui::text_input::hit_test::char_index_to_byte(
                        source, caret,
                    );
                    if !rai_engine_core::player_ui::text_input::mutate_literal_text(
                        &mut b.text,
                        |text| text.replace_range(start..end, ""),
                    ) {
                        return;
                    }
                    updated = Some(b.text.clone());
                }
            }
            if updated.is_some() {
                self.player_ui_text_caret = caret - 1;
            }
            if let Some(text) = updated {
                self.player_ui_restart_caret_blink();
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_updated(id, &text);
            }
        }

        fn player_ui_text_delete_after_caret(&mut self, id: u32) {
            let caret = self.player_ui_text_caret;
            let mut updated: Option<rai_engine_core::i18n::TextValue> = None;
            if let Some(boxes) = self.player_ui_boxes_mut() {
                if let Some(b) = Self::find_box_by_id_mut(boxes, id) {
                    let source = b.text.source_text();
                    let char_count = source.chars().count();
                    if caret >= char_count {
                        return;
                    }
                    let start =
                        rai_engine_core::player_ui::text_input::hit_test::char_index_to_byte(
                            source, caret,
                        );
                    let end = rai_engine_core::player_ui::text_input::hit_test::char_index_to_byte(
                        source,
                        caret + 1,
                    );
                    if !rai_engine_core::player_ui::text_input::mutate_literal_text(
                        &mut b.text,
                        |text| text.replace_range(start..end, ""),
                    ) {
                        return;
                    }
                    updated = Some(b.text.clone());
                }
            }
            if let Some(text) = updated {
                self.player_ui_restart_caret_blink();
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_updated(id, &text);
            }
        }

        pub(crate) fn player_ui_text_ime_commit(&mut self, text: &str) -> bool {
            if !self.player_ui_edit_active {
                return false;
            }
            let Some(edit_id) = self.player_ui_text_editing_id else {
                return false;
            };
            if text.is_empty() {
                return true;
            }
            self.player_ui_text_insert_at_caret(edit_id, text);
            true
        }

        fn player_ui_text_insert_at_caret(&mut self, id: u32, s: &str) {
            let caret = self.player_ui_text_caret;
            let mut updated: Option<rai_engine_core::i18n::TextValue> = None;
            let mut inserted_chars = 0usize;
            if let Some(boxes) = self.player_ui_boxes_mut() {
                if let Some(b) = Self::find_box_by_id_mut(boxes, id) {
                    let source = b.text.source_text();
                    let byte_start =
                        rai_engine_core::player_ui::text_input::hit_test::char_index_to_byte(
                            source, caret,
                        );
                    let mut chunk = String::new();
                    for ch in s.chars() {
                        if ch == '\n' || ch == '\r' || ch == '\u{8}' || ch == '\u{7f}' {
                            continue;
                        }
                        if source.chars().count() + chunk.chars().count() >= MAX_TEXT_CHARS {
                            break;
                        }
                        chunk.push(ch);
                    }
                    if !chunk.is_empty() {
                        inserted_chars = chunk.chars().count();
                        if !rai_engine_core::player_ui::text_input::mutate_literal_text(
                            &mut b.text,
                            |text| text.insert_str(byte_start, &chunk),
                        ) {
                            return;
                        }
                        updated = Some(b.text.clone());
                    }
                }
            }
            if let Some(text) = updated {
                self.player_ui_text_caret = caret + inserted_chars;
                self.player_ui_clamp_caret_for_box(text.source_text());
                self.player_ui_restart_caret_blink();
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_updated(id, &text);
            }
        }
    };
}
