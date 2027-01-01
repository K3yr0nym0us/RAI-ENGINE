use rai_engine_core::i18n::TextValue;
use serde::Serialize;

use super::super::types::*;

#[derive(Debug, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
#[allow(dead_code)]
pub enum EngineEvent {
    Ready {
        gravity: f32,
    },
    Pong,
    /// Distant models instantiated so far; loaded == total ends the stream.
    SceneStreamProgress {
        loaded: usize,
        total: usize,
    },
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
    /// A water limit was reached (`message` is the UI catalog source text).
    WaterLimit {
        message: String,
    },
    /// Answer to `query_water`.
    WaterState {
        sources: Vec<crate::engine3d::ipc::SaveParticleEmitterSnapshot>,
        bodies: usize,
        columns: usize,
        volume_m3: f32,
        cube_volume_m3: f32,
        settled: bool,
        surface_level: Option<f32>,
        floor_level: Option<f32>,
        max_sources: usize,
        max_cubes: f32,
        max_body_columns: usize,
        max_columns: usize,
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
        /// Figure definition when the entity is a shape placed with the
        /// figures tool; drives the "Shape" properties view.
        #[serde(skip_serializing_if = "Option::is_none")]
        box_shape: Option<crate::engine3d::ipc::BoxShapeSnapshot>,
        #[serde(skip_serializing_if = "Option::is_none")]
        npc_ai: Option<crate::engine3d::config_3d::npc_ai::NpcAiConfig>,
        is_npc: bool,
        /// Height of the blend into the terrain at scale 1, 0 when off.
        ground_blend: f32,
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
        /// Part index inside a group blueprint instance.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        blueprint_part: Option<u32>,
    },
    /// The sun was hidden or restored.
    SunVisibility {
        hidden: bool,
    },
    /// Registry of blueprints known to the engine (`list_blueprints` and every
    /// change to it).
    EngineBlueprints {
        blueprints: Vec<EngineBlueprintEntry>,
    },
    /// Geometry of the entity a blueprint was made from.
    BlueprintGeometry {
        blueprint_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        box_shape: Option<crate::engine3d::ipc::BoxShapeSnapshot>,
        #[serde(skip_serializing_if = "Option::is_none")]
        merged_mesh: Option<crate::engine3d::merge::SharedMergedMesh>,
        colision: bool,
    },
    /// Layout, parts and metadata of several entities turned into one blueprint.
    BlueprintGroupGeometry {
        blueprint_id: String,
        rotation: [f32; 4],
        scale: [f32; 3],
        parts: Vec<crate::engine3d::ipc::BlueprintPartMeta>,
    },
    /// Right click that opens the viewport context menu.
    ViewportContextMenu {
        x: f32,
        y: f32,
        targets: Vec<ContextMenuTarget>,
        can_paste: bool,
    },
    /// The user copied these entities: the editor keeps their metadata.
    EntitiesCopied {
        ids: Vec<u32>,
    },
    /// New entities made from existing ones, as `[source, new]` pairs.
    EntitiesPasted {
        pairs: Vec<[u32; 2]>,
        from_clipboard: bool,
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
    /// The interactive cut tool was activated, updated or left.
    CutToolChanged {
        active: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        settings: Option<crate::engine3d::config_3d::cut::CutToolSettings>,
    },
    /// An entity was cut (source and result share the id).
    EntityCut {
        source_id: u32,
        result_id: u32,
    },
    /// Geometry of an entity changed by sculpting, undo or reset.
    ObjectSculpted {
        id: u32,
        /// `false` once it is back to its original shape.
        sculpted: bool,
        vertices: usize,
        triangles: usize,
        /// Subdivision stopped at the vertex or triangle cap.
        capped: bool,
    },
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
        animation_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        loop_: Option<bool>,
    },
    /// El array de texturas (lado del tier × 256 capas) está lleno.
    #[serde(rename = "texture_array_exhausted")]
    TextureArrayExhausted {
        max_layers: u32,
    },
    /// Scene piece animation clips after an editor edit, undo/redo or load.
    PieceAnimationsChanged {
        clips: Vec<crate::engine3d::config_3d::piece_animation::PieceAnimationClip>,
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
    /// con `clip_id` vacío se quitan todos los envíos y `clip_id` llega
    /// como cadena vacía.
    AnimationRetargetResult {
        target_id: u32,
        source_model_id: String,
        clip_id: String,
        success: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// Undo/redo restored an entity: carries the saved retarget state so the
    /// editor can restore `entity_meta` (it drops metadata on `entity_removed`
    /// so reused ids never inherit retarget).
    EntityRestored {
        target_id: u32,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        retarget_clips: Vec<RetargetClipSource>,
    },
    /// Progreso de carga de un GLB grande (hilo en segundo plano).
    ModelLoadProgress {
        path: String,
        stage: String,
    },
    /// Mensaje legible al abrir un proyecto 3D (también en stderr).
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
    /// `fit_to_grid` indica si Shift estaba presionado al colocar.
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
    /// Undo or redo changed a mass water element; `None` = it is gone.
    MassWaterRestored {
        id: u64,
        element: Option<Box<crate::engine3d::ipc::SaveParticleEmitterSnapshot>>,
    },
    /// El editor hizo click (sin arrastre) sobre un emisor de partículas en el
    /// viewport: la UI abre sus propiedades directamente.
    EmitterPicked {
        id: u64,
    },
    /// Emitido cuando SetAnimation resolvió/normalizó el tamaño lógico final.
    AnimationLogicalResolved {
        id: u32,
        animation_id: String,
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
    /// Vínculos de fusión restaurados al cargar escena desde el proyecto.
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
        model_rotation: [f32; 4],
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
        socket_id: String,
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
        attach_socket_id: Option<String>,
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
        /// Pies del Player (mundo). Para la posición independiente del ojo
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
        camera_view: crate::engine3d::ipc::PlayCameraView,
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
    /// Whether the scene can be put back as it was before playing.
    PlayResetAvailable {
        available: bool,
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
    /// Undo or redo removed (`screen = None`) or restored a duplicated screen.
    PlayerUiScreenCopyChanged {
        kind: String,
        screen_id: String,
        screen: Option<rai_engine_core::ipc::PlayerUiScreenInfo>,
    },
    /// Menú UI abierto/cerrado en play.
    #[serde(rename = "ui_menu_changed")]
    UiMenuChanged {
        open: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        screen_id: Option<String>,
    },
    /// Lista de entidades de la escena activa.
    EntityList {
        entities: Vec<EntityListItem>,
    },
    /// Answer to `list_particle_emitters` (excludes the sun halo and weather).
    ParticleEmitterList {
        emitters: Vec<crate::engine3d::ipc::SaveParticleEmitterSnapshot>,
    },
    /// Resultado de capturar el viewport 3D a PNG.
    ViewportCaptured {
        path: String,
        width: u32,
        height: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Progress of a background operation (merge, glb export).
    #[serde(rename = "background_task")]
    BackgroundTask {
        task_id: String,
        kind: String,
        status: String,
        done: u32,
        total: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    /// Result of `export_glb`: written file or error, plus skipped warnings.
    GlbExported {
        path: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
        entities: usize,
        materials: usize,
        textures: usize,
        warnings: Vec<String>,
    },
    /// Emitido cada 15 minutos cuando el autosave está activo.
    AutosaveTick,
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
        /// `project_load` | `boot` | `scene_deleted` | `project_saved` | `sync` |
        /// `clear_demo` | `undo_state`
        update_reason: String,
        /// Elementos DEMO (`[EditorBox]`) de la escena activa: el editor muestra
        /// «Limpiar escena» solo mientras queden.
        #[serde(default)]
        demo_entities: u32,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_list_event_serializes_shape() {
        let event = EngineEvent::EntityList {
            entities: vec![EntityListItem {
                id: 7,
                name: "Box".to_string(),
                category: Some("object".to_string()),
                kind: Some("model".to_string()),
                position: [1.0, 2.0, 3.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0, 1.0, 1.0],
                model_path: Some("assets/box.glb".to_string()),
                blueprint_id: None,
                box_shape: Some(crate::engine3d::ipc::EntityListBoxShape {
                    shape: "cube".to_string(),
                    width: 2.0,
                    height: 1.0,
                    depth: 3.0,
                    texture: Some("library:stone".to_string()),
                    color: [0.8, 0.6, 0.4, 1.0],
                    texture_repeat: [2.0, 3.0],
                    collision: true,
                    edge_radii: None,
                }),
                merged: false,
                materials: Vec::new(),
                material_count: 0,
                has_script: true,
                physics_enabled: true,
                physics_type: Some("static".to_string()),
                interactable: false,
            }],
        };
        let json = serde_json::to_value(&event).expect("serialize entity_list");
        assert_eq!(json["event"], "entity_list");
        assert_eq!(json["entities"][0]["id"], 7);
        assert_eq!(json["entities"][0]["name"], "Box");
        assert_eq!(json["entities"][0]["category"], "object");
        assert_eq!(json["entities"][0]["kind"], "model");
        assert_eq!(json["entities"][0]["has_script"], true);
        assert_eq!(json["entities"][0]["physics_enabled"], true);
        assert_eq!(json["entities"][0]["physics_type"], "static");
        assert_eq!(json["entities"][0]["interactable"], false);
        assert_eq!(json["entities"][0]["box_shape"]["shape"], "cube");
        assert_eq!(json["entities"][0]["box_shape"]["texture"], "library:stone");
        assert_eq!(
            json["entities"][0]["box_shape"]["color"][0],
            f64::from(0.8_f32)
        );
        assert_eq!(
            json["entities"][0]["box_shape"]["texture_repeat"],
            serde_json::json!([2.0, 3.0])
        );
    }

    #[test]
    fn particle_emitter_list_event_serializes_light_fields() {
        let snapshot = serde_json::from_value::<crate::engine3d::ipc::SaveParticleEmitterSnapshot>(
            serde_json::json!({
                "id": 9021,
                "material": "light",
                "position": [-13.0, 2.45, -12.48],
                "intensity": 4.0,
                "range": 12.0,
                "cast_shadows": false
            }),
        )
        .expect("emitter snapshot");
        let event = EngineEvent::ParticleEmitterList {
            emitters: vec![snapshot],
        };
        let json = serde_json::to_value(&event).expect("serialize particle_emitter_list");
        assert_eq!(json["event"], "particle_emitter_list");
        assert_eq!(json["emitters"][0]["id"], 9021);
        assert_eq!(json["emitters"][0]["material"], "light");
        assert_eq!(json["emitters"][0]["cast_shadows"], false);
        assert_eq!(json["emitters"][0]["range"], 12.0);
    }

    #[test]
    fn viewport_captured_event_serializes_shape() {
        let event = EngineEvent::ViewportCaptured {
            path: "C:/tmp/shot.png".to_string(),
            width: 1280,
            height: 720,
            error: None,
        };
        let json = serde_json::to_value(&event).expect("serialize viewport_captured");
        assert_eq!(json["event"], "viewport_captured");
        assert_eq!(json["path"], "C:/tmp/shot.png");
        assert_eq!(json["width"], 1280);
        assert_eq!(json["height"], 720);
        assert!(json.get("error").is_none());
    }

    #[test]
    fn viewport_captured_event_includes_error() {
        let event = EngineEvent::ViewportCaptured {
            path: "C:/tmp/shot.png".to_string(),
            width: 0,
            height: 0,
            error: Some("boom".to_string()),
        };
        let json = serde_json::to_value(&event).expect("serialize viewport_captured error");
        assert_eq!(json["event"], "viewport_captured");
        assert_eq!(json["error"], "boom");
    }

    #[test]
    fn glb_exported_event_serializes_result_and_warnings() {
        let event = EngineEvent::GlbExported {
            path: "C:/tmp/model.glb".to_string(),
            error: None,
            entities: 2,
            materials: 1,
            textures: 3,
            warnings: vec!["Entity \"Robot\" (4) skipped".to_string()],
        };
        let json = serde_json::to_value(&event).expect("serialize glb_exported");
        assert_eq!(json["event"], "glb_exported");
        assert_eq!(json["path"], "C:/tmp/model.glb");
        assert_eq!(json["entities"], 2);
        assert_eq!(json["materials"], 1);
        assert_eq!(json["textures"], 3);
        assert_eq!(json["warnings"][0], "Entity \"Robot\" (4) skipped");
        assert!(json.get("error").is_none());
    }

    #[test]
    fn background_task_event_serializes_contract_fields() {
        let running = EngineEvent::BackgroundTask {
            task_id: "fuse_entities-1".to_string(),
            kind: "fuse_entities".to_string(),
            status: "running".to_string(),
            done: 3,
            total: 10,
            message: None,
        };
        let json = serde_json::to_value(&running).expect("serialize background_task");
        assert_eq!(json["event"], "background_task");
        assert_eq!(json["task_id"], "fuse_entities-1");
        assert_eq!(json["kind"], "fuse_entities");
        assert_eq!(json["status"], "running");
        assert_eq!(json["done"], 3);
        assert_eq!(json["total"], 10);
        assert!(json.get("message").is_none());

        let failed = EngineEvent::BackgroundTask {
            task_id: "export_glb-2".to_string(),
            kind: "export_glb".to_string(),
            status: "failed".to_string(),
            done: 1,
            total: 4,
            message: Some("export cancelled".to_string()),
        };
        let json = serde_json::to_value(&failed).expect("serialize failed background_task");
        assert_eq!(json["status"], "failed");
        assert_eq!(json["message"], "export cancelled");
    }
}
