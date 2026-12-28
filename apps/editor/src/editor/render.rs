//! Contexto Vulkan/egui del editor, apoyado en el núcleo Ash compartido con los motores.
//!
//! No crea instancia, device ni swapchain propios: usa `SharedGpu`, el mismo que el motor
//! 3D. En ventana única graba la escena del motor y la UI de egui en el mismo command
//! buffer: la escena dentro del rectángulo del `CentralPanel` y egui encima.

use ash::vk;
use rai_engine_ui::overlay::{
    EguiOverlayBackground, EguiOverlayTarget, OverlayRenderer, create_overlay_renderer,
    record_egui_overlay,
};
use rai_engine_ui::textures::{EguiTextureSync, PendingTextureOp};
use rai_engine_vulkan::{FrameAcquire, SharedGpu, VulkanOptions};
use winit::dpi::PhysicalSize;
use winit::window::Window;

use super::theme;

pub struct EditorGpu {
    // Orden de destrucción: egui → texturas (en `Drop` tras wait idle) → device.
    egui_renderer: OverlayRenderer,
    textures: EguiTextureSync,
    gpu: SharedGpu,
    clear: vk::ClearValue,
    pending_texture_ops: Vec<PendingTextureOp>,
}

impl EditorGpu {
    pub fn new(window: &Window, options: VulkanOptions) -> Result<Self, String> {
        let gpu = SharedGpu::new(window, &options).map_err(|error| error.to_string())?;
        let format = gpu.swapchain_format();
        let textures = EguiTextureSync::new(gpu.clone())?;

        let egui_renderer = create_overlay_renderer(&gpu, format)
            .map_err(|error| format!("No se pudo crear el renderer egui: {error}"))?;

        Ok(Self {
            egui_renderer,
            textures,
            gpu,
            clear: vk::ClearValue {
                color: vk::ClearColorValue {
                    float32: theme::clear_color(),
                },
            },
            pending_texture_ops: Vec::new(),
        })
    }

    /// Copia del contexto para que el motor 3D comparta device y swapchain.
    pub fn shared_gpu(&self) -> SharedGpu {
        self.gpu.clone()
    }

    pub fn max_texture_dimension_2d(&self) -> u32 {
        self.gpu.max_image_dimension()
    }

    pub fn resize(&mut self, size: PhysicalSize<u32>) -> Result<(), String> {
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        self.gpu
            .resize(size.width, size.height)
            .map_err(|error| error.to_string())
    }

    /// Dibuja un frame completo: escena opcional del motor + egui, y lo presenta.
    ///
    /// `build` construye la UI de egui y devuelve el rect del viewport que el
    /// layout de ESTE frame dejó en el panel central (puntos egui, coordenadas
    /// de ventana); la escena se graba en su equivalente físico. Componer sobre
    /// ese rect —y no sobre el del frame anterior— es lo que mantiene el HUD
    /// dentro del área visible cuando el rect cambia sin resize de ventana
    /// (sidebars, consola). `viewport` (rect del frame anterior) solo cubre el
    /// caso en que el build no dejó rect. Devuelve el retraso de repintado que
    /// egui solicita.
    pub fn render(
        &mut self,
        window: &Window,
        egui_ctx: &egui::Context,
        egui_state: &mut egui_winit::State,
        mut build: impl FnMut(&mut egui::Ui) -> Option<egui::Rect>,
        engine: Option<&mut crate::editor::host::InProcessEngine>,
        viewport: Option<egui::Rect>,
    ) -> Result<std::time::Duration, String> {
        let raw_input = egui_state.take_egui_input(window);
        let cursor_captured = engine.as_ref().is_some_and(|app| app.is_cursor_captured());
        let mut built_viewport: Option<egui::Rect> = None;
        let mut full_output = {
            crate::editor_profile_scope!("egui/run_ui");
            let _timing =
                rai_engine_3d::frame_timing::Span::new(rai_engine_3d::frame_timing::Stage::Ui);
            egui_ctx.run_ui(raw_input, |ui| {
                built_viewport = build(ui);
            })
        };
        let viewport = scene_viewport(built_viewport, viewport);
        // Extraemos los deltas: egui exige vaciar `textures_delta` antes de
        // soltarlo (debug_assert en builds debug), también en early-returns.
        let texture_sets = std::mem::take(&mut full_output.textures_delta.set);
        let texture_frees = std::mem::take(&mut full_output.textures_delta.free);
        egui_state.handle_platform_output(window, full_output.platform_output);
        // egui_winit vuelve a mostrar el cursor al aplicar el icono; en modo play
        // el cursor debe permanecer oculto aunque la UI siga dibujándose.
        if cursor_captured {
            window.set_cursor_visible(false);
        }

        let mut primitives = {
            crate::editor_profile_scope!("egui/tessellate");
            let _timing =
                rai_engine_3d::frame_timing::Span::new(rai_engine_3d::frame_timing::Stage::Egui);
            egui_ctx.tessellate(full_output.shapes, full_output.pixels_per_point)
        };
        let repaint_delay = full_output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|output| output.repaint_delay)
            .unwrap_or(std::time::Duration::ZERO);

