/// Sub-macro de `__rai_player_ui_text_drag!`: __rai_player_ui_text_drag_hit_test.
///
/// No invocar directamente; lo compone la macro fachada.
#[doc(hidden)]
#[macro_export]
macro_rules! __rai_player_ui_text_drag_hit_test {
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

    };
}
