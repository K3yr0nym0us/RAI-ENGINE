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
    /// Envío de una animación a otro personaje (selector de destino +
    /// confirmación + resultado). Sustituye al inspector mientras está
    /// abierta y lo reabre al cerrar.
    AnimationSend,
    RemoveAsset,
    ExitConfirm,
    DeleteScene,
    CreateScene,
    DeleteUiScreen,
    CreateUiScreen,
    RenameUiScreen,
    ControlBindings,
    WorldGen,
    /// Vista previa grande de una textura de bioma (WorldGen).
    WorldGenBiomeTexturePreview,
    Plugins,
    /// Selector de plataforma del build final del juego (cards estilo launcher).
    BuildGame,
    /// Texture Upscale plugin window (models, textures by tier, job queue).
    /// Closing it never cancels background jobs.
    TextureUpscale,
    /// Independent before/after review of a finished texture job.
    TextureUpscaleReview,
    /// Small independent progress modal for a running texture pack
    /// (auxiliary slot, coexists with the main plugin window).
    TextureUpscaleProgress,
    HudEditor,
    QuickBuild,
    /// Biblioteca de modelos: pestañas por categoría, rejilla e importación.
    ModelLibrary,
    /// «Crear entidad»: misma ventana que la biblioteca, con la rejilla de
    /// recursos elegibles; al elegir uno se crea la entidad y se cierra.
    CreateEntity,
    /// Varios modelos dentro de un mismo archivo: elegir agrupación/categoría.
    ModelSplit,
    SocketConfig,
    SceneScript,
    SceneVisualScript,
    /// Script Rhai de una pantalla UI Menu.
    UiScreenScript,
    /// Formulario de creación/edición de un tooltip de interacción (slot
    /// coexistente con el inspector de entidad, ver `tooltip_slot_kind`).
    InteractionTooltip,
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
    /// Generic host-managed modal declared by a plugin (ui-modal capability).
    PluginUi,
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
/// blueprints para las siete pestañas y la rejilla de tarjetas. «Crear
/// entidad» comparte exactamente este tamaño (mismo registro que
/// `ModelLibrary`: fijo, sin redimensionar ni ajustar al contenido).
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
const WORLDGEN_BIOME_PREVIEW_WIDTH: f64 = 440.0;
const WORLDGEN_BIOME_PREVIEW_HEIGHT: f64 = 440.0;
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
/// Texture Upscale: model combo + tiered texture list + job queue.
const TEXTURE_UPSCALE_WIDTH: f64 = 760.0;
const TEXTURE_UPSCALE_HEIGHT: f64 = 620.0;
/// Pack progress: fixed width; initial/minimum height, real height measured
/// from content every frame (dynamic size system, like `MODEL_SPLIT_HEIGHT`).
const TEXTURE_UPSCALE_PROGRESS_WIDTH: f64 = 360.0;
const TEXTURE_UPSCALE_PROGRESS_HEIGHT: f64 = 190.0;
/// Review of one finished texture: before/after previews side by side.
const TEXTURE_UPSCALE_REVIEW_WIDTH: f64 = 780.0;
const TEXTURE_UPSCALE_REVIEW_HEIGHT: f64 = 560.0;
/// Terraforming shape picker: intro line + three stacked full-width buttons.
const TERRAFORM_PICKER_WIDTH: f64 = 340.0;
const TERRAFORM_PICKER_HEIGHT: f64 = 300.0;
/// Selector de personaje destino para enviar una animación: rejilla de
/// tarjetas con miniatura, mismo ancho que la biblioteca de modelos.
const ANIMATION_SEND_WIDTH: f64 = 640.0;
const ANIMATION_SEND_HEIGHT: f64 = 480.0;
/// Editor de definición de tooltip: ancho para sus filas proporcionales
/// (tecla 15 % / acción 37,5 % / script 47,5 %) y columnas de distancias; el
/// alto lo manda el contenido medido (sistema dinámico, no esta constante).
const TOOLTIP_WIDTH: f64 = 440.0;
const TOOLTIP_HEIGHT: f64 = 320.0;

