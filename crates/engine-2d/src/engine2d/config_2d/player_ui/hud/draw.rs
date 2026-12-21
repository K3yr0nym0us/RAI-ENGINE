use crate::engine2d::engine::State;
use crate::engine2d::gizmo;

use rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget as HitTarget;

use super::super::button_render;
use super::super::image_render;
use super::super::text_render;
use super::types::{HudScreenLayerData, PreparedHudDraw};

impl State {
    pub(super) fn draw_player_ui_hud_layers(&mut self, prepared: PreparedHudDraw) {
        let PreparedHudDraw {
            layers,
            vw,
            vh,
            fx,
            fy,
            edit_active,
            show_common_layers,
        } = prepared;
        // Selección efectiva de edición: marcas múltiples (Ctrl+click) o, si
        // no las hay, la selección única heredada. Los discos de resize solo
        // se dibujan con exactamente una selección.
        let effective_marked: Vec<HitTarget> = if edit_active {
            self.player_ui_effective_marked()
        } else {
            Vec::new()
        };
        let show_handles = effective_marked.len() == 1;
        let marked_text_inputs: Vec<u32> = effective_marked
            .iter()
            .filter_map(|t| match t {
                HitTarget::TextInput(id) => Some(*id),
                _ => None,
            })
            .collect();
        let marked_ranges: Vec<u32> = effective_marked
            .iter()
            .filter_map(|t| match t {
                HitTarget::Range(id) => Some(*id),
                _ => None,
            })
            .collect();
        let marked_selects: Vec<u32> = effective_marked
            .iter()
            .filter_map(|t| match t {
                HitTarget::Select(id) => Some(*id),
                _ => None,
            })
            .collect();
        let marked_radios: Vec<u32> = effective_marked
            .iter()
            .filter_map(|t| match t {
                HitTarget::Radio(id) => Some(*id),
                _ => None,
            })
            .collect();
        let marked_life_bars: Vec<u32> = effective_marked
            .iter()
            .filter_map(|t| match t {
                HitTarget::LifeBar(id) => Some(*id),
                _ => None,
            })
            .collect();

        // Foco/flash de teclado del menú: solo para la capa de menú (y la de
        // edición, como hasta ahora); la del jugador se dibuja sin ellos.
        let menu_focused_key = self.player_ui_menu_focused_key.clone();
        let menu_pressed_key = self.player_ui_menu_pressed_key.clone();
        let layer_focus = |layer: &HudScreenLayerData| {
            if layer.is_menu_layer || edit_active {
                (menu_focused_key.as_deref(), menu_pressed_key.as_deref())
            } else {
                (None, None)
            }
        };

        self.sync_life_bar_readback();

        let mut verts = Vec::new();
        for layer in &layers {
            let (layer_focused_key, layer_pressed_key) = layer_focus(layer);
            // Elementos comunes por capa: en edición se ven con su estado
            // guardado; en play solo cuando hay un menú abierto, también los
            // de la pantalla del jugador (debajo del menú, sin interacción:
            // el foco/arrastre de `common_play` solo busca en el menú).
            let show_common = show_common_layers;
            let open_select_id = if layer.is_menu_layer {
                self.player_ui_open_select_id
            } else {
                None
            };
            for layer_ref in &layer.draw_order {
                match layer_ref.kind {
                    super::super::hud_layers::HudLayerKind::Object => {
                        let obj = &layer.objects[layer_ref.index];
                        let selected = if effective_marked.contains(&HitTarget::Object(obj.id)) {
                            Some(obj.id)
                        } else {
                            None
                        };
                        super::super::object::append_object_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(obj),
                            selected,
                        );
                    }
                    super::super::hud_layers::HudLayerKind::Text if edit_active => {
                        let b = &layer.text_boxes[layer_ref.index];
                        let selected = if effective_marked.contains(&HitTarget::Text(b.id)) {
                            Some(b.id)
                        } else {
                            None
                        };
                        text_render::append_text_box_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(b),
                            selected,
                            self.player_ui_text_editing_id,
                            show_handles,
                        );
                    }
                    super::super::hud_layers::HudLayerKind::Button => {
                        let btn = &layer.buttons[layer_ref.index];
                        let selected = if effective_marked.contains(&HitTarget::Button(btn.id)) {
                            Some(btn.id)
                        } else {
                            None
                        };
                        button_render::append_button_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(btn),
                            selected,
                            layer_focused_key,
                            layer_pressed_key,
                            edit_active,
                            show_handles,
                        );
                    }
                    super::super::hud_layers::HudLayerKind::Image if edit_active => {
                        let img = &layer.images[layer_ref.index];
                        let selected = if effective_marked.contains(&HitTarget::Image(img.id)) {
                            Some(img.id)
                        } else {
                            None
                        };
                        image_render::append_image_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(img),
                            selected,
                            show_handles,
                        );
                    }
                    super::super::hud_layers::HudLayerKind::TextInput if show_common => {
                        let item = &layer.text_inputs[layer_ref.index];
                        let start = verts.len();
                        super::super::common_render::append_text_input_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(item),
                            &marked_text_inputs,
                            edit_active,
                            show_handles,
                        );
                        let alpha = layer
                            .anim_alpha
                            .get(&(super::super::hud_layers::HudLayerKind::TextInput, item.id))
                            .copied()
                            .unwrap_or(1.0);
                        scale_gizmo_verts_alpha(&mut verts[start..], alpha);
                    }
                    super::super::hud_layers::HudLayerKind::Range if show_common => {
                        let item = &layer.ranges[layer_ref.index];
                        let start = verts.len();
                        super::super::common_render::append_range_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(item),
                            &marked_ranges,
                            edit_active,
                            show_handles,
                        );
                        let alpha = layer
                            .anim_alpha
                            .get(&(super::super::hud_layers::HudLayerKind::Range, item.id))
                            .copied()
                            .unwrap_or(1.0);
                        scale_gizmo_verts_alpha(&mut verts[start..], alpha);
                    }
                    super::super::hud_layers::HudLayerKind::Select if show_common => {
                        let item = &layer.selects[layer_ref.index];
                        let start = verts.len();
                        super::super::common_render::append_select_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(item),
                            &marked_selects,
                            edit_active,
                            open_select_id,
                            show_handles,
                        );
                        let alpha = layer
                            .anim_alpha
                            .get(&(super::super::hud_layers::HudLayerKind::Select, item.id))
                            .copied()
                            .unwrap_or(1.0);
                        scale_gizmo_verts_alpha(&mut verts[start..], alpha);
                    }
                    super::super::hud_layers::HudLayerKind::Radio if show_common => {
                        let item = &layer.radios[layer_ref.index];
                        let start = verts.len();
                        super::super::common_render::append_radio_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(item),
                            &marked_radios,
                            edit_active,
                            show_handles,
                        );
                        let alpha = layer
                            .anim_alpha
                            .get(&(super::super::hud_layers::HudLayerKind::Radio, item.id))
                            .copied()
                            .unwrap_or(1.0);
                        scale_gizmo_verts_alpha(&mut verts[start..], alpha);
                    }
                    super::super::hud_layers::HudLayerKind::LifeBar => {
                        let bar = &layer.life_bars[layer_ref.index];
                        super::super::life_render::append_life_bar_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(bar),
                            &marked_life_bars,
                            edit_active,
                            show_handles,
                        );
                    }
                    _ => {}
                }
            }
            if layer.is_menu_layer
                && let Some(focused) = menu_focused_key.as_deref()
                && let Some(button) = layer
                    .buttons
                    .iter()
                    .find(|button| button.visible && button.key == focused)
            {
                button_render::append_button_hover_outline(&mut verts, button);
            }
            if show_common {
                // Caret del text input enfocado en play (solo capa de menú):
                // al final del texto, con el mismo estilo/rect que el glifo.
                if layer.is_menu_layer
                    && !edit_active
                    && let Some(focused_id) = self.player_ui_focused_text_input_id
                    && let Some(item) = layer
                        .text_inputs
                        .iter()
                        .find(|e| e.id == focused_id && e.visible)
                {
                    use super::super::config::HasUiHudRect as _;

                    let rect = item.ui_hud_rect();
                    let label_rect = super::super::config::UiHudRect {
                        width: (rect.width * 0.92).max(0.01),
                        ..rect
                    };
                    if let Ok(family) = self.i18n.ensure_font(&item.font_path, &item.font_name) {
                        let display = self
                            .i18n
                            .resolve(&item.text)
                            .map(|r| r.display)
                            .unwrap_or_default();
                        let (width_px, height_px) =
                            super::super::font::hud_pixel_size(label_rect, vw, vh);
                        let size_px =
                            item.font_size * super::super::config::hud_layout_scale(vw, vh);
                        let language = self.i18n.text_shaping_language(&item.text);
                        let mut style = crate::text::hud_button_style(
                            family,
                            width_px,
                            height_px,
                            [1.0, 1.0, 1.0, 1.0],
                            Some(&language),
                            size_px,
                        );
                        style.align = rai_engine_core::text::TextAlign::Left;
                        if let Some(line) = super::super::font::text_caret_line_ndc(
                            self.i18n.text_system_mut(),
                            &display,
                            display.chars().count(),
                            &style,
                            &label_rect,
                            vw,
                            vh,
                        ) {
                            super::super::ndc_draw::push_line_segment(
                                &mut verts,
                                [line.x, line.y0, 0.0],
                                [line.x, line.y1, 0.0],
                                [1.0, 1.0, 1.0, 0.95],
                            );
                        }
                    }
                }
            }
            // Barras de vida y comunes ya van en el recorrido unificado de
            // arriba, en su sitio por z (sin gate de menú para las barras).
        }
        // Gizmo de grupo (≥2 marcas): bbox envolvente con discos de esquina
        // sobre todos los elementos, desde las posiciones autoradas vivas
        // (al arrastrar/resize el rebuild en vivo lo mueve con el grupo).
        if edit_active && let Some(bbox) = self.player_ui_group_bbox_rect() {
            let rendered = super::super::config::UiHudRect {
                center_x: bbox.center_x * fx,
                center_y: bbox.center_y * fy,
                width: bbox.width * fx,
                height: bbox.height * fy,
            };
            let color = [1.0_f32, 0.85, 0.2, 0.95];
            super::super::ndc_draw::append_rect_outline(&mut verts, rendered, color);
            let (x0, y0, x1, y1) = super::super::config::box_corners(rendered);
            for (cx, cy) in [(x0, y1), (x1, y1), (x0, y0), (x1, y0)] {
                super::super::ndc_draw::push_handle_disc(
                    &mut verts,
                    cx,
                    cy,
                    text_render::HANDLE_RADIUS,
                    color,
                );
            }
        }
        self.player_ui_text_overlay_buffer = gizmo::build_from_vertices(&verts);

        // Siempre reiniciar el atlas: el texto rasterizado se vuelve a empaquetar en cada
        // rebuild y, en preview en vivo, conservar el atlas lo llena rápidamente.
        self.player_ui_text_atlas.reset();
        self.player_ui_hud_texture_cache.clear();
        self.player_ui_text_cache.clear();

        'rebuild: for _ in 0..2 {
            self.player_ui_glyph_instances.clear();
            let mut atlas_reset = false;
            for layer in &layers {
                let (layer_focused_key, layer_pressed_key) = layer_focus(layer);
                let show_common = show_common_layers;
                let open_select_id = if layer.is_menu_layer {
                    self.player_ui_open_select_id
                } else {
                    None
                };
                for layer_ref in &layer.draw_order {
                    let ok = match layer_ref.kind {
                        super::super::hud_layers::HudLayerKind::Text => {
                            let b = &layer.text_boxes[layer_ref.index];
                            text_render::append_text_glyphs(self, std::slice::from_ref(b))
                        }
                        super::super::hud_layers::HudLayerKind::Button => {
                            let btn = &layer.buttons[layer_ref.index];
                            button_render::append_button_hud_glyphs(
                                &mut self.i18n,
                                std::slice::from_ref(btn),
                                &mut self.player_ui_text_atlas,
                                &mut self.player_ui_glyph_instances,
                                vw,
                                vh,
                                &mut self.player_ui_hud_texture_cache,
                                &mut self.player_ui_text_cache,
                                layer_focused_key,
                                layer_pressed_key,
                                edit_active,
                            )
                        }
                        super::super::hud_layers::HudLayerKind::Image => {
                            let img = &layer.images[layer_ref.index];
                            let start = self.player_ui_glyph_instances.len();
                            image_render::append_image_hud_glyphs(
                                std::slice::from_ref(img),
                                &mut self.player_ui_text_atlas,
                                &mut self.player_ui_glyph_instances,
                                vw,
                                vh,
                                &mut self.player_ui_hud_texture_cache,
                            );
                            let alpha = layer
                                .anim_alpha
                                .get(&(super::super::hud_layers::HudLayerKind::Image, img.id))
                                .copied()
                                .unwrap_or(1.0);
                            scale_glyph_instances_alpha(
                                &mut self.player_ui_glyph_instances[start..],
                                alpha,
                            );
                            true
                        }
                        super::super::hud_layers::HudLayerKind::Object => {
                            let obj = &layer.objects[layer_ref.index];
                            super::super::object::append_object_hud_glyphs(
                                std::slice::from_ref(obj),
                                &mut self.player_ui_text_atlas,
                                &mut self.player_ui_glyph_instances,
                                vw,
                                vh,
                                &mut self.player_ui_hud_texture_cache,
                            );
                            true
                        }
                        super::super::hud_layers::HudLayerKind::TextInput => {
                            if !show_common {
                                true
                            } else {
                                let item = &layer.text_inputs[layer_ref.index];
                                let start = self.player_ui_glyph_instances.len();
                                let ok = super::super::common_render::append_text_input_hud_glyphs(
                                    &mut self.i18n,
                                    std::slice::from_ref(item),
                                    &mut self.player_ui_text_atlas,
                                    &mut self.player_ui_glyph_instances,
                                    vw,
                                    vh,
                                    &mut self.player_ui_text_cache,
                                    &mut self.player_ui_hud_texture_cache,
                                    edit_active,
                                );
                                let alpha = layer
                                    .anim_alpha
                                    .get(&(
                                        super::super::hud_layers::HudLayerKind::TextInput,
                                        item.id,
                                    ))
                                    .copied()
                                    .unwrap_or(1.0);
                                scale_glyph_instances_alpha(
                                    &mut self.player_ui_glyph_instances[start..],
                                    alpha,
                                );
                                ok
                            }
                        }
                        // El range no tiene glifos: su pista/thumb viaja en
                        // los vértices gizmo de arriba, en este mismo orden.
                        super::super::hud_layers::HudLayerKind::Range => true,
                        super::super::hud_layers::HudLayerKind::Select => {
                            if !show_common {
                                true
                            } else {
                                let item = &layer.selects[layer_ref.index];
                                let start = self.player_ui_glyph_instances.len();
                                let ok = super::super::common_render::append_select_hud_glyphs(
                                    &mut self.i18n,
                                    std::slice::from_ref(item),
                                    &mut self.player_ui_text_atlas,
                                    &mut self.player_ui_glyph_instances,
                                    vw,
                                    vh,
                                    &mut self.player_ui_text_cache,
                                    &mut self.player_ui_hud_texture_cache,
                                    edit_active,
                                    open_select_id,
                                );
                                let alpha = layer
                                    .anim_alpha
                                    .get(&(super::super::hud_layers::HudLayerKind::Select, item.id))
                                    .copied()
                                    .unwrap_or(1.0);
                                scale_glyph_instances_alpha(
                                    &mut self.player_ui_glyph_instances[start..],
                                    alpha,
                                );
                                ok
                            }
                        }
                        super::super::hud_layers::HudLayerKind::Radio => {
                            if !show_common {
                                true
                            } else {
                                let item = &layer.radios[layer_ref.index];
                                let start = self.player_ui_glyph_instances.len();
                                let ok = super::super::common_render::append_radio_hud_glyphs(
                                    &mut self.i18n,
                                    std::slice::from_ref(item),
                                    &mut self.player_ui_text_atlas,
                                    &mut self.player_ui_glyph_instances,
                                    vw,
                                    vh,
                                    &mut self.player_ui_text_cache,
                                    &mut self.player_ui_hud_texture_cache,
                                    edit_active,
                                );
                                let alpha = layer
                                    .anim_alpha
                                    .get(&(super::super::hud_layers::HudLayerKind::Radio, item.id))
                                    .copied()
                                    .unwrap_or(1.0);
                                scale_glyph_instances_alpha(
                                    &mut self.player_ui_glyph_instances[start..],
                                    alpha,
                                );
                                ok
                            }
                        }
                        super::super::hud_layers::HudLayerKind::LifeBar => {
                            let bar = &layer.life_bars[layer_ref.index];
                            super::super::life_render::append_life_bar_hud_glyphs(
                                &mut self.i18n,
                                std::slice::from_ref(bar),
                                &mut self.player_ui_text_atlas,
                                &mut self.player_ui_glyph_instances,
                                vw,
                                vh,
                                &mut self.player_ui_hud_texture_cache,
                                &mut self.player_ui_text_cache,
                                edit_active,
                            )
                        }
                    };
                    if !ok {
                        atlas_reset = true;
                        break;
                    }
                }
                if atlas_reset {
                    break;
                }
                // Comunes y barras de vida ya van en el recorrido unificado
                // por z de arriba (antes se anexaban siempre encima).
            }
            if !atlas_reset {
                break 'rebuild;
            }
        }
    }
}
/// Multiplica el alfa de los vértices recién añadidos para un elemento común
/// (sus colores base son constantes en el render 2D).
fn scale_gizmo_verts_alpha(verts: &mut [gizmo::GizmoVertex], alpha: f32) {
    let alpha = alpha.clamp(0.0, 1.0);
    if (alpha - 1.0).abs() < 1e-6 {
        return;
    }
    for vert in verts {
        vert.color[3] *= alpha;
    }
}

/// Multiplica el alfa (`flag_pad[1]`) de las instancias de glifo/textura
/// recién añadidas para un elemento común o imagen.
fn scale_glyph_instances_alpha(instances: &mut [crate::engine2d::mesh::InstanceData], alpha: f32) {
    let alpha = alpha.clamp(0.0, 1.0);
    if (alpha - 1.0).abs() < 1e-6 {
        return;
    }
    for instance in instances {
        instance.flag_pad[1] *= alpha;
    }
}
