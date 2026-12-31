use std::sync::Arc;

use ash::vk;
use rai_engine_ui::overlay::{
    EguiOverlayBackground, EguiOverlayTarget, OverlayRenderer, create_overlay_renderer,
    record_egui_overlay,
};
use rai_engine_ui::textures::{EguiTextureSync, PendingTextureOp};
use rai_engine_vulkan::{FrameAcquire, PresentTarget, SharedGpu};
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowId};

use super::super::app::EditorApp;
use super::super::cli::Locale;
use super::super::theme;
use super::super::ui::dialogs::{self, Choice};

use super::kinds::*;
use super::layout::*;
use super::work_area::{content_window_size, keep_inside, measured_width_floor, work_area};

/// Drawing the profiler costs several milliseconds of the main thread, so it only runs
/// fast while someone is using it.
fn profiler_redraw_due(
    since_render: Option<std::time::Duration>,
    since_input: Option<std::time::Duration>,
) -> bool {
    use std::time::Duration;
    let interacting = since_input.is_some_and(|age| age < Duration::from_millis(500));
    let interval = Duration::from_millis(if interacting { 30 } else { 200 });
    since_render.is_none_or(|age| age >= interval)
}

/// A heavy profiler UI buys proportionally more time before its next frame,
/// capping the profiler at roughly `1 / PROFILER_BUDGET_DIVISOR` of the main
/// thread even while its panel is being interacted with.
const PROFILER_BUDGET_DIVISOR: u32 = 12;

fn profiler_budget_due(
    since_render: Option<std::time::Duration>,
    last_render_cost: Option<std::time::Duration>,
) -> bool {
    use std::time::Duration;
    let Some(cost) = last_render_cost else {
        return true;
    };
    let gap = cost
        .saturating_mul(PROFILER_BUDGET_DIVISOR)
        .clamp(Duration::from_millis(30), Duration::from_millis(500));
    since_render.is_none_or(|age| age >= gap)
}