/// Decisión de ancho manual de Plugins (flex): hay «ancho del usuario» si la
/// firma de contenido cambió recientemente se sale del modo (vuelve el
/// auto-fit); si ya estaba en manual se mantiene; si no, lo hay cuando el
/// ancho interior real difiere en >2 px del último que pidió el auto-fit
/// (redimensionado a mano entre frames). El alto nunca entra aquí.
fn plugins_manual_width_decision(
    last_requested: Option<f64>,
    inner_width: f64,
    signature_changed: bool,
    currently_manual: bool,
) -> bool {
    if signature_changed {
        return false;
    }
    if currently_manual {
        return true;
    }
    last_requested.is_some_and(|requested| (inner_width - requested).abs() > 2.0)
}

/// ¿Redimensionable a mano (bordes)? La grande de HUD/«agregar elementos»
/// NO: tamaño fijo al abrir (`HUD_WIDTH`×`HUD_HEIGHT`, con scroll interno si
/// el contenido no cabe); su ajuste por contenido medido sigue pidiendo
/// tamaño por frame, pero en Windows una ventana no redimensionable lo
/// ignora y conserva el inicial. La mini de propiedades sí lo conserva.
fn native_window_resizable(kind: NativeModal) -> bool {
    matches!(
        kind,
        NativeModal::SceneVisualScript
            | NativeModal::InteractionTooltip
            | NativeModal::EntityProperties
            | NativeModal::ElementConfig
            | NativeModal::UiScreenScript
            | NativeModal::Plugins
            | NativeModal::Profiler
            | NativeModal::TextureUpscale
            | NativeModal::TextureUpscaleReview
            | NativeModal::TextureUpscaleProgress
            | NativeModal::PluginUi
    )
}

/// Botones de título habilitados. La grande de HUD va sin MAXIMIZE (sin
/// caja de maximizar ni doble-clic en el título que maximice), igual que el
/// progreso de texturas; el selector de modelos solo conserva la X.
fn native_window_buttons(kind: NativeModal) -> WindowButtons {
    match kind {
        NativeModal::ModelPicker => WindowButtons::CLOSE,
        NativeModal::HudEditor | NativeModal::TextureUpscaleProgress => {
            WindowButtons::CLOSE | WindowButtons::MINIMIZE
        }
        _ => WindowButtons::all(),
    }
}

fn uses_dynamic_size(kind: NativeModal) -> bool {
    matches!(
        kind,
        NativeModal::SocketConfig
            | NativeModal::EntityProperties
            | NativeModal::InteractionTooltip
            | NativeModal::HudEditor
            | NativeModal::ElementConfig
            | NativeModal::ModelSplit
            | NativeModal::TextureUpscale
            | NativeModal::TextureUpscaleProgress
            | NativeModal::PluginUi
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
        NativeModal::InteractionTooltip => app.tooltip_content_height,
        NativeModal::HudEditor => app.hud_editor.content_height,
        NativeModal::ElementConfig => app.hud_editor.mini_content_height,
        NativeModal::ModelSplit => app.model_split.content_height,
        NativeModal::TextureUpscale => app.texture_upscale.content_height,
        NativeModal::TextureUpscaleProgress => app.texture_upscale.progress_content_height,
        NativeModal::PluginUi => app.plugin_ui_modal.content_height,
        _ => app.socket_config.content_height,
    };
    let width = match kind {
        NativeModal::EntityProperties => {
            f64::from(app.entity_properties.content_width).max(base_width)
        }
        NativeModal::HudEditor | NativeModal::ElementConfig => current_width.max(base_width),
        NativeModal::PluginUi => {
            let requested = f64::from(app.plugin_ui_modal.content_width);
            if app.plugin_ui_modal.resizable {
                current_width.max(base_width).max(requested)
            } else {
                requested.max(320.0)
            }
        }
        _ => base_width,
    };
    let min_height = match kind {
        NativeModal::TextureUpscaleProgress => TEXTURE_UPSCALE_PROGRESS_HEIGHT,
        _ => MIN_INNER_HEIGHT,
    };
    (width, f64::from(content_height).ceil().max(min_height))
}

