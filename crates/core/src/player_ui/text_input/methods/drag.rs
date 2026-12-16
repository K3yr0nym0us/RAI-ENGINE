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
            | Some(PuTextDrag::ButtonResize { handle, .. })
            | Some(PuTextDrag::LifeBarResize { handle, .. })
            | Some(PuTextDrag::GroupResize { handle, .. }) => return Some(*handle),
            _ => {}
        }
        // Con ≥2 marcas, las esquinas del bbox de grupo fijan el cursor de
        // resize (sin Ctrl: con Ctrl manda el toggle de marcas).
        if self.player_ui_effective_marked().len() > 1 {
            if self.player_ui_ctrl_active() {
                return None;
            }
            let ndc = self.pixel_to_ndc(px, py);
            return self.player_ui_group_bbox_rect().and_then(|bbox| {
                rai_engine_core::player_ui::text_input::hit_test::hit_test_handle_at_rect(
                    bbox, ndc,
                )
            });
        }
        // Resize individual por esquinas solo con exactamente una selección.
        if self.player_ui_effective_marked().len() != 1 {
            return None;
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
        if let Some(selected_id) = self.player_ui_selected_life_bar_id {
            if !self.player_ui_life_bar_locked(selected_id)
                && let Some(handle) = self.hit_test_life_bar_handle(selected_id, ndc)
            {
                return Some(handle);
            }
        }
        None
    }

    /// Elemento común bajo un punto en edición (text input/range/select/
    /// radio): el hit-test estándar no los cubre, así que van por su propia
    /// consulta; `player_ui_edit_hit` lo compara por `(z_index, id)` con
    /// las capas estándar y las barras de vida.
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

    /// `(z_index, id)` de un objetivo ya resuelto por hit-test, para decidir
    /// entre capas estándar y barras de vida por orden de dibujo (el mismo
    /// criterio `(z, id)` de `hud_draw_order`). Sin lista/clave: mínimo.
    fn player_ui_hit_z(
        &self,
        target: rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget,
    ) -> (i32, u32) {
        use rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget as Hit;
        let id = match target {
            Hit::Text(id)
            | Hit::Button(id)
            | Hit::Image(id)
            | Hit::Object(id)
            | Hit::TextInput(id)
            | Hit::Range(id)
            | Hit::Select(id)
            | Hit::Radio(id)
            | Hit::LifeBar(id) => id,
        };
        let Some(key) = self.player_ui_text_key() else {
            return (i32::MIN, id);
        };
        let z = match target {
            Hit::Text(_) => self
                .player_ui_text_boxes
                .get(&key)
                .and_then(|list| list.iter().find(|e| e.id == id))
                .map(|e| e.z_index),
            Hit::Button(_) => self
                .player_ui_buttons
                .get(&key)
                .and_then(|list| list.iter().find(|e| e.id == id))
                .map(|e| e.z_index),
            Hit::Image(_) => self
                .player_ui_images
                .get(&key)
                .and_then(|list| list.iter().find(|e| e.id == id))
                .map(|e| e.z_index),
            Hit::Object(_) => self
                .player_ui_objects
                .get(&key)
                .and_then(|list| list.iter().find(|e| e.id == id))
                .map(|e| e.z_index),
            Hit::LifeBar(_) => self
                .player_ui_life_bars
                .get(&key)
                .and_then(|list| list.iter().find(|e| e.id == id))
                .map(|e| e.z_index),
            Hit::TextInput(_) => self
                .player_ui_text_inputs
                .get(&key)
                .and_then(|list| list.iter().find(|e| e.id == id))
                .map(|e| e.z_index),
            Hit::Range(_) => self
                .player_ui_ranges
                .get(&key)
                .and_then(|list| list.iter().find(|e| e.id == id))
                .map(|e| e.z_index),
            Hit::Select(_) => self
                .player_ui_selects
                .get(&key)
                .and_then(|list| list.iter().find(|e| e.id == id))
                .map(|e| e.z_index),
            Hit::Radio(_) => self
                .player_ui_radios
                .get(&key)
                .and_then(|list| list.iter().find(|e| e.id == id))
                .map(|e| e.z_index),
        };
        (z.unwrap_or(i32::MIN), id)
    }

    /// Elemento HUD bajo un punto en edición: capas estándar, barras de
    /// vida y elementos comunes compiten por `(z_index, id)` — el mismo
    /// criterio con el que se pintan (`hud_draw_order_all`), así lo visible
    /// encima captura el clic. Solo consulta; no toca selección ni drag.
    fn player_ui_edit_hit(
        &self,
        ndc: [f32; 2],
    ) -> Option<rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget> {
        let std_target = self.hit_test_top_hud(ndc);
        let life_target = self.player_ui_text_key().and_then(|key| {
            let bars = self
                .player_ui_life_bars
                .get(&key)
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            rai_engine_core::player_ui::text_input::hit_test::hit_test_life_top(bars, ndc)
        });
        let common_target = self.player_ui_common_hit(ndc);
        // El orden de comparación espeja el desempate exacto `(z, id)` del
        // orden de dibujo (inserción estándar → comunes → vida): a igualdad
        // total gana el tipo insertado más tarde en `hud_draw_order_all`.
        let mut winner = std_target;
        for candidate in [common_target, life_target] {
            if let Some(candidate) = candidate {
                let beats = match winner {
                    Some(current) => self.player_ui_hit_z(candidate) >= self.player_ui_hit_z(current),
                    None => true,
                };
                if beats {
                    winner = Some(candidate);
                }
            }
        }
        winner
    }

    /// Centro, tamaño y vértices iniciales de un elemento HUD (punto de
    /// partida del drag de grupo). Para objetos el «centro» es el centroide
    /// de sus vértices y el tamaño su caja envolvente.
    fn player_ui_element_start(
        &self,
        target: PlayerUiHitTarget,
    ) -> Option<([f32; 2], f32, f32, Vec<[f32; 2]>)> {
        let key = self.player_ui_text_key()?;
        match target {
            PlayerUiHitTarget::Text(id) => self
                .player_ui_text_boxes
                .get(&key)
                .and_then(|list| list.iter().find(|e| e.id == id))
                .map(|e| ([e.center_x, e.center_y], e.width, e.height, Vec::new())),
            PlayerUiHitTarget::Button(id) => self
                .player_ui_buttons
                .get(&key)
                .and_then(|list| list.iter().find(|e| e.id == id))
                .map(|e| ([e.center_x, e.center_y], e.width, e.height, Vec::new())),
            PlayerUiHitTarget::Image(id) => self
                .player_ui_images
                .get(&key)
                .and_then(|list| list.iter().find(|e| e.id == id))
                .map(|e| ([e.center_x, e.center_y], e.width, e.height, Vec::new())),
            PlayerUiHitTarget::LifeBar(id) => self
                .player_ui_life_bars
                .get(&key)
                .and_then(|list| list.iter().find(|e| e.id == id))
                .map(|e| ([e.center_x, e.center_y], e.width, e.height, Vec::new())),
            PlayerUiHitTarget::TextInput(id) => self
                .player_ui_text_inputs
                .get(&key)
                .and_then(|list| list.iter().find(|e| e.id == id))
                .map(|e| ([e.center_x, e.center_y], e.width, e.height, Vec::new())),
            PlayerUiHitTarget::Range(id) => self
                .player_ui_ranges
                .get(&key)
                .and_then(|list| list.iter().find(|e| e.id == id))
                .map(|e| ([e.center_x, e.center_y], e.width, e.height, Vec::new())),
            PlayerUiHitTarget::Select(id) => self
                .player_ui_selects
                .get(&key)
                .and_then(|list| list.iter().find(|e| e.id == id))
                .map(|e| ([e.center_x, e.center_y], e.width, e.height, Vec::new())),
            PlayerUiHitTarget::Radio(id) => self
                .player_ui_radios
                .get(&key)
                .and_then(|list| list.iter().find(|e| e.id == id))
                .map(|e| ([e.center_x, e.center_y], e.width, e.height, Vec::new())),
            PlayerUiHitTarget::Object(id) => self
                .player_ui_objects
                .get(&key)
                .and_then(|list| list.iter().find(|e| e.id == id))
                .map(|e| {
                    let center =
                        rai_engine_core::player_ui::geometry::polygon_centroid(&e.vertices);
                    let (mut min_x, mut min_y) = (f32::MAX, f32::MAX);
                    let (mut max_x, mut max_y) = (f32::MIN, f32::MIN);
                    for v in &e.vertices {
                        min_x = min_x.min(v[0]);
                        min_y = min_y.min(v[1]);
                        max_x = max_x.max(v[0]);
                        max_y = max_y.max(v[1]);
                    }
                    (
                        center,
                        (max_x - min_x).max(0.0),
                        (max_y - min_y).max(0.0),
                        e.vertices.clone(),
                    )
                }),
        }
    }

    /// Foto inicial de los miembros del drag de grupo: los marcados que
    /// existen y no están bloqueados, en el orden de las marcas.
    fn player_ui_group_members(
        &self,
        marked: &[PlayerUiHitTarget],
    ) -> Vec<rai_engine_core::player_ui::text_input::types::PlayerUiGroupMemberStart> {
        marked
            .iter()
            .filter_map(|target| {
                if self.player_ui_target_locked(*target) {
                    return None;
                }
                self.player_ui_element_start(*target)
                    .map(|(start_center, start_width, start_height, start_vertices)| {
                        rai_engine_core::player_ui::text_input::types::PlayerUiGroupMemberStart {
                            target: *target,
                            start_center,
                            start_width,
                            start_height,
                            start_vertices,
                        }
                    })
            })
            .collect()
    }

    /// Bbox envolvente de la selección efectiva con ≥2 marcas (gizmo de
    /// grupo del editor): unión de los rects autorados de los marcados que
    /// existen (para objetos, la caja de sus vértices). `None` con menos
    /// de 2 (la selección única usa su propio gizmo).
    pub(crate) fn player_ui_group_bbox_rect(
        &self,
    ) -> Option<rai_engine_core::player_ui::config::UiHudRect> {
        let marked = self.player_ui_effective_marked();
        if marked.len() < 2 {
            return None;
        }
        let rects: Vec<rai_engine_core::player_ui::config::UiHudRect> = marked
            .iter()
            .filter_map(|target| {
                self.player_ui_element_start(*target)
                    .map(|(center, width, height, _)| {
                        rai_engine_core::player_ui::config::UiHudRect {
                            center_x: center[0],
                            center_y: center[1],
                            width,
                            height,
                        }
                    })
            })
            .collect();
        if rects.len() < 2 {
            return None;
        }
        rai_engine_core::player_ui::text_input::hit_test::union_bbox(&rects)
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
        self.player_ui_edit_hit(ndc)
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
            rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget::LifeBar(id) => {
                ("life_bar", id)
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

        // Modificadores y marcas (Ctrl alterna marcas; el resize por
        // esquinas solo existe con exactamente una selección efectiva).
        let ctrl_active = self.player_ui_ctrl_active();
        let effective_marked = self.player_ui_effective_marked();
        let single_selection = effective_marked.len() == 1;
        let resize_allowed = single_selection && !ctrl_active;

        if let Some(selected_id) = self.player_ui_selected_text_id {
            if resize_allowed && !self.player_ui_text_locked(selected_id) {
                if let Some(handle) = self.hit_test_text_handle( selected_id, ndc) {
                if let Some(start_box) = self.player_ui_text_key().and_then(|key| {
                    self.player_ui_text_boxes
                        .get(&key)
                        .and_then(|boxes| Self::find_box_by_id(boxes, selected_id).cloned())
                }) {
                    self.player_ui_mark_only(PlayerUiHitTarget::Text(selected_id));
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
            if resize_allowed && !self.player_ui_image_locked(selected_id) {
                if let Some(handle) = self.hit_test_image_handle( selected_id, ndc) {
                if let Some(start_image) = self.player_ui_text_key().and_then(|key| {
                    self.player_ui_images
                        .get(&key)
                        .and_then(|list| list.iter().find(|i| i.id == selected_id).cloned())
                }) {
                    self.player_ui_mark_only(PlayerUiHitTarget::Image(selected_id));
                    self.player_ui_text_editing_id = None;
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
            if resize_allowed && !self.player_ui_button_locked(selected_id) {
                if let Some(handle) = self.hit_test_button_handle( selected_id, ndc) {
                let resize_start = self.player_ui_text_key().and_then(|key| {
                    self.player_ui_buttons
                        .get(&key)
                        .and_then(|list| list.iter().find(|b| b.id == selected_id))
                        .map(|btn| (btn.ui_hud_rect(), btn.source_aspect))
                });
                if let Some((start_rect, source_aspect)) = resize_start {
                    self.player_ui_mark_only(PlayerUiHitTarget::Button(selected_id));
                    self.player_ui_text_editing_id = None;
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

        if let Some(selected_id) = self.player_ui_selected_life_bar_id {
            if resize_allowed && !self.player_ui_life_bar_locked(selected_id) {
                if let Some(handle) = self.hit_test_life_bar_handle( selected_id, ndc) {
                let resize_start = self.player_ui_text_key().and_then(|key| {
                    self.player_ui_life_bars
                        .get(&key)
                        .and_then(|list| list.iter().find(|b| b.id == selected_id))
                        .map(|b| (b.ui_hud_rect(), b.source_aspect))
                });
                if let Some((start_rect, source_aspect)) = resize_start {
                    self.player_ui_mark_only(PlayerUiHitTarget::LifeBar(selected_id));
                    self.player_ui_text_editing_id = None;
                    self.push_undo_player_ui_hud();
                    self.player_ui_text_drag = Some(PuTextDrag::LifeBarResize {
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

        // Gizmo de grupo (≥2 marcas): bbox envolvente de la selección. Las
        // esquinas de resize tienen prioridad sobre el hit-test de
        // elementos (sin Ctrl; con Ctrl manda el toggle de marcas).
        let group_bbox = if effective_marked.len() > 1 {
            self.player_ui_group_bbox_rect()
        } else {
            None
        };
        if !ctrl_active
            && let Some(bbox) = group_bbox
            && let Some(handle) =
                rai_engine_core::player_ui::text_input::hit_test::hit_test_handle_at_rect(
                    bbox, ndc,
                )
        {
            let members = self.player_ui_group_members(&effective_marked);
            if members.len() > 1 {
                self.push_undo_player_ui_hud();
                self.player_ui_text_drag = Some(PuTextDrag::GroupResize {
                    handle,
                    start_mouse: ndc,
                    start_bbox: bbox,
                    members,
                });
                self.player_ui_text_editing_id = None;
                self.rebuild_player_ui_overlay();
                return true;
            }
        }

        let target = self.player_ui_edit_hit(ndc);
        if let Some(target) = target {
            // Ctrl+click: alterna la marca de este elemento (fuente física
            // en Windows) sin borrar las demás y sin armar arrastre: el
            // gesto es solo marcar/desmarcar. Los bloqueados nunca capturan
            // el hit-test, pero se rechequea por seguridad.
            if ctrl_active {
                if !self.player_ui_target_locked(target) {
                    self.player_ui_toggle_mark(target);
                }
                self.player_ui_text_editing_id = None;
                self.player_ui_text_drag = Some(PuTextDrag::MarkOnly);
                self.rebuild_player_ui_overlay();
                return true;
            }
            // Click sin Ctrl sobre un elemento marcado con más de uno
            // marcado: drag de grupo (una sola entrada de undo). Si al
            // filtrar bloqueados/inexistentes queda menos de 2 (o el líder
            // no se puede fotografiar), cae al drag simple de abajo.
            if effective_marked.len() > 1
                && effective_marked.contains(&target)
                && !self.player_ui_target_locked(target)
            {
                let members = self.player_ui_group_members(&effective_marked);
                if members.len() > 1
                    && let Some((leader_center, leader_w, leader_h, _)) =
                        self.player_ui_element_start(target)
                {
                    self.push_undo_player_ui_hud();
                    self.player_ui_text_drag = Some(PuTextDrag::GroupMove {
                        leader: target,
                        start_mouse: ndc,
                        leader_start_center: leader_center,
                        leader_width: leader_w,
                        leader_height: leader_h,
                        leader_is_object: matches!(target, PlayerUiHitTarget::Object(_)),
                        members,
                    });
                    self.player_ui_text_editing_id = None;
                    self.rebuild_player_ui_overlay();
                    return true;
                }
            }
            match target {
                PlayerUiHitTarget::Image(id) => {
                    self.player_ui_mark_only(PlayerUiHitTarget::Image(id));
                    self.player_ui_text_editing_id = None;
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
                    self.player_ui_mark_only(PlayerUiHitTarget::Button(id));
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
                    self.player_ui_mark_only(PlayerUiHitTarget::Object(id));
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
                    self.player_ui_mark_only(PlayerUiHitTarget::Text(id));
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
                PlayerUiHitTarget::LifeBar(id) => {
                    self.player_ui_mark_only(PlayerUiHitTarget::LifeBar(id));
                    if !self.player_ui_life_bar_locked(id) {
                        let start_center = self
                            .player_ui_text_key()
                            .and_then(|key| {
                                self.player_ui_life_bars.get(&key).and_then(|list| {
                                    list.iter()
                                        .find(|b| b.id == id)
                                        .map(|b| [b.center_x, b.center_y])
                                })
                            })
                            .unwrap_or([0.0, 0.0]);
                        self.push_undo_player_ui_hud();
                        self.player_ui_text_drag = Some(PuTextDrag::LifeBarMove {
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
                    self.player_ui_mark_only(target);
                    self.player_ui_text_editing_id = None;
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

        // Vacío dentro del bbox de grupo: sin Ctrl arrastra todo el grupo
        // (líder virtual = el bbox, snap como rect); con Ctrl no hay
        // elemento que alternar y la selección se conserva.
        if let Some(bbox) = group_bbox
            && rai_engine_core::player_ui::text_input::hit_test::point_in_bbox(ndc, bbox)
        {
            if ctrl_active {
                self.player_ui_text_drag = Some(PuTextDrag::MarkOnly);
                self.rebuild_player_ui_overlay();
                return true;
            }
            let members = self.player_ui_group_members(&effective_marked);
            if members.len() > 1 {
                self.push_undo_player_ui_hud();
                self.player_ui_text_drag = Some(PuTextDrag::GroupMove {
                    leader: effective_marked[0],
                    start_mouse: ndc,
                    leader_start_center: [bbox.center_x, bbox.center_y],
                    leader_width: bbox.width,
                    leader_height: bbox.height,
                    leader_is_object: false,
                    members,
                });
                self.player_ui_text_editing_id = None;
                self.rebuild_player_ui_overlay();
                return true;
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
        // `pixel_to_ndc` already returns authored space; all geometry
        // logic below (resize, snap steps, aspect updates) therefore
        // works against the reference dimensions, not the live size.
        let ndc = self.pixel_to_ndc(px, py);
        let vw = rai_engine_core::player_ui::HUD_REFERENCE_WIDTH_PX;
        let vh = rai_engine_core::player_ui::HUD_REFERENCE_HEIGHT_PX;
        let shift = self.player_ui_shift_active();
        // Snap con Shift (fuente física en Windows vía VK_SHIFT); Ctrl ya
        // no ajusta en ningún drag, individual ni de grupo.
        let snap = self.player_ui_snap_active();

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
            PuTextDrag::LifeBarMove {
                id,
                start_mouse,
                start_center,
            } => {
                let dx = ndc[0] - start_mouse[0];
                let dy = ndc[1] - start_mouse[1];
                if let Some(bars) = self.player_ui_life_bars_mut() {
                    if let Some(b) = bars.iter_mut().find(|b| b.id == id) {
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
            PuTextDrag::LifeBarResize {
                id,
                handle,
                start_mouse,
                start_rect,
                ..
            } => {
                if let Some(bars) = self.player_ui_life_bars_mut() {
                    if let Some(b) = bars.iter_mut().find(|b| b.id == id) {
                        let mut rect = start_rect;
                        // Sin bloqueo de aspecto (como la caja de texto): la
                        // barra se ensancha/estrecha por cada eje.
                        apply_resize_free(
                            &mut rect,
                            start_rect,
                            handle,
                            start_mouse,
                            ndc,
                            MIN_BOX_W,
                            MIN_BOX_H,
                        );
                        b.center_x = rect.center_x;
                        b.center_y = rect.center_y;
                        b.width = rect.width;
                        b.height = rect.height;
                        // Physical aspect of the authored rect just shaped
                        // (vw/vh are the reference dims in this space) so
                        // rendering preserves exactly this shape.
                        b.source_aspect =
                            rai_engine_core::player_ui::source_aspect_from_ndc_rect(
                                rect.width, rect.height, vw, vh,
                            );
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
                        // Free resize: the stored aspect follows the authored
                        // rect just shaped (vw/vh are the reference dims).
                        b.source_aspect =
                            rai_engine_core::player_ui::source_aspect_from_ndc_rect(
                                b.width, b.height, vw, vh,
                            );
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
            PuTextDrag::MarkOnly => {
                // Ctrl+click ya alternó la marca en el down: sin movimiento.
            }
            PuTextDrag::GroupMove {
                leader: _,
                start_mouse,
                leader_start_center,
                leader_width,
                leader_height,
                leader_is_object,
                members,
            } => {
                // Delta del líder (con snap con Shift solo sobre él); el
                // mismo delta mueve a todos los miembros marcados.
                let eff = rai_engine_core::player_ui::text_input::hit_test::group_drag_delta(
                    leader_start_center,
                    leader_width,
                    leader_height,
                    leader_is_object,
                    start_mouse,
                    ndc,
                    vw,
                    vh,
                    snap,
                );
                for member in &members {
                    match member.target {
                        PlayerUiHitTarget::Text(id) => {
                            if let Some(boxes) = self.player_ui_boxes_mut() {
                                if let Some(b) = Self::find_box_by_id_mut(boxes, id) {
                                    b.center_x = member.start_center[0] + eff[0];
                                    b.center_y = member.start_center[1] + eff[1];
                                }
                            }
                        }
                        PlayerUiHitTarget::Button(id) => {
                            if let Some(buttons) = self.player_ui_buttons_mut() {
                                if let Some(b) = buttons.iter_mut().find(|b| b.id == id) {
                                    b.center_x = member.start_center[0] + eff[0];
                                    b.center_y = member.start_center[1] + eff[1];
                                }
                            }
                        }
                        PlayerUiHitTarget::Image(id) => {
                            if let Some(images) = self.player_ui_images_mut() {
                                if let Some(img) = images.iter_mut().find(|i| i.id == id) {
                                    img.center_x = member.start_center[0] + eff[0];
                                    img.center_y = member.start_center[1] + eff[1];
                                }
                            }
                        }
                        PlayerUiHitTarget::LifeBar(id) => {
                            if let Some(bars) = self.player_ui_life_bars_mut() {
                                if let Some(b) = bars.iter_mut().find(|b| b.id == id) {
                                    b.center_x = member.start_center[0] + eff[0];
                                    b.center_y = member.start_center[1] + eff[1];
                                }
                            }
                        }
                        PlayerUiHitTarget::Object(id) => {
                            if let Some(objects) = self.player_ui_objects_mut() {
                                if let Some(obj) = objects.iter_mut().find(|o| o.id == id) {
                                    obj.vertices = member
                                        .start_vertices
                                        .iter()
                                        .map(|v| [v[0] + eff[0], v[1] + eff[1]])
                                        .collect();
                                }
                            }
                        }
                        PlayerUiHitTarget::TextInput(id) => {
                            if let Some(key) = self.player_ui_text_key() {
                                if let Some(list) = self.player_ui_text_inputs.get_mut(&key) {
                                    if let Some(e) = list.iter_mut().find(|e| e.id == id) {
                                        e.center_x = member.start_center[0] + eff[0];
                                        e.center_y = member.start_center[1] + eff[1];
                                    }
                                }
                            }
                        }
                        PlayerUiHitTarget::Range(id) => {
                            if let Some(key) = self.player_ui_text_key() {
                                if let Some(list) = self.player_ui_ranges.get_mut(&key) {
                                    if let Some(e) = list.iter_mut().find(|e| e.id == id) {
                                        e.center_x = member.start_center[0] + eff[0];
                                        e.center_y = member.start_center[1] + eff[1];
                                    }
                                }
                            }
                        }
                        PlayerUiHitTarget::Select(id) => {
                            if let Some(key) = self.player_ui_text_key() {
                                if let Some(list) = self.player_ui_selects.get_mut(&key) {
                                    if let Some(e) = list.iter_mut().find(|e| e.id == id) {
                                        e.center_x = member.start_center[0] + eff[0];
                                        e.center_y = member.start_center[1] + eff[1];
                                    }
                                }
                            }
                        }
                        PlayerUiHitTarget::Radio(id) => {
                            if let Some(key) = self.player_ui_text_key() {
                                if let Some(list) = self.player_ui_radios.get_mut(&key) {
                                    if let Some(e) = list.iter_mut().find(|e| e.id == id) {
                                        e.center_x = member.start_center[0] + eff[0];
                                        e.center_y = member.start_center[1] + eff[1];
                                    }
                                }
                            }
                        }
                    }
                }
            }
            PuTextDrag::GroupResize {
                handle,
                start_mouse,
                start_bbox,
                members,
            } => {
                // Escala del grupo desde la esquina opuesta (ancla): cada
                // miembro escala posición y tamaño (clamp de mínimos por
                // elemento) y el `source_aspect` guardado sigue al rect
                // resultante, como en el resize libre individual.
                let (anchor, scale) =
                    rai_engine_core::player_ui::text_input::hit_test::group_resize_transform(
                        start_bbox,
                        handle,
                        start_mouse,
                        ndc,
                    );
                for member in &members {
                    let (center, size) =
                        rai_engine_core::player_ui::text_input::hit_test::scaled_group_member(
                            member.start_center,
                            [member.start_width, member.start_height],
                            anchor,
                            scale,
                        );
                    let aspect =
                        |w: f32, h: f32| {
                            rai_engine_core::player_ui::source_aspect_from_ndc_rect(
                                w, h, vw, vh,
                            )
                        };
                    match member.target {
                        PlayerUiHitTarget::Text(id) => {
                            if let Some(boxes) = self.player_ui_boxes_mut() {
                                if let Some(b) = Self::find_box_by_id_mut(boxes, id) {
                                    b.center_x = center[0];
                                    b.center_y = center[1];
                                    b.width = size[0];
                                    b.height = size[1];
                                    b.source_aspect = aspect(size[0], size[1]);
                                }
                            }
                        }
                        PlayerUiHitTarget::Button(id) => {
                            if let Some(buttons) = self.player_ui_buttons_mut() {
                                if let Some(b) = buttons.iter_mut().find(|b| b.id == id) {
                                    b.center_x = center[0];
                                    b.center_y = center[1];
                                    b.width = size[0];
                                    b.height = size[1];
                                    b.source_aspect = aspect(size[0], size[1]);
                                }
                            }
                        }
                        PlayerUiHitTarget::Image(id) => {
                            if let Some(images) = self.player_ui_images_mut() {
                                if let Some(img) = images.iter_mut().find(|i| i.id == id) {
                                    img.center_x = center[0];
                                    img.center_y = center[1];
                                    img.width = size[0];
                                    img.height = size[1];
                                    img.source_aspect = aspect(size[0], size[1]);
                                }
                            }
                        }
                        PlayerUiHitTarget::LifeBar(id) => {
                            if let Some(bars) = self.player_ui_life_bars_mut() {
                                if let Some(b) = bars.iter_mut().find(|b| b.id == id) {
                                    b.center_x = center[0];
                                    b.center_y = center[1];
                                    b.width = size[0];
                                    b.height = size[1];
                                    b.source_aspect = aspect(size[0], size[1]);
                                }
                            }
                        }
                        PlayerUiHitTarget::Object(id) => {
                            if let Some(objects) = self.player_ui_objects_mut() {
                                if let Some(obj) = objects.iter_mut().find(|o| o.id == id) {
                                    obj.vertices = member
                                        .start_vertices
                                        .iter()
                                        .map(|v| {
                                            [
                                                anchor[0] + (v[0] - anchor[0]) * scale[0],
                                                anchor[1] + (v[1] - anchor[1]) * scale[1],
                                            ]
                                        })
                                        .collect();
                                    obj.source_aspect =
                                        rai_engine_core::player_ui::source_aspect_from_vertices(
                                            &obj.vertices, vw, vh,
                                        );
                                }
                            }
                        }
                        PlayerUiHitTarget::TextInput(id) => {
                            if let Some(key) = self.player_ui_text_key() {
                                if let Some(list) = self.player_ui_text_inputs.get_mut(&key) {
                                    if let Some(e) = list.iter_mut().find(|e| e.id == id) {
                                        e.center_x = center[0];
                                        e.center_y = center[1];
                                        e.width = size[0];
                                        e.height = size[1];
                                        e.source_aspect = aspect(size[0], size[1]);
                                    }
                                }
                            }
                        }
                        PlayerUiHitTarget::Range(id) => {
                            if let Some(key) = self.player_ui_text_key() {
                                if let Some(list) = self.player_ui_ranges.get_mut(&key) {
                                    if let Some(e) = list.iter_mut().find(|e| e.id == id) {
                                        e.center_x = center[0];
                                        e.center_y = center[1];
                                        e.width = size[0];
                                        e.height = size[1];
                                        e.source_aspect = aspect(size[0], size[1]);
                                    }
                                }
                            }
                        }
                        PlayerUiHitTarget::Select(id) => {
                            if let Some(key) = self.player_ui_text_key() {
                                if let Some(list) = self.player_ui_selects.get_mut(&key) {
                                    if let Some(e) = list.iter_mut().find(|e| e.id == id) {
                                        e.center_x = center[0];
                                        e.center_y = center[1];
                                        e.width = size[0];
                                        e.height = size[1];
                                        e.source_aspect = aspect(size[0], size[1]);
                                    }
                                }
                            }
                        }
                        PlayerUiHitTarget::Radio(id) => {
                            if let Some(key) = self.player_ui_text_key() {
                                if let Some(list) = self.player_ui_radios.get_mut(&key) {
                                    if let Some(e) = list.iter_mut().find(|e| e.id == id) {
                                        e.center_x = center[0];
                                        e.center_y = center[1];
                                        e.width = size[0];
                                        e.height = size[1];
                                        e.source_aspect = aspect(size[0], size[1]);
                                    }
                                }
                            }
                        }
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

        // Ctrl+click: la marca ya se alternó en el down; el release no debe
        // re-seleccionar en simple (borraría el resto de marcas).
        if matches!(drag, Some(PuTextDrag::MarkOnly)) {
            self.rebuild_player_ui_overlay();
            return true;
        }

        // Gesto de grupo (mover/redimensionar): al soltar, la selección
        // múltiple se conserva tal cual (ni click sin arrastre colapsa a
        // simple). La única entrada de undo ya se apiló al pulsar.
        if matches!(
            drag,
            Some(PuTextDrag::GroupMove { .. }) | Some(PuTextDrag::GroupResize { .. })
        ) {
            self.rebuild_player_ui_overlay();
            return true;
        }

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
        let target = self.player_ui_edit_hit(ndc);
        if let Some(target) = target {
            match target {
                PlayerUiHitTarget::Image(id) => {
                    self.player_ui_mark_only(PlayerUiHitTarget::Image(id));
                    self.player_ui_text_editing_id = None;
                    self.player_ui_last_text_click = None;
                    self.rebuild_player_ui_overlay();
                    return true;
                }
                PlayerUiHitTarget::Button(id) => {
                    self.player_ui_mark_only(PlayerUiHitTarget::Button(id));
                    self.player_ui_text_editing_id = None;
                    self.player_ui_last_text_click = None;
                    self.rebuild_player_ui_overlay();
                    return true;
                }
                PlayerUiHitTarget::Object(id) => {
                    self.player_ui_mark_only(PlayerUiHitTarget::Object(id));
                    self.player_ui_text_editing_id = None;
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
                    self.player_ui_mark_only(PlayerUiHitTarget::Text(id));
                    if double && self.player_ui_begin_text_edit(id) {
                        log::info!("[player-ui] edición de texto: id={id}");
                    }
                    self.rebuild_player_ui_overlay();
                    return true;
                }
                PlayerUiHitTarget::LifeBar(id) => {
                    self.player_ui_mark_only(PlayerUiHitTarget::LifeBar(id));
                    self.player_ui_text_editing_id = None;
                    self.player_ui_last_text_click = None;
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
                    self.player_ui_mark_only(target);
                    self.player_ui_text_editing_id = None;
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