pub(crate) struct ModalWindow {
    egui_renderer: Option<OverlayRenderer>,
    textures: EguiTextureSync,
    pending_texture_ops: Vec<PendingTextureOp>,
    present: PresentTarget,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    clear: vk::ClearValue,
    parent_pos: Option<PhysicalPosition<i32>>,
    parent_outer: PhysicalSize<u32>,
    fitted: bool,
    /// Size last derived from the content by [`Self::fit_work_area`].
    content_size: Option<(f64, f64)>,
    /// Least width the content proved to need by overflowing its layout.
    width_floor: f64,
    /// Las confirmaciones se ajustan al contenido; el resto usa tamaño fijo.
    fit_to_content: bool,
    /// Las ventanas dinámicas se reajustan cada frame a medida que crece su contenido.
    dynamic_size: bool,
    /// Ancho base elegido al abrir (se mantiene al reajustar la altura).
    base_width: f64,
    /// Plugins (flex): el usuario redimensionó el ancho a mano; se respeta
    /// hasta que cambie la firma de contenido (cards/instalando).
    plugins_manual_width: bool,
    /// Último ancho lógico que el auto-fit de Plugins pidió/aplicó con éxito.
    plugins_last_requested_width: Option<f64>,
    /// Firma de contenido de Plugins en el último frame (anchos pintados).
    plugins_width_signature: Vec<f32>,
    kind: NativeModal,
    /// Idioma con el que se calculó el título; se refresca si cambia en el editor.
    locale: Locale,
    /// `WindowEvent::Occluded`: DWM no va a completar un present FIFO de esta surface.
    occluded: bool,
    last_render: Option<std::time::Instant>,
    last_render_duration: Option<std::time::Duration>,
    last_input: Option<std::time::Instant>,
    /// Button clicked (or Esc pressed) in a confirmation window, taken by the host.
    choice: Option<Choice>,
    /// Kept last: fields drop in declaration order, so the native window must
    /// outlive `present` (swapchain/surface) and the other Vulkan resources.
    window: Arc<Window>,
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
        let corner = if opens_at_editor_corner(kind) {
            beside.outer_position().ok()
        } else {
            None
        };
        let max_initial_width = (f64::from(beside.outer_size().width) / scale) * 0.9;
        let (width, height) = match kind {
            NativeModal::EntityProperties => (ENTITY_PROPS_WIDTH, ENTITY_PROPS_HEIGHT),
            NativeModal::ModelPicker => (MODEL_PICKER_WIDTH, MODEL_PICKER_HEIGHT),
            NativeModal::AnimationSend => (ANIMATION_SEND_WIDTH, ANIMATION_SEND_HEIGHT),
            NativeModal::QuickBuild => (QUICKBUILD_WIDTH, QUICKBUILD_HEIGHT),
            NativeModal::ModelLibrary => (MODEL_LIBRARY_WIDTH, MODEL_LIBRARY_HEIGHT),
            NativeModal::CreateEntity => (MODEL_LIBRARY_WIDTH, MODEL_LIBRARY_HEIGHT),
            NativeModal::TextureLibrary => (MODEL_LIBRARY_WIDTH, MODEL_LIBRARY_HEIGHT),
            NativeModal::ModelSplit => (MODEL_SPLIT_WIDTH, MODEL_SPLIT_HEIGHT),
            NativeModal::SocketConfig => (SOCKETS_WIDTH, SOCKETS_INITIAL_HEIGHT),
            NativeModal::SceneScript => (SCRIPT_WIDTH, SCRIPT_HEIGHT),
            NativeModal::UiScreenScript => (SCRIPT_WIDTH, SCRIPT_HEIGHT),
            NativeModal::SceneVisualScript => (VISUAL_SCRIPT_WIDTH, VISUAL_SCRIPT_HEIGHT),
            NativeModal::ControlBindings => (CONTROLS_WIDTH, CONTROLS_HEIGHT),
            NativeModal::WorldGen => (WORLDGEN_WIDTH, WORLDGEN_HEIGHT),
            NativeModal::WorldGenBiomeTexturePreview => {
                (WORLDGEN_BIOME_PREVIEW_WIDTH, WORLDGEN_BIOME_PREVIEW_HEIGHT)
            }
            NativeModal::TextureUpscale => (TEXTURE_UPSCALE_WIDTH, TEXTURE_UPSCALE_HEIGHT),
            NativeModal::TextureUpscaleReview => {
                (TEXTURE_UPSCALE_REVIEW_WIDTH, TEXTURE_UPSCALE_REVIEW_HEIGHT)
            }
            NativeModal::TextureUpscaleProgress => (
                TEXTURE_UPSCALE_PROGRESS_WIDTH,
                TEXTURE_UPSCALE_PROGRESS_HEIGHT,
            ),
            // Sin app al crear: tamaño inicial desde el catálogo (sin
            // instalación ni mensaje); el primer frame ya reajusta al estado real.
            NativeModal::Plugins => {
                let layout =
                    crate::editor::ui::plugins_modal::initial_layout(max_initial_width as f32);
                (f64::from(layout.width), f64::from(layout.estimated_height))
            }
            // Dos filas de cards de plataforma (4 + 3): tamaño fijo derivado de su layout.
            NativeModal::BuildGame => (
                crate::editor::ui::build_game_modal::WINDOW_WIDTH,
                crate::editor::ui::build_game_modal::WINDOW_HEIGHT,
            ),
            NativeModal::HudEditor => (HUD_WIDTH, HUD_HEIGHT),
            NativeModal::ElementConfig => (ELEMENT_CONFIG_WIDTH, ELEMENT_CONFIG_HEIGHT),
            NativeModal::TooltipScriptEditor => (TOOLTIP_SCRIPT_WIDTH, TOOLTIP_SCRIPT_HEIGHT),
            NativeModal::Profiler => (PROFILER_WIDTH, PROFILER_HEIGHT),
            NativeModal::TerraformShape => (TERRAFORM_PICKER_WIDTH, TERRAFORM_PICKER_HEIGHT),
            NativeModal::ObjectSculpt => (SCULPT_PICKER_WIDTH, SCULPT_PICKER_HEIGHT),
            NativeModal::CutTool => (CUT_PICKER_WIDTH, CUT_PICKER_HEIGHT),
            NativeModal::ShapeTool => {
                use crate::editor::ui::shape_tool_modal::{WINDOW_HEIGHT, WINDOW_WIDTH};
                // The editor's own title bar stands in for this window's.
                let decoration = beside
                    .outer_size()
                    .height
                    .saturating_sub(beside.inner_size().height);
                let height = anchored_height(
                    WINDOW_HEIGHT,
                    corner.map_or(0.0, |position| f64::from(position.y) / scale),
                    f64::from(beside.outer_size().height) / scale,
                    beside.current_monitor().map(|monitor| {
                        (
                            f64::from(monitor.position().y) / scale,
                            f64::from(monitor.size().height) / scale,
                        )
                    }),
                    f64::from(decoration) / scale,
                );
                (WINDOW_WIDTH, height)
            }
            NativeModal::InteractionTooltip => (TOOLTIP_WIDTH, TOOLTIP_HEIGHT),
            NativeModal::PluginUi => (520.0, 360.0),
            NativeModal::AssistantSettings => (ASSISTANT_SETTINGS_WIDTH, 260.0),
            NativeModal::Confirm(_) | NativeModal::Form(_) => (dialogs::width(kind), 320.0),
            _ => (INNER_WIDTH, 320.0),
        };
        // Plugins (flex) puede auto-ajustarse a menos de 320 px (1 card +
        // márgenes); el suelo de 320 del resto de modales le dejaría hueco.
        // The figure picker is deliberately narrower than that floor.
        let width = if matches!(kind, NativeModal::Plugins | NativeModal::ShapeTool) {
            width.min(max_initial_width)
        } else {
            width.min(max_initial_width).max(320.0)
        };
        // Las dinámicas (propiedades, mini HUD, Plugins…) deben poder
        // crecer/encoger a mano: con `resizable=false` Windows ignora
        // `request_inner_size` y deja el tamaño inicial fijo. La grande de
        // HUD es la excepción a propósito (ver `native_window_resizable`).
        let resizable = native_window_resizable(kind);
        let (min_width, min_height) = match kind {
            NativeModal::SceneVisualScript => (VISUAL_SCRIPT_MIN_WIDTH, VISUAL_SCRIPT_MIN_HEIGHT),
            NativeModal::EntityProperties => (ENTITY_PROPS_WIDTH, MIN_INNER_HEIGHT),
            NativeModal::ModelPicker => (MODEL_PICKER_MIN_WIDTH, MIN_INNER_HEIGHT),
            NativeModal::ModelSplit => (MODEL_SPLIT_MIN_WIDTH, 360.0),
            NativeModal::HudEditor => (HUD_WIDTH, 220.0),
            NativeModal::TextureUpscale => (560.0, 420.0),
            NativeModal::TextureUpscaleReview => (560.0, 380.0),
            NativeModal::TextureUpscaleProgress => (
                TEXTURE_UPSCALE_PROGRESS_WIDTH,
                TEXTURE_UPSCALE_PROGRESS_HEIGHT,
            ),
            NativeModal::ElementConfig => (ELEMENT_CONFIG_MIN_WIDTH, ELEMENT_CONFIG_MIN_HEIGHT),
            NativeModal::Profiler => (PROFILER_MIN_WIDTH, PROFILER_MIN_HEIGHT),
            // Flex: la ventana puede estrecharse hasta una sola card.
            NativeModal::Plugins => (
                f64::from(crate::editor::ui::plugins_modal::MIN_WINDOW_WIDTH_PX),
                MIN_INNER_HEIGHT,
            ),
            NativeModal::ShapeTool => (width, MIN_INNER_HEIGHT),
            _ => (320.0, MIN_INNER_HEIGHT),
        };
        let mut attributes = Window::default_attributes()
            .with_title(title)
            // The review window opens maximized (decorations kept, so the
            // user can restore it to the initial size above) to give the
            // before/after images the whole screen; same builder pattern
            // as the main editor window in `host.rs`.
            .with_maximized(kind == NativeModal::TextureUpscaleReview)
            .with_inner_size(LogicalSize::new(width, height))
            .with_min_inner_size(LogicalSize::new(min_width, min_height))
            .with_resizable(resizable)
            // El selector solo tiene botón de cerrar: ni minimizar ni maximizar.
            // El progreso se ajusta a su contenido cada frame: sin maximizar
            // para no pelear con el ajuste. La grande de HUD: sin maximizar
            // (ver `native_window_buttons`).
            .with_enabled_buttons(native_window_buttons(kind))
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
        if let Some(position) = corner.or(outer_position) {
            if opens_at_editor_corner(kind) {
                let border = beside
                    .outer_size()
                    .width
                    .saturating_sub(beside.inner_size().width)
                    / 2;
                let (x, y) = editor_corner_position(
                    (position.x, position.y),
                    window.outer_size().width as i32,
                    beside.current_monitor().map(|monitor| {
                        let origin = monitor.position();
                        ((origin.x, origin.y), monitor.size().width as i32)
                    }),
                    border as i32,
                );
                window.set_outer_position(PhysicalPosition::new(x, y));
            } else {
                window.set_outer_position(position);
            }
        } else if let Some(parent_pos) = parent_pos {
            set_centered_over_parent(&window, parent_pos, parent_outer, window.inner_size());
        }
        let present =
            PresentTarget::new(gpu, window.as_ref()).map_err(|error| error.to_string())?;
        let format = present.swapchain_format();
        let textures = EguiTextureSync::new(present.gpu().clone())?;

