use egui::{Color32, FontId, Vec2};
use rai_engine_core::player_ui::config::HasUiHudRect;
use rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget as HitTarget;

use super::super::object::ui_hud_rect_from_vertices;
use super::layout::{
    button_script_key, effective_rect_points, range_action_value, sort_hud_refs,
    text_box_font_size_pts, transformed_effective_rect_points,
};
use super::snapshot::{
    ButtonDraw, HudRef, HudSnapshot, ImageItem, ObjectItem, RadioItem, RangeItem, SelectItem,
    TextInputItem, TextItem, button_interaction,
};
use super::style::{HANDLE_RADIUS_NDC, color32, scaled_alpha, scaled_alpha_opt, text_frame_colors};
use crate::engine3d::engine::State;

impl State {
    /// Snapshot completo para el pase egui: todas las capas de
    /// `player_ui_render_screen_layers` en orden (en play con menú, la
    /// pantalla del jugador primero y la del menú encima), cada una con sus
    /// tipos visibles (edición siempre muestra; en play manda `visible`),
    /// resueltos (i18n/fuentes) y en orden de dibujo unificado por z dentro
    /// de la capa. Los elementos comunes solo entran en edición o con el
    /// menú abierto (el contexto en que el render viejo los pintaba), en
    /// ambas capas; solo la capa de menú es interactiva en play.
    pub(super) fn egui_hud_snapshot(&mut self, viewport_pts: Vec2, ppp: f32) -> HudSnapshot {
        let mut snapshot = HudSnapshot::default();
        let layers = self.player_ui_render_screen_layers();
        if layers.is_empty() {
            return snapshot;
        }
        let edit_active = self.player_ui_edit_active;
        // Uniform layout scale (same source as rects): ref px -> points.
        let round_scale = super::super::config::hud_layout_scale(viewport_pts.x, viewport_pts.y);
        let handle_radius =
            HANDLE_RADIUS_NDC * super::super::config::HUD_REFERENCE_HEIGHT_PX * 0.5 * round_scale;
        // Selección efectiva de edición (marcas múltiples Ctrl+click o la
        // única heredada); sin exactamente una, sin discos de resize.
        let effective_marked: Vec<HitTarget> = if edit_active {
            self.player_ui_effective_marked()
        } else {
            Vec::new()
        };
        let show_handles = effective_marked.len() == 1;
        let item_handle_radius = if show_handles { handle_radius } else { 0.0 };
        // Reloj de animaciones HUD (reiniciado al entrar en play/edición y al
        // cambiar props de animación); solo Text/Button/Image se animan aquí:
        // Object ya se anima en su pase NDC (`hud.rs`) y duplicarlo aquí lo
        // desincronizaría.
        let active_layers = self.player_ui_active_layers();
        for (key, is_menu_layer) in &layers {
            let layer_active = active_layers
                .iter()
                .any(|(active_key, _)| active_key == key);
            let layer_interact =
                *is_menu_layer && layer_active && self.preview_playing && !edit_active;
            self.push_egui_hud_screen_items(
                &mut snapshot,
                key,
                layer_interact,
                edit_active,
                viewport_pts,
                round_scale,
                item_handle_radius,
                &effective_marked,
            );
        }
        // Gizmo de grupo: bbox envolvente autorado de las marcas (≥2),
        // al mismo espacio de puntos que los rects de los elementos.
        if edit_active
            && effective_marked.len() > 1
            && let Some(bbox) = self.player_ui_group_bbox_rect()
        {
            snapshot.group_bbox = Some(effective_rect_points(bbox, viewport_pts));
            snapshot.group_handle_radius = handle_radius;
        }
        let _ = ppp;
        snapshot
    }

