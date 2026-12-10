//! Orquestación del overlay HUD que queda fuera del pase egui: el marco y
//! el caret del editor para cajas de texto en edición, y el polígono/textura
//! de los objetos (elemento NDC que se compone aquí, no en egui: ver la
//! cabecera de `egui_hud.rs`). Todo lo demás (Text, Button, Image y los
//! elementos comunes) se dibuja y se sensa solo en el pase egui.
//!
//! El rebuild sigue existiendo porque lo llaman la edición (drag/resize del
//! editor), los scripts (cambiar texto/visibilidad de un menú) y los
//! comandos de props: ahora solo reconstruye estos vértices NDC, el atlas
//! de la textura de los objetos y limpia las cachés de glifos de HUD.

use crate::engine3d::engine::State;
use crate::engine3d::gizmo::GizmoVertex;
use crate::text::{FontFamily, TextStyle, hud_button_style, hud_style};

use rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget as HitTarget;

use super::config::{HasUiHudRect, PlayerUiTextBox, box_corners};
use super::font::text_caret_line_ndc;
use super::ndc_draw::{push_handle_disc, push_line_segment, push_quad};

/// Radio NDC de los discos de esquina del editor (antes en `text_render`).
pub const HANDLE_RADIUS: f32 = 0.008;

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
    /// resolviendo la pantalla activa para comandos/edición.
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
        // menú abierto): los objetos del jugador (p. ej. el crosshair) se
        // componen aquí en su pase NDC y no desaparecen bajo el menú; el
        // pase egui los dibuja encima y solo reserva su bbox (sin duplicar).
        let layers = self.player_ui_render_screen_layers();
        if layers.is_empty() {
            // Se reutiliza el buffer en vez de reasignarlo: al salir de play el frame
            // anterior puede seguir leyéndolo y su `Drop` destruiría un VkBuffer en uso.
            crate::engine3d::gizmo::write_triangles(
                &self.vulkan,
                &mut self.player_ui_text_overlay_buffer,
                &[],
            );
            self.player_ui_glyph_instances.clear();
            return;
        }

        let vw = self.size.width.max(1) as f32;
        let vh = self.size.height.max(1) as f32;
        let _ = reset_atlas;
        // Uniform render-time layout transform (authored model -> this
        // viewport): centres/sizes and object vertices scale by (fx, fy),
        // preserving shapes, pitches and gaps at any aspect without ever
        // mutating the persisted model.
        let (fx, fy) = super::config::hud_layout_factors(vw, vh);

        let mut text_boxes = self
            .player_ui_screen_key()
            .and_then(|key| self.player_ui_text_boxes.get(&key).cloned())
            .unwrap_or_default();
        for b in &mut text_boxes {
            b.center_x *= fx;
            b.center_y *= fy;
            b.width *= fx;
            b.height *= fy;
        }

        // Objetos de todas las capas, en orden de dibujo (jugador, luego menú).
        let mut objects: Vec<_> = layers
            .iter()
            .flat_map(|(key, _is_menu_layer)| {
                self.player_ui_objects.get(key).cloned().unwrap_or_default()
            })
            .collect();
        // Animación de objetos sobre los clones de este rebuild (el
        // polígono/textura se compone aquí, no en egui): escala sobre el
        // centro del bbox + offset en px de referencia, alfa al relleno.
        // Button/Text/Image se animan en el pase egui (`egui_hud.rs`).
        let anim_t = self.player_ui_animation_epoch.elapsed().as_secs_f32();
        for obj in &mut objects {
            let cfg = obj.animation_config();
            let alpha = animated_object_vertices(&mut obj.vertices, cfg, anim_t);
            obj.fill_color[3] *= alpha;
            for vertex in &mut obj.vertices {
                vertex[0] *= fx;
                vertex[1] *= fy;
            }
        }

        // Vértices NDC que quedan fuera del pase egui: el relleno/contorno
        // de los objetos (siempre) y el marco de las cajas de texto en
        // edición (crome del editor; el texto lo pinta egui). La selección
        // de botón/imagen/comunes la pinta el pase egui encima de su widget.
        let mut verts = Vec::new();
        // Selección efectiva de edición: marcas múltiples (Ctrl+click) o, si
        // no las hay, la selección única heredada. Los discos de resize solo
        // se dibujan con exactamente una selección.
        let effective_marked: Vec<HitTarget> = if self.player_ui_edit_active {
            self.player_ui_effective_marked()
        } else {
            Vec::new()
        };
        let show_handles = effective_marked.len() == 1;
        for obj in &objects {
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
        if self.player_ui_edit_active {
            for b in &text_boxes {
                let selected = if effective_marked.contains(&HitTarget::Text(b.id)) {
                    Some(b.id)
                } else {
                    None
                };
                append_text_box_gizmo_verts(
                    &mut verts,
                    std::slice::from_ref(b),
                    selected,
                    self.player_ui_text_editing_id,
                    show_handles,
                );
            }
        }
        crate::engine3d::gizmo::write_triangles(
            &self.vulkan,
            &mut self.player_ui_text_overlay_buffer,
            &verts,
        );

        // Siempre reiniciar el atlas: la textura de los objetos se vuelve a
        // empaquetar en cada rebuild y, en preview en vivo, conservar el
        // atlas lo llena rápidamente. (El prompt de interacción usa el
        // mismo atlas y se reconstruye por frame en play.)
        self.player_ui_text_atlas.reset(&self.vulkan);
        self.player_ui_hud_texture_cache.clear();
        self.player_ui_text_cache.clear();
        self.interaction_prompt_cache.clear();
        self.interaction_key_box = None;

        self.player_ui_glyph_instances.clear();
        for obj in &objects {
            super::object::append_object_hud_glyphs(
                std::slice::from_ref(obj),
                &self.vulkan,
                &mut self.player_ui_text_atlas,
                &mut self.player_ui_glyph_instances,
                vw,
                vh,
                &mut self.player_ui_hud_texture_cache,
            );
        }
    }

    /// Reconstruye el cursor de texto visible antes de grabar el frame
    /// (edición de una caja de texto en el editor).
    pub fn sync_player_ui_hud(&mut self) {
        // Objetos con animación en curso: recomponer el overlay por frame
        // (sync se llama al inicio de cada render, como el caret).
        if self.player_ui_has_active_object_animation() {
            self.rebuild_player_ui_overlay_live();
        }
        if self.player_ui_caret_blink_visible()
            && let Some(edit_id) = self.player_ui_text_editing_id
        {
            rebuild_caret_buffer(self, edit_id);
        }
    }

    /// `true` si alguna pantalla compuesta (jugador y/o menú) tiene algún
    /// objeto con animación en curso (loop siempre; one-shot hasta
    /// `delay + duration`).
    pub fn player_ui_has_active_object_animation(&self) -> bool {
        let layers = self.player_ui_render_screen_layers();
        if layers.is_empty() {
            return false;
        }
        let t = self.player_ui_animation_epoch.elapsed().as_secs_f32();
        layers.iter().any(|(key, _is_menu_layer)| {
            self.player_ui_objects.get(key).is_some_and(|list| {
                list.iter().any(|o| {
                    o.animation.is_animated()
                        && o.animation_duration.is_finite()
                        && o.animation_duration > 0.0
                        && (o.animation_loop
                            || t < o.animation_delay.max(0.0) + o.animation_duration)
                })
            })
        })
    }
}