/// Alto objetivo de la ventana de propiedades: contenido medido (techo) con
/// suelo `MIN_INNER_HEIGHT` y tope del 90 % del alto del editor (si el tope
/// no supera el suelo, manda el contenido, como en el clamp genérico). El
/// ancho queda fuera: lo fija `content_width` (máximo entre vistas) y es
/// estable al cambiar de vista; este alto se reajusta cada frame y manda
/// también tras un redimensionado manual del usuario.
/// Clamp genérico de alto al 90 % del alto del padre (editor): si el tope no
/// supera el suelo, manda el alto pedido. El padre debe ser la ventana del
/// editor — con una ventana modal baja de padre (p. ej. el inspector en una
/// vista corta) el contenido quedaría topado muy por debajo de su alto real.
fn fit_height_clamp(height: f64, parent_height: f64) -> f64 {
    let max_height = parent_height * 0.9;
    if max_height > MIN_INNER_HEIGHT {
        height.min(max_height)
    } else {
        height
    }
}

fn entity_props_target_height(content_height: f64, editor_height: f64) -> f64 {
    let height = content_height.ceil().max(MIN_INNER_HEIGHT);
    let max_height = editor_height * 0.9;
    if max_height > MIN_INNER_HEIGHT {
        height.min(max_height)
    } else {
        height
    }
}

/// Qué ventana ocupa el slot coexistente del tooltip (nunca la principal):
/// la cadena del editor de definición con sus sub-editores. Orden espejo de
/// la antigua cadena principal (quitar script > editor de script), con el
/// grafo de nodos — abierto desde el formulario — por encima de la definición
/// y por debajo de ambos. Decisión pura para el sync del host.
pub(crate) fn tooltip_slot_kind(
    definition_open: bool,
    script_editor_open: bool,
    remove_script_pending: bool,
    tooltip_visual_open: bool,
) -> Option<NativeModal> {
    if remove_script_pending {
        Some(NativeModal::RemoveTooltipScript)
    } else if script_editor_open {
        Some(NativeModal::TooltipScriptEditor)
    } else if tooltip_visual_open && definition_open {
        // El grafo solo ocupa este slot si viene del formulario de definición;
        // el grafo de una entidad sigue por la cadena principal como siempre.
        Some(NativeModal::SceneVisualScript)
    } else if definition_open {
        Some(NativeModal::InteractionTooltip)
    } else {
        None
    }
}

