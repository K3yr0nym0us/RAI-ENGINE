use std::collections::HashMap;

use ash::vk;
use egui::epaint::Primitive;
use egui::{OutputCommand, RawInput, Rect, TextureId, Vec2, ViewportId, ViewportInfo};
use rai_engine_ui::overlay::{EguiOverlayBackground, EguiOverlayTarget, record_egui_overlay};
use rai_engine_vulkan::{FrameTarget, SharedGpu};

use super::context::EguiHud;
use super::dispatch::draw_hud_item;
use super::input::EguiHudInput;
use super::outcome::HudOutcome;
use super::snapshot::HudSnapshot;
use super::style::paint_selected_outline;

pub struct HudFrameParams<'a> {
    pub vulkan: &'a SharedGpu,
    pub frame: &'a FrameTarget,
    pub ppp: f32,
    pub hud: &'a mut EguiHud,
    pub input: &'a mut EguiHudInput,
    pub snapshot: &'a HudSnapshot,
    pub menu_open: bool,
    pub interact: bool,
}

/// Render one HUD egui pass over an already-recorded scene frame.
/// Returns the outcome to be applied by engine glue (state/window side effects).
/// Never panics on Vulkan/egui draw failure; logs and returns the outcome.
pub fn render_hud_frame(params: HudFrameParams<'_>) -> HudOutcome {
    let HudFrameParams {
        vulkan,
        frame,
        ppp,
        hud,
        input,
        snapshot,
        menu_open,
        interact,
    } = params;

    let viewport_pts = egui::vec2(
        frame.extent.width as f32 / ppp,
        frame.extent.height as f32 / ppp,
    );
    let events = std::mem::take(&mut input.events);
    let focused = input.focused;
    let command = frame.command;
    let slot = frame.slot;
    let color_view = frame.color_view;
    let area = vk::Rect2D {
        offset: frame.offset,
        extent: frame.extent,
    };
    let offset_pts = egui::vec2(frame.offset.x as f32 / ppp, frame.offset.y as f32 / ppp);
    let device = vulkan.device().clone();
    let full_extent = vulkan.extent();

    let mut outcome = HudOutcome::default();
    let mut primitives: Vec<egui::ClippedPrimitive>;
    let mut draw_failed = false;

    {
        if !interact && let Some(widget_id) = input.focused_widget_id.take() {
            // Sin interacci�n (edici�n o men� cerrado) el foco egui de
            // un TextEdit no debe sobrevivir al siguiente pase.
            hud.surrender_focus(widget_id);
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
                    snapshot,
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
        let texture_frees: Vec<egui::TextureId> = full_output.textures_delta.free.drain().collect();
        // `platform_output` m�s all� de cursor/copia no se aplica: en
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

    if draw_failed || primitives.is_empty() {
        return outcome;
    }
    // Las primitivas van en puntos del viewport; el renderer dibuja en
    // espacio de ventana completa (viewport en (0,0) con la extensi�n
    // del swapchain), as� que en embebido hay que desplazarlas por el
    // offset f�sico del viewport convertido a puntos. El �rea de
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
    outcome
}