    /// Añade al snapshot los items de una pantalla (una capa): visibles y
    /// resueltos, con `interact` solo si es la capa de menú en play, y su
    /// orden por z se anexa al de las capas anteriores.
    #[allow(clippy::too_many_arguments)]
    fn push_egui_hud_screen_items(
        &mut self,
        snapshot: &mut HudSnapshot,
        key: &str,
        layer_interact: bool,
        edit_active: bool,
        viewport_pts: Vec2,
        round_scale: f32,
        item_handle_radius: f32,
        effective_marked: &[HitTarget],
    ) {
        let text_boxes = self
            .player_ui_text_boxes
            .get(key)
            .cloned()
            .unwrap_or_default();
        let buttons = self.player_ui_buttons.get(key).cloned().unwrap_or_default();
        let images = self.player_ui_images.get(key).cloned().unwrap_or_default();
        let objects = self.player_ui_objects.get(key).cloned().unwrap_or_default();
        // El foco/flash de teclado del menú solo aplica a su capa: la del
        // jugador se dibuja sin interacción y sin esos estados.
        let focused_key = layer_interact
            .then(|| self.player_ui_menu_focused_key.clone())
            .flatten();
        let pressed_key = layer_interact
            .then(|| self.player_ui_menu_pressed_key.clone())
            .flatten();

        let mut refs: Vec<(i32, u32, HudRef)> = Vec::new();

        for b in &text_boxes {
            let Some((tr, anim_interact)) = self.player_ui_element_animation(
                key,
                rai_engine_core::player_ui::HudLayerKind::Text,
                b.id,
                b.animation_config(),
                b.exit_animation_config(),
                edit_active,
            ) else {
                continue;
            };
            let (rect, alpha) =
                transformed_effective_rect_points(b.ui_hud_rect(), tr, viewport_pts);
            let what = format!("cuadro {}", b.id);
            let text = self.egui_resolved_text(&b.text, &what);
            let family =
                self.egui_font_family(&b.font_path, &b.font_name, &what, &mut snapshot.fonts);
            let font_size_pts =
                text_box_font_size_pts(b.font_size, rect.height(), round_scale).max(1.0);
            refs.push((b.z_index, b.id, HudRef::Text(snapshot.texts.len())));
            let selected = effective_marked.contains(&HitTarget::Text(b.id));
            let editing = self.player_ui_text_editing_id == Some(b.id);
            let frame = edit_active.then(|| {
                let (fill, border) = text_frame_colors(selected, editing, item_handle_radius > 0.0);
                (color32(fill), color32(border))
            });
            snapshot.texts.push(TextItem {
                id: b.id,
                screen_key: key.to_string(),
                interact: layer_interact && anim_interact,
                rect,
                text,
                // `text_color`/fuente del elemento se conservan: solo cambia el alfa.
                color: scaled_alpha(color32(b.text_color), alpha),
                font_id: FontId::new(font_size_pts, family),
                frame,
                selected,
                handle_radius: item_handle_radius,
            });
        }

        for btn in &buttons {
            let Some((tr, anim_interact)) = self.player_ui_element_animation(
                key,
                rai_engine_core::player_ui::HudLayerKind::Button,
                btn.id,
                btn.animation_config(),
                btn.exit_animation_config(),
                edit_active,
            ) else {
                continue;
            };
            let what = format!("botón {}", btn.id);
            let text = self.egui_resolved_text(&btn.text, &what);
            let family =
                self.egui_font_family(&btn.font_path, &btn.font_name, &what, &mut snapshot.fonts);
            let font_size_pts = (btn.font_size * round_scale).max(1.0);
            let mut fill_base = btn.background_color;
            fill_base[3] *= btn.transparency_background.clamp(0.0, 1.0);
            let mut text_base = btn.text_color;
            text_base[3] *= btn.transparency_text.clamp(0.0, 1.0);
            let (rect, alpha) =
                transformed_effective_rect_points(btn.ui_hud_rect(), tr, viewport_pts);
            let corner_radius = (btn.round.clamp(0.0, 64.0) * round_scale)
                .min(rect.width() * 0.5)
                .min(rect.height() * 0.5)
                .max(0.0);
            let texture_path = btn
                .texture_path
                .as_deref()
                .filter(|path| !path.trim().is_empty())
                .map(str::to_owned);
            if let Some(path) = &texture_path {
                snapshot.texture_paths.push(path.clone());
            }
            // Foco/flash de la navegación por teclado del menú (sin hit-test:
            // el hover/pressed de ratón sale de la Response de egui). El
            // panel contenedor queda sin estados ni activación en play.
            let item_interact = layer_interact && anim_interact;
            let (item_interact, passive_container) =
                button_interaction(&btn.key, item_interact, edit_active);
            let keyboard_focused = item_interact
                && !btn.key.is_empty()
                && focused_key.as_deref() == Some(btn.key.as_str());
            let keyboard_pressed = item_interact
                && pressed_key.as_deref() == Some(btn.key.as_str())
                && !btn.key.is_empty();
            refs.push((btn.z_index, btn.id, HudRef::Button(snapshot.buttons.len())));
            snapshot.buttons.push(ButtonDraw {
                id: btn.id,
                screen_key: key.to_string(),
                interact: item_interact,
                passive_container,
                script_key: button_script_key(btn),
                rect,
                shape_type: btn.shape_type.clone(),
                corner_radius,
                border_weight: (btn.border_weight * round_scale).max(0.0),
                border_color: scaled_alpha(color32(btn.border_color), alpha),
                fill_base: scaled_alpha(color32(fill_base), alpha),
                fill_hover: scaled_alpha_opt(btn.hover_background_color.map(color32), alpha),
                fill_pressed: scaled_alpha_opt(btn.pressed_background_color.map(color32), alpha),
                text,
                text_base: scaled_alpha(color32(text_base), alpha),
                text_hover: scaled_alpha_opt(btn.hover_text_color.map(color32), alpha),
                text_pressed: scaled_alpha_opt(btn.pressed_text_color.map(color32), alpha),
                font_id: FontId::new(font_size_pts, family),
                keyboard_focused,
                keyboard_pressed,
                texture_path,
                texture_tint: scaled_alpha(Color32::WHITE, alpha),
                selected: effective_marked.contains(&HitTarget::Button(btn.id)),
                handle_radius: item_handle_radius,
            });
        }

        for img in &images {
            let Some((tr, anim_interact)) = self.player_ui_element_animation(
                key,
                rai_engine_core::player_ui::HudLayerKind::Image,
                img.id,
                img.animation_config(),
                img.exit_animation_config(),
                edit_active,
            ) else {
                continue;
            };
            let path = img.image_path.trim().to_owned();
            if !path.is_empty() {
                snapshot.texture_paths.push(path.clone());
            }
            let (rect, alpha) =
                transformed_effective_rect_points(img.ui_hud_rect(), tr, viewport_pts);
            refs.push((img.z_index, img.id, HudRef::Image(snapshot.images.len())));
            snapshot.images.push(ImageItem {
                id: img.id,
                screen_key: key.to_string(),
                interact: layer_interact && anim_interact,
                rect,
                path,
                tint: scaled_alpha(Color32::WHITE, alpha),
                selected: effective_marked.contains(&HitTarget::Image(img.id)),
                handle_radius: item_handle_radius,
            });
        }

        for obj in &objects {
            // Object se dibuja en su pase NDC (ver cabecera); aquí solo se
            // reserva su bbox en el orden z y se bloquea el click debajo.
            let Some((tr, anim_interact)) = self.player_ui_element_animation(
                key,
                rai_engine_core::player_ui::HudLayerKind::Object,
                obj.id,
                obj.animation_config(),
                obj.exit_animation_config(),
                edit_active,
            ) else {
                continue;
            };
            let (rect, _alpha) = transformed_effective_rect_points(
                ui_hud_rect_from_vertices(&obj.vertices),
                tr,
                viewport_pts,
            );
            refs.push((obj.z_index, obj.id, HudRef::Object(snapshot.objects.len())));
            snapshot.objects.push(ObjectItem {
                id: obj.id,
                screen_key: key.to_string(),
                interact: layer_interact && anim_interact,
                rect,
            });
        }

        {
            let text_inputs = self
                .player_ui_text_inputs
                .get(key)
                .cloned()
                .unwrap_or_default();
            for item in &text_inputs {
                let Some((tr, anim_interact)) = self.player_ui_element_animation(
                    key,
                    rai_engine_core::player_ui::HudLayerKind::TextInput,
                    item.id,
                    item.animation_config(),
                    item.exit_animation_config(),
                    edit_active,
                ) else {
                    continue;
                };
                let what = format!("elemento común {}", item.id);
                let value = self.egui_resolved_text(&item.text, &what);
                let family = self.egui_font_family(
                    &item.font_path,
                    &item.font_name,
                    &what,
                    &mut snapshot.fonts,
                );
                let (rect, alpha) =
                    transformed_effective_rect_points(item.ui_hud_rect(), tr, viewport_pts);
                let font_size_pts = (item.font_size * round_scale).max(1.0);
                refs.push((
                    item.z_index,
                    item.id,
                    HudRef::TextInput(snapshot.text_inputs.len()),
                ));
                snapshot.text_inputs.push(TextInputItem {
                    id: item.id,
                    screen_key: key.to_string(),
                    interact: layer_interact && anim_interact,
                    rect,
                    alpha,
                    value,
                    placeholder: item.placeholder.clone(),
                    max_length: item.max_length,
                    read_only: item.read_only,
                    font_id: FontId::new(font_size_pts, family),
                    selected: effective_marked.contains(&HitTarget::TextInput(item.id)),
                    handle_radius: item_handle_radius,
                });
            }

            let ranges = self.player_ui_ranges.get(key).cloned().unwrap_or_default();
            for item in &ranges {
                let Some((tr, anim_interact)) = self.player_ui_element_animation(
                    key,
                    rai_engine_core::player_ui::HudLayerKind::Range,
                    item.id,
                    item.animation_config(),
                    item.exit_animation_config(),
                    edit_active,
                ) else {
                    continue;
                };
                let (rect, alpha) =
                    transformed_effective_rect_points(item.ui_hud_rect(), tr, viewport_pts);
                refs.push((item.z_index, item.id, HudRef::Range(snapshot.ranges.len())));
                snapshot.ranges.push(RangeItem {
                    id: item.id,
                    screen_key: key.to_string(),
                    interact: layer_interact && anim_interact,
                    rect,
                    alpha,
                    value: range_action_value(item.value, item.min, item.max, item.step),
                    min: item.min,
                    max: item.max,
                    step: item.step,
                    selected: effective_marked.contains(&HitTarget::Range(item.id)),
                    handle_radius: item_handle_radius,
                });
            }

            let selects = self.player_ui_selects.get(key).cloned().unwrap_or_default();
            for item in &selects {
                let Some((tr, anim_interact)) = self.player_ui_element_animation(
                    key,
                    rai_engine_core::player_ui::HudLayerKind::Select,
                    item.id,
                    item.animation_config(),
                    item.exit_animation_config(),
                    edit_active,
                ) else {
                    continue;
                };
                let what = format!("elemento común {}", item.id);
                let family = self.egui_font_family(
                    &item.font_path,
                    &item.font_name,
                    &what,
                    &mut snapshot.fonts,
                );
                let selected = if item.options.is_empty() {
                    0
                } else {
                    item.selected.min(item.options.len() - 1)
                };
                refs.push((
                    item.z_index,
                    item.id,
                    HudRef::Select(snapshot.selects.len()),
                ));
                let (rect, alpha) =
                    transformed_effective_rect_points(item.ui_hud_rect(), tr, viewport_pts);
                snapshot.selects.push(SelectItem {
                    id: item.id,
                    screen_key: key.to_string(),
                    interact: layer_interact && anim_interact,
                    rect,
                    alpha,
                    options: item.options.clone(),
                    selected,
                    font_id: FontId::new((item.font_size * round_scale).max(1.0), family),
                    selected_edit: effective_marked.contains(&HitTarget::Select(item.id)),
                    handle_radius: item_handle_radius,
                });
            }

            let radios = self.player_ui_radios.get(key).cloned().unwrap_or_default();
            for item in &radios {
                let Some((tr, anim_interact)) = self.player_ui_element_animation(
                    key,
                    rai_engine_core::player_ui::HudLayerKind::Radio,
                    item.id,
                    item.animation_config(),
                    item.exit_animation_config(),
                    edit_active,
                ) else {
                    continue;
                };
                let what = format!("elemento común {}", item.id);
                let family = self.egui_font_family(
                    &item.font_path,
                    &item.font_name,
                    &what,
                    &mut snapshot.fonts,
                );
                let selected = if item.options.is_empty() {
                    0
                } else {
                    item.selected.min(item.options.len() - 1)
                };
                refs.push((item.z_index, item.id, HudRef::Radio(snapshot.radios.len())));
                let (rect, alpha) =
                    transformed_effective_rect_points(item.ui_hud_rect(), tr, viewport_pts);
                snapshot.radios.push(RadioItem {
                    id: item.id,
                    screen_key: key.to_string(),
                    interact: layer_interact && anim_interact,
                    rect,
                    alpha,
                    options: item.options.clone(),
                    selected,
                    font_id: FontId::new((item.font_size * round_scale).max(1.0), family),
                    selected_edit: effective_marked.contains(&HitTarget::Radio(item.id)),
                    handle_radius: item_handle_radius,
                });
            }
        }

        // Barras de vida de esta pantalla: entran en el MISMO orden por
        // z que el resto (antes se pintaban en bloque antes/después de los
        // items según la capa, ignorando su z frente a los demás tipos).
        // Sin gate de menú: visibles en edición o según `visible` en play.
        let life_bars = self
            .player_ui_life_bars
            .get(key)
            .cloned()
            .unwrap_or_default();
        let show_life_handles = effective_marked.len() == 1;
        for bar in &life_bars {
            let Some((tr, _anim_interact)) = self.player_ui_element_animation(
                key,
                rai_engine_core::player_ui::HudLayerKind::LifeBar,
                bar.id,
                bar.animation_config(),
                bar.exit_animation_config(),
                edit_active,
            ) else {
                continue;
            };
            let selected = effective_marked.contains(&HitTarget::LifeBar(bar.id));
            let draw = self.build_life_bar_draw(
                bar,
                key,
                tr,
                viewport_pts,
                round_scale,
                selected,
                show_life_handles,
                &mut snapshot.fonts,
            );
            refs.push((
                bar.z_index,
                bar.id,
                HudRef::LifeBar(snapshot.life_bars.len()),
            ));
            snapshot.life_bars.push(draw);
        }

        snapshot.order.extend(sort_hud_refs(refs));
    }
}
