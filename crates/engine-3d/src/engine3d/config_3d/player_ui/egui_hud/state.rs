use std::collections::HashMap;

use ash::vk;
use egui::epaint::Primitive;
use egui::{FontFamily, OutputCommand, RawInput, Rect, TextureId, Vec2, ViewportId, ViewportInfo};
use rai_engine_core::i18n::TextValue;
use rai_engine_ui::overlay::{EguiOverlayBackground, EguiOverlayTarget, record_egui_overlay};
use rai_engine_vulkan::FrameTarget;
use winit::event::WindowEvent;

use super::context::EguiHud;
use super::dispatch::draw_hud_item;
use super::input::winit_cursor_icon;
use super::outcome::{HudAction, HudOutcome};
use super::snapshot::HudSnapshot;
use super::style::paint_selected_outline;
use crate::engine3d::engine::State;

impl State {
    /// `true` cuando el ctx egui del juego debe recibir input: menú UI
    /// abierto en play o edición HUD (misma condición que el ratón de
    /// juego en `host.rs`).
    pub fn egui_hud_input_active(&self) -> bool {
        self.ui_menu_open() || self.player_ui_edit_active
    }

    /// Reenvía un evento de ventana al HUD egui si el input está activo.
    pub fn egui_hud_on_window_event(&mut self, event: &WindowEvent) {
        if self.egui_hud_input_active() {
            self.egui_hud_input.on_window_event(event);
        }
    }

    /// `true` si un TextEdit del HUD tiene el foco en play (el host traga
    /// el teclado para que no llegue ni al menú ni al juego).
    pub fn ui_menu_text_input_focused(&self) -> bool {
        self.player_ui_focused_text_input_id.is_some()
    }

    /// Limpia el foco/transitorios comunes (cerrar menú, salir a edición):
    /// el foco de teclado egui vive en el ctx, así que también se suelta
    /// el widget enfocado conocido.
    pub fn clear_ui_common_play_state(&mut self) {
        self.player_ui_focused_text_input_id = None;
        self.egui_hud_input.hovered_button_key = None;
        let focused_widget = self.egui_hud_input.focused_widget_id.take();
        if let (Some(hud), Some(widget_id)) = (self.egui_hud.as_mut(), focused_widget) {
            hud.ctx
                .memory_mut(|memory| memory.surrender_focus(widget_id));
        }
    }

    /// Familia egui para una fuente de proyecto del elemento (resuelve vía
    /// i18n como el render viejo y anota la fuente a registrar en egui).
    /// `what` describe el elemento para el aviso único de carga.
    pub(super) fn egui_font_family(
        &mut self,
        font_path: &str,
        font_name: &str,
        what: &str,
        fonts: &mut Vec<(String, String)>,
    ) -> FontFamily {
        if font_path.trim().is_empty() {
            return FontFamily::Proportional;
        }
        match self.i18n.ensure_font(font_path, font_name) {
            Ok(rai_engine_core::text::FontFamily::Custom(alias)) => {
                fonts.push((font_path.to_owned(), alias.clone()));
                FontFamily::Name(alias.into())
            }
            Ok(_) => FontFamily::Proportional,
            Err(error) => {
                self.egui_hud_input.warn_once(
                    format!("font:{font_path}"),
                    format!("[player-ui] no se pudo cargar fuente para {what}: {error}"),
                );
                FontFamily::Proportional
            }
        }
    }

    /// Texto resuelto (i18n) de un elemento, con aviso único si falla.
    pub(super) fn egui_resolved_text(&mut self, value: &TextValue, what: &str) -> String {
        match self.i18n.resolve(value) {
            Ok(resolved) => resolved.display,
            Err(_) => {
                self.egui_hud_input.warn_once(
                    format!("text:{what}"),
                    format!("[player-ui] no se pudo resolver texto para {what}"),
                );
                String::new()
            }
        }
    }

