//! Ventana nativa winit independiente para las modales del editor.
//!
//! Comparte el `SharedGpu` del editor (mismo device) y crea su propia superficie.
//! Cada modal se dibuja en su propia ventana, fuera del viewport del motor; el
//! contenido vive en los módulos `ui::*_modal` y esta ventana solo aporta el
//! ciclo de vida y el render. El editor de emisores no usa esta ventana: es una
//! modal egui dentro del viewport principal (ver `ui::particles_config_modal`).

use std::sync::Arc;

use ash::vk;
use egui_ash_renderer::{
    DynamicRendering, Options, RenderMode, Renderer, allocator::DefaultAllocator,
};
use rai_engine_vulkan::gpu::cmd_image_barrier;
use rai_engine_vulkan::select::is_srgb_format;
use rai_engine_vulkan::{FRAMES_IN_FLIGHT, FrameAcquire, PresentTarget, SharedGpu};
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowButtons, WindowId};

use super::app::EditorApp;
use super::cli::Locale;
use super::theme;
use rai_engine_ui::textures::{EguiTextureSync, PendingTextureOp};

/// Modal mostrada en la ventana externa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NativeModal {
    /// Inspector de la entidad seleccionada.
    EntityProperties,
    /// Selector de modelos para «Reemplazar modelo», abierto desde propiedades
    /// como ventana nativa aparte.
    ModelPicker,
    /// Confirmación para convertir una entidad en blueprint. Sustituye al
    /// inspector mientras está abierta y lo reabre al confirmar o cancelar.
    ConvertToBlueprint,
    RemoveAsset,
    ExitConfirm,
    DeleteScene,
    CreateScene,
    DeleteUiScreen,
    CreateUiScreen,
    RenameUiScreen,
    ControlBindings,
    WorldGen,
    Plugins,
    HudEditor,
    QuickBuild,
    /// Biblioteca de modelos: pestañas por categoría, rejilla e importación.
    ModelLibrary,
    /// Varios modelos dentro de un mismo archivo: elegir agrupación/categoría.
    ModelSplit,
    SocketConfig,
    SceneScript,
    SceneVisualScript,
    /// Script Rhai de una pantalla UI Menu.
    UiScreenScript,
    /// Formulario de creación/edición de un tooltip de interacción.
    InteractionTooltip,
    /// Confirmación de borrado de un tooltip.
    DeleteInteractionTooltip,
    /// Editor nativo del script asignado a un tooltip.
    TooltipScriptEditor,
    /// Confirmación de quitar el script/nodo de un tooltip.
    RemoveTooltipScript,
    /// Panel de profiling de puffin (solo con la feature `profiling`): ventana
    /// nativa auxiliar, coexistente con la modal principal, como el selector.
    /// Sin la feature nunca se construye (el host solo la crea con profiling).
    #[cfg_attr(not(feature = "profiling"), allow(dead_code))]
    Profiler,
    /// Configuración de un elemento HUD colocado (mini-modal del alta o del
    /// clic derecho): ventana nativa auxiliar y coexistente, como el selector.
    ElementConfig,
    /// Shape picker for the terraforming tool: Circle / Square / Triangle.
    TerraformShape,
}

