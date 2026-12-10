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
        let Some(key) = self.player_ui_screen_key() else {
            self.player_ui_text_overlay_buffer = gizmo::build_from_vertices(&[]);
            self.player_ui_glyph_instances.clear();
            return;
        };

        let mut text_boxes = self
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

        let mut images = self.player_ui_images.get(&key).cloned().unwrap_or_default();
        let mut buttons = self
            .player_ui_buttons
            .get(&key)
            .cloned()
            .unwrap_or_default();
        let mut objects = self
            .player_ui_objects
            .get(&key)
            .cloned()
            .unwrap_or_default();
        // Animación HUD sobre los clones de este rebuild: offset/escala
        // sobre el rect (px de referencia → NDC) y alfa sobre los colores.
        // El modelo persistido no se toca; gizmo y glifos leen los clones.
        let anim_t = self.player_ui_animation_epoch.elapsed().as_secs_f32();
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
        // Barras de vida (card #51): tras los comunes, sin gate de menú.
        let life_bars = self
            .player_ui_life_bars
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
                super::hud_layers::HudLayerKind::Button => {
                    let btn = &buttons[layer.index];
                    let selected = if self.player_ui_edit_active {
                        self.player_ui_selected_button_id
                    } else {
                        None
                    };
                    button_render::append_button_gizmo_verts(
                        &mut verts,
                        std::slice::from_ref(btn),
                        selected,
                        self.player_ui_menu_focused_key.as_deref(),
                        self.player_ui_menu_pressed_key.as_deref(),
                        self.player_ui_edit_active,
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
        // Elementos comunes: en edición se ven con su estado guardado; en
        // play solo cuando hay un menú abierto (contexto de `append_*`).
        let show_common =
            self.player_ui_edit_active || self.player_ui_active_menu_screen_id.is_some();
        if show_common {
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
                self.player_ui_open_select_id,
            );
            // Caret del text input enfocado en play: al final del texto (el
            // tecleo añade/quita por el final). Mismo estilo alineado a la
            // izquierda y mismo rect con padding que el glifo, para que el
            // caret siga exactamente al texto pintado.
            if !self.player_ui_edit_active
                && let Some(focused_id) = self.player_ui_focused_text_input_id
                && let Some(item) = text_inputs.iter().find(|e| e.id == focused_id && e.visible)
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
                    let size_px = item.font_size * vh / super::config::HUD_REFERENCE_HEIGHT_PX;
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
        // Barras de vida: visibles en edición y en play (pantalla activa),
        // sin el gate de menú de los comunes.
        self.sync_life_bar_readback();
        super::life_render::append_life_bar_gizmo_verts(
            &mut verts,
            &life_bars,
            self.player_ui_selected_life_bar_id,
            self.player_ui_edit_active,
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
                        button_render::append_button_hud_glyphs(
                            &mut self.i18n,
                            std::slice::from_ref(btn),
                            &mut self.player_ui_text_atlas,
                            &mut self.player_ui_glyph_instances,
                            vw,
                            vh,
                            &mut self.player_ui_hud_texture_cache,
                            &mut self.player_ui_text_cache,
                            self.player_ui_menu_focused_key.as_deref(),
                            self.player_ui_menu_pressed_key.as_deref(),
                            self.player_ui_edit_active,
                        )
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
                && show_common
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
                    self.player_ui_open_select_id,
                )
            {
                atlas_reset = true;
            }
            if !atlas_reset
                && !super::life_render::append_life_bar_hud_glyphs(
                    &mut self.i18n,
                    &life_bars,
                    &mut self.player_ui_text_atlas,
                    &mut self.player_ui_glyph_instances,
                    vw,
                    vh,
                    &mut self.player_ui_hud_texture_cache,
                    &mut self.player_ui_text_cache,
                    self.player_ui_edit_active,
                )
            {
                atlas_reset = true;
            }
            if !atlas_reset {
                break 'rebuild;
            }
        }
    }

    /// `true` si la pantalla activa tiene alguna animación en curso
    /// (loop siempre; one-shot hasta `delay + duration`): el tick
    /// reconstruye el overlay para que se vea el movimiento.
    pub fn player_ui_has_active_animation(&self) -> bool {
        let Some(key) = self.player_ui_screen_key() else {
            return false;
        };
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
        self.player_ui_text_boxes.get(&key).is_some_and(|list| {
            list.iter().any(|b| {
                active(
                    b.animation,
                    b.animation_duration,
                    b.animation_delay,
                    b.animation_loop,
                )
            })
        }) || self.player_ui_buttons.get(&key).is_some_and(|list| {
            list.iter().any(|b| {
                active(
                    b.animation,
                    b.animation_duration,
                    b.animation_delay,
                    b.animation_loop,
                )
            })
        }) || self.player_ui_images.get(&key).is_some_and(|list| {
            list.iter().any(|i| {
                active(
                    i.animation,
                    i.animation_duration,
                    i.animation_delay,
                    i.animation_loop,
                )
            })
        }) || self.player_ui_objects.get(&key).is_some_and(|list| {
            list.iter().any(|o| {
                active(
                    o.animation,
                    o.animation_duration,
                    o.animation_delay,
                    o.animation_loop,
                )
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