        let egui_renderer = create_overlay_renderer(present.gpu(), format)
            .map_err(|error| format!("No se pudo crear el renderer de la modal: {error}"))?;

        let egui_ctx = egui::Context::default();
        theme::apply(&egui_ctx);
        if kind == NativeModal::WorldGen {
            // A screen too small for the content must show that it scrolls:
            // the default floating bars stay invisible until hovered.
            egui_ctx.all_styles_mut(|style| {
                style.spacing.scroll = egui::style::ScrollStyle::solid();
            });
        }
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
            last_render: None,
            last_render_duration: None,
            last_input: None,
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
            content_size: None,
            width_floor: 0.0,
            fit_to_content: matches!(
                kind,
                // Plugins se ajusta al alto de su contenido.
                NativeModal::Plugins
                    | NativeModal::RemoveAsset
                    | NativeModal::ExitConfirm
                    | NativeModal::DeleteScene
                    | NativeModal::CreateScene
                    | NativeModal::DeleteUiScreen
                    | NativeModal::CreateUiScreen
                    | NativeModal::RenameUiScreen
                    | NativeModal::ConvertToBlueprint
                    | NativeModal::TooltipScriptEditor
                    | NativeModal::RemoveTooltipScript
            ),
            dynamic_size: uses_dynamic_size(kind),
            base_width: width,
            plugins_manual_width: false,
            plugins_last_requested_width: Some(width),
            plugins_width_signature: Vec::new(),
            kind,
            locale: Locale::parse("en"),
            occluded: false,
            choice: None,
        })
    }

    pub(crate) fn take_choice(&mut self) -> Option<Choice> {
        self.choice.take()
    }

    pub(crate) fn focus(&self) {
        self.window.set_minimized(false);
        self.window.focus_window();
    }

    pub(crate) fn set_on_top(&self, on_top: bool) {
        self.window.set_window_level(if on_top {
            winit::window::WindowLevel::AlwaysOnTop
        } else {
            winit::window::WindowLevel::Normal
        });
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
        if self.kind == NativeModal::Profiler {
            let since_render = self.last_render.map(|at| at.elapsed());
            if !profiler_redraw_due(since_render, self.last_input.map(|at| at.elapsed()))
                || !profiler_budget_due(since_render, self.last_render_duration)
            {
                return;
            }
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
        if matches!(
            event,
            WindowEvent::MouseInput { .. }
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. }
        ) {
            self.last_input = Some(std::time::Instant::now());
        }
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
        crate::editor_profile_scope!("editor/aux_window");
        let render_started = std::time::Instant::now();
        self.last_render = Some(render_started);
        let kind = self.kind;
        let raw_input = self.egui_state.take_egui_input(self.window.as_ref());
        // Plugins es flex: el layout se calcula antes de pintar para que las
        // filas usen las columnas del ancho vigente. En modo auto manda el
        // ancho derivado del contenido (con tope del 90 % del editor); si el
        // usuario redimensionó a mano, las columnas salen de su ancho actual
        // y el auto-fit no lo sobrescribe hasta que cambie la firma.
        let plugins_layout = if kind == NativeModal::Plugins {
            let scale = self.window.scale_factor();
            let inner_width = f64::from(self.window.inner_size().width) / scale;
            let card_widths = crate::editor::ui::plugins_modal::card_widths_for_app(app);
            let signature_changed = card_widths != self.plugins_width_signature;
            if signature_changed {
                self.plugins_width_signature.clone_from(&card_widths);
            }
            let manual = plugins_manual_width_decision(
                self.plugins_last_requested_width,
                inner_width,
                signature_changed,
                self.plugins_manual_width,
            );
            self.plugins_manual_width = manual;
            if manual {
                Some(
                    crate::editor::ui::plugins_modal::window_layout_for_inner_width(
                        &card_widths,
                        crate::editor::ui::plugins_modal::message_visible(app),
                        inner_width as f32,
                    ),
                )
            } else {
                let max_width = (f64::from(self.parent_outer.width) / scale * 0.9) as f32;
                Some(crate::editor::ui::plugins_modal::layout_for_app(
                    app, max_width,
                ))
            }
        } else {
            None
        };
        let mut content_height: Option<f32> = None;
        // Size the content asks for and how far it spilled past its layout.
        let mut world_gen_size: Option<(egui::Vec2, f32)> = None;
        let mut choice = None;
        let mut full_output = {
            crate::editor_profile_scope!("editor/aux_ui");
            self.egui_ctx.run_ui(raw_input, |ui| {
                // Read before the body draws: an open combo takes Esc for itself.
                let closes_on_escape = matches!(
                    kind,
                    NativeModal::AssistantSettings
                        | NativeModal::SceneScript
                        | NativeModal::UiScreenScript
                        | NativeModal::TooltipScriptEditor
                );
                if (kind.blocks_editor() || closes_on_escape)
                    && !egui::Popup::is_any_open(ui.ctx())
                    && ui.input(|input| input.key_pressed(egui::Key::Escape))
                {
                    choice = Some(Choice::Cancel);
                }
                match kind {
                    NativeModal::EntityProperties => {
                        crate::editor::ui::entity_properties_modal::show_in_window(ui, app)
                    }
                    NativeModal::ModelPicker => {
                        crate::editor::ui::entity_properties_modal::model_picker_window(ui, app)
                    }
                    NativeModal::ConvertToBlueprint => {
                        crate::editor::ui::convert_blueprint_modal::show_in_window(ui, app)
                    }
                    NativeModal::AnimationSend => {
                        crate::editor::ui::animation_send_modal::show_in_window(ui, app)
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
                    NativeModal::WorldGen => {
                        let size = crate::editor::ui::worldgen_modal::show_in_window(ui, app);
                        world_gen_size =
                            Some((size.window, size.content_width - size.layout_width));
                    }
                    NativeModal::WorldGenBiomeTexturePreview => {
                        crate::editor::ui::worldgen_modal::show_texture_preview_in_window(ui, app)
                    }
                    NativeModal::BuildGame => {
                        crate::editor::ui::build_game_modal::show_in_window(ui, app)
                    }
                    NativeModal::TextureUpscale => {
                        crate::editor::ui::texture_upscale_modal::show_in_window(ui, app)
                    }
                    NativeModal::TextureUpscaleReview => {
                        crate::editor::ui::texture_upscale_modal::show_review_in_window(ui, app)
                    }
                    NativeModal::TextureUpscaleProgress => {
                        crate::editor::ui::texture_upscale_modal::show_progress_in_window(ui, app)
                    }
                    NativeModal::Plugins => {
                        let layout = plugins_layout.unwrap_or_else(|| {
                            crate::editor::ui::plugins_modal::initial_layout(f32::MAX)
                        });
                        content_height = Some(crate::editor::ui::plugins_modal::show_in_window(
                            ui, app, layout,
                        ));
                    }
                    NativeModal::HudEditor => {
                        crate::editor::ui::hud_editor_modal::show_in_window(ui, app)
                    }
                    NativeModal::ElementConfig => {
                        crate::editor::ui::hud_editor_modal::show_element_mini_in_window(ui, app)
                    }
                    NativeModal::QuickBuild => {
                        crate::editor::ui::quick_build_modal::show_in_window(ui, app)
                    }
                    NativeModal::ModelLibrary => {
                        crate::editor::ui::model_library_modal::show_in_window(ui, app)
                    }
                    NativeModal::TextureLibrary => {
                        crate::editor::ui::texture_library_modal::show_in_window(ui, app)
                    }
                    NativeModal::CreateEntity => {
                        crate::editor::ui::create_entity_modal::show_in_window(ui, app)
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
                    NativeModal::ObjectSculpt => {
                        crate::editor::ui::sculpt_modal::show_in_window(ui, app)
                    }
                    NativeModal::CutTool => crate::editor::ui::cut_modal::show_in_window(ui, app),
                    NativeModal::ShapeTool => {
                        crate::editor::ui::shape_tool_modal::show_in_window(ui, app)
                    }
                    NativeModal::PluginUi => {
                        crate::editor::ui::plugin_ui_modal::show_in_window(ui, app)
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
                        crate::editor_profile_scope!("editor/aux_profiler_ui");
                        #[cfg(feature = "profiling")]
                        puffin_egui::profiler_ui(ui);
                    }
                    NativeModal::AssistantSettings => {
                        let scroll = egui::ScrollArea::vertical()
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                crate::editor::ui::assistant_chat::show_settings_in_window(ui, app)
                            });
                        content_height = Some(scroll.content_size.y);
                    }
                    NativeModal::Confirm(_) | NativeModal::Form(_) => {
                        let scroll = egui::ScrollArea::vertical()
                            .auto_shrink([false, true])
                            .show(ui, |ui| dialogs::show_in_window(ui, app, kind));
                        content_height = Some(scroll.content_size.y);
                        choice = choice.or(scroll.inner);
                    }
                }
            })
        };
        self.choice = choice.or(self.choice);
        let texture_sets = std::mem::take(&mut full_output.textures_delta.set);
        let texture_frees = std::mem::take(&mut full_output.textures_delta.free);
        self.egui_state
            .handle_platform_output(self.window.as_ref(), full_output.platform_output);
        match world_gen_size {
            Some((size, overflow)) => self.fit_work_area(size, overflow),
            None => self.fit_to_content(app, content_height),
        }

        let mut primitives = {
            crate::editor_profile_scope!("editor/aux_tessellate");
            self.egui_ctx
                .tessellate(full_output.shapes, full_output.pixels_per_point)
        };

        let Some(egui_renderer) = self.egui_renderer.as_mut() else {
            self.last_render_duration = Some(render_started.elapsed());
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
                self.last_render_duration = Some(render_started.elapsed());
                return Ok(());
            }
            Err(FrameAcquire::Fail(error)) => {
                EguiTextureSync::stash_skipped(
                    &mut self.pending_texture_ops,
                    texture_sets,
                    texture_frees,
                );
                self.last_render_duration = Some(render_started.elapsed());
                return Err(error.to_string());
            }
        };
        crate::editor_profile_scope!("editor/aux_present");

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

        let target = EguiOverlayTarget {
            command: frame.command,
            color_image: frame.color_image,
            color_view: frame.color_view,
            extent: frame.extent,
            render_area: vk::Rect2D {
                offset: vk::Offset2D::default(),
                extent: frame.extent,
            },
            pixels_per_point: full_output.pixels_per_point,
        };
        unsafe {
            record_egui_overlay(
                self.present.gpu().device(),
                egui_renderer,
                &target,
                EguiOverlayBackground::Clear(self.clear),
                &primitives,
                true,
            )
        }
        .map_err(|error| format!("No se pudo grabar la modal: {error}"))?;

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

        self.last_render_duration = Some(render_started.elapsed());
        Ok(())
    }

    /// Sizes the window (and its minimum) from the content, capped to the
    /// monitor work area. Acts only when that size changes, so a manual resize
    /// to something larger is kept.
    fn fit_work_area(&mut self, content: egui::Vec2, overflow: f32) {
        if self.window.is_maximized() {
            return;
        }
        let scale = self.window.scale_factor();
        let inner = self.window.inner_size();
        let outer = self.window.outer_size();
        let decoration = (
            outer.width.saturating_sub(inner.width),
            outer.height.saturating_sub(inner.height),
        );
        let Some((origin, area)) = work_area(&self.window) else {
            return;
        };
        let max_inner = (
            f64::from(area.width.saturating_sub(decoration.0)) / scale,
            f64::from(area.height.saturating_sub(decoration.1)) / scale,
        );
        self.width_floor = measured_width_floor(
            self.width_floor,
            f64::from(inner.width) / scale,
            f64::from(overflow),
        );
        let wanted_width = f64::from(content.x).max(self.width_floor);
        let size = content_window_size((wanted_width, f64::from(content.y)), max_inner);
        if self.content_size == Some(size) {
            return;
        }
        let first_fit = self.content_size.replace(size).is_none();
        self.window
            .set_min_inner_size(Some(LogicalSize::new(size.0, size.1)));
        let (width, height) = if first_fit {
            size
        } else {
            (
                size.0.max(f64::from(inner.width) / scale),
                size.1.max(f64::from(inner.height) / scale),
            )
        };
        let logical = LogicalSize::new(width, height);
        let applied = self
            .window
            .request_inner_size(logical)
            .unwrap_or_else(|| logical.to_physical(scale));
        let child = (
            (applied.width + decoration.0) as i32,
            (applied.height + decoration.1) as i32,
        );
        // Opened centred over the editor; later growth only pushes it back in.
        let wanted = match (first_fit, self.parent_pos) {
            (true, Some(parent)) => (
                parent.x + (self.parent_outer.width as i32 - child.0) / 2,
                parent.y + (self.parent_outer.height as i32 - child.1) / 2,
            ),
            _ => match self.window.outer_position() {
                Ok(position) => (position.x, position.y),
                Err(_) => return,
            },
        };
        let (x, y) = keep_inside(
            wanted,
            child,
            (origin.x, origin.y),
            (area.width as i32, area.height as i32),
        );
        self.window.set_outer_position(PhysicalPosition::new(x, y));
    }

    /// Ajusta la ventana al contenido y la centra sobre el editor solo en el
    /// primer ajuste. Las ventanas dinámicas (sockets) se reajustan cada frame
    /// sin recentrarse; las demás solo una vez. EntityProperties se reajusta
    /// en alto cada frame al contenido medido de la vista activa (ancho
    /// estable por `content_width`, el máximo entre vistas). Plugins es la excepción a
    /// «solo una vez» y además es flex: en auto su ancho sale de las tarjetas
    /// pintadas, pero si el usuario lo redimensiona a mano ese ancho se
    /// respeta (columnas desde el ancho vigente) hasta que cambie el
    /// contenido; su alto sale siempre del contenido medido.
    fn fit_to_content(&mut self, app: &EditorApp, content_height: Option<f32>) {
        // Sized from the height measured around the body every frame.
        let measured_body =
            dialogs::is_dialog(self.kind) || self.kind == NativeModal::AssistantSettings;
        if !self.fit_to_content && !self.dynamic_size && !measured_body {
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
            let height = content_height
                .map(|measured| f64::from(measured).ceil())
                .unwrap_or_else(|| f64::from(layout.estimated_height));
            // Flex: en manual el ancho es el vigente (no se pide otro); el
            // alto medido manda siempre. En auto, el ancho derivado.
            let width = if self.plugins_manual_width {
                current_width
            } else {
                f64::from(layout.width)
            };
            (width, height.max(MIN_INNER_HEIGHT))
        } else if measured_body {
            let measured = f64::from(content_height.unwrap_or_default()).ceil();
            let floor = dialogs::min_height(self.kind).max(MIN_INNER_HEIGHT);
            (self.base_width, measured.max(floor))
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
            let width = f64::from(used.width()).max(min_width);
            (width, f64::from(used.height()).ceil().max(MIN_INNER_HEIGHT))
        };
        let editor_height = f64::from(self.parent_outer.height) / scale;
        let height = if self.kind == NativeModal::EntityProperties {
            entity_props_target_height(
                f64::from(app.entity_properties.content_height),
                editor_height,
            )
        } else {
            fit_height_clamp(height, editor_height)
        };
        // Red de seguridad de pantalla para todas las kinds: el ancho nunca
        // supera el 90 % del editor. Sin condicionar a `base_width` (el ancho
        // inicial al crear): ese guard dejaba pasar anchos por encima del
        // límite cuando la base ya nacía grande.
        let max_width = (f64::from(self.parent_outer.width) / scale) * 0.9;
        // En manual (Plugins) ni el clamp de pantalla pelea con el arrastre:
        // el usuario puede ensanchar más allá del 90 % del editor si quiere.
        let width = if self.kind == NativeModal::Plugins && self.plugins_manual_width {
            width
        } else if max_width > 0.0 {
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
            // Plugins en auto: el ancho vigente es el pedido (sin resize).
            if self.kind == NativeModal::Plugins && !self.plugins_manual_width {
                self.plugins_last_requested_width = Some(f64::from(current.width) / scale);
            }
            return;
        }
        let logical = LogicalSize::new(width, height);
        let inner = self
            .window
            .request_inner_size(logical)
            .unwrap_or_else(|| logical.to_physical(scale));
        // Plugins en auto: se recuerda el ancho realmente aplicado (no el
        // pedido) para detectar el próximo resize manual sin falsos positivos
        // por cuantización del SO.
        if self.kind == NativeModal::Plugins && !self.plugins_manual_width {
            self.plugins_last_requested_width = Some(f64::from(inner.width) / scale);
        }
        // Solo se centra en el primer ajuste (apertura). Si el contenido cambia
        // después (dropdowns, grupos, campos), la ventana conserva su posición:
        // recentrarla en cada cambio la hacía saltar al centro constantemente.
        // La config de elemento HUD nació ya posicionada (esquina del
        // viewport) y las de esquina del editor también: nunca se recentran.
        if first_fit
            && self.kind != NativeModal::ElementConfig
            && !opens_at_editor_corner(self.kind)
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
        let _ = self.present.gpu().wait_idle();
        self.egui_renderer.take();
    }
}