    /// Aplica al `State` lo que el pase egui produjo (valores, foco de
    /// tecleo, sincronía de hover del menú, portapapeles y cursor) y
    /// dispara los scripts de click una sola vez, en el momento del soltar.
    fn apply_egui_hud_outcome(&mut self, outcome: HudOutcome, interact: bool) {
        self.player_ui_focused_text_input_id = outcome.focused_text_input;
        self.egui_hud_input.focused_widget_id = outcome.focused_widget_id;

        if interact {
            // Borde de entrada del hover: el foco de menú sigue al cursor,
            // como el viejo `menu_hover_at` (y consume el flash pressed).
            if self.egui_hud_input.hovered_button_key != outcome.hovered_button_key {
                self.egui_hud_input.hovered_button_key = outcome.hovered_button_key.clone();
                self.player_ui_menu_focused_key = outcome.hovered_button_key.clone();
                self.player_ui_menu_pressed_key = None;
            }
        } else {
            self.egui_hud_input.hovered_button_key = None;
        }

        for text in &outcome.copied_texts {
            self.egui_hud_input.write_clipboard(text);
        }

        // Cursor desde egui (en edición manda el editor: no tocar).
        if !self.player_ui_edit_active
            && let Some(icon) = outcome.cursor_icon
            && self.egui_hud_input.cursor_icon != Some(icon)
        {
            self.egui_hud_input.cursor_icon = Some(icon);
            self.window()
                .set_cursor(winit::window::Cursor::Icon(winit_cursor_icon(icon)));
        }

        // Cada cambio lleva su pantalla de origen: con dos capas compuestas
        // (jugador + menú) no hay una única clave para todo el pase.
        for action in outcome.actions {
            match action {
                HudAction::UiClick(target) => {
                    self.player_ui_menu_pressed_key = None;
                    self.run_ui_menu_click(&target);
                }
                HudAction::TextChanged {
                    screen_key,
                    id,
                    value,
                } => {
                    if let Some(list) = self.player_ui_text_inputs.get_mut(&screen_key)
                        && let Some(item) = list.iter_mut().find(|item| item.id == id)
                    {
                        item.text = TextValue::literal(value);
                    }
                }
                HudAction::RangeChanged {
                    screen_key,
                    id,
                    value,
                } => {
                    if let Some(list) = self.player_ui_ranges.get_mut(&screen_key)
                        && let Some(item) = list.iter_mut().find(|item| item.id == id)
                    {
                        item.value = value;
                    }
                }
                HudAction::SelectChanged {
                    screen_key,
                    id,
                    index,
                } => {
                    if let Some(list) = self.player_ui_selects.get_mut(&screen_key)
                        && let Some(item) = list.iter_mut().find(|item| item.id == id)
                    {
                        item.selected = index.min(item.options.len().saturating_sub(1));
                    }
                }
                HudAction::RadioChanged {
                    screen_key,
                    id,
                    index,
                } => {
                    if let Some(list) = self.player_ui_radios.get_mut(&screen_key)
                        && let Some(item) = list.iter_mut().find(|item| item.id == id)
                    {
                        item.selected = index.min(item.options.len().saturating_sub(1));
                    }
                }
            }
        }
    }