        let frame = {
            crate::editor_profile_scope!("editor/begin_frame");
            let _timing =
                rai_engine_3d::frame_timing::Span::new(rai_engine_3d::frame_timing::Stage::GpuWait);
            match self.gpu.begin_frame() {
                Ok(frame) => frame,
                // `Skip` = sin imagen esta vez (acquire vencido, p. ej. surface
                // recién ocluida): se reintenta el frame siguiente sin recrear el
                // swapchain; recrear es solo para `Outdated`.
                Err(FrameAcquire::Skip) => {
                    crate::editor_profile_scope!("editor/frame_skipped");
                    EguiTextureSync::stash_skipped(
                        &mut self.pending_texture_ops,
                        texture_sets,
                        texture_frees,
                    );
                    return Ok(std::time::Duration::ZERO);
                }
                Err(FrameAcquire::Outdated) => {
                    EguiTextureSync::stash_skipped(
                        &mut self.pending_texture_ops,
                        texture_sets,
                        texture_frees,
                    );
                    self.reconfigure(window)?;
                    return Ok(std::time::Duration::ZERO);
                }
                Err(FrameAcquire::Fail(error)) => {
                    EguiTextureSync::stash_skipped(
                        &mut self.pending_texture_ops,
                        texture_sets,
                        texture_frees,
                    );
                    return Err(error.to_string());
                }
            }
        };

        let current_sets = texture_sets
            .into_iter()
            .map(|(id, deltas)| (id, deltas.into_iter().collect()))
            .collect::<Vec<_>>();
        let textures_started = std::time::Instant::now();
        {
            crate::editor_profile_scope!("editor/egui_textures");
            self.textures
                .apply(
                    &mut self.egui_renderer,
                    frame.command,
                    frame.slot,
                    &mut self.pending_texture_ops,
                    current_sets,
                )
                .map_err(|error| format!("No se pudieron subir texturas egui: {error}"))?;
            self.textures.remap(&mut primitives);
        }
        rai_engine_3d::frame_timing::add_since(
            rai_engine_3d::frame_timing::Stage::Egui,
            textures_started,
        );

        let command = frame.command;
        let extent = frame.extent;

        // Escena del motor en el rectángulo del viewport, si está disponible.
        let scene_area = if let (Some(app), Some(rect)) = (engine, viewport) {
            match scene_rect(rect, full_output.pixels_per_point, extent) {
                Some(area) => {
                    let scene_frame = rai_engine_3d::vulkan::FrameTarget {
                        offset: area.offset,
                        extent: area.extent,
                        ..frame
                    };
                    crate::editor_profile_scope!("editor/scene_render");
                    let result = match app {
                        crate::editor::host::InProcessEngine::Three(app) => {
                            app.render_scene(&scene_frame)
                        }
                        crate::editor::host::InProcessEngine::Two(app) => {
                            app.render_scene(&scene_frame)
                        }
                    };
                    match result {
                        Ok(()) => Some(area),
                        Err(error) => {
                            log::warn!("[editor] no se pudo grabar la escena: {error:?}");
                            None
                        }
                    }
                }
                None => None,
            }
        } else {
            None
        };

        let background = if scene_area.is_some() {
            EguiOverlayBackground::Scene
        } else {
            EguiOverlayBackground::Clear(self.clear)
        };
        let target = EguiOverlayTarget {
            command,
            color_image: frame.color_image,
            color_view: frame.color_view,
            extent,
            render_area: vk::Rect2D {
                offset: vk::Offset2D::default(),
                extent,
            },
            pixels_per_point: full_output.pixels_per_point,
        };
        let record_started = std::time::Instant::now();
        {
            crate::editor_profile_scope!("editor/egui_record");
            unsafe {
                record_egui_overlay(
                    self.gpu.device(),
                    &mut self.egui_renderer,
                    &target,
                    background,
                    &primitives,
                    true,
                )
            }
            .map_err(|error| format!("No se pudo grabar egui: {error}"))?;
        }
        rai_engine_3d::frame_timing::add_since(
            rai_engine_3d::frame_timing::Stage::Egui,
            record_started,
        );

        let presented = {
            crate::editor_profile_scope!("editor/present");
            let _timing =
                rai_engine_3d::frame_timing::Span::new(rai_engine_3d::frame_timing::Stage::Present);
            self.gpu.submit_and_present(&frame)
        };
        match presented {
            Ok(()) | Err(FrameAcquire::Skip) => {}
            Err(FrameAcquire::Outdated) => self.reconfigure(window)?,
            Err(FrameAcquire::Fail(error)) => return Err(error.to_string()),
        }

