use crate::engine2d::engine::State;

use super::types::{HudScreenLayerData, PreparedHudDraw};

impl State {
    pub(super) fn prepare_player_ui_hud_layers(
        &mut self,
        layer_keys: Vec<(String, bool)>,
    ) -> Option<PreparedHudDraw> {
        let vw = self.size.width.max(1) as f32;
        let vh = self.size.height.max(1) as f32;
        // Uniform render-time layout transform (authored model -> this
        // viewport): centres and sizes scale by (fx, fy) on each axis and
        // object vertices too, so shapes, pitches and gaps all scale
        // together at any aspect. The persisted model is never mutated.
        let (fx, fy) = super::super::config::hud_layout_factors(vw, vh);

        let edit_active = self.player_ui_edit_active;
        let menu_open = self.player_ui_active_menu_screen_id.is_some();
        let show_common_layers = edit_active
            || menu_open
            || self
                .player_ui_anim_states
                .iter()
                .any(|((_, kind, _), state)| {
                    state.is_drawn()
                        && matches!(
                            kind,
                            rai_engine_core::player_ui::HudLayerKind::TextInput
                                | rai_engine_core::player_ui::HudLayerKind::Range
                                | rai_engine_core::player_ui::HudLayerKind::Select
                                | rai_engine_core::player_ui::HudLayerKind::Radio
                        )
                });

        // Clones por capa (el modelo persistido no se toca). En play se
        // filtran los elementos ocultos y se aplica la transformación de su
        // fase runtime (entrada/salida); en edición todo se ve estable.
        let mut layers: Vec<HudScreenLayerData> = Vec::with_capacity(layer_keys.len());
        for (key, is_menu_layer) in &layer_keys {
            let mut text_boxes = self
                .player_ui_text_boxes
                .get(key)
                .cloned()
                .unwrap_or_default();
            let mut images = self.player_ui_images.get(key).cloned().unwrap_or_default();
            let mut buttons = self.player_ui_buttons.get(key).cloned().unwrap_or_default();
            let mut objects = self.player_ui_objects.get(key).cloned().unwrap_or_default();
            let mut text_inputs = self
                .player_ui_text_inputs
                .get(key)
                .cloned()
                .unwrap_or_default();
            let mut ranges = self.player_ui_ranges.get(key).cloned().unwrap_or_default();
            let mut selects = self.player_ui_selects.get(key).cloned().unwrap_or_default();
            let mut radios = self.player_ui_radios.get(key).cloned().unwrap_or_default();
            let mut life_bars = self
                .player_ui_life_bars
                .get(key)
                .cloned()
                .unwrap_or_default();
            let mut anim_alpha = std::collections::HashMap::new();

            if !edit_active || self.player_ui_edit_preview.is_some() {
                use rai_engine_core::player_ui::{HasUiHudRect, HudLayerKind};
                text_boxes.retain_mut(|b| {
                    let Some((tr, _)) = self.player_ui_element_animation(
                        key,
                        HudLayerKind::Text,
                        b.id,
                        b.animation_config(),
                        b.exit_animation_config(),
                        edit_active,
                    ) else {
                        return false;
                    };
                    if edit_active && tr.is_identity() {
                        return true;
                    }
                    let rect =
                        rai_engine_core::player_ui::hud_rect_with_transform(b.ui_hud_rect(), tr);
                    b.center_x = rect.center_x;
                    b.center_y = rect.center_y;
                    b.width = rect.width;
                    b.height = rect.height;
                    let alpha = tr.alpha.clamp(0.0, 1.0);
                    b.text_color[3] *= alpha;
                    anim_alpha.insert((HudLayerKind::Text, b.id), alpha);
                    true
                });
                buttons.retain_mut(|btn| {
                    let Some((tr, _)) = self.player_ui_element_animation(
                        key,
                        HudLayerKind::Button,
                        btn.id,
                        btn.animation_config(),
                        btn.exit_animation_config(),
                        edit_active,
                    ) else {
                        return false;
                    };
                    if edit_active && tr.is_identity() {
                        return true;
                    }
                    let rect =
                        rai_engine_core::player_ui::hud_rect_with_transform(btn.ui_hud_rect(), tr);
                    btn.center_x = rect.center_x;
                    btn.center_y = rect.center_y;
                    btn.width = rect.width;
                    btn.height = rect.height;
                    let alpha = tr.alpha.clamp(0.0, 1.0);
                    btn.background_color[3] *= alpha;
                    btn.text_color[3] *= alpha;
                    btn.border_color[3] *= alpha;
                    if let Some(color) = &mut btn.hover_background_color {
                        color[3] *= alpha;
                    }
                    if let Some(color) = &mut btn.pressed_background_color {
                        color[3] *= alpha;
                    }
                    if let Some(color) = &mut btn.hover_text_color {
                        color[3] *= alpha;
                    }
                    if let Some(color) = &mut btn.pressed_text_color {
                        color[3] *= alpha;
                    }
                    anim_alpha.insert((HudLayerKind::Button, btn.id), alpha);
                    true
                });
                images.retain_mut(|img| {
                    let Some((tr, _)) = self.player_ui_element_animation(
                        key,
                        HudLayerKind::Image,
                        img.id,
                        img.animation_config(),
                        img.exit_animation_config(),
                        edit_active,
                    ) else {
                        return false;
                    };
                    if edit_active && tr.is_identity() {
                        return true;
                    }
                    let rect =
                        rai_engine_core::player_ui::hud_rect_with_transform(img.ui_hud_rect(), tr);
                    img.center_x = rect.center_x;
                    img.center_y = rect.center_y;
                    img.width = rect.width;
                    img.height = rect.height;
                    anim_alpha.insert((HudLayerKind::Image, img.id), tr.alpha.clamp(0.0, 1.0));
                    true
                });
                objects.retain_mut(|obj| {
                    let Some((tr, _)) = self.player_ui_element_animation(
                        key,
                        HudLayerKind::Object,
                        obj.id,
                        obj.animation_config(),
                        obj.exit_animation_config(),
                        edit_active,
                    ) else {
                        return false;
                    };
                    if edit_active && tr.is_identity() {
                        return true;
                    }
                    rai_engine_core::player_ui::hud_vertices_with_transform(&mut obj.vertices, tr);
                    let alpha = tr.alpha.clamp(0.0, 1.0);
                    obj.fill_color[3] *= alpha;
                    anim_alpha.insert((HudLayerKind::Object, obj.id), alpha);
                    true
                });
                text_inputs.retain_mut(|item| {
                    let Some((tr, _)) = self.player_ui_element_animation(
                        key,
                        HudLayerKind::TextInput,
                        item.id,
                        item.animation_config(),
                        item.exit_animation_config(),
                        edit_active,
                    ) else {
                        return false;
                    };
                    if edit_active && tr.is_identity() {
                        return true;
                    }
                    let rect =
                        rai_engine_core::player_ui::hud_rect_with_transform(item.ui_hud_rect(), tr);
                    item.center_x = rect.center_x;
                    item.center_y = rect.center_y;
                    item.width = rect.width;
                    item.height = rect.height;
                    anim_alpha.insert((HudLayerKind::TextInput, item.id), tr.alpha.clamp(0.0, 1.0));
                    true
                });
                ranges.retain_mut(|item| {
                    let Some((tr, _)) = self.player_ui_element_animation(
                        key,
                        HudLayerKind::Range,
                        item.id,
                        item.animation_config(),
                        item.exit_animation_config(),
                        edit_active,
                    ) else {
                        return false;
                    };
                    if edit_active && tr.is_identity() {
                        return true;
                    }
                    let rect =
                        rai_engine_core::player_ui::hud_rect_with_transform(item.ui_hud_rect(), tr);
                    item.center_x = rect.center_x;
                    item.center_y = rect.center_y;
                    item.width = rect.width;
                    item.height = rect.height;
                    anim_alpha.insert((HudLayerKind::Range, item.id), tr.alpha.clamp(0.0, 1.0));
                    true
                });
                selects.retain_mut(|item| {
                    let Some((tr, _)) = self.player_ui_element_animation(
                        key,
                        HudLayerKind::Select,
                        item.id,
                        item.animation_config(),
                        item.exit_animation_config(),
                        edit_active,
                    ) else {
                        return false;
                    };
                    if edit_active && tr.is_identity() {
                        return true;
                    }
                    let rect =
                        rai_engine_core::player_ui::hud_rect_with_transform(item.ui_hud_rect(), tr);
                    item.center_x = rect.center_x;
                    item.center_y = rect.center_y;
                    item.width = rect.width;
                    item.height = rect.height;
                    anim_alpha.insert((HudLayerKind::Select, item.id), tr.alpha.clamp(0.0, 1.0));
                    true
                });
                radios.retain_mut(|item| {
                    let Some((tr, _)) = self.player_ui_element_animation(
                        key,
                        HudLayerKind::Radio,
                        item.id,
                        item.animation_config(),
                        item.exit_animation_config(),
                        edit_active,
                    ) else {
                        return false;
                    };
                    if edit_active && tr.is_identity() {
                        return true;
                    }
                    let rect =
                        rai_engine_core::player_ui::hud_rect_with_transform(item.ui_hud_rect(), tr);
                    item.center_x = rect.center_x;
                    item.center_y = rect.center_y;
                    item.width = rect.width;
                    item.height = rect.height;
                    anim_alpha.insert((HudLayerKind::Radio, item.id), tr.alpha.clamp(0.0, 1.0));
                    true
                });
                life_bars.retain_mut(|bar| {
                    let Some((tr, _)) = self.player_ui_element_animation(
                        key,
                        HudLayerKind::LifeBar,
                        bar.id,
                        bar.animation_config(),
                        bar.exit_animation_config(),
                        edit_active,
                    ) else {
                        return false;
                    };
                    if edit_active && tr.is_identity() {
                        return true;
                    }
                    let rect =
                        rai_engine_core::player_ui::hud_rect_with_transform(bar.ui_hud_rect(), tr);
                    bar.center_x = rect.center_x;
                    bar.center_y = rect.center_y;
                    bar.width = rect.width;
                    bar.height = rect.height;
                    let alpha = tr.alpha.clamp(0.0, 1.0);
                    bar.background_color[3] *= alpha;
                    bar.fill_color[3] *= alpha;
                    bar.text_color[3] *= alpha;
                    bar.border_color[3] *= alpha;
                    anim_alpha.insert((HudLayerKind::LifeBar, bar.id), alpha);
                    true
                });
            }
            // Authored -> rendered transform on the clones (see `fx`/`fy`).
            for b in &mut text_boxes {
                b.center_x *= fx;
                b.center_y *= fy;
                b.width *= fx;
                b.height *= fy;
            }
            for btn in &mut buttons {
                btn.center_x *= fx;
                btn.center_y *= fy;
                btn.width *= fx;
                btn.height *= fy;
            }
            for img in &mut images {
                img.center_x *= fx;
                img.center_y *= fy;
                img.width *= fx;
                img.height *= fy;
            }
            for obj in &mut objects {
                for vertex in &mut obj.vertices {
                    vertex[0] *= fx;
                    vertex[1] *= fy;
                }
            }
            for element in text_inputs.iter_mut() {
                element.center_x *= fx;
                element.center_y *= fy;
                element.width *= fx;
                element.height *= fy;
            }
            for element in ranges.iter_mut() {
                element.center_x *= fx;
                element.center_y *= fy;
                element.width *= fx;
                element.height *= fy;
            }
            for element in selects.iter_mut() {
                element.center_x *= fx;
                element.center_y *= fy;
                element.width *= fx;
                element.height *= fy;
            }
            for element in radios.iter_mut() {
                element.center_x *= fx;
                element.center_y *= fy;
                element.width *= fx;
                element.height *= fy;
            }
            for element in life_bars.iter_mut() {
                element.center_x *= fx;
                element.center_y *= fy;
                element.width *= fx;
                element.height *= fy;
            }
            let draw_order = super::super::hud_layers::hud_draw_order_all(
                &text_boxes,
                &buttons,
                &images,
                &objects,
                &text_inputs,
                &ranges,
                &selects,
                &radios,
                &life_bars,
            );
            layers.push(HudScreenLayerData {
                is_menu_layer: *is_menu_layer,
                anim_alpha,
                text_boxes,
                buttons,
                images,
                objects,
                text_inputs,
                ranges,
                selects,
                radios,
                life_bars,
                draw_order,
            });
        }

        Some(PreparedHudDraw {
            layers,
            vw,
            vh,
            fx,
            fy,
            edit_active,
            show_common_layers,
        })
    }
}