pub(crate) struct ModalWindow {
    egui_renderer: Option<Renderer<DefaultAllocator>>,
    textures: EguiTextureSync,
    pending_texture_ops: Vec<PendingTextureOp>,
    present: PresentTarget,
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
        let max_initial_width = (f64::from(beside.outer_size().width) / scale) * 0.9;
        let (width, height) = match kind {
            NativeModal::EntityProperties => (ENTITY_PROPS_WIDTH, ENTITY_PROPS_HEIGHT),
            NativeModal::ModelPicker => (MODEL_PICKER_WIDTH, MODEL_PICKER_HEIGHT),
            NativeModal::AnimationSend => (ANIMATION_SEND_WIDTH, ANIMATION_SEND_HEIGHT),
            NativeModal::QuickBuild => (QUICKBUILD_WIDTH, QUICKBUILD_HEIGHT),
            NativeModal::ModelLibrary => (MODEL_LIBRARY_WIDTH, MODEL_LIBRARY_HEIGHT),
            NativeModal::CreateEntity => (MODEL_LIBRARY_WIDTH, MODEL_LIBRARY_HEIGHT),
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
            NativeModal::InteractionTooltip => (TOOLTIP_WIDTH, TOOLTIP_HEIGHT),
            NativeModal::PluginUi => (520.0, 360.0),
            _ => (INNER_WIDTH, 320.0),
        };
        // Plugins (flex) puede auto-ajustarse a menos de 320 px (1 card +
        // márgenes); el suelo de 320 del resto de modales le dejaría hueco.
        let width = if kind == NativeModal::Plugins {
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
            NativeModal::WorldGen => crate::editor::ui::worldgen_modal::show_in_window(ui, app),
            NativeModal::WorldGenBiomeTexturePreview => {
                crate::editor::ui::worldgen_modal::show_texture_preview_in_window(ui, app)
            }
            NativeModal::BuildGame => crate::editor::ui::build_game_modal::show_in_window(ui, app),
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
                let layout = plugins_layout
                    .unwrap_or_else(|| crate::editor::ui::plugins_modal::initial_layout(f32::MAX));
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
            NativeModal::PluginUi => crate::editor::ui::plugin_ui_modal::show_in_window(ui, app),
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
    /// sin recentrarse; las demás solo una vez. EntityProperties se reajusta
    /// en alto cada frame al contenido medido de la vista activa (ancho
    /// estable por `content_width`, el máximo entre vistas). Plugins es la excepción a
    /// «solo una vez» y además es flex: en auto su ancho sale de las tarjetas
    /// pintadas, pero si el usuario lo redimensiona a mano ese ancho se
    /// respeta (columnas desde el ancho vigente) hasta que cambie el
    /// contenido; su alto sale siempre del contenido medido.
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
            // Flex: en manual el ancho es el vigente (no se pide otro); el
            // alto medido manda siempre. En auto, el ancho derivado.
            let width = if self.plugins_manual_width {
                current_width
            } else {
                f64::from(layout.width)
            };
            (width, height.max(MIN_INNER_HEIGHT))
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
    fn create_entity_window_mirrors_the_fixed_model_library_size() {
        // Mismo registro que ModelLibrary: tamaño fijo inicial, sin ajuste
        // dinámico por contenido (la rejilla scrollea dentro de la ventana).
        assert!(!uses_dynamic_size(NativeModal::ModelLibrary));
        assert!(!uses_dynamic_size(NativeModal::CreateEntity));
        assert_eq!(MODEL_LIBRARY_WIDTH, QUICKBUILD_WIDTH);
        assert_eq!(MODEL_LIBRARY_HEIGHT, QUICKBUILD_HEIGHT);
    }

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

    #[test]
    fn hud_editor_window_is_fixed_size_without_maximize() {
        // La grande de «agregar elementos»: ni redimensionable ni
        // maximizable (sin caja de maximizar), pero cerrable/minimizable.
        assert!(!native_window_resizable(NativeModal::HudEditor));
        let buttons = native_window_buttons(NativeModal::HudEditor);
        assert!(buttons.contains(WindowButtons::CLOSE));
        assert!(buttons.contains(WindowButtons::MINIMIZE));
        assert!(!buttons.contains(WindowButtons::MAXIMIZE));

        // La mini de propiedades conserva su resize manual y el selector
        // de modelos sigue solo con la X.
        assert!(native_window_resizable(NativeModal::ElementConfig));
        assert_eq!(
            native_window_buttons(NativeModal::ModelPicker),
            WindowButtons::CLOSE
        );
    }

    #[test]
    fn texture_upscale_windows_use_measured_dynamic_height() {
        let mut app = crate::editor::app::EditorApp::new(crate::editor::cli::Cli::default());
        app.texture_upscale.content_height = 318.0;
        app.texture_upscale.progress_content_height = 243.0;
        // Poison the wildcard fallback: progress must use its explicit arm.
        app.socket_config.content_height = 999.0;

        assert!(uses_dynamic_size(NativeModal::TextureUpscale));
        assert!(uses_dynamic_size(NativeModal::TextureUpscaleProgress));
        assert_eq!(
            dynamic_content_size(&app, NativeModal::TextureUpscale, 760.0, 360.0),
            (760.0, 318.0)
        );
        assert_eq!(
            dynamic_content_size(
                &app,
                NativeModal::TextureUpscaleProgress,
                TEXTURE_UPSCALE_PROGRESS_WIDTH,
                999.0
            ),
            (360.0, 243.0)
        );

        // Sin medición aún: suelo propio del progreso, nunca `MIN_INNER_HEIGHT`
        // ni el alto de `socket_config`.
        app.texture_upscale.progress_content_height = 0.0;
        let (_, height) = dynamic_content_size(
            &app,
            NativeModal::TextureUpscaleProgress,
            TEXTURE_UPSCALE_PROGRESS_WIDTH,
            999.0,
        );
        assert_eq!(height, TEXTURE_UPSCALE_PROGRESS_HEIGHT);
    }

    #[test]
    fn entity_props_height_follows_content_with_floor_and_cap() {
        // Vista corta: el alto medido manda (sin hueco vacío debajo).
        assert_eq!(entity_props_target_height(240.2, 1000.0), 241.0);
        // Suelo de alto mínimo de ventana.
        assert_eq!(entity_props_target_height(40.0, 1000.0), MIN_INNER_HEIGHT);
        // Vista larga: tope del 90 % del alto del editor (scroll interno).
        assert_eq!(entity_props_target_height(5000.0, 1000.0), 900.0);
        // Editor diminuto (tope ≤ suelo): manda el contenido, como antes.
        assert_eq!(entity_props_target_height(300.0, 100.0), 300.0);
        // EntityProperties sigue en el conjunto dinámico (reajuste por frame).
        assert!(uses_dynamic_size(NativeModal::EntityProperties));
    }

    #[test]
    fn interaction_tooltip_window_uses_the_measured_content_height() {
        let mut app = crate::editor::app::EditorApp::new(crate::editor::cli::Cli::default());
        app.tooltip_content_height = 512.6;

        // Dinámica por frame (no fit único): ancho = base fijada al abrir.
        assert!(uses_dynamic_size(NativeModal::InteractionTooltip));
        let (width, height) =
            dynamic_content_size(&app, NativeModal::InteractionTooltip, TOOLTIP_WIDTH, 999.0);
        assert_eq!(width, TOOLTIP_WIDTH);
        assert_eq!(height, 513.0);

        // Sin medición aún: suelo `MIN_INNER_HEIGHT`, nunca 0.
        let mut app = crate::editor::app::EditorApp::new(crate::editor::cli::Cli::default());
        app.tooltip_content_height = 0.0;
        let (_, height) =
            dynamic_content_size(&app, NativeModal::InteractionTooltip, TOOLTIP_WIDTH, 999.0);
        assert_eq!(height, MIN_INNER_HEIGHT);
    }

    #[test]
    fn fit_height_clamp_uses_editor_parent_not_a_short_modal() {
        // Formulario completo (~520) con padre = editor: pasa entero.
        assert_eq!(fit_height_clamp(520.0, 1000.0), 520.0);
        // Regresión: con padre = ventana de entidad baja (380), el mismo
        // formulario quedaba topado a 342 y cortado (foto del usuario).
        assert_eq!(fit_height_clamp(520.0, 380.0), 342.0);
        // Padre diminuto (tope ≤ suelo): manda el alto pedido, como siempre.
        assert_eq!(fit_height_clamp(520.0, 100.0), 520.0);
    }

    #[test]
    fn tooltip_slot_picks_editor_before_definition_and_never_entity() {
        use NativeModal::*;
        // Nada abierto: el slot está vacío aunque la entidad viva en el principal.
        assert_eq!(tooltip_slot_kind(false, false, false, false), None);
        // Solo la definición.
        assert_eq!(
            tooltip_slot_kind(true, false, false, false),
            Some(InteractionTooltip)
        );
        // El sub-editor sustituye solo a la de tooltip (nunca a la de entidad,
        // que ni siquiera es un candidato de este slot).
        assert_eq!(
            tooltip_slot_kind(true, true, false, false),
            Some(TooltipScriptEditor)
        );
        assert_eq!(
            tooltip_slot_kind(true, true, true, false),
            Some(RemoveTooltipScript)
        );
        assert_eq!(
            tooltip_slot_kind(true, false, false, true),
            Some(SceneVisualScript)
        );
        // Sin definición abierta no hay slot (el grafo de entidad sigue su canal).
        assert_eq!(tooltip_slot_kind(false, false, false, true), None);
    }

    #[test]
    fn plugins_manual_width_is_respected_until_content_changes() {
        // Sin cambio de firma y ancho = el pedido por el auto-fit (±2 px de
        // cuantización): no hay resize manual.
        assert!(!plugins_manual_width_decision(
            Some(848.0),
            848.0,
            false,
            false
        ));
        assert!(!plugins_manual_width_decision(
            Some(848.0),
            849.5,
            false,
            false
        ));
        // Mismo contenido, ancho distinto del pedido: resize manual del
        // usuario → se respeta (y se mantiene aunque vuelva al ancho pedido).
        assert!(plugins_manual_width_decision(
            Some(848.0),
            640.0,
            false,
            false
        ));
        assert!(plugins_manual_width_decision(
            Some(848.0),
            848.0,
            false,
            true
        ));
        // Nueva firma de contenido (cards/instalando): sale del manual y el
        // auto-fit vuelve a mandar.
        assert!(!plugins_manual_width_decision(
            Some(848.0),
            640.0,
            true,
            true
        ));
        // Sin ancho pedido previo no hay evidencia de resize manual.
        assert!(!plugins_manual_width_decision(None, 640.0, false, false));
    }
}
