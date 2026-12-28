use rai_engine_core::i18n::TextValue;
use serde::{Deserialize, Serialize};

use super::project_loaded::EntityTransformUpdate;
use super::snapshots::SaveSceneSnapshotPayload;

// ---------------------------------------------------------------------------
// Eventos que el motor envía al editor (sink in-process) o a stdout sin sink
// ---------------------------------------------------------------------------
#[derive(Debug, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum EngineEvent {
    Ready {
        gravity: f32,
    },
    Pong,
    /// Idioma de catálogos o locale de formato cambiado en el runtime.
    LocaleChanged {
        #[serde(rename = "activeLanguage")]
        language: String,
        #[serde(rename = "formattingLocale")]
        locale: String,
        epoch: u64,
    },
    Error {
        message: String,
    },
    /// Resultado de evaluar un snippet Rhai desde la consola del editor
    /// (valor de retorno formateado o error de compilación/runtime).
    /// Authored maximum of the global player life.
    PlayerMaxLifeChanged {
        max_health: f32,
    },
    RhaiSnippetResult {
        source: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        value: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Emitido cuando el preview cambia de estado desde el motor.
    PreviewPlayingChanged {
        playing: bool,
    },
    /// Espejo del menú UI del juego abierto/cerrado en play.
    UiMenuChanged {
        open: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        screen_id: Option<String>,
    },
    /// Emitido cuando debe mostrarse/ocultarse el aviso textual de snap 2D.
    SnapHintChanged {
        visible: bool,
    },
    /// Emitido cuando el usuario hace click izquierdo sobre una entidad.
    EntitySelected {
        id: u32,
        name: String,
        position: [f32; 3],
        rotation: [f32; 4], // quaternion xyzw
        scale: [f32; 3],
        physics_enabled: bool,
        physics_type: String,
    },
    /// Emitido cuando el usuario hace click izquierdo en vacío.
    EntityDeselected,
    /// Doble click izquierdo sobre una entidad: abrir propiedades en el editor.
    EntityPropertiesOpen {
        id: u32,
    },
    /// Emitido cuando el cursor pasa por encima de una entidad (solo cuando cambia).
    EntityHovered {
        id: u32,
    },
    /// Emitido cuando el cursor deja de estar sobre cualquier entidad.
    EntityUnhovered,
    /// Emitido cuando un escenario PNG se cargó correctamente.
    ScenarioLoaded {
        id: u32,
        path: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        img_width: u32,
        img_height: u32,
        default_pivot_x: f32,
        default_pivot_y: f32,
    },
    /// Emitido cuando un personaje PNG se cargó correctamente.
    CharacterLoaded {
        id: u32,
        path: String,
        img_width: u32,
        img_height: u32,
        default_pivot_x: f32,
        default_pivot_y: f32,
    },
    /// Emitido cuando una plantilla de proyectil PNG se cargó correctamente.
    ProjectileLoaded {
        id: u32,
        path: String,
        img_width: u32,
        img_height: u32,
        default_pivot_x: f32,
        default_pivot_y: f32,
    },
    /// Emitido al terminar `import_scene` (carga atómica de escena 2D).
    SceneImported {
        entity_count: u32,
    },
    /// Emitido cuando la cámara 2D cambia (fin de pan o zoom).
    #[serde(rename = "camera_2d_updated")]
    Camera2dUpdated {
        x: f32,
        y: f32,
        half_h: f32,
    },
    /// Emitido cuando se cargó una imagen de fondo del mundo.
    BackgroundLoaded {
        path: String,
    },
    /// Emitido mientras el usuario está colocando puntos con una herramienta de dibujo.
    DrawingProgress {
        count: u32,
    },
    /// Emitido cuando se creó un colisionador de 4 puntos.
    ColliderCreated {
        id: u32,
        points: [[f32; 2]; 4],
    },
    /// Emitido cuando se creó un área de ejecución de 4 puntos.
    ExecutionAreaCreated {
        id: u32,
        points: [[f32; 2]; 4],
    },
    /// Emitido cuando una herramienta de dibujo fue cancelada desde el motor.
    ToolCancelled,
    /// Emitido cuando el usuario selecciona el pivot de un frame en modo edición.
    PivotSelected {
        frame_path: String,
        pivot_x: f32,
        pivot_y: f32,
    },
    /// Emitido cuando una animación termina (no loop) o se detiene.
    AnimationFinished {
        entity_id: u32,
    },
    /// Estado de reproducción de animación de una entidad (consulta o tras play/stop).
    #[serde(rename = "entity_animation_play_state")]
    EntityAnimationPlayState {
        entity_id: u32,
        playing: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        animation_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        loop_: Option<bool>,
    },
    /// Emitido cuando el estado de física de una entidad cambia (activado/desactivado por script).
    PhysicsChanged {
        entity_id: u32,
        enabled: bool,
        body_type: String,
    },
    /// Emitido cuando un sprite PNG se cargó correctamente en el almacén.
    SpriteLoaded {
        id: String,
        path: String,
        name: String,
        width: u32,
        height: u32,
    },
    /// Emitido cuando se eliminó un sprite del almacén.
    SpriteRemoved {
        id: String,
        path: String,
    },
    /// Emitido como respuesta a GetSpritesList: lista de sprites disponibles.
    SpritesList {
        sprites: Vec<SpriteInfo>,
    },
    /// Emitido cuando un archivo de audio se registró en el almacén.
    SoundLoaded {
        id: String,
        path: String,
        name: String,
    },
    /// Emitido cuando se eliminó un sonido del almacén.
    SoundRemoved {
        id: String,
        path: String,
    },
    /// Emitido como respuesta a GetSoundsList: lista de sonidos disponibles.
    SoundsList {
        sounds: Vec<SoundInfo>,
    },
    /// Emitido cuando un archivo de fuente se registró en el almacén.
    FontLoaded {
        id: String,
        path: String,
        name: String,
    },
    /// Emitido cuando se eliminó una fuente del almacén.
    FontRemoved {
        id: String,
        path: String,
    },
    /// Emitido como respuesta a GetFontsList: lista de fuentes disponibles.
    FontsList {
        fonts: Vec<FontInfo>,
    },
    HudImageLoaded {
        id: String,
        path: String,
        name: String,
        width: u32,
        height: u32,
    },
    HudImageRemoved {
        id: String,
        path: String,
    },
    HudImagesList {
        images: Vec<HudImageInfo>,
    },
    PlayerUiTextBoxAdded {
        id: u32,
        font_path: String,
        font_name: String,
        text: String,
        center_x: f32,
        center_y: f32,
        width: f32,
        height: f32,
    },
    PlayerUiTextBoxUpdated {
        id: u32,
        text: TextValue,
    },
    PlayerUiTextBoxRemoved {
        id: u32,
    },
    PlayerUiElements {
        elements: Vec<serde_json::Value>,
    },
    PlayerUiTextBoxesList {
        scope: String,
        screen_id: String,
        boxes: Vec<PlayerUiTextBoxListItem>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        buttons: Vec<PlayerUiButtonListItem>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<PlayerUiImageListItem>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        objects: Vec<PlayerUiObjectListItem>,
        text_inputs: Vec<PlayerUiTextInputListItem>,
        ranges: Vec<PlayerUiRangeListItem>,
        selects: Vec<PlayerUiSelectListItem>,
        radios: Vec<PlayerUiRadioGroupListItem>,
        life_bars: Vec<PlayerUiLifeBarListItem>,
    },
    PlayerUiButtonAdded {
        id: u32,
        text: String,
        font_name: String,
    },
    PlayerUiButtonRemoved {
        id: u32,
    },
    PlayerUiImageAdded {
        id: u32,
        image_name: String,
    },
    PlayerUiImageRemoved {
        id: u32,
    },
    PlayerUiObjectAdded {
        id: u32,
        vertex_count: u32,
    },
    PlayerUiObjectRemoved {
        id: u32,
    },
    PlayerUiObjectDrawEnded,
    /// Clic derecho sobre un elemento HUD en edición (abre su mini-modal).
    PlayerUiElementRightClicked {
        element_kind: String,
        id: u32,
    },
    /// La selección única cambió a otro elemento HUD en edición (clic
    /// izquierdo): el editor sigue el foco en su mini-modal si ya está
    /// abierta; nunca la abre por sí solo.
    PlayerUiElementSelected {
        element_kind: String,
        id: u32,
    },
    /// Undo or redo removed (`screen = None`) or restored a duplicated screen.
    PlayerUiScreenCopyChanged {
        kind: String,
        screen_id: String,
        screen: Option<rai_engine_core::ipc::PlayerUiScreenInfo>,
    },
    /// Emitido cuando un fondo se registró en el almacén.
    BackgroundAssetLoaded {
        id: String,
        path: String,
        name: String,
    },
    /// Emitido cuando se eliminó un fondo del almacén.
    BackgroundAssetRemoved {
        id: String,
        path: String,
    },
    /// Un recurso no se pudo leer/decodificar (sprite, fuente, imagen HUD).
    AssetLoadFailed {
        kind: String,
        name: String,
        path: String,
        message: String,
    },
    /// Emitido como respuesta a GetBackgroundsList: lista de fondos disponibles.
    BackgroundsList {
        backgrounds: Vec<BackgroundInfo>,
    },
    /// Emitido cuando el cursor se mueve y la herramienta quick_build_place está activa.
    QuickBuildMove {
        x: f32,
        y: f32,
    },
    /// Emitido cuando el usuario hace click con la herramienta quick_build_place activa.
    /// `fit_to_grid` indica si Shift estaba presionado al colocar.
    /// `scale` contiene el tamaño final resuelto por el motor para esta colocación.
    QuickBuildClick {
        x: f32,
        y: f32,
        fit_to_grid: bool,
        scale: [f32; 3],
    },
    /// Emitido cuando SetAnimation resolvió/normalizó el tamaño lógico final.
    AnimationLogicalResolved {
        id: u32,
        animation_id: String,
        name: String,
        logical_w: u32,
        logical_h: u32,
    },
    /// Config de proyectil actualizada.
    #[serde(rename = "projectile_config_changed")]
    ProjectileConfigChanged {
        entity_id: u32,
        speed: f32,
        lifetime_s: f32,
        affected_by_gravity: bool,
        gravity_scale: f32,
        align_to_velocity: bool,
        max_bounces: u32,
        bounce_speed_loss: f32,
        hardness: u32,
    },
    /// Impacto de proyectil (`bounced` true = rebote en misma capa Z).
    #[serde(rename = "projectile_hit")]
    ProjectileHit {
        projectile_id: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        hit_entity_id: Option<u32>,
        position: [f32; 3],
        bounced: bool,
    },
    /// Emitido cuando una entidad es eliminada del mundo (por Ctrl+Z, RemoveEntity, etc.).
    /// `kind` permite al frontend sincronizar estado sin inferencias locales.
    EntityRemoved {
        id: u32,
        kind: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        points: Option<[[f32; 2]; 4]>,
    },
    /// Emitido cuando el usuario mantiene Ctrl y hace click añadiendo/quitando entidades
    /// a la selección múltiple. `ids` contiene todos los IDs actualmente seleccionados.
    MultiSelectChanged {
        ids: Vec<u32>,
    },
    /// Emitido durante el arrastre en multiselección, contiene todas las transformaciones
    /// actualizadas de las entidades seleccionadas. Permite sincronizar entityTransformsRef
    /// en el frontend para guardar correctamente.
    MultiSelectionTransformed {
        entities: Vec<EntityTransformUpdate>,
    },
    /// Emitido ~1 vez por segundo con métricas de rendimiento del motor.
    DebugMetrics {
        fps: f32,
        frame_time_ms: f32,
        draw_calls: u32,
        physics_bodies: u32,
        cpu_percent: f32,
        #[serde(skip_serializing_if = "Option::is_none")]
        gpu_percent: Option<f32>,
    },
    /// Emitido cuando un actor entra en un área de ejecución (trigger).
    TriggerEntered {
        trigger_id: u32,
        actor_id: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        has_attached_script: Option<bool>,
    },
    /// Emitido cuando un actor sale de un área de ejecución (trigger).
    TriggerExited {
        trigger_id: u32,
        actor_id: u32,
    },
    /// Emitido cada 15 minutos cuando el autosave está activo.
    AutosaveTick,
    /// Atlas de sprites 2D sin espacio para empacar la imagen solicitada (una vez por llenado).
    AtlasExhausted {
        atlas_size: u32,
        width: u32,
        height: u32,
    },
    /// Respuesta a `export_save_snapshot`: escena activa lista para el manifiesto.
    SaveSnapshotReady {
        scene: Box<SaveSceneSnapshotPayload>,
    },
    /// Respuesta a `get_default_scene_name`.
    DefaultSceneNameReady {
        id: u32,
        name: String,
    },
    /// Escena creada en el registro del motor.
    EditorSceneCreated {
        id: u32,
        name: String,
        scenes: Vec<EditorSceneListItem>,
        #[serde(default)]
        demo_entities: u32,
    },
    /// Cambio de escena permitido.
    EditorSceneSwitched {
        active_scene_id: u32,
        scenes: Vec<EditorSceneListItem>,
        #[serde(default)]
        demo_entities: u32,
    },
    /// What draws with a user texture; `applied` once it has been cleared.
    UserTextureUsers {
        folder: String,
        users: Vec<String>,
        applied: bool,
    },
    /// Cambio bloqueado (escena activa modificada vs baseline).
    EditorSceneSwitchBlocked {
        reason: String,
        active_scene_id: u32,
        target_scene_id: u32,
    },
    /// Lista de escenas del editor (registro sincronizado con el motor).
    EditorScenesUpdated {
        active_scene_id: u32,
        scenes: Vec<EditorSceneListItem>,
        update_reason: String,
        #[serde(default)]
        demo_entities: u32,
    },
    /// Progreso humano de `load_proyect` (stdout + panel del editor).
    #[serde(rename = "load_progress")]
    LoadProgress {
        message: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        step_ms: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        total_ms: Option<u64>,
    },
}

