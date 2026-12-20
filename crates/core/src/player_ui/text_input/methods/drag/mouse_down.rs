/// Sub-macro de `__rai_player_ui_text_drag!`: __rai_player_ui_text_drag_mouse_down.
///
/// No invocar directamente; lo compone la macro fachada.
#[doc(hidden)]
#[macro_export]
macro_rules! __rai_player_ui_text_drag_mouse_down {
    () => {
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
                        self.player_ui_text_boxes.get(&key).is_some_and(|boxes| {
                            rai_engine_core::player_ui::text_input::hit_test::hit_test_box(
                                boxes, edit_id, ndc,
                            )
                        })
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
                    if let Some(handle) = self.hit_test_text_handle(selected_id, ndc) {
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
                    if let Some(handle) = self.hit_test_image_handle(selected_id, ndc) {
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
                    if let Some(handle) = self.hit_test_button_handle(selected_id, ndc) {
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
                    if let Some(handle) = self.hit_test_life_bar_handle(selected_id, ndc) {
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
                            if let Some(start_vertices) =
                                self.player_ui_text_key().and_then(|key| {
                                    self.player_ui_objects.get(&key).and_then(|list| {
                                        list.iter().find(|o| o.id == id).map(|o| o.vertices.clone())
                                    })
                                })
                            {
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
                            found
                                .filter(|(_, locked)| !locked)
                                .map(|(center, _)| center)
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
    };
}