/// Ancho interior (puntos egui), alineado con el diseño de las modales nativas.
const INNER_WIDTH: f64 = 380.0;
const MIN_INNER_HEIGHT: f64 = 120.0;
/// Ancho mínimo del modal de propiedades: lo suficiente para una pestaña y sus
/// campos. El ancho real lo manda `content_width` (solo las pestañas visibles).
const ENTITY_PROPS_WIDTH: f64 = 360.0;
const ENTITY_PROPS_HEIGHT: f64 = 560.0;
/// El selector de modelos es solo un combo + un botón: ventana compacta que se
/// ajusta a su contenido.
const MODEL_PICKER_WIDTH: f64 = 300.0;
/// Alto suficiente para el rótulo del modelo actual, el combo y el botón: la
/// ventana es de tamaño fijo (no redimensionable), así que debe caber todo.
const MODEL_PICKER_HEIGHT: f64 = 175.0;
const MODEL_PICKER_MIN_WIDTH: f64 = 260.0;
/// El selector de blueprints también usa tamaño fijo.
const QUICKBUILD_WIDTH: f64 = 720.0;
const QUICKBUILD_HEIGHT: f64 = 520.0;
/// La biblioteca de modelos reutiliza el tamaño ancho del selector de
/// blueprints para las siete pestañas y la rejilla de tarjetas.
const MODEL_LIBRARY_WIDTH: f64 = QUICKBUILD_WIDTH;
const MODEL_LIBRARY_HEIGHT: f64 = QUICKBUILD_HEIGHT;
/// Variantes de un modelo: tabla de piezas + categorías por variante.
const MODEL_SPLIT_WIDTH: f64 = 680.0;
/// Alto inicial holgado para que el primer layout no recorte contenido; el
/// alto real se mide y la ventana se ajusta cada frame.
const MODEL_SPLIT_HEIGHT: f64 = 700.0;
const MODEL_SPLIT_MIN_WIDTH: f64 = 560.0;
/// El editor de sockets crece con su contenido (ancho base, sin alto fijo).
const SOCKETS_WIDTH: f64 = 460.0;
const SOCKETS_INITIAL_HEIGHT: f64 = 240.0;
/// El editor de scripts reemplaza la modal `lg` del renderer.
const SCRIPT_WIDTH: f64 = 820.0;
const SCRIPT_HEIGHT: f64 = 620.0;
/// El editor de nodos era una modal `xl` redimensionable en el renderer.
const VISUAL_SCRIPT_WIDTH: f64 = 1180.0;
const VISUAL_SCRIPT_HEIGHT: f64 = 760.0;
const VISUAL_SCRIPT_MIN_WIDTH: f64 = 900.0;
const VISUAL_SCRIPT_MIN_HEIGHT: f64 = 560.0;
/// La modal de controles era `xl` en el renderer (1140 de contenido + 48 de padding).
const CONTROLS_WIDTH: f64 = 1188.0;
const CONTROLS_HEIGHT: f64 = 460.0;
/// El generador de mundo necesita más ancho que `lg`: terreno y reparto de
/// blueprints van uno al lado del otro (antes `xl` medía 1140 + 48 de padding).
const WORLDGEN_WIDTH: f64 = 1140.0;
const WORLDGEN_HEIGHT: f64 = 780.0;
/// La modal de Plugins ya no tiene tamaño fijo: su ancho/alto iniciales se
/// derivan del nº de tarjetas y del mensaje visible (ver
/// `plugins_modal::window_layout_for_content`).
/// El editor de HUD usa un ancho de trabajo compacto y alto adaptativo.
const HUD_WIDTH: f64 = 420.0;
const HUD_HEIGHT: f64 = 360.0;
/// Editor del script asignado a un tooltip (520 de contenido + 48 de padding).
const TOOLTIP_SCRIPT_WIDTH: f64 = 568.0;
const TOOLTIP_SCRIPT_HEIGHT: f64 = 560.0;
/// Config de un elemento HUD: una tarjeta (≈360-420 px) con scroll interno.
const ELEMENT_CONFIG_WIDTH: f64 = 420.0;
const ELEMENT_CONFIG_HEIGHT: f64 = 480.0;
const ELEMENT_CONFIG_MIN_WIDTH: f64 = 320.0;
const ELEMENT_CONFIG_MIN_HEIGHT: f64 = 220.0;
/// El panel de puffin nacía como `egui::Window` de 1024×600: se conserva.
const PROFILER_WIDTH: f64 = 1024.0;
const PROFILER_HEIGHT: f64 = 600.0;
const PROFILER_MIN_WIDTH: f64 = 640.0;
const PROFILER_MIN_HEIGHT: f64 = 400.0;
/// Terraforming shape picker: intro line + three stacked full-width buttons.
const TERRAFORM_PICKER_WIDTH: f64 = 340.0;
const TERRAFORM_PICKER_HEIGHT: f64 = 300.0;

fn uses_dynamic_size(kind: NativeModal) -> bool {
    matches!(
        kind,
        NativeModal::SocketConfig
            | NativeModal::EntityProperties
            | NativeModal::HudEditor
            | NativeModal::ElementConfig
            | NativeModal::ModelSplit
    )
}

fn dynamic_content_size(
    app: &EditorApp,
    kind: NativeModal,
    base_width: f64,
    current_width: f64,
) -> (f64, f64) {
    let content_height = match kind {
        NativeModal::EntityProperties => app.entity_properties.content_height,
        NativeModal::HudEditor => app.hud_editor.content_height,
        NativeModal::ElementConfig => app.hud_editor.mini_content_height,
        NativeModal::ModelSplit => app.model_split.content_height,
        _ => app.socket_config.content_height,
    };
    let width = match kind {
        NativeModal::EntityProperties => {
            f64::from(app.entity_properties.content_width).max(base_width)
        }
        NativeModal::HudEditor | NativeModal::ElementConfig => current_width.max(base_width),
        _ => base_width,
    };
    (
        width,
        f64::from(content_height).ceil().max(MIN_INNER_HEIGHT),
    )
}