#[cfg(test)]
mod tests {
    use super::{profiler_budget_due, profiler_redraw_due};
    use std::time::Duration;

    #[test]
    fn an_idle_profiler_redraws_slowly_and_a_used_one_fast() {
        let ms = |value| Some(Duration::from_millis(value));
        assert!(profiler_redraw_due(None, None));
        assert!(!profiler_redraw_due(ms(33), None));
        assert!(profiler_redraw_due(ms(200), None));
        assert!(profiler_redraw_due(ms(33), ms(100)));
        assert!(!profiler_redraw_due(ms(10), ms(100)));
        assert!(!profiler_redraw_due(ms(33), ms(600)));
    }

    #[test]
    fn a_heavy_profiler_frame_buys_proportionally_more_time() {
        let ms = |value| Some(Duration::from_millis(value));
        assert!(profiler_budget_due(None, None));
        // 4 ms render -> at least 48 ms before the next one.
        assert!(!profiler_budget_due(ms(40), ms(4)));
        assert!(profiler_budget_due(ms(50), ms(4)));
        // 20 ms render -> 240 ms spacing.
        assert!(!profiler_budget_due(ms(200), ms(20)));
        assert!(profiler_budget_due(ms(240), ms(20)));
        // A very slow frame never stalls the profiler for more than 500 ms.
        assert!(!profiler_budget_due(ms(499), ms(1000)));
        assert!(profiler_budget_due(ms(500), ms(1000)));
    }
}
