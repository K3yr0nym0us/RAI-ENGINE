/// Sub-macro de `__rai_player_ui_text_drag!`: __rai_player_ui_text_drag_mouse_up.
///
/// No invocar directamente; lo compone la macro fachada.
#[doc(hidden)]
#[macro_export]
macro_rules! __rai_player_ui_text_drag_mouse_up {
    () => {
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
                        let double = self.player_ui_last_text_click.is_some_and(|(last_id, t)| {
                            last_id == id && now.duration_since(t) <= DOUBLE_CLICK
                        });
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