pub(crate) struct ModalWindow {
    window: Arc<Window>,
    present: PresentTarget,
    egui_renderer: Option<Renderer<DefaultAllocator>>,
    textures: EguiTextureSync,
    pending_texture_ops: Vec<PendingTextureOp>,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    clear: vk::ClearValue,
    parent_pos: Option<PhysicalPosition<i32>>,
    parent_outer: PhysicalSize<u32>,
    fitted: bool,
    /// Las confirmaciones se ajustan al contenido; el resto usa tamaño fijo.
    fit_to_content: bool,
    /// Las ventanas dinámicas se reajustan cada frame a medida que crece su contenido.
    dynamic_size: bool,
    /// Ancho base elegido al abrir (se mantiene al reajustar la altura).
    base_width: f64,
    kind: NativeModal,
    /// Idioma con el que se calculó el título; se refresca si cambia en el editor.
    locale: Locale,
    /// `WindowEvent::Occluded`: DWM no va a completar un present FIFO de esta surface.
    occluded: bool,
}

impl ModalWindow {
    pub(crate) fn open(
        event_loop: &ActiveEventLoop,
        gpu: SharedGpu,
        beside: &Window,
        icon: Option<winit::window::Icon>,
        kind: NativeModal,
        title: String,
    ) -> Result<Self, String> {
        Self::open_at(event_loop, gpu, beside, icon, kind, title, None)
    }

