//! Orquestación del overlay HUD (texto, botones, imágenes y objetos poligonales).

use crate::engine2d::engine::State;
use crate::engine2d::gizmo;

use rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget as HitTarget;

use super::button_render;
use super::image_render;
use super::text_render;

/// Datos clonados (y animados) de una capa de pantalla a componer en el
/// rebuild: en play con menú, la del jugador va primero (debajo, sin
/// interacción) y la del menú después (encima, interactiva).
struct HudScreenLayerData {
    is_menu_layer: bool,
    text_boxes: Vec<super::config::PlayerUiTextBox>,
    buttons: Vec<super::config::PlayerUiButton>,
    images: Vec<super::config::PlayerUiImage>,
    objects: Vec<super::config::PlayerUiObject>,
    text_inputs: Vec<super::config::PlayerUiTextInput>,
    ranges: Vec<super::config::PlayerUiRange>,
    selects: Vec<super::config::PlayerUiSelect>,
    radios: Vec<super::config::PlayerUiRadioGroup>,
    life_bars: Vec<super::config::PlayerUiLifeBar>,
    draw_order: Vec<rai_engine_core::player_ui::HudLayerRef>,
}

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

    /// Pantallas a componer en render, en orden de dibujo, con una marca de
    /// «capa de menú abierto» (la única interactiva en play): en edición solo
    /// la pantalla en edición; en play con menú, primero la pantalla del
    /// jugador (debajo, sin interacción) y luego la del menú (encima); sin
    /// menú, solo la del jugador. `player_ui_screen_key` no cambia: sigue
    /// resolviendo la pantalla activa para comandos/edición y el hit-test de
    /// menú (que ya solo apunta a la pantalla de menú abierta).
    pub(crate) fn player_ui_render_screen_layers(&self) -> Vec<(String, bool)> {
        if self.player_ui_edit_active {
            return self
                .player_ui_screen_key()
                .map(|key| vec![(key, false)])
                .unwrap_or_default();
        }
        if self.preview_playing
            && let Some(id) = self.player_ui_active_menu_screen_id.as_ref()
        {
            let mut layers = Vec::with_capacity(2);
            if let Some(screen_id) = self.player_ui_play_screen_id() {
                layers.push((format!("player:{screen_id}"), false));
            }
            layers.push((format!("menu:{id}"), true));
            return layers;
        }
        self.player_ui_screen_key()
            .map(|key| vec![(key, false)])
            .unwrap_or_default()
    }

    pub fn apply_player_ui_play_hud(&mut self, entering_play: bool) {
        if entering_play {
            if self.player_ui_play_screen_id().is_some() {
                // Las animaciones HUD arrancan al entrar en play.
                self.player_ui_animation_epoch = std::time::Instant::now();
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
        // Capas de render en orden (jugador debajo, menú encima en play con
        // menú abierto): el cinturón, la vida y el crosshair del jugador no
        // desaparecen bajo el menú. La interacción no cambia: el hit-test de
        // `menu.rs`/`common_play.rs` solo apunta a la pantalla de menú
        // abierta, así que la capa del jugador se dibuja sin recibir clicks.
        let layer_keys = self.player_ui_render_screen_layers();
        if layer_keys.is_empty() {
            self.player_ui_text_overlay_buffer = gizmo::build_from_vertices(&[]);
            self.player_ui_glyph_instances.clear();
            return;
        }

        let vw = self.size.width.max(1) as f32;
        let vh = self.size.height.max(1) as f32;
        // Uniform render-time layout transform (authored model -> this
        // viewport): centres and sizes scale by (fx, fy) on each axis and
        // object vertices too, so shapes, pitches and gaps all scale
        // together at any aspect. The persisted model is never mutated.
        let (fx, fy) = super::config::hud_layout_factors(vw, vh);
        let _ = reset_atlas;

        let edit_active = self.player_ui_edit_active;
        let menu_open = self.player_ui_active_menu_screen_id.is_some();
        let anim_t = self.player_ui_animation_epoch.elapsed().as_secs_f32();

        // Clones por capa (el modelo persistido no se toca), con la animación
        // HUD aplicada sobre cada clon como hasta ahora.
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
            for b in &mut text_boxes {
                let (cx, cy, w, h, alpha) = animated_rect(
                    b.center_x,
                    b.center_y,
                    b.width,
                    b.height,
                    b.animation_config(),
                    anim_t,
                );
                b.center_x = cx;
                b.center_y = cy;
                b.width = w;
                b.height = h;
                b.text_color[3] *= alpha;
            }
            for btn in &mut buttons {
                let (cx, cy, w, h, alpha) = animated_rect(
                    btn.center_x,
                    btn.center_y,
                    btn.width,
                    btn.height,
                    btn.animation_config(),
                    anim_t,
                );
                btn.center_x = cx;
                btn.center_y = cy;
                btn.width = w;
                btn.height = h;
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
            }
            for img in &mut images {
                let (cx, cy, w, h, alpha) = animated_rect(
                    img.center_x,
                    img.center_y,
                    img.width,
                    img.height,
                    img.animation_config(),
                    anim_t,
                );
                img.center_x = cx;
                img.center_y = cy;
                img.width = w;
                img.height = h;
                let _ = alpha; // la imagen no tiene tinte persistido en 2D
            }
            for obj in &mut objects {
                let cfg = obj.animation_config();
                let alpha = animated_object_vertices(&mut obj.vertices, cfg, anim_t);
                obj.fill_color[3] *= alpha;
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
            let draw_order = super::hud_layers::hud_draw_order_all(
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
            let show_common = edit_active || menu_open;
            let open_select_id = if layer.is_menu_layer {
                self.player_ui_open_select_id
            } else {
                None
            };
            for layer_ref in &layer.draw_order {
                match layer_ref.kind {
                    super::hud_layers::HudLayerKind::Object => {
                        let obj = &layer.objects[layer_ref.index];
                        let selected = if effective_marked.contains(&HitTarget::Object(obj.id)) {
                            Some(obj.id)
                        } else {
                            None
                        };
                        super::object::append_object_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(obj),
                            selected,
                        );
                    }
                    super::hud_layers::HudLayerKind::Text if edit_active => {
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
                    super::hud_layers::HudLayerKind::Button => {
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
                    super::hud_layers::HudLayerKind::Image if edit_active => {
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
                    super::hud_layers::HudLayerKind::TextInput if show_common => {
                        let item = &layer.text_inputs[layer_ref.index];
                        super::common_render::append_text_input_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(item),
                            &marked_text_inputs,
                            edit_active,
                            show_handles,
                        );
                    }
                    super::hud_layers::HudLayerKind::Range if show_common => {
                        let item = &layer.ranges[layer_ref.index];
                        super::common_render::append_range_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(item),
                            &marked_ranges,
                            edit_active,
                            show_handles,
                        );
                    }
                    super::hud_layers::HudLayerKind::Select if show_common => {
                        let item = &layer.selects[layer_ref.index];
                        super::common_render::append_select_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(item),
                            &marked_selects,
                            edit_active,
                            open_select_id,
                            show_handles,
                        );
                    }
                    super::hud_layers::HudLayerKind::Radio if show_common => {
                        let item = &layer.radios[layer_ref.index];
                        super::common_render::append_radio_gizmo_verts(
                            &mut verts,
                            std::slice::from_ref(item),
                            &marked_radios,
                            edit_active,
                            show_handles,
                        );
                    }
                    super::hud_layers::HudLayerKind::LifeBar => {
                        let bar = &layer.life_bars[layer_ref.index];
                        super::life_render::append_life_bar_gizmo_verts(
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
                    use super::config::HasUiHudRect as _;

                    let rect = item.ui_hud_rect();
                    let label_rect = super::config::UiHudRect {
                        width: (rect.width * 0.92).max(0.01),
                        ..rect
                    };
                    if let Ok(family) = self.i18n.ensure_font(&item.font_path, &item.font_name) {
                        let display = self
                            .i18n
                            .resolve(&item.text)
                            .map(|r| r.display)
                            .unwrap_or_default();
                        let (width_px, height_px) = super::font::hud_pixel_size(label_rect, vw, vh);
                        let size_px = item.font_size * super::config::hud_layout_scale(vw, vh);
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
                        if let Some(line) = super::font::text_caret_line_ndc(
                            self.i18n.text_system_mut(),
                            &display,
                            display.chars().count(),
                            &style,
                            &label_rect,
                            vw,
                            vh,
                        ) {
                            super::ndc_draw::push_line_segment(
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
            let rendered = super::config::UiHudRect {
                center_x: bbox.center_x * fx,
                center_y: bbox.center_y * fy,
                width: bbox.width * fx,
                height: bbox.height * fy,
            };
            let color = [1.0_f32, 0.85, 0.2, 0.95];
            super::ndc_draw::append_rect_outline(&mut verts, rendered, color);
            let (x0, y0, x1, y1) = super::config::box_corners(rendered);
            for (cx, cy) in [(x0, y1), (x1, y1), (x0, y0), (x1, y0)] {
                super::ndc_draw::push_handle_disc(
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
                let show_common = edit_active || menu_open;
                let open_select_id = if layer.is_menu_layer {
                    self.player_ui_open_select_id
                } else {
                    None
                };
                for layer_ref in &layer.draw_order {
                    let ok = match layer_ref.kind {
                        super::hud_layers::HudLayerKind::Text => {
                            let b = &layer.text_boxes[layer_ref.index];
                            text_render::append_text_glyphs(self, std::slice::from_ref(b))
                        }
                        super::hud_layers::HudLayerKind::Button => {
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
                        super::hud_layers::HudLayerKind::Image => {
                            let img = &layer.images[layer_ref.index];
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
                            let obj = &layer.objects[layer_ref.index];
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
                        super::hud_layers::HudLayerKind::TextInput => {
                            if !show_common {
                                true
                            } else {
                                let item = &layer.text_inputs[layer_ref.index];
                                super::common_render::append_text_input_hud_glyphs(
                                    &mut self.i18n,
                                    std::slice::from_ref(item),
                                    &mut self.player_ui_text_atlas,
                                    &mut self.player_ui_glyph_instances,
                                    vw,
                                    vh,
                                    &mut self.player_ui_text_cache,
                                    &mut self.player_ui_hud_texture_cache,
                                    edit_active,
                                )
                            }
                        }
                        // El range no tiene glifos: su pista/thumb viaja en
                        // los vértices gizmo de arriba, en este mismo orden.
                        super::hud_layers::HudLayerKind::Range => true,
                        super::hud_layers::HudLayerKind::Select => {
                            if !show_common {
                                true
                            } else {
                                let item = &layer.selects[layer_ref.index];
                                super::common_render::append_select_hud_glyphs(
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
                                )
                            }
                        }
                        super::hud_layers::HudLayerKind::Radio => {
                            if !show_common {
                                true
                            } else {
                                let item = &layer.radios[layer_ref.index];
                                super::common_render::append_radio_hud_glyphs(
                                    &mut self.i18n,
                                    std::slice::from_ref(item),
                                    &mut self.player_ui_text_atlas,
                                    &mut self.player_ui_glyph_instances,
                                    vw,
                                    vh,
                                    &mut self.player_ui_text_cache,
                                    &mut self.player_ui_hud_texture_cache,
                                    edit_active,
                                )
                            }
                        }
                        super::hud_layers::HudLayerKind::LifeBar => {
                            let bar = &layer.life_bars[layer_ref.index];
                            super::life_render::append_life_bar_hud_glyphs(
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

    /// `true` si alguna pantalla compuesta (jugador y/o menú) tiene alguna
    /// animación en curso (loop siempre; one-shot hasta `delay + duration`):
    /// el tick reconstruye el overlay para que se vea el movimiento.
    pub fn player_ui_has_active_animation(&self) -> bool {
        let layers = self.player_ui_render_screen_layers();
        if layers.is_empty() {
            return false;
        }
        let t = self.player_ui_animation_epoch.elapsed().as_secs_f32();
        let active = |animation: rai_engine_core::player_ui::HudElementAnimation,
                      duration: f32,
                      delay: f32,
                      looping: bool| {
            animation.is_animated()
                && duration.is_finite()
                && duration > 0.0
                && (looping || t < delay.max(0.0) + duration)
        };
        layers.iter().any(|(key, _is_menu_layer)| {
            self.player_ui_text_boxes.get(key).is_some_and(|list| {
                list.iter().any(|b| {
                    active(
                        b.animation,
                        b.animation_duration,
                        b.animation_delay,
                        b.animation_loop,
                    )
                })
            }) || self.player_ui_buttons.get(key).is_some_and(|list| {
                list.iter().any(|b| {
                    active(
                        b.animation,
                        b.animation_duration,
                        b.animation_delay,
                        b.animation_loop,
                    )
                })
            }) || self.player_ui_images.get(key).is_some_and(|list| {
                list.iter().any(|i| {
                    active(
                        i.animation,
                        i.animation_duration,
                        i.animation_delay,
                        i.animation_loop,
                    )
                })
            }) || self.player_ui_objects.get(key).is_some_and(|list| {
                list.iter().any(|o| {
                    active(
                        o.animation,
                        o.animation_duration,
                        o.animation_delay,
                        o.animation_loop,
                    )
                })
            })
        })
    }
}

/// Rect animado (centro/tamaño) + alfa: offset en px de referencia 1080 →
/// NDC (`+y` del evaluador = abajo en pantalla, en NDC se resta).
fn animated_rect(
    center_x: f32,
    center_y: f32,
    width: f32,
    height: f32,
    cfg: rai_engine_core::player_ui::HudAnimationConfig,
    t: f32,
) -> (f32, f32, f32, f32, f32) {
    let tr = rai_engine_core::player_ui::animation_transform(cfg, t);
    if tr.is_identity() {
        return (center_x, center_y, width, height, 1.0);
    }
    let k = 2.0 / rai_engine_core::player_ui::HUD_REFERENCE_HEIGHT_PX;
    (
        center_x + tr.offset_x_px * k,
        center_y - tr.offset_y_px * k,
        width * tr.scale,
        height * tr.scale,
        tr.alpha,
    )
}

/// Vértices de un objeto animados (escala sobre el centro del bbox +
/// offset) en el clon del rebuild; devuelve el alfa a aplicar al relleno.
fn animated_object_vertices(
    vertices: &mut [[f32; 2]],
    cfg: rai_engine_core::player_ui::HudAnimationConfig,
    t: f32,
) -> f32 {
    let tr = rai_engine_core::player_ui::animation_transform(cfg, t);
    if tr.is_identity() || vertices.is_empty() {
        return tr.alpha;
    }
    let [mut min_x, mut min_y] = vertices[0];
    let [mut max_x, mut max_y] = vertices[0];
    for v in vertices.iter() {
        min_x = min_x.min(v[0]);
        min_y = min_y.min(v[1]);
        max_x = max_x.max(v[0]);
        max_y = max_y.max(v[1]);
    }
    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;
    let k = 2.0 / rai_engine_core::player_ui::HUD_REFERENCE_HEIGHT_PX;
    let dx = tr.offset_x_px * k;
    let dy = -tr.offset_y_px * k;
    for v in vertices.iter_mut() {
        *v = [
            cx + (v[0] - cx) * tr.scale + dx,
            cy + (v[1] - cy) * tr.scale + dy,
        ];
    }
    tr.alpha
}