/// Vértices de un objeto animados (escala sobre el centro del bbox +
/// offset) en el clon del rebuild; devuelve el alfa a aplicar al relleno.
/// `+y` del evaluador = abajo en pantalla; en NDC se resta.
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

/// Marco de una caja de texto en edición (relleno/borde según selección o
/// edición, discos de esquina si está seleccionada). El texto en sí lo
/// pinta el pase egui, encima de este marco.
fn append_text_box_gizmo_verts(
    verts: &mut Vec<GizmoVertex>,
    boxes: &[PlayerUiTextBox],
    selected: Option<u32>,
    editing: Option<u32>,
    show_handles: bool,
) {
    for b in boxes {
        let hw = b.width * 0.5;
        let hh = b.height * 0.5;
        let is_selected = selected == Some(b.id);
        let is_editing = editing == Some(b.id);
        let fill = if is_editing {
            [0.22_f32, 0.48, 0.95, 0.48]
        } else if is_selected {
            [0.2_f32, 0.46, 0.9, 0.42]
        } else {
            [0.18_f32, 0.42, 0.88, 0.38]
        };
        let border = if is_editing {
            [1.0_f32, 0.92, 0.35, 0.95]
        } else if is_selected && !show_handles {
            // Multiselección: contorno amarillo sin discos de resize.
            [1.0_f32, 0.85, 0.2, 0.95]
        } else if is_selected {
            [0.98_f32, 0.99, 1.0, 0.95]
        } else {
            [0.92_f32, 0.94, 1.0, 0.88]
        };
        push_quad(
            verts,
            [b.center_x - hw, b.center_y - hh, 0.0],
            [b.center_x + hw, b.center_y - hh, 0.0],
            [b.center_x + hw, b.center_y + hh, 0.0],
            [b.center_x - hw, b.center_y + hh, 0.0],
            fill,
        );
        let (x0, y0, x1, y1) = box_corners(super::config::UiHudRect {
            center_x: b.center_x,
            center_y: b.center_y,
            width: b.width,
            height: b.height,
        });
        push_line_segment(verts, [x0, y0, 0.0], [x1, y0, 0.0], border);
        push_line_segment(verts, [x1, y0, 0.0], [x1, y1, 0.0], border);
        push_line_segment(verts, [x1, y1, 0.0], [x0, y1, 0.0], border);
        push_line_segment(verts, [x0, y0, 0.0], [x0, y1, 0.0], border);

        if is_selected && !is_editing && show_handles {
            let handle_color = [1.0_f32, 0.85, 0.2, 0.95];
            for (cx, cy) in [(x0, y1), (x1, y1), (x0, y0), (x1, y0)] {
                push_handle_disc(verts, cx, cy, HANDLE_RADIUS, handle_color);
            }
        }
    }
}

