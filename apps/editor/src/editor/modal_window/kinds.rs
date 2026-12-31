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
    /// Biblioteca de texturas (2D y 3D): pestañas por categoría y rejilla.
    TextureLibrary,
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
    /// Brush settings and mode of the object sculpt tool.
    ObjectSculpt,
    /// Geometry cut tool settings window.
    CutTool,
    /// Figure picker for the shape placement tool (one grid of cards).
    ShapeTool,
    /// Generic host-managed modal declared by a plugin (ui-modal capability).
    PluginUi,
    /// RAI-AGENT settings: auxiliary window of its own, never blocks.
    AssistantSettings,
    /// Generic confirmation window (`ui::dialogs`), in the dialog slot.
    Confirm(ConfirmSource),
    /// Small form opened over the editor or one of its windows, same slot.
    Form(FormDialog),
}

/// What a confirmation window is asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConfirmSource {
    VulkanRestart,
    SwitchBlocked,
    SwitchScene,
    ClearScene,
    PlayReset,
    GlobalizeModel,
    UiScope,
    ViewportDelete,
    EntityAction,
    TooltipDelete,
    BiomeTexture,
    HudElement,
    Blueprint,
    CloseScript,
    BlueprintScript,
    ScatterModel,
    RemoveItem,
}

/// Forms of the dialog slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FormDialog {
    LoadFromScene,
    FontDetails,
    ParticleEmitter,
    ControlScript,
    EntityEditor,
    HudPicker,
    ScatterModel,
    FootstepSound,
    ProjectName,
    GitRemote,
    BlueprintScript,
    BlueprintProperties,
}

impl NativeModal {
    /// Questions and dialog forms block the editor and every other window until
    /// closed; Esc cancels them.
    pub(crate) fn blocks_editor(self) -> bool {
        matches!(
            self,
            Self::Confirm(_)
                | Self::Form(_)
                | Self::ExitConfirm
                | Self::RemoveAsset
                | Self::DeleteScene
                | Self::CreateScene
                | Self::DeleteUiScreen
                | Self::CreateUiScreen
                | Self::RenameUiScreen
                | Self::ConvertToBlueprint
                | Self::RemoveTooltipScript
        )
    }
}