#[derive(Debug, Serialize, Clone)]
pub struct EditorSceneListItem {
    pub id: u32,
    pub name: String,
    pub dirty: bool,
}
/// Información básica de un sprite almacenado en el motor.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SpriteInfo {
    pub id: String,
    pub path: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
}

/// Información básica de un sonido almacenado en el motor.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SoundInfo {
    pub id: String,
    pub path: String,
    pub name: String,
}

/// Información básica de una fuente almacenada en el motor.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct FontInfo {
    pub id: String,
    pub path: String,
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct HudImageInfo {
    pub id: String,
    pub path: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiTextBoxListItem {
    pub id: u32,
    #[serde(default)]
    pub font_path: String,
    pub font_name: String,
    pub text: TextValue,
    pub text_color: [f32; 4],
    pub font_size: f32,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiButtonListItem {
    pub id: u32,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub script_rhai: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub text: TextValue,
    #[serde(default)]
    pub shape_type: String,
    #[serde(default)]
    pub round: f32,
    #[serde(default)]
    pub background_color: [f32; 4],
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub texture_path: Option<String>,
    #[serde(default)]
    pub transparency_background: f32,
    #[serde(default)]
    pub text_color: [f32; 4],
    #[serde(default)]
    pub transparency_text: f32,
    #[serde(default)]
    pub font_path: String,
    pub font_name: String,
    #[serde(default)]
    pub border_color: [f32; 4],
    #[serde(default)]
    pub border_weight: f32,
    /// Fondo en hover (`None` = sin estado); serializado siempre.
    pub hover_background_color: Option<[f32; 4]>,
    /// Fondo al activar.
    pub pressed_background_color: Option<[f32; 4]>,
    /// Texto en hover.
    pub hover_text_color: Option<[f32; 4]>,
    /// Texto al activar.
    pub pressed_text_color: Option<[f32; 4]>,
    #[serde(default)]
    pub hover_sound: String,
    #[serde(default)]
    pub select_sound: String,
    /// Tamaño de fuente (px a 1080p); siempre presente.
    pub font_size: f32,
    /// Padding horizontal (px de referencia) por lado.
    pub padding_x: f32,
    /// Padding vertical (px de referencia) por lado.
    pub padding_y: f32,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiTextInputListItem {
    pub id: u32,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub text: TextValue,
    #[serde(default)]
    pub placeholder: String,
    #[serde(default)]
    pub max_length: u32,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub font_path: String,
    pub font_name: String,
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiRangeListItem {
    pub id: u32,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub value: f32,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiLifeBarListItem {
    pub id: u32,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub script_rhai: String,
    pub show_text: bool,
    pub background_color: [f32; 4],
    pub transparency_background: f32,
    pub fill_color: [f32; 4],
    pub transparency_fill: f32,
    pub text_color: [f32; 4],
    pub transparency_text: f32,
    pub border_color: [f32; 4],
    pub border_weight: f32,
    pub round: f32,
    #[serde(default)]
    pub font_path: String,
    pub font_name: String,
    pub font_size: f32,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiSelectListItem {
    pub id: u32,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub options: Vec<String>,
    pub selected: usize,
    #[serde(default)]
    pub font_path: String,
    pub font_name: String,
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiRadioGroupListItem {
    pub id: u32,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub options: Vec<String>,
    pub selected: usize,
    #[serde(default)]
    pub font_path: String,
    pub font_name: String,
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiImageListItem {
    pub id: u32,
    pub image_name: String,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiObjectListItem {
    pub id: u32,
    pub vertex_count: u32,
    pub fill_color: [f32; 4],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub texture_path: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub texture_name: String,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

/// Información básica de un fondo almacenado en el motor.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct BackgroundInfo {
    pub id: String,
    pub path: String,
    pub name: String,
}
