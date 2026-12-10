//! Ratón: press, move y release con resize/arrastre.
//!
//! Expande los métodos de este grupo dentro del `impl State` del motor.

#[doc(hidden)]
#[macro_export]
macro_rules! __rai_player_ui_text_drag {
    () => {
    /// Esquina de resize bajo el puntero en edición HUD (solo consulta, para
    /// fijar el cursor): mismo hit-test y tolerancia que `player_ui_mouse_down`.
    /// Durante un drag de resize devuelve la esquina arrastrada.
    pub(crate) fn player_ui_resize_handle_at(
        &self,
        px: f32,
        py: f32,
    ) -> Option<rai_engine_core::player_ui::config::PlayerUiResizeHandle> {
        if !self.player_ui_edit_active {
            return None;
        }
        match &self.player_ui_text_drag {
            Some(PuTextDrag::Resize { handle, .. })
            | Some(PuTextDrag::ImageResize { handle, .. })
            | Some(PuTextDrag::ButtonResize { handle, .. }) => return Some(*handle),
            _ => {}
        }
        let ndc = self.pixel_to_ndc(px, py);
        if let Some(selected_id) = self.player_ui_selected_text_id {
            // Editando el texto no se dibujan tiradores: sin cursor de resize.
            if self.player_ui_text_editing_id != Some(selected_id)
                && !self.player_ui_text_locked(selected_id)
                && let Some(handle) = self.hit_test_text_handle(selected_id, ndc)
            {
                return Some(handle);
            }
        }
        if let Some(selected_id) = self.player_ui_selected_image_id {
            if !self.player_ui_image_locked(selected_id)
                && let Some(handle) = self.hit_test_image_handle(selected_id, ndc)
            {
                return Some(handle);
            }
        }
        if let Some(selected_id) = self.player_ui_selected_button_id {
            if !self.player_ui_button_locked(selected_id)
                && let Some(handle) = self.hit_test_button_handle(selected_id, ndc)
            {
                return Some(handle);
            }
        }
        None
    }

    /// Elemento común bajo un punto en edición (text input/range/select/
    /// radio): el hit-test estándar no los cubre, así que van por su propia
    /// consulta, siempre como fallback tras las capas estándar.
    fn player_ui_common_hit(
        &self,
        ndc: [f32; 2],
    ) -> Option<rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget> {
        let key = self.player_ui_text_key()?;
        rai_engine_core::player_ui::text_input::hit_test::hit_test_common_top(
            self.player_ui_text_inputs.get(&key).map(|v| v.as_slice()).unwrap_or(&[]),
            self.player_ui_ranges.get(&key).map(|v| v.as_slice()).unwrap_or(&[]),
            self.player_ui_selects.get(&key).map(|v| v.as_slice()).unwrap_or(&[]),
            self.player_ui_radios.get(&key).map(|v| v.as_slice()).unwrap_or(&[]),
            ndc,
        )
    }

    /// Selección única entre todos los tipos al pulsar un elemento común en
    /// edición (mismo criterio que `clear_player_ui_selection_except_*`):
    /// limpia el resto de selecciones y marca solo la del objetivo.
    fn select_player_ui_common(
        &mut self,
        target: rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget,
    ) {
        self.player_ui_selected_text_id = None;
        self.player_ui_selected_button_id = None;
        self.player_ui_selected_image_id = None;
        self.player_ui_selected_object_id = None;
        self.player_ui_selected_text_input_id = None;
        self.player_ui_selected_range_id = None;
        self.player_ui_selected_select_id = None;
        self.player_ui_selected_radio_id = None;
        self.player_ui_text_editing_id = None;
        match target {
            PlayerUiHitTarget::TextInput(id) => {
                self.player_ui_selected_text_input_id = Some(id);
            }
            PlayerUiHitTarget::Range(id) => {
                self.player_ui_selected_range_id = Some(id);
            }
            PlayerUiHitTarget::Select(id) => {
                self.player_ui_selected_select_id = Some(id);
            }
            PlayerUiHitTarget::Radio(id) => {
                self.player_ui_selected_radio_id = Some(id);
            }
            _ => {}
        }
    }

    /// Elemento HUD bajo un punto en edición (solo consulta, para el clic
    /// derecho que abre la mini-modal): capas estándar por `z` y, si ninguno
    /// casa, los elementos comunes. No toca selección ni drag.
    pub(crate) fn player_ui_element_at(
        &self,
        px: f32,
        py: f32,
    ) -> Option<rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget> {
        if !self.player_ui_edit_active {
            return None;
        }
        let ndc = self.pixel_to_ndc(px, py);
        self.hit_test_top_hud(ndc)
            .or_else(|| self.player_ui_common_hit(ndc))
    }

    /// Clic derecho ya resuelto a elemento: emite el evento para que el
    /// editor abra su mini-modal. `true` si había elemento bajo el cursor
    /// (el host no inicia look/pan ni drag sobre ese gesto).
    pub(crate) fn player_ui_right_click_element(&mut self, px: f32, py: f32) -> bool {
        let Some(target) = self.player_ui_element_at(px, py) else {
            return false;
        };
        let (element_kind, id) = match target {
            rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget::Text(id) => {
                ("text", id)
            }
            rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget::Button(id) => {
                ("button", id)
            }
            rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget::Image(id) => {
                ("image", id)
            }
            rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget::Object(id) => {
                ("object", id)
            }
            rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget::TextInput(id) => {
                ("text_input", id)
            }
            rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget::Range(id) => {
                ("range", id)
            }
            rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget::Select(id) => {
                ("select", id)
            }
            rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget::Radio(id) => {
                ("radio", id)
            }
        };
        send_event(&EngineEvent::PlayerUiElementRightClicked {
            element_kind: element_kind.to_string(),
            id,
        });
        true
    }

    pub(crate) fn player_ui_mouse_down(&mut self, px: f32, py: f32) -> bool {
        if !self.player_ui_edit_active {
            return false;
        }
        if self.handle_player_ui_object_draw_click(px, py) {
            return true;
        }
        let ndc = self.pixel_to_ndc(px, py);
        let editing_id = self.player_ui_text_editing_id;

        if let Some(edit_id) = editing_id {
            let hit = self
                .player_ui_text_key()
                .map(|key| {
                    self.player_ui_text_boxes
                        .get(&key)
                        .is_some_and(|boxes| rai_engine_core::player_ui::text_input::hit_test::hit_test_box(boxes, edit_id, ndc))
                })
                .unwrap_or(false);
            if !hit {
                self.player_ui_text_editing_id = None;
                self.rebuild_player_ui_overlay();
            } else {
                return true;
            }
        }

        if let Some(selected_id) = self.player_ui_selected_text_id {
            if !self.player_ui_text_locked(selected_id) {
                if let Some(handle) = self.hit_test_text_handle( selected_id, ndc) {
                if let Some(start_box) = self.player_ui_text_key().and_then(|key| {
                    self.player_ui_text_boxes
                        .get(&key)
                        .and_then(|boxes| Self::find_box_by_id(boxes, selected_id).cloned())
                }) {
                    self.push_undo_player_ui_hud();
                    self.player_ui_text_drag = Some(PuTextDrag::Resize {
                        id: selected_id,
                        handle,
                        start_mouse: ndc,
                        start_box,
                    });
                    self.player_ui_text_editing_id = None;
                    return true;
                }
                }
            }
        }

        if let Some(selected_id) = self.player_ui_selected_image_id {
            if !self.player_ui_image_locked(selected_id) {
                if let Some(handle) = self.hit_test_image_handle( selected_id, ndc) {
                if let Some(start_image) = self.player_ui_text_key().and_then(|key| {
                    self.player_ui_images
                        .get(&key)
                        .and_then(|list| list.iter().find(|i| i.id == selected_id).cloned())
                }) {
                    self.clear_player_ui_selection_except_image();
                    self.push_undo_player_ui_hud();
                    self.player_ui_text_drag = Some(PuTextDrag::ImageResize {
                        id: selected_id,
                        handle,
                        start_mouse: ndc,
                        start_image,
                    });
                    return true;
                }
                }
            }
        }

        if let Some(selected_id) = self.player_ui_selected_button_id {
            if !self.player_ui_button_locked(selected_id) {
                if let Some(handle) = self.hit_test_button_handle( selected_id, ndc) {
                let resize_start = self.player_ui_text_key().and_then(|key| {
                    self.player_ui_buttons
                        .get(&key)
                        .and_then(|list| list.iter().find(|b| b.id == selected_id))
                        .map(|btn| (btn.ui_hud_rect(), btn.source_aspect))
                });
                if let Some((start_rect, source_aspect)) = resize_start {
                    self.clear_player_ui_selection_except_button();
                    self.push_undo_player_ui_hud();
                    self.player_ui_text_drag = Some(PuTextDrag::ButtonResize {
                        id: selected_id,
                        handle,
                        start_mouse: ndc,
                        start_rect,
                        source_aspect,
                    });
                    return true;
                }
                }
            }
        }

        let target = self
            .hit_test_top_hud(ndc)
            .or_else(|| self.player_ui_common_hit(ndc));
        if let Some(target) = target {
            match target {
                PlayerUiHitTarget::Image(id) => {
                    self.player_ui_selected_image_id = Some(id);
                    self.clear_player_ui_selection_except_image();
                    if !self.player_ui_image_locked(id) {
                        let start_center = self
                            .player_ui_text_key()
                            .and_then(|key| {
                                self.player_ui_images.get(&key).and_then(|list| {
                                    list.iter()
                                        .find(|i| i.id == id)
                                        .map(|i| [i.center_x, i.center_y])
                                })
                            })
                            .unwrap_or([0.0, 0.0]);
                        self.push_undo_player_ui_hud();
                        self.player_ui_text_drag = Some(PuTextDrag::ImageMove {
                            id,
                            start_mouse: ndc,
                            start_center,
                        });
                    }
                    self.rebuild_player_ui_overlay();
                    return true;
                }
                PlayerUiHitTarget::Button(id) => {
                    self.player_ui_selected_button_id = Some(id);
                    self.clear_player_ui_selection_except_button();
                    if !self.player_ui_button_locked(id) {
                        let start_center = self
                            .player_ui_text_key()
                            .and_then(|key| {
                                self.player_ui_buttons.get(&key).and_then(|list| {
                                    list.iter()
                                        .find(|b| b.id == id)
                                        .map(|b| [b.center_x, b.center_y])
                                })
                            })
                            .unwrap_or([0.0, 0.0]);
                        self.push_undo_player_ui_hud();
                        self.player_ui_text_drag = Some(PuTextDrag::ButtonMove {
                            id,
                            start_mouse: ndc,
                            start_center,
                        });
                    }
                    self.player_ui_text_editing_id = None;
                    self.rebuild_player_ui_overlay();
                    return true;
                }
                PlayerUiHitTarget::Object(id) => {
                    self.player_ui_selected_object_id = Some(id);
                    self.clear_player_ui_selection_except_object();
                    if !self.player_ui_object_locked(id) {
                        if let Some(start_vertices) = self.player_ui_text_key().and_then(|key| {
                            self.player_ui_objects.get(&key).and_then(|list| {
                                list.iter()
                                    .find(|o| o.id == id)
                                    .map(|o| o.vertices.clone())
                            })
                        }) {
                            self.push_undo_player_ui_hud();
                            self.player_ui_text_drag = Some(PuTextDrag::ObjectMove {
                                id,
                                start_mouse: ndc,
                                start_vertices,
                            });
                        }
                    }
                    self.player_ui_text_editing_id = None;
                    self.rebuild_player_ui_overlay();
                    return true;
                }
                PlayerUiHitTarget::Text(id) => {
                    self.player_ui_selected_text_id = Some(id);
                    self.clear_player_ui_selection_except_text();
                    if !self.player_ui_text_locked(id) {
                        let start_center = self
                            .player_ui_text_key()
                            .and_then(|key| {
                                self.player_ui_text_boxes.get(&key).and_then(|boxes| {
                                    Self::find_box_by_id(boxes, id)
                                        .map(|b| [b.center_x, b.center_y])
                                })
                            })
                            .unwrap_or([0.0, 0.0]);
                        self.push_undo_player_ui_hud();
                        self.player_ui_text_drag = Some(PuTextDrag::Move {
                            id,
                            start_mouse: ndc,
                            start_center,
                        });
                    }
                    self.player_ui_text_editing_id = None;
                    self.rebuild_player_ui_overlay();
                    return true;
                }
                // Elementos comunes: mismo mecanismo que el resto — pulsar
                // selecciona y arma el drag de posición (sin handles de
                // resize: los comunes no los tienen). En edición nunca
                // cambia su valor/opción al pulsar; eso es solo del play.
                PlayerUiHitTarget::TextInput(id)
                | PlayerUiHitTarget::Range(id)
                | PlayerUiHitTarget::Select(id)
                | PlayerUiHitTarget::Radio(id) => {
                    self.select_player_ui_common(target);
                    let start_center = self.player_ui_text_key().and_then(|key| {
                        let found = match target {
                            PlayerUiHitTarget::TextInput(_) => self
                                .player_ui_text_inputs
                                .get(&key)
                                .and_then(|list| list.iter().find(|e| e.id == id))
                                .map(|e| ([e.center_x, e.center_y], e.locked)),
                            PlayerUiHitTarget::Range(_) => self
                                .player_ui_ranges
                                .get(&key)
                                .and_then(|list| list.iter().find(|e| e.id == id))
                                .map(|e| ([e.center_x, e.center_y], e.locked)),
                            PlayerUiHitTarget::Select(_) => self
                                .player_ui_selects
                                .get(&key)
                                .and_then(|list| list.iter().find(|e| e.id == id))
                                .map(|e| ([e.center_x, e.center_y], e.locked)),
                            PlayerUiHitTarget::Radio(_) => self
                                .player_ui_radios
                                .get(&key)
                                .and_then(|list| list.iter().find(|e| e.id == id))
                                .map(|e| ([e.center_x, e.center_y], e.locked)),
                            _ => None,
                        };
                        found.filter(|(_, locked)| !locked).map(|(center, _)| center)
                    });
                    if let Some(start_center) = start_center {
                        self.push_undo_player_ui_hud();
                        self.player_ui_text_drag = Some(PuTextDrag::CommonMove {
                            target,
                            start_mouse: ndc,
                            start_center,
                        });
                    }
                    self.rebuild_player_ui_overlay();
                    return true;
                }
            }
        }

        self.clear_player_ui_hud_selection();
        self.player_ui_text_editing_id = None;
        self.player_ui_text_drag = None;
        self.rebuild_player_ui_overlay();
        true
    }

    pub(crate) fn player_ui_mouse_move(&mut self, px: f32, py: f32) -> bool {
        if !self.player_ui_edit_active {
            return false;
        }
        if self.player_ui_object_draw_active() {
            self.update_player_ui_object_draw_cursor(px, py);
            return true;
        }
        let Some(drag) = self.player_ui_text_drag.clone() else {
            return false;
        };
        let ndc = self.pixel_to_ndc(px, py);
        let vw = self.size.width.max(1) as f32;
        let vh = self.size.height.max(1) as f32;
        let shift = self.player_ui_shift_active();
        let snap = self.player_ui_ctrl_active();

        match drag {
            PuTextDrag::ImageMove {
                id,
                start_mouse,
                start_center,
            } => {
                let dx = ndc[0] - start_mouse[0];
                let dy = ndc[1] - start_mouse[1];
                if let Some(images) = self.player_ui_images_mut() {
                    if let Some(img) = images.iter_mut().find(|i| i.id == id) {
                        img.center_x = start_center[0] + dx;
                        img.center_y = start_center[1] + dy;
                        if snap {
                            let (cx, cy) = rai_engine_core::player_ui::text_input::hit_test::snap_player_ui_element_move(
                                img.center_x,
                                img.center_y,
                                img.width,
                                img.height,
                                vw,
                                vh,
                            );
                            img.center_x = cx;
                            img.center_y = cy;
                        }
                    }
                }
            }
            PuTextDrag::ImageResize {
                id,
                handle,
                start_mouse,
                start_image,
            } => {
                if let Some(images) = self.player_ui_images_mut() {
                    if let Some(img) = images.iter_mut().find(|i| i.id == id) {
                        let start_rect = start_image.ui_hud_rect();
                        let mut rect = start_rect;
                        if shift {
                            apply_resize_free(
                                &mut rect,
                                start_rect,
                                handle,
                                start_mouse,
                                ndc,
                                MIN_BOX_W,
                                MIN_BOX_H,
                            );
                        } else {
                            apply_resize_locked_aspect(
                                &mut rect,
                                start_rect,
                                handle,
                                start_mouse,
                                ndc,
                                start_image.source_aspect,
                                vw,
                                vh,
                                MIN_BOX_W,
                            );
                        }
                        img.center_x = rect.center_x;
                        img.center_y = rect.center_y;
                        img.width = rect.width;
                        img.height = rect.height;
                    }
                }
            }
            PuTextDrag::ButtonResize {
                id,
                handle,
                start_mouse,
                start_rect,
                source_aspect,
            } => {
                if let Some(buttons) = self.player_ui_buttons_mut() {
                    if let Some(b) = buttons.iter_mut().find(|b| b.id == id) {
                        let mut rect = start_rect;
                        apply_resize_locked_aspect(
                            &mut rect,
                            start_rect,
                            handle,
                            start_mouse,
                            ndc,
                            source_aspect,
                            vw,
                            vh,
                            MIN_BOX_W,
                        );
                        b.center_x = rect.center_x;
                        b.center_y = rect.center_y;
                        b.width = rect.width;
                        b.height = rect.height;
                    }
                }
            }
            PuTextDrag::ButtonMove {
                id,
                start_mouse,
                start_center,
            } => {
                let dx = ndc[0] - start_mouse[0];
                let dy = ndc[1] - start_mouse[1];
                if let Some(buttons) = self.player_ui_buttons_mut() {
                    if let Some(b) = buttons.iter_mut().find(|b| b.id == id) {
                        b.center_x = start_center[0] + dx;
                        b.center_y = start_center[1] + dy;
                        if snap {
                            let (cx, cy) = rai_engine_core::player_ui::text_input::hit_test::snap_player_ui_element_move(
                                b.center_x,
                                b.center_y,
                                b.width,
                                b.height,
                                vw,
                                vh,
                            );
                            b.center_x = cx;
                            b.center_y = cy;
                        }
                    }
                }
            }
            PuTextDrag::Move {
                id,
                start_mouse,
                start_center,
            } => {
                let dx = ndc[0] - start_mouse[0];
                let dy = ndc[1] - start_mouse[1];
                if let Some(boxes) = self.player_ui_boxes_mut() {
                    if let Some(b) = Self::find_box_by_id_mut(boxes, id) {
                        b.center_x = start_center[0] + dx;
                        b.center_y = start_center[1] + dy;
                        if snap {
                            let (cx, cy) = rai_engine_core::player_ui::text_input::hit_test::snap_player_ui_element_move(
                                b.center_x,
                                b.center_y,
                                b.width,
                                b.height,
                                vw,
                                vh,
                            );
                            b.center_x = cx;
                            b.center_y = cy;
                        }
                    }
                }
            }
            PuTextDrag::Resize {
                id,
                handle,
                start_mouse,
                start_box,
            } => {
                if let Some(boxes) = self.player_ui_boxes_mut() {
                    if let Some(b) = Self::find_box_by_id_mut(boxes, id) {
                        rai_engine_core::player_ui::text_input::hit_test::apply_resize(b, &start_box, handle, start_mouse, ndc);
                    }
                }
            }
            PuTextDrag::ObjectMove {
                id,
                start_mouse,
                start_vertices,
            } => {
                let dx = ndc[0] - start_mouse[0];
                let dy = ndc[1] - start_mouse[1];
                let (step_x, step_y) = player_ui_grid_steps(vw, vh);
                let (ox, oy) = if snap {
                    let c0 = rai_engine_core::player_ui::geometry::polygon_centroid(&start_vertices);
                    let target = [c0[0] + dx, c0[1] + dy];
                    let snapped = snap_ndc_point_to_grid(target[0], target[1], step_x, step_y);
                    (snapped[0] - c0[0], snapped[1] - c0[1])
                } else {
                    (dx, dy)
                };
                if let Some(objects) = self.player_ui_objects_mut() {
                    if let Some(obj) = objects.iter_mut().find(|o| o.id == id) {
                        obj.vertices = start_vertices
                            .iter()
                            .map(|v| [v[0] + ox, v[1] + oy])
                            .collect();
                    }
                }
            }
            PuTextDrag::CommonMove {
                target,
                start_mouse,
                start_center,
            } => {
                let dx = ndc[0] - start_mouse[0];
                let dy = ndc[1] - start_mouse[1];
                let center_x = start_center[0] + dx;
                let center_y = start_center[1] + dy;
                if let Some(key) = self.player_ui_text_key() {
                    match target {
                        PlayerUiHitTarget::TextInput(id) => {
                            if let Some(list) =
                                self.player_ui_text_inputs.get_mut(&key)
                            {
                                if let Some(e) = list.iter_mut().find(|e| e.id == id) {
                                    e.center_x = center_x;
                                    e.center_y = center_y;
                                    if snap {
                                        let (cx, cy) = rai_engine_core::player_ui::text_input::hit_test::snap_player_ui_element_move(
                                            e.center_x,
                                            e.center_y,
                                            e.width,
                                            e.height,
                                            vw,
                                            vh,
                                        );
                                        e.center_x = cx;
                                        e.center_y = cy;
                                    }
                                }
                            }
                        }
                        PlayerUiHitTarget::Range(id) => {
                            if let Some(list) = self.player_ui_ranges.get_mut(&key) {
                                if let Some(e) = list.iter_mut().find(|e| e.id == id) {
                                    e.center_x = center_x;
                                    e.center_y = center_y;
                                    if snap {
                                        let (cx, cy) = rai_engine_core::player_ui::text_input::hit_test::snap_player_ui_element_move(
                                            e.center_x,
                                            e.center_y,
                                            e.width,
                                            e.height,
                                            vw,
                                            vh,
                                        );
                                        e.center_x = cx;
                                        e.center_y = cy;
                                    }
                                }
                            }
                        }
                        PlayerUiHitTarget::Select(id) => {
                            if let Some(list) = self.player_ui_selects.get_mut(&key) {
                                if let Some(e) = list.iter_mut().find(|e| e.id == id) {
                                    e.center_x = center_x;
                                    e.center_y = center_y;
                                    if snap {
                                        let (cx, cy) = rai_engine_core::player_ui::text_input::hit_test::snap_player_ui_element_move(
                                            e.center_x,
                                            e.center_y,
                                            e.width,
                                            e.height,
                                            vw,
                                            vh,
                                        );
                                        e.center_x = cx;
                                        e.center_y = cy;
                                    }
                                }
                            }
                        }
                        PlayerUiHitTarget::Radio(id) => {
                            if let Some(list) = self.player_ui_radios.get_mut(&key) {
                                if let Some(e) = list.iter_mut().find(|e| e.id == id) {
                                    e.center_x = center_x;
                                    e.center_y = center_y;
                                    if snap {
                                        let (cx, cy) = rai_engine_core::player_ui::text_input::hit_test::snap_player_ui_element_move(
                                            e.center_x,
                                            e.center_y,
                                            e.width,
                                            e.height,
                                            vw,
                                            vh,
                                        );
                                        e.center_x = cx;
                                        e.center_y = cy;
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        self.rebuild_player_ui_overlay_live();
        true
    }

    pub(crate) fn player_ui_mouse_up(
        &mut self,
        px: f32,
        py: f32,
        press_px: f32,
        press_py: f32,
    ) -> bool {
        if !self.player_ui_edit_active {
            return false;
        }

        let drag = self.player_ui_text_drag.clone();
        let was_drag = self.player_ui_text_drag.take().is_some();
        let dx = (px - press_px).abs();
        let dy = (py - press_py).abs();
        let is_click = dx < DRAG_THRESHOLD_PX && dy < DRAG_THRESHOLD_PX;

        if was_drag && !is_click {
            if let Some(PuTextDrag::ImageResize { id, .. }) = drag {
                self.commit_player_ui_image_display_aspect(id);
            }
            self.rebuild_player_ui_overlay();
            return true;
        }

        if !is_click {
            return true;
        }

        let ndc = self.pixel_to_ndc(px, py);
        let target = self
            .hit_test_top_hud(ndc)
            .or_else(|| self.player_ui_common_hit(ndc));
        if let Some(target) = target {
            match target {
                PlayerUiHitTarget::Image(id) => {
                    self.player_ui_selected_image_id = Some(id);
                    self.clear_player_ui_selection_except_image();
                    self.player_ui_last_text_click = None;
                    self.rebuild_player_ui_overlay();
                    return true;
                }
                PlayerUiHitTarget::Button(id) => {
                    self.player_ui_selected_button_id = Some(id);
                    self.clear_player_ui_selection_except_button();
                    self.player_ui_text_editing_id = None;
                    self.player_ui_last_text_click = None;
                    self.rebuild_player_ui_overlay();
                    return true;
                }
                PlayerUiHitTarget::Object(id) => {
                    self.player_ui_selected_object_id = Some(id);
                    self.clear_player_ui_selection_except_object();
                    self.player_ui_last_text_click = None;
                    self.rebuild_player_ui_overlay();
                    return true;
                }
                PlayerUiHitTarget::Text(id) => {
                    let now = Instant::now();
                    let double = self.player_ui_last_text_click.is_some_and(
                        |(last_id, t)| last_id == id && now.duration_since(t) <= DOUBLE_CLICK,
                    );
                    self.player_ui_last_text_click = Some((id, now));
                    self.player_ui_selected_text_id = Some(id);
                    self.clear_player_ui_selection_except_text();
                    if double && self.player_ui_begin_text_edit(id) {
                        log::info!("[player-ui] edición de texto: id={id}");
                    }
                    self.rebuild_player_ui_overlay();
                    return true;
                }
                // Elementos comunes: el click los selecciona (mismo criterio
                // que el resto de tipos); el arrastre ya quedó armado en el
                // down y fijado por la rama `was_drag` de arriba.
                PlayerUiHitTarget::TextInput(_)
                | PlayerUiHitTarget::Range(_)
                | PlayerUiHitTarget::Select(_)
                | PlayerUiHitTarget::Radio(_) => {
                    self.select_player_ui_common(target);
                    self.player_ui_last_text_click = None;
                    self.rebuild_player_ui_overlay();
                    return true;
                }
            }
        }

        self.player_ui_last_text_click = None;
        true
    }
    };
}