/// Ancho interior (puntos egui), alineado con el diseño de las modales nativas.
pub(super) const INNER_WIDTH: f64 = 380.0;
/// Fits the token field + Connect row and the longest translated hint.
pub(super) const ASSISTANT_SETTINGS_WIDTH: f64 = 480.0;
pub(super) const MIN_INNER_HEIGHT: f64 = 120.0;
/// Ancho mínimo del modal de propiedades: lo suficiente para una pestaña y sus
/// campos. El ancho real lo manda `content_width` (solo las pestañas visibles).
pub(super) const ENTITY_PROPS_WIDTH: f64 = 360.0;
pub(super) const ENTITY_PROPS_HEIGHT: f64 = 560.0;
/// El selector de modelos es solo un combo + un botón: ventana compacta que se
/// ajusta a su contenido.
pub(super) const MODEL_PICKER_WIDTH: f64 = 300.0;
/// Alto suficiente para el rótulo del modelo actual, el combo y el botón: la
/// ventana es de tamaño fijo (no redimensionable), así que debe caber todo.
pub(super) const MODEL_PICKER_HEIGHT: f64 = 175.0;
pub(super) const MODEL_PICKER_MIN_WIDTH: f64 = 260.0;
/// El selector de blueprints también usa tamaño fijo.
pub(super) const QUICKBUILD_WIDTH: f64 = 720.0;
pub(super) const QUICKBUILD_HEIGHT: f64 = 520.0;
/// La biblioteca de modelos reutiliza el tamaño ancho del selector de
/// blueprints para las siete pestañas y la rejilla de tarjetas. «Crear
/// entidad» comparte exactamente este tamaño (mismo registro que
/// `ModelLibrary`: fijo, sin redimensionar ni ajustar al contenido).
pub(super) const MODEL_LIBRARY_WIDTH: f64 = QUICKBUILD_WIDTH;
pub(super) const MODEL_LIBRARY_HEIGHT: f64 = QUICKBUILD_HEIGHT;
/// Variantes de un modelo: tabla de piezas + categorías por variante.
pub(super) const MODEL_SPLIT_WIDTH: f64 = 680.0;
/// Alto inicial holgado para que el primer layout no recorte contenido; el
/// alto real se mide y la ventana se ajusta cada frame.
pub(super) const MODEL_SPLIT_HEIGHT: f64 = 700.0;
pub(super) const MODEL_SPLIT_MIN_WIDTH: f64 = 560.0;
/// El editor de sockets crece con su contenido (ancho base, sin alto fijo).
pub(super) const SOCKETS_WIDTH: f64 = 460.0;
pub(super) const SOCKETS_INITIAL_HEIGHT: f64 = 240.0;
/// El editor de scripts reemplaza la modal `lg` del renderer.
pub(super) const SCRIPT_WIDTH: f64 = 820.0;
pub(super) const SCRIPT_HEIGHT: f64 = 620.0;
/// El editor de nodos era una modal `xl` redimensionable en el renderer.
pub(super) const VISUAL_SCRIPT_WIDTH: f64 = 1180.0;
pub(super) const VISUAL_SCRIPT_HEIGHT: f64 = 760.0;
pub(super) const VISUAL_SCRIPT_MIN_WIDTH: f64 = 900.0;
pub(super) const VISUAL_SCRIPT_MIN_HEIGHT: f64 = 560.0;
/// La modal de controles era `xl` en el renderer (1140 de contenido + 48 de padding).
pub(super) const CONTROLS_WIDTH: f64 = 1188.0;
pub(super) const CONTROLS_HEIGHT: f64 = 460.0;
/// El generador de mundo necesita más ancho que `lg`: terreno y reparto de
/// blueprints van uno al lado del otro.
pub(super) const WORLDGEN_WIDTH: f64 = 1140.0;
pub(super) const WORLDGEN_HEIGHT: f64 = 780.0;
pub(super) const WORLDGEN_BIOME_PREVIEW_WIDTH: f64 = 440.0;
pub(super) const WORLDGEN_BIOME_PREVIEW_HEIGHT: f64 = 440.0;
/// La modal de Plugins no tiene tamaño fijo: su ancho/alto iniciales se
/// derivan del nº de tarjetas y del mensaje visible (ver
/// `plugins_modal::window_layout_for_content`).
/// El editor de HUD usa un ancho de trabajo compacto y alto adaptativo.
pub(super) const HUD_WIDTH: f64 = 420.0;
pub(super) const HUD_HEIGHT: f64 = 360.0;
/// Editor del script asignado a un tooltip (520 de contenido + 48 de padding).
pub(super) const TOOLTIP_SCRIPT_WIDTH: f64 = 568.0;
pub(super) const TOOLTIP_SCRIPT_HEIGHT: f64 = 560.0;
/// Config de un elemento HUD: una tarjeta (≈360-420 px) con scroll interno.
pub(super) const ELEMENT_CONFIG_WIDTH: f64 = 420.0;
pub(super) const ELEMENT_CONFIG_HEIGHT: f64 = 480.0;
pub(super) const ELEMENT_CONFIG_MIN_WIDTH: f64 = 320.0;
pub(super) const ELEMENT_CONFIG_MIN_HEIGHT: f64 = 220.0;
/// El panel de puffin nacía como `egui::Window` de 1024×600: se conserva.
pub(super) const PROFILER_WIDTH: f64 = 1024.0;
pub(super) const PROFILER_HEIGHT: f64 = 600.0;
pub(super) const PROFILER_MIN_WIDTH: f64 = 640.0;
pub(super) const PROFILER_MIN_HEIGHT: f64 = 400.0;
/// Texture Upscale: model combo + tiered texture list + job queue.
pub(super) const TEXTURE_UPSCALE_WIDTH: f64 = 760.0;
pub(super) const TEXTURE_UPSCALE_HEIGHT: f64 = 620.0;
/// Pack progress: fixed width; initial/minimum height, real height measured
/// from content every frame (dynamic size system, like `MODEL_SPLIT_HEIGHT`).
pub(super) const TEXTURE_UPSCALE_PROGRESS_WIDTH: f64 = 360.0;
pub(super) const TEXTURE_UPSCALE_PROGRESS_HEIGHT: f64 = 190.0;
/// Review of one finished texture: before/after previews side by side.
pub(super) const TEXTURE_UPSCALE_REVIEW_WIDTH: f64 = 780.0;
pub(super) const TEXTURE_UPSCALE_REVIEW_HEIGHT: f64 = 560.0;
/// Terraforming shape picker: intro line + three stacked full-width buttons.
pub(super) const TERRAFORM_PICKER_WIDTH: f64 = 340.0;
pub(super) const TERRAFORM_PICKER_HEIGHT: f64 = 300.0;
/// Object sculpt window: brush settings, mode grid and reset.
pub(super) const SCULPT_PICKER_WIDTH: f64 = 360.0;
pub(super) const SCULPT_PICKER_HEIGHT: f64 = 580.0;
/// Cut tool window: shape, size, rotation, depth and activation.
pub(super) const CUT_PICKER_WIDTH: f64 = 360.0;
pub(super) const CUT_PICKER_HEIGHT: f64 = 560.0;
/// Selector de personaje destino para enviar una animación: rejilla de
/// tarjetas con miniatura, mismo ancho que la biblioteca de modelos.
pub(super) const ANIMATION_SEND_WIDTH: f64 = 640.0;
pub(super) const ANIMATION_SEND_HEIGHT: f64 = 480.0;
/// Editor de definición de tooltip: ancho para sus filas proporcionales
/// (tecla 15 % / acción 37,5 % / script 47,5 %) y columnas de distancias; el
/// alto lo manda el contenido medido (sistema dinámico, no esta constante).
pub(super) const TOOLTIP_WIDTH: f64 = 440.0;
pub(super) const TOOLTIP_HEIGHT: f64 = 320.0;