    /// Como [`Self::open`] pero con posición exterior inicial en pantalla
    /// (la config de elemento HUD nace en la esquina del viewport, no centrada).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn open_at(
        event_loop: &ActiveEventLoop,
        gpu: SharedGpu,
        beside: &Window,
        icon: Option<winit::window::Icon>,
        kind: NativeModal,
        title: String,
        outer_position: Option<PhysicalPosition<i32>>,
    ) -> Result<Self, String> {
        // Windows ignora `request_inner_size` en ventanas no redimensionables,
        // así que el ancho inicial es el definitivo: se limita al 90 % del
        // editor para que la modal nunca se corte en el costado de la pantalla.
        let scale = beside.scale_factor();
        let max_initial_width = (f64::from(beside.outer_size().width) / scale) * 0.9;
        let (width, height) = match kind {
            NativeModal::EntityProperties => (ENTITY_PROPS_WIDTH, ENTITY_PROPS_HEIGHT),
            NativeModal::ModelPicker => (MODEL_PICKER_WIDTH, MODEL_PICKER_HEIGHT),
            NativeModal::QuickBuild => (QUICKBUILD_WIDTH, QUICKBUILD_HEIGHT),
            NativeModal::ModelLibrary => (MODEL_LIBRARY_WIDTH, MODEL_LIBRARY_HEIGHT),
            NativeModal::ModelSplit => (MODEL_SPLIT_WIDTH, MODEL_SPLIT_HEIGHT),
            NativeModal::SocketConfig => (SOCKETS_WIDTH, SOCKETS_INITIAL_HEIGHT),
            NativeModal::SceneScript => (SCRIPT_WIDTH, SCRIPT_HEIGHT),
            NativeModal::UiScreenScript => (SCRIPT_WIDTH, SCRIPT_HEIGHT),
            NativeModal::SceneVisualScript => (VISUAL_SCRIPT_WIDTH, VISUAL_SCRIPT_HEIGHT),
            NativeModal::ControlBindings => (CONTROLS_WIDTH, CONTROLS_HEIGHT),
            NativeModal::WorldGen => (WORLDGEN_WIDTH, WORLDGEN_HEIGHT),
            // Sin app al crear: tamaño inicial desde el catálogo (sin
            // instalación ni mensaje); el primer frame ya reajusta al estado real.
            NativeModal::Plugins => {
                let layout = crate::editor::ui::plugins_modal::window_layout_for_content(
                    crate::editor::ui::plugins_modal::card_count(),
                    false,
                    false,
                    max_initial_width as f32,
                );
                (f64::from(layout.width), f64::from(layout.estimated_height))
            }
            NativeModal::HudEditor => (HUD_WIDTH, HUD_HEIGHT),
            NativeModal::ElementConfig => (ELEMENT_CONFIG_WIDTH, ELEMENT_CONFIG_HEIGHT),
            NativeModal::TooltipScriptEditor => (TOOLTIP_SCRIPT_WIDTH, TOOLTIP_SCRIPT_HEIGHT),
            NativeModal::Profiler => (PROFILER_WIDTH, PROFILER_HEIGHT),
            NativeModal::TerraformShape => (TERRAFORM_PICKER_WIDTH, TERRAFORM_PICKER_HEIGHT),
            _ => (INNER_WIDTH, 320.0),
        };
        let width = width.min(max_initial_width).max(320.0);
        // Propiedades, HUD y Plugins también deben poder crecer/encoger: con
        // `resizable=false` Windows ignora `request_inner_size` y deja el
        // tamaño inicial fijo.
        let resizable = matches!(
            kind,
            NativeModal::SceneVisualScript
                | NativeModal::EntityProperties
                | NativeModal::HudEditor
                | NativeModal::ElementConfig
                | NativeModal::UiScreenScript
                | NativeModal::Plugins
                | NativeModal::Profiler
        );
        let (min_width, min_height) = match kind {
            NativeModal::SceneVisualScript => (VISUAL_SCRIPT_MIN_WIDTH, VISUAL_SCRIPT_MIN_HEIGHT),
            NativeModal::EntityProperties => (ENTITY_PROPS_WIDTH, MIN_INNER_HEIGHT),
            NativeModal::ModelPicker => (MODEL_PICKER_MIN_WIDTH, MIN_INNER_HEIGHT),
            NativeModal::ModelSplit => (MODEL_SPLIT_MIN_WIDTH, 360.0),
            NativeModal::HudEditor => (HUD_WIDTH, 220.0),
            NativeModal::ElementConfig => (ELEMENT_CONFIG_MIN_WIDTH, ELEMENT_CONFIG_MIN_HEIGHT),
            NativeModal::Profiler => (PROFILER_MIN_WIDTH, PROFILER_MIN_HEIGHT),
            _ => (320.0, MIN_INNER_HEIGHT),
        };
        let mut attributes = Window::default_attributes()
            .with_title(title)
            .with_inner_size(LogicalSize::new(width, height))
            .with_min_inner_size(LogicalSize::new(min_width, min_height))
            .with_resizable(resizable)
            // El selector solo tiene botón de cerrar: ni minimizar ni maximizar.
            .with_enabled_buttons(if kind == NativeModal::ModelPicker {
                WindowButtons::CLOSE
            } else {
                WindowButtons::all()
            })
            // Estas ventanas acompañan al viewport: nunca deben quedar detrás
            // de la ventana nativa del motor (p. ej. para elegir huesos clickeando
            // en la escena con la modal de sockets abierta).
            // Estas ventanas acompañan al viewport: nunca deben quedar detrás
            // de la ventana nativa del motor (p. ej. para elegir huesos clickeando
            // en la escena con la modal de sockets abierta).
            .with_window_level(winit::window::WindowLevel::AlwaysOnTop)
            .with_visible(false);
        if let Some(icon) = icon {
            attributes = attributes.with_window_icon(Some(icon));
        }

        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .map_err(|error| format!("No se pudo crear la ventana modal: {error}"))?,
        );
        let parent_pos = beside.outer_position().ok();
        let parent_outer = beside.outer_size();
        if let Some(position) = outer_position {
            window.set_outer_position(position);
        } else if let Some(parent_pos) = parent_pos {
            set_centered_over_parent(&window, parent_pos, parent_outer, window.inner_size());
        }
        let present =
            PresentTarget::new(gpu, window.as_ref()).map_err(|error| error.to_string())?;
        let format = present.swapchain_format();
        let textures = EguiTextureSync::new(present.gpu().clone())?;

        let egui_renderer = Renderer::with_default_allocator(
            present.gpu().instance(),
            present.gpu().physical_device(),
            present.gpu().device().clone(),
            RenderMode::DynamicRendering(DynamicRendering {
                color_attachment_format: format,
                depth_attachment_format: None,
                stencil_attachment_format: None,
            }),
            Options {
                in_flight_frames: FRAMES_IN_FLIGHT,
                enable_depth_test: false,
                enable_depth_write: false,
                srgb_framebuffer: is_srgb_format(format),
            },
        )
        .map_err(|error| format!("No se pudo crear el renderer de la modal: {error}"))?;

        let egui_ctx = egui::Context::default();
        theme::apply(&egui_ctx);
        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            window.as_ref(),
            Some(window.scale_factor() as f32),
            Some(winit::window::Theme::Dark),
            Some(present.gpu().max_image_dimension() as usize),
        );

        window.set_visible(true);
        window.focus_window();
        window.request_redraw();

        Ok(Self {
            window,
            present,
            egui_renderer: Some(egui_renderer),
            textures,
            pending_texture_ops: Vec::new(),
            egui_ctx,
            egui_state,
            clear: vk::ClearValue {
                color: vk::ClearColorValue {
                    float32: theme::clear_color(),
                },
            },
            parent_pos,
            parent_outer,
            fitted: false,
            fit_to_content: matches!(
                kind,
                // Plugins y WorldGen se ajustan al alto de su contenido.
                NativeModal::Plugins
                    | NativeModal::WorldGen
                    | NativeModal::RemoveAsset
                    | NativeModal::ExitConfirm
                    | NativeModal::DeleteScene
                    | NativeModal::CreateScene
                    | NativeModal::DeleteUiScreen
                    | NativeModal::CreateUiScreen
                    | NativeModal::RenameUiScreen
                    | NativeModal::InteractionTooltip
                    | NativeModal::DeleteInteractionTooltip
                    | NativeModal::ConvertToBlueprint
                    | NativeModal::TooltipScriptEditor
                    | NativeModal::RemoveTooltipScript
            ),
            dynamic_size: uses_dynamic_size(kind),
            base_width: width,
            kind,
            locale: Locale::parse("en"),
            occluded: false,
        })
    }

    pub(crate) fn kind(&self) -> NativeModal {
        self.kind
    }

    pub(crate) fn locale(&self) -> Locale {
        self.locale
    }

    /// `true` si el título actual de la ventana difiere del deseado
    /// (cambio de elemento o de idioma): el host lo refresca con `set_locale`.
    pub(crate) fn title_needs_refresh(&self, title: &str) -> bool {
        self.window.title() != title
    }

    /// Actualiza el título y fuerza un repintado cuando cambia el idioma.
    pub(crate) fn set_locale(&mut self, locale: Locale, title: String) {
        self.locale = locale;
        self.window.set_title(&title);
        self.egui_ctx.request_repaint();
    }

    pub(crate) fn window_id(&self) -> WindowId {
        self.window.id()
    }

    /// Ventana subyacente, para centrar sobre ella una modal hija.
    pub(crate) fn window(&self) -> &Window {
        &self.window
    }

    pub(crate) fn request_redraw(&self) {
        if !self.can_present() {
            return;
        }
        self.window.request_redraw();
    }

    pub(crate) fn set_occluded(&mut self, occluded: bool) {
        self.occluded = occluded;
    }

    /// Minimizada, ocluida o con swapchain 0×0: presentar bloquearía la cola del motor.
    pub(crate) fn can_present(&self) -> bool {
        if self.occluded || self.window.is_minimized().unwrap_or(false) {
            return false;
        }
        let size = self.window.inner_size();
        size.width > 0 && size.height > 0
    }

    pub(crate) fn inner_size(&self) -> PhysicalSize<u32> {
        self.window.inner_size()
    }

    pub(crate) fn on_window_event(&mut self, event: &WindowEvent) -> egui_winit::EventResponse {
        self.egui_state.on_window_event(self.window.as_ref(), event)
    }

    pub(crate) fn resize(&self, size: PhysicalSize<u32>) -> Result<(), String> {
        self.present
            .resize(size.width, size.height)
            .map_err(|error| error.to_string())
    }

    pub(crate) fn render(&mut self, app: &mut EditorApp) -> Result<(), String> {
        if !self.can_present() {
            return Ok(());
        }
        let kind = self.kind;
        let raw_input = self.egui_state.take_egui_input(self.window.as_ref());
        // Plugins se reajusta cada frame (ancho desde el contenido, alto
        // medido): el layout se calcula antes de pintar para que las filas de
        // tarjetas usen las mismas columnas que el ancho de la ventana.
        let plugins_layout = if kind == NativeModal::Plugins {
            let max_width =
                (f64::from(self.parent_outer.width) / self.window.scale_factor() * 0.9) as f32;
            Some(crate::editor::ui::plugins_modal::layout_for_app(
                app, max_width,
            ))
        } else {
            None
        };
        let mut plugins_content_height: Option<f32> = None;
        let mut full_output = self.egui_ctx.run_ui(raw_input, |ui| match kind {
            NativeModal::EntityProperties => {
                crate::editor::ui::entity_properties_modal::show_in_window(ui, app)
            }
            NativeModal::ModelPicker => {
                crate::editor::ui::entity_properties_modal::model_picker_window(ui, app)
            }
            NativeModal::ConvertToBlueprint => {
                crate::editor::ui::convert_blueprint_modal::show_in_window(ui, app)
            }
            NativeModal::RemoveAsset => {
                crate::editor::ui::remove_asset_modal::show_in_window(ui, app)
            }
            NativeModal::ExitConfirm => {
                crate::editor::ui::exit_confirm_modal::show_in_window(ui, app)
            }
            NativeModal::DeleteScene => {
                crate::editor::ui::delete_scene_modal::show_in_window(ui, app)
            }
            NativeModal::CreateScene => {
                crate::editor::ui::create_scene_modal::show_in_window(ui, app)
            }
            NativeModal::DeleteUiScreen => {
                crate::editor::ui::delete_ui_screen_modal::show_in_window(ui, app)
            }
            NativeModal::CreateUiScreen => {
                crate::editor::ui::create_ui_screen_modal::show_in_window(ui, app)
            }
            NativeModal::RenameUiScreen => {
                crate::editor::ui::rename_ui_screen_modal::show_in_window(ui, app)
            }
            NativeModal::ControlBindings => {
                crate::editor::ui::control_bindings_modal::show_in_window(ui, app)
            }
            NativeModal::WorldGen => crate::editor::ui::worldgen_modal::show_in_window(ui, app),
            NativeModal::Plugins => {
                let layout = plugins_layout.unwrap_or_else(|| {
                    crate::editor::ui::plugins_modal::window_layout_for_content(
                        crate::editor::ui::plugins_modal::card_count(),
                        false,
                        false,
                        f32::MAX,
                    )
                });
                plugins_content_height = Some(crate::editor::ui::plugins_modal::show_in_window(
                    ui, app, layout,
                ));
            }
            NativeModal::HudEditor => crate::editor::ui::hud_editor_modal::show_in_window(ui, app),
            NativeModal::ElementConfig => {
                crate::editor::ui::hud_editor_modal::show_element_mini_in_window(ui, app)
            }
            NativeModal::QuickBuild => {
                crate::editor::ui::quick_build_modal::show_in_window(ui, app)
            }
            NativeModal::ModelLibrary => {
                crate::editor::ui::model_library_modal::show_in_window(ui, app)
            }
            NativeModal::ModelSplit => {
                crate::editor::ui::model_split_modal::show_in_window(ui, app)
            }
            NativeModal::SocketConfig => {
                crate::editor::ui::socket_config_modal::show_in_window(ui, app)
            }
            NativeModal::TerraformShape => {
                crate::editor::ui::terraform_modal::show_in_window(ui, app)
            }
            NativeModal::SceneScript => {
                crate::editor::ui::scene_script_modal::show_in_window(ui, app)
            }
            NativeModal::UiScreenScript => {
                crate::editor::ui::ui_screen_script_modal::show_in_window(ui, app)
            }
            NativeModal::SceneVisualScript => {
                crate::editor::ui::visual_script_modal::show_in_window(ui, app)
            }
            NativeModal::InteractionTooltip => {
                crate::editor::ui::interaction_tooltip_modal::show_in_window(ui, app)
            }
            NativeModal::DeleteInteractionTooltip => {
                crate::editor::ui::delete_interaction_tooltip_modal::show_in_window(ui, app)
            }
            NativeModal::TooltipScriptEditor => {
                crate::editor::ui::tooltip_script_editor_modal::show_in_window(ui, app)
            }
            NativeModal::RemoveTooltipScript => {
                crate::editor::ui::remove_tooltip_script_modal::show_in_window(ui, app)
            }
            // Widget upstream alojado tal cual en este `egui_ctx` propio: sus
            // etiquetas internas siguen en inglés (limitación de puffin_egui);
            // el título de la ventana nativa sí va localizado vía i18n.
            NativeModal::Profiler => {
                #[cfg(feature = "profiling")]
                puffin_egui::profiler_ui(ui);
            }
        });
        let texture_sets = std::mem::take(&mut full_output.textures_delta.set);
        let texture_frees = std::mem::take(&mut full_output.textures_delta.free);
        self.egui_state
            .handle_platform_output(self.window.as_ref(), full_output.platform_output);
        self.fit_to_content(app, plugins_content_height);

        let mut primitives = self
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);

        let Some(egui_renderer) = self.egui_renderer.as_mut() else {
            return Ok(());
        };

        let frame = match self.present.begin_frame() {
            Ok(frame) => frame,
            Err(FrameAcquire::Outdated | FrameAcquire::Skip) => {
                EguiTextureSync::stash_skipped(
                    &mut self.pending_texture_ops,
                    texture_sets,
                    texture_frees,
                );
                let size = self.window.inner_size();
                self.present
                    .resize(size.width, size.height)
                    .map_err(|error| error.to_string())?;
                return Ok(());
            }
            Err(FrameAcquire::Fail(error)) => {
                EguiTextureSync::stash_skipped(
                    &mut self.pending_texture_ops,
                    texture_sets,
                    texture_frees,
                );
                return Err(error.to_string());
            }
        };

        let current_sets = texture_sets
            .into_iter()
            .map(|(id, deltas)| (id, deltas.into_iter().collect()))
            .collect::<Vec<_>>();
        self.textures
            .apply(
                egui_renderer,
                frame.command,
                frame.slot,
                &mut self.pending_texture_ops,
                current_sets,
            )
            .map_err(|error| format!("No se pudieron subir texturas de la modal: {error}"))?;
        self.textures.remap(&mut primitives);

        let command = frame.command;
        let extent = frame.extent;
        let device = self.present.gpu().device();

        unsafe {
            cmd_image_barrier(
                device,
                command,
                frame.color_image,
                vk::ImageAspectFlags::COLOR,
                1,
                1,
                vk::ImageLayout::UNDEFINED,
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                vk::PipelineStageFlags::TOP_OF_PIPE,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::AccessFlags::empty(),
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
            );
            let attachment = vk::RenderingAttachmentInfo::default()
                .image_view(frame.color_view)
                .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::STORE)
                .clear_value(self.clear);
            let rendering = vk::RenderingInfo::default()
                .render_area(vk::Rect2D {
                    offset: vk::Offset2D::default(),
                    extent,
                })
                .layer_count(1)
                .color_attachments(std::slice::from_ref(&attachment));
            device.cmd_begin_rendering(command, &rendering);
        }

        egui_renderer
            .cmd_draw(command, extent, full_output.pixels_per_point, &primitives)
            .map_err(|error| format!("No se pudo grabar la modal: {error}"))?;

        unsafe {
            device.cmd_end_rendering(command);
            cmd_image_barrier(
                device,
                command,
                frame.color_image,
                vk::ImageAspectFlags::COLOR,
                1,
                1,
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                vk::ImageLayout::PRESENT_SRC_KHR,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                vk::AccessFlags::empty(),
            );
        }

        match self.present.submit_and_present(&frame) {
            Ok(()) | Err(FrameAcquire::Skip) => {}
            Err(FrameAcquire::Outdated) => {
                let size = self.window.inner_size();
                self.present
                    .resize(size.width, size.height)
                    .map_err(|error| error.to_string())?;
            }
            Err(FrameAcquire::Fail(error)) => return Err(error.to_string()),
        }

        let frees: Vec<_> = texture_frees.into_iter().collect();
        self.textures.queue_frees(frame.slot, &frees);

        Ok(())
    }

    /// Ajusta la ventana al contenido y la centra sobre el editor solo en el
    /// primer ajuste. Las ventanas dinámicas (sockets) se reajustan cada frame
    /// sin recentrarse; las demás solo una vez. Plugins es la excepción a
    /// «solo una vez»: su ancho sale del nº de tarjetas y su alto del contenido
    /// medido, así que crece/encoge cuando aparece o desaparece un mensaje.
    fn fit_to_content(&mut self, app: &EditorApp, plugins_content_height: Option<f32>) {
        if !self.fit_to_content && !self.dynamic_size {
            return;
        }
        if self.fit_to_content && self.fitted && self.kind != NativeModal::Plugins {
            return;
        }
        let scale = self.window.scale_factor();
        let current_width = f64::from(self.window.inner_size().width) / scale;
        let (width, height) = if self.kind == NativeModal::Plugins {
            let max_width = (f64::from(self.parent_outer.width) / scale * 0.9) as f32;
            let layout = crate::editor::ui::plugins_modal::layout_for_app(app, max_width);
            let height = plugins_content_height
                .map(|measured| f64::from(measured).ceil())
                .unwrap_or_else(|| f64::from(layout.estimated_height));
            (f64::from(layout.width), height.max(MIN_INNER_HEIGHT))
        } else if self.dynamic_size {
            dynamic_content_size(app, self.kind, self.base_width, current_width)
        } else {
            let used = self.egui_ctx.globally_used_rect();
            if !used.is_finite() || used.height() <= 1.0 {
                return;
            }
            let min_width = if self.kind == NativeModal::ModelPicker {
                MODEL_PICKER_MIN_WIDTH
            } else {
                INNER_WIDTH
            };
            // WorldGen conserva el ancho `lg` para el que está diseñado
            // (3×3 campos / 5 biomas); solo se ajusta la altura al contenido.
            // Medir también el ancho puede encoger la ventana y apretar esas
            // rejillas. (Plugins ya quedó arriba: su ancho es derivado.)
            let width = if self.kind == NativeModal::WorldGen {
                self.base_width
            } else {
                f64::from(used.width()).max(min_width)
            };
            (width, f64::from(used.height()).ceil().max(MIN_INNER_HEIGHT))
        };
        let max_height = (f64::from(self.parent_outer.height) / scale) * 0.9;
        let height = if max_height > MIN_INNER_HEIGHT {
            height.min(max_height)
        } else {
            height
        };
        let max_width = (f64::from(self.parent_outer.width) / scale) * 0.9;
        let width = if max_width > self.base_width {
            width.min(max_width)
        } else {
            width
        };
        let first_fit = !self.fitted;
        self.fitted = true;
        let current = self.window.inner_size();
        if (f64::from(current.width) / scale - width).abs() < 1.0
            && (f64::from(current.height) / scale - height).abs() < 1.0
        {
            return;
        }
        let logical = LogicalSize::new(width, height);
        let inner = self
            .window
            .request_inner_size(logical)
            .unwrap_or_else(|| logical.to_physical(scale));
        // Solo se centra en el primer ajuste (apertura). Si el contenido cambia
        // después (dropdowns, grupos, campos), la ventana conserva su posición:
        // recentrarla en cada cambio la hacía saltar al centro constantemente.
        // La config de elemento HUD nació ya posicionada (esquina del
        // viewport): nunca se recentra.
        if first_fit
            && self.kind != NativeModal::ElementConfig
            && let Some(parent_pos) = self.parent_pos
        {
            set_centered_over_parent(&self.window, parent_pos, self.parent_outer, inner);
        }
    }
}