    /// Pase egui del juego tras grabar la escena en `frame` (mismo command
    /// buffer). Nunca propaga error: si egui falla se loguea y la escena se
    /// presenta sin la capa egui del HUD.
    pub fn render_egui_hud(&mut self, frame: &FrameTarget) {
        if self.egui_hud_unavailable {
            self.egui_hud_input.events.clear();
            self.player_ui_focused_text_input_id = None;
            return;
        }
        let hud_visible = self.player_ui_hud_visible();
        if self.egui_hud.is_none() {
            if !hud_visible {
                self.egui_hud_input.events.clear();
                return;
            }
            match EguiHud::new(&self.vulkan) {
                Ok(hud) => self.egui_hud = Some(hud),
                Err(error) => {
                    log::error!("[player-ui] HUD egui no disponible: {error}");
                    self.egui_hud_unavailable = true;
                    self.egui_hud_input.events.clear();
                    self.player_ui_focused_text_input_id = None;
                    return;
                }
            }
        }

        let ppp = self.window.scale_factor() as f32;
        let ppp = if ppp > 0.0 { ppp } else { 1.0 };
        self.egui_hud_input.ppp = ppp;
        let viewport_pts = egui::vec2(
            frame.extent.width as f32 / ppp,
            frame.extent.height as f32 / ppp,
        );
        let edit_active = self.player_ui_edit_active;
        let menu_open = self.ui_menu_open();
        let interact = self.preview_playing && !edit_active && menu_open;
        let snapshot = if hud_visible {
            self.egui_hud_snapshot(viewport_pts, ppp)
        } else {
            HudSnapshot::default()
        };
        let events = std::mem::take(&mut self.egui_hud_input.events);
        let focused = self.egui_hud_input.focused;
        let command = frame.command;
        let slot = frame.slot;
        let color_view = frame.color_view;
        let area = vk::Rect2D {
            offset: frame.offset,
            extent: frame.extent,
        };
        let offset_pts = egui::vec2(frame.offset.x as f32 / ppp, frame.offset.y as f32 / ppp);
        let device = self.vulkan.device().clone();
        let full_extent = self.vulkan.extent();

        let mut outcome = HudOutcome::default();
        let mut primitives: Vec<egui::ClippedPrimitive>;
        let mut draw_failed = false;

        {
            let hud = self.egui_hud.as_mut().expect("HUD egui creado arriba");
            if !interact && let Some(widget_id) = self.egui_hud_input.focused_widget_id {
                // Sin interacción (edición o menú cerrado) el foco egui de
                // un TextEdit no debe sobrevivir al siguiente pase.
                hud.ctx
                    .memory_mut(|memory| memory.surrender_focus(widget_id));
            }
            for (path, alias) in &snapshot.fonts {
                hud.register_font(path, alias);
            }
            let textures_map: HashMap<String, TextureId> = snapshot
                .texture_paths
                .iter()
                .filter_map(|path| hud.ensure_texture(path).map(|id| (path.clone(), id)))
                .collect();

            let mut viewports = egui::ViewportIdMap::default();
            viewports.insert(
                ViewportId::ROOT,
                ViewportInfo {
                    native_pixels_per_point: Some(ppp),
                    ..ViewportInfo::default()
                },
            );
            let raw_input = RawInput {
                viewport_id: ViewportId::ROOT,
                viewports,
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, viewport_pts)),
                time: Some(hud.started.elapsed().as_secs_f64()),
                predicted_dt: 1.0 / 60.0,
                events,
                focused,
                ..RawInput::default()
            };
            let mut full_output = hud.ctx.run_ui(raw_input, |ui| {
                // Un solo recorrido en el orden del snapshot (capas en
                // orden, z dentro de cada capa, barras de vida incluidas):
                // el orden de pintado y de registro de widgets de esta
                // pasada ES el orden visual, sin capas intermedias.
                for reference in &snapshot.order {
                    draw_hud_item(
                        ui,
                        &snapshot,
                        *reference,
                        &textures_map,
                        menu_open,
                        &mut outcome,
                    );
                }
                // Gizmo de grupo sobre todo el conjunto (marco + discos de
                // esquina para redimensionar el grupo).
                if let Some(rect) = snapshot.group_bbox {
                    paint_selected_outline(ui.painter(), rect, snapshot.group_handle_radius);
                }
            });
            outcome.cursor_icon = Some(full_output.platform_output.cursor_icon);
            outcome.copied_texts = full_output
                .platform_output
                .commands
                .iter()
                .filter_map(|command| match command {
                    OutputCommand::CopyText(text) => Some(text.clone()),
                    _ => None,
                })
                .collect();
            let texture_sets: Vec<(egui::TextureId, Vec<egui::epaint::ImageDelta>)> = full_output
                .textures_delta
                .set
                .drain()
                .map(|(id, deltas)| (id, deltas.into_iter().collect()))
                .collect();
            let texture_frees: Vec<egui::TextureId> =
                full_output.textures_delta.free.drain().collect();
            // `platform_output` más allá de cursor/copia no se aplica: en
            // embebido el resto del cursor lo fija el ctx del editor.
            primitives = hud
                .ctx
                .tessellate(full_output.shapes, full_output.pixels_per_point);
            if let Err(error) = hud.textures.apply(
                &mut hud.renderer,
                command,
                slot,
                &mut hud.pending,
                texture_sets,
            ) {
                log::error!("[player-ui] no se pudieron subir texturas egui del HUD: {error}");
                hud.textures.queue_frees(slot, &texture_frees);
                draw_failed = true;
            } else {
                hud.textures.remap(&mut primitives);
                hud.textures.queue_frees(slot, &texture_frees);
            }
        }

        // Fuera del borrow del HUD: valores, scripts, portapapeles y cursor.
        self.apply_egui_hud_outcome(std::mem::take(&mut outcome), interact);

        if draw_failed || primitives.is_empty() {
            return;
        }
        // Las primitivas van en puntos del viewport; el renderer dibuja en
        // espacio de ventana completa (viewport en (0,0) con la extensión
        // del swapchain), así que en embebido hay que desplazarlas por el
        // offset físico del viewport convertido a puntos. El área de
        // dibujo de abajo recorta al sub-rect real.
        if offset_pts != Vec2::ZERO {
            for primitive in &mut primitives {
                primitive.clip_rect = primitive.clip_rect.translate(offset_pts);
                match &mut primitive.primitive {
                    Primitive::Mesh(mesh) => {
                        for vertex in &mut mesh.vertices {
                            vertex.pos += offset_pts;
                        }
                    }
                    Primitive::Callback(callback) => {
                        callback.rect = callback.rect.translate(offset_pts);
                    }
                }
            }
        }

        let hud = self.egui_hud.as_mut().expect("HUD egui creado arriba");
        let target = EguiOverlayTarget {
            command,
            color_image: frame.color_image,
            color_view,
            extent: full_extent,
            render_area: area,
            pixels_per_point: ppp,
        };
        let result = unsafe {
            record_egui_overlay(
                &device,
                &mut hud.renderer,
                &target,
                EguiOverlayBackground::Scene,
                &primitives,
                false,
            )
        };
        if let Err(error) = result {
            log::error!("[player-ui] no se pudo grabar el HUD egui: {error}");
        }
    }
}