/// Estilo de una caja de texto: tinte y tamaño persistidos (px a 1080p
/// reescalados por `vh / 1080`, como el botón) dentro del rect existente; la
/// caja no crece con el contenido (su tamaño lo fijan drag/resize). Fallback
/// histórico solo si `font_size` es `0`/no finito en memoria (instancia creada
/// por código sin pasar por el alta): tamaño derivado de la altura del rect
/// vía [`hud_style`] (`0.62·h`); con saves nuevos el campo siempre trae valor.
fn text_box_style(
    b: &PlayerUiTextBox,
    family: FontFamily,
    width_px: u32,
    height_px: u32,
    language: &str,
    vw: f32,
    vh: f32,
) -> TextStyle {
    if b.font_size > 0.0 && b.font_size.is_finite() {
        let font_size_px = b.font_size * super::config::hud_layout_scale(vw, vh);
        hud_button_style(
            family,
            width_px,
            height_px,
            b.text_color,
            Some(language),
            font_size_px,
        )
    } else {
        hud_style(family, width_px, height_px, b.text_color, Some(language))
    }
}

/// Cursor de texto (parpadeante) de la caja en edición del editor: el pase
/// egui no edita cajas en edición (eso es el editor), así que el caret sigue
/// siendo un segmento NDC, con el mismo estilo que los glifos egui de la caja.
fn rebuild_caret_buffer(state: &mut State, edit_id: u32) {
    let Some(b) = state.player_ui_boxes_for_id(edit_id).cloned() else {
        state.player_ui_caret_buffer =
            crate::engine3d::gizmo::build_from_vertices(&state.vulkan, &[]);
        return;
    };
    let Ok(resolved) = state.i18n.resolve(&b.text) else {
        state.player_ui_caret_buffer =
            crate::engine3d::gizmo::build_from_vertices(&state.vulkan, &[]);
        return;
    };
    let Ok(family) = state.i18n.ensure_font(&b.font_path, &b.font_name) else {
        state.player_ui_caret_buffer =
            crate::engine3d::gizmo::build_from_vertices(&state.vulkan, &[]);
        return;
    };
    let vw = state.size.width.max(1) as f32;
    let vh = state.size.height.max(1) as f32;
    let rect = super::config::effective_hud_rect(b.ui_hud_rect(), vw, vh);
    let (width_px, height_px) = super::font::hud_pixel_size(rect, vw, vh);
    let language = state.i18n.text_shaping_language(&b.text);
    // Mismo estilo que los glifos: el caret debe seguir al tamaño persistido.
    let style = text_box_style(&b, family, width_px, height_px, &language, vw, vh);
    let caret = state.player_ui_text_caret;
    let Some(line) = text_caret_line_ndc(
        state.i18n.text_system_mut(),
        &resolved.display,
        caret,
        &style,
        &rect,
        vw,
        vh,
    ) else {
        state.player_ui_caret_buffer =
            crate::engine3d::gizmo::build_from_vertices(&state.vulkan, &[]);
        return;
    };
    let mut verts = Vec::new();
    push_line_segment(
        &mut verts,
        [line.x, line.y0, 0.0],
        [line.x, line.y1, 0.0],
        [1.0, 1.0, 1.0, 0.95],
    );
    state.player_ui_caret_buffer =
        crate::engine3d::gizmo::build_from_vertices(&state.vulkan, &verts);
}
