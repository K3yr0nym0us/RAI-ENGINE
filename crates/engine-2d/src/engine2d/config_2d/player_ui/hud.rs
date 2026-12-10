//! Orquestación del overlay HUD (texto, botones, imágenes y objetos poligonales).

use crate::engine2d::engine::State;
use crate::engine2d::gizmo;

use super::button_render;
use super::image_render;
use super::text_render;

impl State {
    /// Clave `scope:screen_id` de la pantalla HUD activa (edición o play).
    pub fn player_ui_screen_key(&self) -> Option<String> {
        if self.player_ui_edit_active {
            let scope = self.player_ui_edit_scope.as_deref()?;
            let screen_id = self.player_ui_edit_screen_id.as_deref()?;
            return Some(format!("{scope}:{screen_id}"));
        }
        if self.preview_playing {
            let screen_id = self.player_ui_play_screen_id()?;
            return Some(format!("player:{screen_id}"));
        }
        None
    }

    pub fn player_ui_hud_visible(&self) -> bool {
        self.player_ui_edit_active
            || (self.preview_playing && self.player_ui_play_screen_id().is_some())
    }

    pub fn apply_player_ui_play_hud(&mut self, entering_play: bool) {
        if entering_play {
            if self.player_ui_play_screen_id().is_some() {
                self.rebuild_player_ui_overlay();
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
            self.player_ui_text_overlay_buffer = gizmo::build_from_vertices(&[]);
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
            if let Some(list) = self.player_ui_text_inputs.get_mut(&key) {
                for b in list.iter_mut() {
                    b.height = crate::engine2d::config_2d::player_ui::config::ndc_height_for_width(
                        b.width,
                        b.source_aspect,
                        vw,
                        vh,
                    );
                }
            }
            if let Some(list) = self.player_ui_ranges.get_mut(&key) {
                for b in list.iter_mut() {
                    b.height = crate::engine2d::config_2d::player_ui::config::ndc_height_for_width(
                        b.width,
                        b.source_aspect,
                        vw,
                        vh,
                    );
                }
            }
            if let Some(list) = self.player_ui_selects.get_mut(&key) {
                for b in list.iter_mut() {
                    b.height = crate::engine2d::config_2d::player_ui::config::ndc_height_for_width(
                        b.width,
                        b.source_aspect,
                        vw,
                        vh,
                    );
                }
            }
            // Los radios no se sincronizan por aspecto: su alto manda el
            // contenido (número de filas), ver `radio_group_height_ndc`.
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
        // Elementos comunes: se dibujan tras las capas estándar (sin
        // intercalar por z entre tipos; ver la nota en `common.rs`).
        let text_inputs = self
            .player_ui_text_inputs
            .get(&key)
            .cloned()
            .unwrap_or_default();
        let ranges = self.player_ui_ranges.get(&key).cloned().unwrap_or_default();
        let selects = self
            .player_ui_selects
            .get(&key)
            .cloned()
            .unwrap_or_default();
        let radios = self.player_ui_radios.get(&key).cloned().unwrap_or_default();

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
                super::hud_layers::HudLayerKind::Button => {
                    let btn = &buttons[layer.index];
                    if self.player_ui_edit_active || btn.visible {
                        let selected = if self.player_ui_edit_active {
                            self.player_ui_selected_button_id
                        } else {
                            None
                        };
                        button_render::append_button_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(btn),
                            selected,
                        );
                    }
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
        super::common_render::append_common_gizmo_verts(
            &mut verts,
            &text_inputs,
            &ranges,
            &selects,
            &radios,
            self.player_ui_edit_active,
            self.player_ui_selected_text_input_id,
            self.player_ui_selected_range_id,
            self.player_ui_selected_select_id,
            self.player_ui_selected_radio_id,
            None,
        );
        self.player_ui_text_overlay_buffer = gizmo::build_from_vertices(&verts);

        // Siempre reiniciar el atlas: el texto rasterizado se vuelve a empaquetar en cada
        // rebuild y, en preview en vivo, conservar el atlas lo llena rápidamente.
        self.player_ui_text_atlas.reset();
        self.player_ui_hud_texture_cache.clear();
        self.player_ui_text_cache.clear();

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
                        if self.player_ui_edit_active || btn.visible {
                            button_render::append_button_hud_glyphs(
                                &mut self.i18n,
                                std::slice::from_ref(btn),
                                &mut self.player_ui_text_atlas,
                                &mut self.player_ui_glyph_instances,
                                vw,
                                vh,
                                &mut self.player_ui_hud_texture_cache,
                                &mut self.player_ui_text_cache,
                            )
                        } else {
                            true
                        }
                    }
                    super::hud_layers::HudLayerKind::Image => {
                        let img = &images[layer.index];
                        image_render::append_image_hud_glyphs(
                            std::slice::from_ref(img),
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
            if !atlas_reset
                && !super::common_render::append_common_hud_glyphs(
                    &mut self.i18n,
                    &text_inputs,
                    &selects,
                    &radios,
                    &mut self.player_ui_text_atlas,
                    &mut self.player_ui_glyph_instances,
                    vw,
                    vh,
                    &mut self.player_ui_text_cache,
                    &mut self.player_ui_hud_texture_cache,
                    self.player_ui_edit_active,
                    None,
                )
            {
                atlas_reset = true;
            }
            if !atlas_reset {
                break 'rebuild;
            }
        }
    }
}
