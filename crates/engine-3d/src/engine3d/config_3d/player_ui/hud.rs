//! Orquestación del overlay HUD (texto, botones, imágenes y objetos poligonales).

use crate::engine3d::engine::State;

use super::{button_render, image_render, text_render};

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
        self.player_ui_edit_active
            || (self.preview_playing
                && (self.player_ui_active_menu_screen_id.is_some()
                    || self.player_ui_play_screen_id().is_some()))
    }

    pub fn apply_player_ui_play_hud(&mut self, entering_play: bool) {
        if entering_play {
            if let Some(id) = self.player_ui_play_screen_id() {
                self.rebuild_player_ui_overlay();
                log::info!("[player-ui] HUD en play: pantalla {id}");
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
        let Some(key) = self.player_ui_screen_key() else {
            // Se reutiliza el buffer en vez de reasignarlo: al salir de play el frame
            // anterior puede seguir leyéndolo y su `Drop` destruiría un VkBuffer en uso.
            crate::engine3d::gizmo::write_triangles(
                &self.vulkan,
                &mut self.player_ui_text_overlay_buffer,
                &[],
            );
            self.player_ui_glyph_instances.clear();
            return;
        };

        let text_boxes = self
            .player_ui_text_boxes
            .get(&key)
            .cloned()
            .unwrap_or_default();
        let vw = self.size.width.max(1) as f32;
        let vh = self.size.height.max(1) as f32;

        // Solo normalizar proporción en rebuild completo; en vivo respetar width/height del drag
        // (p. ej. resize libre con Shift).
        if reset_atlas {
            if let Some(list) = self.player_ui_images.get_mut(&key) {
                for img in list.iter_mut() {
                    img.sync_height_for_viewport(vw, vh);
                }
            }
            if let Some(list) = self.player_ui_buttons.get_mut(&key) {
                for btn in list.iter_mut() {
                    btn.sync_height_for_viewport(vw, vh);
                }
            }
        }

        let images = self.player_ui_images.get(&key).cloned().unwrap_or_default();
        let buttons = self
            .player_ui_buttons
            .get(&key)
            .cloned()
            .unwrap_or_default();
        let objects = self
            .player_ui_objects
            .get(&key)
            .cloned()
            .unwrap_or_default();

        let mut verts = Vec::new();
        let draw_order =
            super::hud_layers::hud_draw_order(&text_boxes, &buttons, &images, &objects);
        for layer in &draw_order {
            match layer.kind {
                super::hud_layers::HudLayerKind::Object => {
                    let obj = &objects[layer.index];
                    let selected = if self.player_ui_edit_active {
                        self.player_ui_selected_object_id
                    } else {
                        None
                    };
                    super::object::append_object_gizmo_verts(
                        &mut verts,
                        std::slice::from_ref(obj),
                        selected,
                    );
                }
                super::hud_layers::HudLayerKind::Text if self.player_ui_edit_active => {
                    let b = &text_boxes[layer.index];
                    text_render::append_text_box_gizmo_verts(
                        &mut verts,
                        std::slice::from_ref(b),
                        self.player_ui_selected_text_id,
                        self.player_ui_text_editing_id,
                    );
                }
                super::hud_layers::HudLayerKind::Button if self.player_ui_edit_active => {
                    let btn = &buttons[layer.index];
                    button_render::append_button_gizmo_verts(
                        &mut verts,
                        std::slice::from_ref(btn),
                        self.player_ui_selected_button_id,
                    );
                }
                super::hud_layers::HudLayerKind::Image if self.player_ui_edit_active => {
                    let img = &images[layer.index];
                    image_render::append_image_gizmo_verts(
                        &mut verts,
                        std::slice::from_ref(img),
                        self.player_ui_selected_image_id,
                    );
                }
                _ => {}
            }
        }
        if self.player_ui_active_menu_screen_id.is_some()
            && let Some(focused) = self.player_ui_menu_focused_key.as_deref()
            && let Some(button) = buttons
                .iter()
                .find(|button| button.visible && button.key == focused)
        {
            button_render::append_button_hover_outline(&mut verts, button);
        }
        crate::engine3d::gizmo::write_triangles(
            &self.vulkan,
            &mut self.player_ui_text_overlay_buffer,
            &verts,
        );

        // Siempre reiniciar el atlas: el texto rasterizado se vuelve a empaquetar en cada
        // rebuild y, en preview en vivo, conservar el atlas lo llena rápidamente.
        self.player_ui_text_atlas.reset(&self.vulkan);
        self.player_ui_hud_texture_cache.clear();
        self.player_ui_text_cache.clear();
        self.interaction_prompt_cache.clear();
        self.interaction_key_box = None;

        'rebuild: for _ in 0..2 {
            self.player_ui_glyph_instances.clear();
            let mut atlas_reset = false;
            for layer in &draw_order {
                let ok = match layer.kind {
                    super::hud_layers::HudLayerKind::Text => {
                        let b = &text_boxes[layer.index];
                        text_render::append_text_glyphs(self, std::slice::from_ref(b))
                    }
                    super::hud_layers::HudLayerKind::Button => {
                        let btn = &buttons[layer.index];
                        button_render::append_button_hud_glyphs(
                            &mut self.i18n,
                            std::slice::from_ref(btn),
                            &self.vulkan,
                            &mut self.player_ui_text_atlas,
                            &mut self.player_ui_glyph_instances,
                            vw,
                            vh,
                            &mut self.player_ui_hud_texture_cache,
                            &mut self.player_ui_text_cache,
                        )
                    }
                    super::hud_layers::HudLayerKind::Image => {
                        let img = &images[layer.index];
                        image_render::append_image_hud_glyphs(
                            std::slice::from_ref(img),
                            &self.vulkan,
                            &mut self.player_ui_text_atlas,
                            &mut self.player_ui_glyph_instances,
                            vw,
                            vh,
                            &mut self.player_ui_hud_texture_cache,
                        );
                        true
                    }
                    super::hud_layers::HudLayerKind::Object => {
                        let obj = &objects[layer.index];
                        super::object::append_object_hud_glyphs(
                            std::slice::from_ref(obj),
                            &self.vulkan,
                            &mut self.player_ui_text_atlas,
                            &mut self.player_ui_glyph_instances,
                            vw,
                            vh,
                            &mut self.player_ui_hud_texture_cache,
                        );
                        true
                    }
                };
                if !ok {
                    atlas_reset = true;
                    break;
                }
            }
            if !atlas_reset {
                break 'rebuild;
            }
        }
    }

    /// Reconstruye el cursor de texto visible antes de grabar el frame.
    pub fn sync_player_ui_hud(&mut self) {
        if self.player_ui_caret_blink_visible()
            && let Some(edit_id) = self.player_ui_text_editing_id
        {
            text_render::rebuild_caret_buffer(self, edit_id);
        }
    }
}