        let frees: Vec<_> = texture_frees.into_iter().collect();
        self.textures.queue_frees(frame.slot, &frees);

        Ok(repaint_delay)
    }

    fn reconfigure(&mut self, window: &Window) -> Result<(), String> {
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        self.gpu
            .resize(size.width, size.height)
            .map_err(|error| error.to_string())
    }
}

/// Rect sobre el que se compone la escena este frame: manda el que el layout
/// actual (recién construido por egui) dejó en el panel central; el del frame
/// anterior solo vale como fallback si el build no dejó ninguno. Usar el
/// anterior cuando el rect cambia (sidebars, consola, resize) compondría el
/// HUD sobre otra área y el recorte contra la chrome lo dejaría cortado bajo
/// la topbar o la consola.
fn scene_viewport(current: Option<egui::Rect>, previous: Option<egui::Rect>) -> Option<egui::Rect> {
    current.or(previous)
}

/// Convierte el rectángulo del `CentralPanel` (puntos) a píxeles físicos, recortado al swapchain.
fn scene_rect(rect: egui::Rect, pixels_per_point: f32, extent: vk::Extent2D) -> Option<vk::Rect2D> {
    let x = (rect.min.x * pixels_per_point).round() as i32;
    let y = (rect.min.y * pixels_per_point).round() as i32;
    let width = (rect.width() * pixels_per_point).round() as i32;
    let height = (rect.height() * pixels_per_point).round() as i32;
    if width <= 0 || height <= 0 {
        return None;
    }
    let x = x.clamp(0, extent.width as i32);
    let y = y.clamp(0, extent.height as i32);
    let width = width.min(extent.width as i32 - x).max(1) as u32;
    let height = height.min(extent.height as i32 - y).max(1) as u32;
    Some(vk::Rect2D {
        offset: vk::Offset2D { x, y },
        extent: vk::Extent2D { width, height },
    })
}

impl Drop for EditorGpu {
    fn drop(&mut self) {
        let _ = self.gpu.wait_idle();
    }
}

#[cfg(test)]
mod tests {
    use super::{scene_rect, scene_viewport};
    use ash::vk;

    fn viewport() -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(268.0, 46.0), egui::vec2(744.0, 554.0))
    }

    fn extent() -> vk::Extent2D {
        vk::Extent2D {
            width: 1600,
            height: 1000,
        }
    }

    #[test]
    fn maps_viewport_at_100_percent() {
        let area = scene_rect(viewport(), 1.0, extent()).unwrap();
        assert_eq!(area.offset, vk::Offset2D { x: 268, y: 46 });
        assert_eq!(
            area.extent,
            vk::Extent2D {
                width: 744,
                height: 554
            }
        );
    }

    #[test]
    fn maps_viewport_at_125_percent() {
        let area = scene_rect(viewport(), 1.25, extent()).unwrap();
        assert_eq!(area.offset, vk::Offset2D { x: 335, y: 58 });
        assert_eq!(
            area.extent,
            vk::Extent2D {
                width: 930,
                height: 693
            }
        );
    }

    #[test]
    fn maps_viewport_at_150_percent() {
        let area = scene_rect(viewport(), 1.5, extent()).unwrap();
        assert_eq!(area.offset, vk::Offset2D { x: 402, y: 69 });
        assert_eq!(
            area.extent,
            vk::Extent2D {
                width: 1116,
                height: 831
            }
        );
    }

    #[test]
    fn clips_viewport_to_swapchain() {
        let rect = egui::Rect::from_min_size(egui::pos2(1000.0, 900.0), egui::vec2(800.0, 400.0));
        let area = scene_rect(rect, 1.0, extent()).unwrap();
        assert_eq!(area.offset, vk::Offset2D { x: 1000, y: 900 });
        assert_eq!(
            area.extent,
            vk::Extent2D {
                width: 600,
                height: 100
            }
        );
    }

    #[test]
    fn scene_uses_current_layout_rect_not_previous_frame() {
        // El rect que el layout de este frame dejó en el CentralPanel manda
        // sobre el del frame anterior: con la consola/sidebars recién
        // cambiados, componer sobre ese recortaría el HUD contra la chrome.
        let current = egui::Rect::from_min_size(egui::pos2(268.0, 46.0), egui::vec2(744.0, 300.0));
        let previous = egui::Rect::from_min_size(egui::pos2(268.0, 46.0), egui::vec2(744.0, 554.0));
        assert_eq!(scene_viewport(Some(current), Some(previous)), Some(current));
        // Sin rect del build (primer frame), vale el anterior como fallback.
        assert_eq!(scene_viewport(None, Some(previous)), Some(previous));
        assert_eq!(scene_viewport(None, None), None);
    }

    #[test]
    fn rejects_empty_viewport() {
        let rect = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(0.0, 100.0));
        assert!(scene_rect(rect, 1.0, extent()).is_none());
    }
}
