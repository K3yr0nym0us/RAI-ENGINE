use std::{
    io::{self, BufRead, Write},
    sync::{OnceLock, mpsc},
    thread,
};

use rai_engine_core::i18n::TextValue;
use serde::Serialize;
use winit::event_loop::EventLoopProxy;

use super::types::*;
use super::*;

#[derive(Debug, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
#[allow(dead_code)]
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
    RhaiSnippetResult {
        source: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        value: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Mesh visual de una entidad reemplazado por otro archivo 3D.
    EntityModelReplaced {
        id: u32,
        path: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        position: Option<[f32; 3]>,
        #[serde(skip_serializing_if = "Option::is_none")]
        rotation: Option<[f32; 4]>,
        #[serde(skip_serializing_if = "Option::is_none")]
        scale: Option<[f32; 3]>,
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
        #[serde(skip_serializing_if = "Option::is_none")]
        blueprint_id: Option<String>,
        /// Categoría real de la entidad en el motor (`character`, `environment`,
        /// `weapon`, `animal`, …). El editor la usa para agrupar blueprints.
        #[serde(skip_serializing_if = "Option::is_none")]
        entity_category: Option<String>,
        /// Tipo de entidad en el motor (`character`, `scenario`, `model`, …).
        #[serde(skip_serializing_if = "Option::is_none")]
        entity_kind: Option<String>,
        /// Ruta del modelo de la entidad, para crear blueprints válidos.
        #[serde(skip_serializing_if = "Option::is_none")]
        model_path: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        tooltip_id: Option<String>,
        /// Whether the entity is marked as interactable in the engine.
        interactable_enabled: bool,
    },
    /// Emitido cuando el usuario hace click izquierdo en vacío.
    EntityDeselected,
    /// Entidad nueva creada desde construcción rápida. El editor la registra
    /// como instancia del blueprint para poder sincronizarla.
    EntityCreated {
        id: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        blueprint_id: Option<String>,
    },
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
    },
    /// Emitido cuando un personaje PNG se cargó correctamente.
    CharacterLoaded {
        id: u32,
        path: String,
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
    /// Emitido cuando una herramienta de dibujo fue cancelada desde el motor.
    ToolCancelled,
    /// Progreso de herramienta de dibujo por puntos (colisionador 2D u objeto HUD UI).
    DrawingProgress {
        count: u32,
    },
    /// Colisionador creado (2D: `points`; 3D: `position` + `scale` del muro plano).
    ColliderCreated {
        id: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        points: Option<[[f32; 2]; 4]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        position: Option<[f32; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scale: Option<[f32; 3]>,
    },
    /// Área de ejecución creada (2D: `points`; 3D: `position` + `scale` del plano trigger).
    ExecutionAreaCreated {
        id: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        points: Option<[[f32; 2]; 4]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        position: Option<[f32; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scale: Option<[f32; 3]>,
    },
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
        name: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        loop_: Option<bool>,
    },
    /// El array de texturas (lado del tier × 256 capas) está lleno.
    #[serde(rename = "texture_array_exhausted")]
    TextureArrayExhausted {
        max_layers: u32,
    },
    /// Clips de animación embebidos en el modelo 3D de una entidad.
    ModelClipsReady {
        id: u32,
        path: String,
        clips: Vec<ModelClipInfoEvent>,
    },
    /// Resultado de `set_retarget_source` / `remove_retarget_source`: la
    /// entidad destino acepta (o no) la fuente de retarget humanoid, o quita
    /// el envío. `reason` es código estable en fallo (`entity_not_found`,
    /// `target_not_skinned`, `source_unavailable`, `clip_not_found`,
    /// `incompatible_rigs`); en éxito, `None`. En `remove_retarget_source`
    /// con `clip_name` vacío se quitan todos los envíos y `clip_name` llega
    /// como cadena vacía.
    AnimationRetargetResult {
        target_id: u32,
        source_model_id: String,
        clip_name: String,
        success: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// Undo/redo restored an entity: carries the saved retarget state so the
    /// editor can restore `entity_meta` (it drops metadata on `entity_removed`
    /// so reused ids never inherit retarget).
    EntityRestored {
        target_id: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        retarget_source_model_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        retarget_clip: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        retarget_clips: Vec<RetargetClipSource>,
        #[serde(skip_serializing_if = "Option::is_none")]
        retarget_model_wide_source_model_id: Option<String>,
    },
    /// Progreso de carga de un GLB grande (hilo en segundo plano).
    ModelLoadProgress {
        path: String,
        stage: String,
    },
    /// Mensaje legible al abrir un `.save` 3D (también en stderr).
    LoadProgress {
        message: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        step_ms: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        total_ms: Option<u64>,
    },
    /// Emitido cuando el estado de física de una entidad cambia (activado/desactivado por script).
    PhysicsChanged {
        entity_id: u32,
        enabled: bool,
        body_type: String,
    },
    // -- Plugin worldgen (generación procedural de terreno) -------------------
    /// Cambio de estado del plugin (`missing_library`, `library_error`, `idle`,
    /// `ready`, `generating`, `complete`).
    WorldGenStatus {
        state: String,
    },
    /// Progreso de la generación (`scan` = columnas, `mesh` = chunks).
    WorldGenProgress {
        completed: u32,
        total: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        phase: Option<String>,
    },
    /// Chunk de terreno listo en escena (`entity_id = 0` si el chunk era aire).
    WorldGenChunkReady {
        cx: i32,
        cy: i32,
        cz: i32,
        entity_id: u32,
    },
    /// Generación completa.
    WorldGenCompleted {
        chunks: u32,
    },
    /// Error del plugin (carga de DLL, ABI o generación). Nunca degrada el motor.
    WorldGenError {
        message: String,
    },
    /// Scatter completado para un blueprint.
    WorldGenScatterDone {
        blueprint_id: String,
        count: u32,
    },
    /// Emitido cuando un sprite PNG se cargó correctamente en el almacén.
    SpriteLoaded {
        path: String,
        name: String,
        width: u32,
        height: u32,
    },
    /// Emitido cuando se eliminó un sprite del almacén.
    SpriteRemoved {
        path: String,
    },
    /// Emitido como respuesta a GetSpritesList: lista de sprites disponibles.
    SpritesList {
        sprites: Vec<SpriteInfo>,
    },
    /// Análisis de un archivo para detectar variantes independientes.
    ModelSplitAnalysis {
        path: String,
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        category: Option<String>,
        /// `false` para skinned/animados (se importan enteros).
        static_model: bool,
        parts: Vec<ModelSplitPart>,
        /// Grupos sugeridos (índices de `parts`).
        groups: Vec<Vec<u32>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Bake `.raiasset` en curso (import en Resources).
    ModelAssetImporting {
        model_id: String,
        path: String,
        name: String,
        /// Categoría de biblioteca para que el renderer pueda listar el modelo
        /// en los selectores filtrados mientras todavía se está cargando.
        #[serde(skip_serializing_if = "Option::is_none")]
        category: Option<String>,
    },
    /// Bake `.raiasset` completado (aún puede estar subiendo a GPU).
    ModelAssetImported {
        model_id: String,
        path: String,
        name: String,
        asset: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        category: Option<String>,
    },
    /// Modelo 3D registrado en el almacén de recursos (GPU listo).
    ModelAssetLoaded {
        path: String,
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        model_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        category: Option<String>,
    },
    /// Precarga de modelo 3D iniciada (parseo en segundo plano).
    ModelAssetPreloadStarted {
        path: String,
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        model_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        category: Option<String>,
    },
    /// Falló la carga/precarga de un modelo en Recursos (libera `loading` en el renderer).
    ModelAssetLoadFailed {
        path: String,
        message: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        model_id: Option<String>,
    },
    ModelAssetRemoved {
        path: String,
    },
    ModelsList {
        models: Vec<ModelInfo>,
        /// Hay trabajo de texturas pendiente (bake, subida a GPU o cambio de
        /// tier): el editor bloquea el selector de resolución con este valor.
        texture_work_busy: bool,
        /// Trabajos pendientes en la cola global (sin el cambio de tier en vuelo).
        texture_work_pending: usize,
    },
    /// Respuesta a `render_model_thumbnail`: RGBA8 de `size` × `size`.
    /// En un fallo `rgba` va vacío y `error` trae el motivo (el editor conserva
    /// el icono).
    ModelThumbnail {
        model_id: String,
        request_id: u64,
        size: [u32; 2],
        rgba: Vec<u8>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Un trabajo de texturas se cerró como fallido: se elimina de la cola y el
    /// selector no queda bloqueado esperándolo.
    TextureWorkFailed {
        model_id: String,
        work: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        tier: Option<u16>,
        reason: String,
    },
    /// Emitido cuando un archivo de audio se registró en el almacén.
    SoundLoaded {
        path: String,
        name: String,
    },
    /// Emitido cuando se eliminó un sonido del almacén.
    SoundRemoved {
        path: String,
    },
    /// Emitido como respuesta a GetSoundsList: lista de sonidos disponibles.
    SoundsList {
        sounds: Vec<SoundInfo>,
    },
    /// Emitido cuando un archivo de fuente se registró en el almacén.
    FontLoaded {
        path: String,
        name: String,
    },
    /// Emitido cuando se eliminó una fuente del almacén.
    FontRemoved {
        path: String,
    },
    /// Emitido como respuesta a GetFontsList: lista de fuentes disponibles.
    FontsList {
        fonts: Vec<FontInfo>,
    },
    HudImageLoaded {
        path: String,
        name: String,
        width: u32,
        height: u32,
    },
    HudImageRemoved {
        path: String,
    },
    HudImagesList {
        images: Vec<HudImageInfo>,
    },
    /// Emitido cuando un fondo se registró en el almacén.
    BackgroundAssetLoaded {
        path: String,
        name: String,
    },
    /// Emitido cuando se eliminó un fondo del almacén.
    BackgroundAssetRemoved {
        path: String,
    },
    /// Emitido como respuesta a GetBackgroundsList: lista de fondos disponibles.
    BackgroundsList {
        backgrounds: Vec<BackgroundInfo>,
    },
    /// Ghost de construcción rápida 3D listo para previsualizar.
    QuickBuildGhostReady {
        path: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// Herramienta muro/trigger 3D activa (ghost listo).
    PlaneToolReady {
        tool: String,
        width: f32,
        height: f32,
    },
    /// Emitido cuando el cursor se mueve y la herramienta quick_build_place está activa.
    QuickBuildMove {
        x: f32,
        y: f32,
        #[serde(default)]
        z: f32,
    },
    /// Emitido cuando el usuario hace click con la herramienta quick_build_place activa.
    /// `fit_to_grid` indica si Ctrl estaba presionado al colocar.
    /// `scale` contiene el tamaño final resuelto por el motor para esta colocación.
    QuickBuildClick {
        x: f32,
        y: f32,
        #[serde(default)]
        z: f32,
        fit_to_grid: bool,
        scale: [f32; 3],
    },
    /// Click del ghost de emisor de partículas: posición elegida en el mundo y
    /// altura del suelo detectada por el raycast (plano de colisión del emisor).
    ParticleEmitterPlaced {
        x: f32,
        y: f32,
        #[serde(default)]
        z: f32,
        #[serde(default)]
        ground_y: f32,
    },
    /// El editor hizo click (sin arrastre) sobre un emisor de partículas en el
    /// viewport: la UI abre sus propiedades directamente.
    EmitterPicked {
        id: u64,
    },
    /// Emitido cuando SetAnimation resolvió/normalizó el tamaño lógico final.
    AnimationLogicalResolved {
        id: u32,
        name: String,
        logical_w: u32,
        logical_h: u32,
    },
    /// Emitido cuando una entidad es eliminada del mundo (por Ctrl+Z, RemoveEntity, etc.).
    /// `kind` permite al frontend sincronizar estado sin inferencias locales.
    EntityRemoved {
        id: u32,
        kind: String,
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
    /// Emitido cuando el usuario mantiene Ctrl y hace click añadiendo/quitando entidades
    /// a la selección múltiple. `ids` contiene todos los IDs actualmente seleccionados.
    MultiSelectChanged {
        ids: Vec<u32>,
    },
    /// Entidades fusionadas en editor (padre + hijos con offset local).
    #[serde(rename = "entities_merged")]
    EntitiesMerged {
        parent_id: u32,
        child_ids: Vec<u32>,
    },
    /// Vínculos de fusión restaurados al cargar escena desde `.save`.
    #[serde(rename = "entities_attachments_restored")]
    EntitiesAttachmentsRestored {
        count: usize,
    },
    /// Lista de huesos del modelo skinned de una entidad.
    #[serde(rename = "entity_bones_list")]
    EntityBonesList {
        entity_id: u32,
        bones: Vec<String>,
    },
    /// Respuesta de consulta de sockets (sin mutación; no re-disparar fetch).
    #[serde(rename = "entity_sockets_list")]
    EntitySocketsList {
        entity_id: u32,
        sockets: Vec<crate::engine3d::config_3d::entity_sockets::EntitySocketSnapshot>,
    },
    /// Sockets de una entidad host actualizados (mutación: crear/editar/eliminar).
    #[serde(rename = "entity_sockets_changed")]
    EntitySocketsChanged {
        entity_id: u32,
        sockets: Vec<crate::engine3d::config_3d::entity_sockets::EntitySocketSnapshot>,
    },
    /// Hueso elegido con click en viewport (modo socket).
    #[serde(rename = "socket_bone_picked")]
    SocketBonePicked {
        entity_id: u32,
        bone_name: String,
    },
    /// Hueso elegido con click en viewport (modo física por hueso).
    #[serde(rename = "bone_physics_picked")]
    BonePhysicsPicked {
        entity_id: u32,
        bone_name: String,
    },
    /// Lista de física por hueso de una entidad.
    #[serde(rename = "entity_bone_physics_list")]
    EntityBonePhysicsList {
        entity_id: u32,
        entries: Vec<crate::engine3d::config_3d::bone_physics::BonePhysicsSnapshot>,
    },
    /// Física por hueso actualizada.
    #[serde(rename = "entity_bone_physics_changed")]
    EntityBonePhysicsChanged {
        entity_id: u32,
        entries: Vec<crate::engine3d::config_3d::bone_physics::BonePhysicsSnapshot>,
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
        #[serde(skip_serializing_if = "Option::is_none")]
        muzzle_socket: Option<String>,
        max_bounces: u32,
        bounce_speed_loss: f32,
        hardness: u32,
    },
    /// Impacto de proyectil (`bounced` true = rebote por dureza; false = pierce/ignore/stop).
    #[serde(rename = "projectile_hit")]
    ProjectileHit {
        projectile_id: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        hit_entity_id: Option<u32>,
        position: [f32; 3],
        bounced: bool,
    },
    /// Entidad(es) vinculada(s) a un socket.
    #[serde(rename = "entity_socket_attached")]
    EntitySocketAttached {
        host_id: u32,
        socket_name: String,
        child_ids: Vec<u32>,
    },
    /// Attachment de una entidad restaurado (undo/redo de vínculo a socket).
    #[serde(rename = "entity_attachment_restored")]
    EntityAttachmentRestored {
        child_id: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        attach_parent_id: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        attach_socket_host_id: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        attach_socket_name: Option<String>,
    },
    /// Vista del personaje jugable (pies, cámara y transform del mesh).
    #[serde(rename = "play_character_view_changed")]
    PlayCharacterViewChanged {
        #[serde(skip_serializing_if = "Option::is_none")]
        player_id: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        editor_camera_id: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        editor_orbit_target: Option<[f32; 3]>,
        /// Pies del Player (mundo). Legacy: el panel Cámara usaba esto como su POSITION
        /// (la cámara estaba acoplada al Player). Para la posición independiente del ojo
        /// de la cámara FPS, leer `camera_eye_position`.
        position: [f32; 3],
        /// Posición absoluta del ojo de la cámara FPS (independiente del Player).
        camera_eye_position: [f32; 3],
        /// Yaw/pitch del cono FPS en editor (`self.camera`), distinto del viewport orbital.
        fps_camera_yaw: f32,
        fps_camera_pitch: f32,
        yaw: f32,
        pitch: f32,
        fov_y: f32,
        frustum_distance: f32,
        /// Radio de exclusión alrededor del ojo en primera persona (m).
        camera_clip_radius: f32,
        camera_follow_mode: PlayCameraFollowMode,
        /// Filtros de cámara vigentes (editor + runtime Rhai).
        #[serde(default)]
        camera_filters: rai_engine_core::camera_filters::CameraFilters,
        body_center: [f32; 3],
        body_rotation: [f32; 4],
        body_scale: [f32; 3],
        /// true solo tras `set_play_character_view` / panel Cámara; false tras `set_transform` del jugador.
        #[serde(default)]
        sync_editor_viewport: bool,
    },
    #[serde(rename = "graphics_texture_tier_changed")]
    GraphicsTextureTierChanged {
        tier: String,
    },
    /// Empieza la re-subida de texturas al cambiar el tier (bloquea el control
    /// en el editor hasta `texture_tier_apply_finished`).
    #[serde(rename = "texture_tier_apply_started")]
    TextureTierApplyStarted {
        tier: String,
        models: u32,
    },
    #[serde(rename = "texture_tier_apply_progress")]
    TextureTierApplyProgress {
        tier: String,
        done: u32,
        total: u32,
    },
    #[serde(rename = "texture_tier_apply_finished")]
    TextureTierApplyFinished {
        tier: String,
    },
    #[serde(rename = "texture_detail_distance_changed")]
    TextureDetailDistanceChanged {
        distance_m: f32,
    },
    #[serde(rename = "reflection_tier_changed")]
    ReflectionTierChanged {
        tier: String,
    },
    #[serde(rename = "reflection_mode_changed")]
    ReflectionModeChanged {
        mode: String,
    },
    #[serde(rename = "rt_tier_changed")]
    RtTierChanged {
        tier: String,
    },
    #[serde(rename = "reflection_probes_changed")]
    ReflectionProbesChanged {
        enabled: bool,
    },
    #[serde(rename = "reflection_raytracing_changed")]
    ReflectionRaytracingChanged {
        enabled: bool,
    },
    /// Tier de reflejos pedido vs efectivo (p. ej. High degradado a Medium sin RT).
    #[serde(rename = "reflection_tier_effective")]
    ReflectionTierEffective {
        requested: String,
        effective: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rt_available: Option<bool>,
    },
    #[serde(rename = "shadow_tier_changed")]
    ShadowTierChanged {
        tier: String,
    },
    #[serde(rename = "msaa_tier_changed")]
    MsaaTierChanged {
        tier: String,
        sample_count: u32,
    },
    #[serde(rename = "ssaa_tier_changed")]
    SsaaTierChanged {
        tier: String,
        /// Escala lineal de supersampling efectiva (1 = sin SSAA).
        scale: f32,
    },
    #[serde(rename = "reflection_debug_view_changed")]
    ReflectionDebugViewChanged {
        view: String,
    },
    #[serde(rename = "ssr_debug_mode_changed")]
    SsrDebugModeChanged {
        enabled: bool,
    },
    #[serde(rename = "taa_changed")]
    TaaChanged {
        enabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        blend: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        jitter_scale: Option<f32>,
    },
    /// Confirmación de la configuración LOD de modelos (`set_model_lod`).
    #[serde(rename = "model_lod_changed")]
    ModelLodChanged {
        enabled: bool,
        lod1_distance_m: f32,
        lod2_distance_m: f32,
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
        #[serde(skip_serializing_if = "Option::is_none")]
        play_character_position: Option<[f32; 3]>,
        #[serde(skip_serializing_if = "Option::is_none")]
        play_character_yaw: Option<f32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        play_character_pitch: Option<f32>,
        /// Fase actual del ciclo día/noche [0,1) para sincronizar el slider de la UI.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sun_cycle_phase: Option<f32>,
    },
    /// Emitido cuando el preview cambia de estado desde el motor.
    PreviewPlayingChanged {
        playing: bool,
    },
    /// Cuadro de texto HUD creado en edición de UI.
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
    /// Lista de cuadros de la pantalla UI al entrar en edición (sincroniza sidebar).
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
    /// Dibujo de objeto HUD cancelado (Esc o comando desde el editor).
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
    /// Pantalla Player UI activa cambiada (editor o script Rhai).
    PlayerUiActiveScreenChanged {
        #[serde(skip_serializing_if = "Option::is_none")]
        screen_id: Option<String>,
    },
    /// Menú UI abierto/cerrado en play.
    #[serde(rename = "ui_menu_changed")]
    UiMenuChanged {
        open: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        screen_id: Option<String>,
    },
    /// Emitido cada 15 minutos cuando el autosave está activo.
    AutosaveTick,
    /// Respuesta a `export_save_snapshot`: escena activa lista para el `.save`.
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
        /// Elementos DEMO (`[EditorBox]`) presentes en la escena activa.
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
        /// `project_load` | `boot` | `scene_deleted` | `project_saved` | `sync` |
        /// `clear_demo` | `undo_state`
        update_reason: String,
        /// Elementos DEMO (`[EditorBox]`) de la escena activa: el editor muestra
        /// «Limpiar escena» solo mientras queden.
        #[serde(default)]
        demo_entities: u32,
    },
}

/// Escribe `project_loaded_3d` en stdout (claves camelCase = `ProjectLoaded3dPayload` en TS).
pub fn send_project_loaded_3d_event(payload: &ProjectLoaded3dEvent) {
    if let Ok(json) = serde_json::to_string(payload) {
        let stdout = io::stdout();
        let mut handle = stdout.lock();
        let _ = writeln!(handle, "{json}");
        let _ = handle.flush();
    }
}

/// Fin de carga 3D desde `extract_dir` (el front sincroniza con snapshot).
pub fn send_project_load_3d_complete_event() {
    if let Ok(json) = serde_json::to_string(&serde_json::json!({
        "event": "project_load_3d_complete",
    })) {
        let stdout = io::stdout();
        let mut handle = stdout.lock();
        let _ = writeln!(handle, "{json}");
        let _ = handle.flush();
    }
}

/// Progreso humano de `load_proyect` (stdout + panel del editor).
pub fn send_load_progress(message: &str, step_ms: Option<u64>, total_ms: Option<u64>) {
    send_event(&EngineEvent::LoadProgress {
        message: message.to_string(),
        step_ms,
        total_ms,
    });
}

/// Sink en proceso: cuando el editor hospeda el motor, los eventos van por canal en vez
/// de stdout/stderr y el editor los reenvía a Electron con el mismo JSON.
static EVENT_SINK: OnceLock<mpsc::Sender<String>> = OnceLock::new();

/// Instala el sink de eventos del editor. Solo tiene efecto la primera vez.
pub fn install_event_sink(tx: mpsc::Sender<String>) {
    let _ = EVENT_SINK.set(tx);
}

/// Parsea un comando IPC desde el JSON que envía Electron.
pub fn parse_command(value: &serde_json::Value) -> Option<EngineCommand> {
    serde_json::from_value(value.clone()).ok()
}

fn emit(json: String, silent: bool) {
    if let Some(sink) = EVENT_SINK.get() {
        let _ = sink.send(json);
        return;
    }
    if silent {
        let stderr = io::stderr();
        let mut handle = stderr.lock();
        let _ = writeln!(handle, "[IPC_EVENT]{json}");
        let _ = handle.flush();
    } else {
        let stdout = io::stdout();
        let mut handle = stdout.lock();
        let _ = writeln!(handle, "{json}");
        let _ = handle.flush();
    }
}

/// Serializa un evento JSON. Con sink in-process (editor) va por canal;
/// si no, a stdout con flush (motor standalone).
pub fn send_event(event: &EngineEvent) {
    if let Ok(json) = serde_json::to_string(event) {
        emit(json, false);
    }
}

/// Escribe un evento JSON a stderr con prefijo `[IPC_EVENT]` para que el handler de
/// Electron lo reconozca y lo reenvíe al renderer sin mostrar en la terminal.
/// Útil para eventos ruidosos como `entity_bones_list` / `entity_bone_physics_list`.
pub fn send_event_silent(event: &EngineEvent) {
    if let Ok(json) = serde_json::to_string(event) {
        emit(json, true);
    }
}

/// Lanza un hilo dedicado que lee stdin línea a línea y envía
/// los comandos parseados al event loop del motor vía EventLoopProxy.
/// El proxy despierta el event loop inmediatamente (sin esperar el siguiente frame),
/// lo que elimina la latencia de hasta 16 ms del canal mpsc + WaitUntil.
pub fn start_ipc_thread(proxy: EventLoopProxy<EngineCommand>) {
    thread::Builder::new()
        .name("ipc-stdin".into())
        .spawn(move || {
            let stdin = io::stdin();
            for line in stdin.lock().lines() {
                match line {
                    Ok(line) if !line.trim().is_empty() => {
                        match serde_json::from_str::<EngineCommand>(&line) {
                            Ok(cmd) => {
                                if proxy.send_event(cmd).is_err() {
                                    break; // El event loop cerró el proxy
                                }
                            }
                            Err(e) => eprintln!("[ipc] parse error: {e}"),
                        }
                    }
                    Err(_) => break, // stdin cerrado
                    _ => {}
                }
            }
        })
        .expect("No se pudo crear el hilo IPC");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{EngineEvent, RetargetClipSource};

    #[test]
    fn locale_changed_event_uses_active_and_formatting_locale_names() {
        let value = serde_json::to_value(EngineEvent::LocaleChanged {
            language: "ar".to_owned(),
            locale: "ar-EG".to_owned(),
            epoch: 9,
        })
        .expect("LocaleChanged debe serializar");

        assert_eq!(
            value,
            json!({
                "event": "locale_changed",
                "activeLanguage": "ar",
                "formattingLocale": "ar-EG",
                "epoch": 9,
            })
        );
    }

    #[test]
    fn retarget_result_event_matches_editor_contract() {
        let remove_all = serde_json::to_value(EngineEvent::AnimationRetargetResult {
            target_id: 9,
            source_model_id: "model_hero".to_owned(),
            clip_name: String::new(),
            success: true,
            reason: None,
        })
        .expect("AnimationRetargetResult serializa");
        assert_eq!(
            remove_all,
            json!({
                "event": "animation_retarget_result",
                "target_id": 9,
                "source_model_id": "model_hero",
                "clip_name": "",
                "success": true,
            })
        );

        let failure = serde_json::to_value(EngineEvent::AnimationRetargetResult {
            target_id: 9,
            source_model_id: "model_hero".to_owned(),
            clip_name: "wave".to_owned(),
            success: false,
            reason: Some("clip_not_found".to_owned()),
        })
        .expect("failure serializa");
        assert_eq!(
            failure,
            json!({
                "event": "animation_retarget_result",
                "target_id": 9,
                "source_model_id": "model_hero",
                "clip_name": "wave",
                "success": false,
                "reason": "clip_not_found",
            })
        );
    }

    #[test]
    fn entity_restored_event_carries_retarget_state() {
        let value = serde_json::to_value(EngineEvent::EntityRestored {
            target_id: 42,
            retarget_source_model_id: Some("model_hero".to_owned()),
            retarget_clip: Some("wave".to_owned()),
            retarget_clips: vec![RetargetClipSource {
                clip: "wave".to_owned(),
                source_model_id: "model_hero".to_owned(),
            }],
            retarget_model_wide_source_model_id: None,
        })
        .expect("EntityRestored serializa");
        assert_eq!(
            value,
            json!({
                "event": "entity_restored",
                "target_id": 42,
                "retarget_source_model_id": "model_hero",
                "retarget_clip": "wave",
                "retarget_clips": [
                    { "clip": "wave", "source_model_id": "model_hero" }
                ],
            })
        );
    }
}
