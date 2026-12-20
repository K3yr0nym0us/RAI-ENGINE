/// Sub-macro de `__rai_player_ui_text_drag!`: __rai_player_ui_text_drag_mouse_move.
///
/// No invocar directamente; lo compone la macro fachada.
#[doc(hidden)]
#[macro_export]
macro_rules! __rai_player_ui_text_drag_mouse_move {
    () => {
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

    };
}