/// Posición exterior para centrar la modal sobre el rectángulo exterior del editor.
fn set_centered_over_parent(
    window: &Window,
    parent_pos: PhysicalPosition<i32>,
    parent_outer: PhysicalSize<u32>,
    child_inner: PhysicalSize<u32>,
) {
    let inner = window.inner_size();
    let outer = window.outer_size();
    let deco = PhysicalSize::new(
        outer.width.saturating_sub(inner.width),
        outer.height.saturating_sub(inner.height),
    );
    let child_outer = PhysicalSize::new(
        child_inner.width.saturating_add(deco.width),
        child_inner.height.saturating_add(deco.height),
    );
    window.set_outer_position(PhysicalPosition::new(
        parent_pos.x + (parent_outer.width as i32 - child_outer.width as i32) / 2,
        parent_pos.y + (parent_outer.height as i32 - child_outer.height as i32) / 2,
    ));
}

impl Drop for ModalWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = self.present.gpu().device().device_wait_idle();
        }
        self.egui_renderer.take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hud_editor_window_uses_the_measured_content_height() {
        let mut app = crate::editor::app::EditorApp::new(crate::editor::cli::Cli::default());
        app.hud_editor.content_height = 287.0;

        assert!(uses_dynamic_size(NativeModal::HudEditor));
        let (width, height) =
            dynamic_content_size(&app, NativeModal::HudEditor, HUD_WIDTH, HUD_WIDTH);
        assert_eq!(width, HUD_WIDTH);
        assert_eq!(height, 287.0);

        let (resized_width, _) =
            dynamic_content_size(&app, NativeModal::HudEditor, HUD_WIDTH, 510.0);
        assert_eq!(resized_width, 510.0);
    }
}
