//! Ensamblaje del contrato IPC 3D: comandos comunes + extensión exclusiva.

use serde::Deserialize;

pub use rai_engine_core::ipc::EngineCommandCommon;

use crate::engine3d::ipc::{BlueprintPlacementMeta, PlayCameraFollowMode};

fn default_unit_quat() -> [f32; 4] {
    [0.0, 0.0, 0.0, 1.0]
}

fn default_unit_scale() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}

fn default_plane_area_size() -> [f32; 2] {
    [
        crate::engine3d::config_3d::plane_tools::DEFAULT_PLANE_WIDTH,
        crate::engine3d::config_3d::plane_tools::DEFAULT_PLANE_HEIGHT,
    ]
}

fn default_plane_kind() -> String {
    "wall".to_string()
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
// `Common` espeja el JSON IPC 1:1 y creció con las props de estilo HUD;
// boxearlo obligaría a reescribir todos los patrones de comandos (fuera de rebanada).
#[allow(clippy::large_enum_variant)]
pub enum EngineCommand {
    Common(EngineCommandCommon),
    Only3d(EngineCommand3dOnly),
}

/// Comandos solo en `rai_engine_3d` (rechazados en main si projectType es 2D).
#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum EngineCommand3dOnly {
    SpawnCachedModel {
        model_id: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        position: [f32; 3],
        #[serde(default = "default_unit_quat")]
        rotation: [f32; 4],
        #[serde(default = "default_unit_scale")]
        scale: [f32; 3],
        #[serde(default)]
        entity_category: Option<String>,
        #[serde(default)]
        blueprint_id: Option<String>,
        #[serde(default)]
        physics_enabled: Option<bool>,
        #[serde(default)]
        physics_type: Option<String>,
        /// Collision flag (same as set_entity_colision); omitted keeps the default.
        #[serde(default)]
        collision: Option<bool>,
        /// Optional interaction setup (same fields as set_interactable).
        #[serde(default)]
        interactable: Option<crate::engine3d::ipc::InteractableConfig>,
    },
    SpawnQuickBuildInstance {
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    },
    PlaceQuickBuildAtCursor {
        #[serde(default)]
        pixel_x: Option<f32>,
        #[serde(default)]
        pixel_y: Option<f32>,
    },
    RegisterBlueprint {
        blueprint: Box<BlueprintPlacementMeta>,
    },
    /// Lists the engine blueprint registry (answer: `engine_blueprints`).
    ListBlueprints,
    /// Edits a blueprint in the engine registry and applies the change to its
    /// queued jobs and already-spawned instances.
    UpdateBlueprint {
        blueprint_id: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        category: Option<String>,
        #[serde(default)]
        colision: Option<bool>,
        #[serde(default)]
        physics_enabled: Option<bool>,
        #[serde(default)]
        physics_type: Option<String>,
        #[serde(default)]
        scale: Option<[f32; 3]>,
        #[serde(default)]
        rotation: Option<[f32; 4]>,
        #[serde(default)]
        scripts: Option<Vec<crate::engine3d::ipc::SaveScriptSnapshot>>,
        #[serde(default)]
        ground_blend: Option<f32>,
    },
    LoadModelAsset {
        path: String,
        name: String,
        #[serde(default)]
        category: Option<String>,
        /// Variantes detectadas: cada grupo se hornea como modelo independiente.
        #[serde(default)]
        groups: Option<Vec<crate::engine3d::ipc::ModelImportGroup>>,
    },
    /// Analiza un modelo estático y devuelve piezas/grupos candidatos.
    AnalyzeModelAsset {
        path: String,
        name: Option<String>,
        #[serde(default)]
        category: Option<String>,
    },
    RemoveModelAsset {
        model_id: String,
    },
    GetModelsList,
    /// Renderiza una miniatura RGBA de un modelo de la biblioteca en un target
    /// fuera de pantalla. La respuesta llega como `EngineEvent::ModelThumbnail`.
    RenderModelThumbnail {
        model_id: String,
        size: u32,
        request_id: u64,
    },
    /// Convierte un modelo de la escena actual en recurso global: deja de estar
    /// atado a su escena y se mantiene disponible en todas.
    GlobalizeModel {
        model_id: String,
    },
    /// «Limpiar escena»: elimina el contenido por defecto conservando jugador y cámaras.
    ClearSceneContent,
    /// Caras del mundo (m): norte (-Z), sur (+Z), este (+X), oeste (-X).
    SetWorldBounds {
        north: f32,
        south: f32,
        east: f32,
        west: f32,
        #[serde(default)]
        height: Option<f32>,
    },
    SpawnEditorBox {
        /// Entity name; empty/omitted picks the next numbered default.
        #[serde(default)]
        name: String,
        #[serde(default)]
        position: [f32; 3],
        #[serde(default = "default_unit_scale")]
        scale: [f32; 3],
        /// "cube" | "cylinder" | "sphere" | "ramp" | "stairs" | "cone" | "pyramid" | "triangular_prism" | "hexagonal_prism" | "capsule" | "hemisphere" | "torus" | "tube" | "arch"
        #[serde(default)]
        shape: Option<String>,
        /// Quaternion [x,y,z,w]. Defaults to identity.
        #[serde(default)]
        rotation: Option<[f32; 4]>,
        /// RGBA color 0..1.
        #[serde(default)]
        color: Option<[f32; 4]>,
        /// Image texture path used as skin.
        #[serde(default)]
        texture_path: Option<String>,
        /// UV repeat/tiling [u,v].
        #[serde(default)]
        texture_repeat: Option<[f32; 2]>,
        /// Step count for stairs.
        #[serde(default)]
        steps: Option<u32>,
        /// Collision enabled (default true).
        #[serde(default)]
        collision: Option<bool>,
        /// Physics body override (default: collider from `collision`).
        #[serde(default)]
        physics_enabled: Option<bool>,
        /// Physics body type when physics is enabled (default "static").
        #[serde(default)]
        physics_type: Option<String>,
        /// Optional interaction setup (same fields as set_interactable).
        #[serde(default)]
        interactable: Option<crate::engine3d::ipc::InteractableConfig>,
    },
    /// Updates a procedural shape entity in place (mesh/collider/meta) and supports undo.
    SetBoxShape {
        id: u32,
        shape: crate::engine3d::ipc::BoxShapeSnapshot,
    },
    /// Creates an invisible wall or a trigger area as the viewport tools do
    /// (answers `collider_created` / `execution_area_created`).
    SpawnPlaneArea {
        /// `wall` or `trigger` (default wall).
        #[serde(default = "default_plane_kind")]
        kind: String,
        /// Centre of the plane in world metres.
        #[serde(default)]
        position: [f32; 3],
        /// Width and height in metres.
        #[serde(default = "default_plane_area_size")]
        size: [f32; 2],
        /// Turn about +Y in degrees; ignored when `rotation` is given.
        #[serde(default)]
        yaw_degrees: f32,
        /// Quaternion [x,y,z,w].
        #[serde(default)]
        rotation: Option<[f32; 4]>,
        #[serde(default)]
        name: Option<String>,
        /// Physics body override (default: static wall collider, none on triggers).
        #[serde(default)]
        physics_enabled: Option<bool>,
        /// Physics body type when physics is enabled (default "static").
        #[serde(default)]
        physics_type: Option<String>,
        /// Optional interaction setup (same fields as set_interactable).
        #[serde(default)]
        interactable: Option<crate::engine3d::ipc::InteractableConfig>,
    },
    SpawnSun {
        name: String,
        position: [f32; 3],
        scale: [f32; 3],
    },
    SpawnGround {
        position: [f32; 3],
        scale: [f32; 3],
    },
    /// Plugin worldgen: ruta de `rai_worldgen_plugin.dll` instalado por el editor.
    WorldGenSetLibraryPath {
        path: String,
    },
    /// Plugin worldgen: configuración del mundo (JSON camelCase de `WorldGenConfig`).
    WorldGenSetConfig {
        config_json: String,
    },
    /// Plugin worldgen: planifica y encola la generación de todos los chunks activos.
    /// `replace_world` quita el suelo checker y el contenido demo al terminar, no al empezar.
    WorldGenStart {
        #[serde(default)]
        replace_world: bool,
    },
    /// Footsteps: changes one mixing or detection setting by key.
    SetFootstepSetting {
        key: String,
        value: f32,
    },
    /// Footsteps: turns an entity's steps on/off and sets its intensity.
    SetFootstepEntity {
        id: u32,
        enabled: bool,
        intensity: f32,
    },
    /// Footsteps: sound id per biome, in `BIOME_IDS` order (empty = default).
    SetBiomeFootsteps {
        sounds: [String; 4],
    },
    /// Footsteps on the mud of rivers and lakes (empty = default).
    SetMudFootstep {
        sound: String,
    },
    /// Own photos of the snow and mud ground layers; `None` or empty keeps the
    /// library texture.
    SetSurfaceTextures {
        snow: Option<String>,
        mud: Option<String>,
    },
    /// Plugin worldgen: cancela la cola de chunks pendientes.
    WorldGenStop,
    /// Plugin worldgen: elimina los chunks en escena y libera el handle de la DLL.
    WorldGenReset,
    /// Plugin worldgen: suelta escena, handle y DLL (desactivar / desinstalar).
    WorldGenUnload,
    /// Plugin worldgen: distribuye un blueprint según reglas (JSON camelCase de
    /// `ScatterRules` con `blueprintId`).
    WorldGenScatter {
        rules_json: String,
    },
    /// Scatter: enables or disables the static collider of a blueprint's
    /// instances ("With collision").
    SetBlueprintCollision {
        blueprint_id: String,
        collision: bool,
    },
    SetDirectionalLight {
        #[serde(default)]
        ambient: Option<f32>,
        #[serde(default)]
        intensity: Option<f32>,
        #[serde(default)]
        shadow_darkness: Option<f32>,
        /// Ciclo día/noche activado.
        #[serde(default)]
        sun_cycle_enabled: Option<bool>,
        /// Cardinal de salida del sol: east / north / west / south.
        #[serde(default)]
        sun_rise_cardinal: Option<String>,
        /// Duración del día en unidades UI (1000 = 1 hora).
        #[serde(default)]
        sun_cycle_day: Option<f32>,
        /// Duración de la noche en unidades UI (1000 = 1 hora).
        #[serde(default)]
        sun_cycle_night: Option<f32>,
        /// Fase manual del ciclo [0,1).
        #[serde(default)]
        sun_cycle_phase: Option<f32>,
    },
    #[serde(rename = "set_play_character_spawn")]
    SetPlayCharacterSpawn {
        position: [f32; 3],
        yaw: f32,
        pitch: f32,
    },
    #[serde(rename = "set_play_character_view")]
    SetPlayCharacterView {
        #[serde(default)]
        position: Option<[f32; 3]>,
        #[serde(default)]
        position_axis: Option<rai_engine_core::ipc::AxisValue>,
        #[serde(default)]
        yaw: Option<f32>,
        #[serde(default)]
        pitch: Option<f32>,
        #[serde(default)]
        fov_y: Option<f32>,
        #[serde(default)]
        frustum_distance: Option<f32>,
        /// Radio de exclusión del ojo en primera persona (m).
        #[serde(default)]
        camera_clip_radius: Option<f32>,
        #[serde(default)]
        camera_only: Option<bool>,
        #[serde(default)]
        camera_follow_mode: Option<PlayCameraFollowMode>,
        #[serde(default)]
        camera_view: Option<crate::engine3d::ipc::PlayCameraView>,
        #[serde(default)]
        body_rotation: Option<[f32; 4]>,
        #[serde(default)]
        body_scale: Option<[f32; 3]>,
        #[serde(default)]
        camera_eye_position: Option<[f32; 3]>,
        #[serde(default)]
        fps_camera_yaw: Option<f32>,
        #[serde(default)]
        fps_camera_pitch: Option<f32>,
        /// Filtros de cámara (pase final). Con `camera_only` viaja en el
        /// patch del acordeón Cámara; en carga completa también se aplica.
        #[serde(default)]
        camera_filters: Option<rai_engine_core::camera_filters::CameraFilters>,
    },
    SetGraphicsTextureTier {
        tier: String,
    },
    SetReflectionTier {
        tier: String,
    },
    /// Sistema activo: off | ssr | rt (mutuamente excluyentes).
    SetReflectionMode {
        mode: String,
    },
    /// Tier de RTX con sus parámetros reales.
    SetRtTier {
        tier: String,
    },
    SetReflectionProbes {
        enabled: bool,
    },
    SpawnReflectionProbe {
        #[serde(default)]
        position: Option<[f32; 3]>,
    },
    SetReflectionDebugView {
        view: String,
    },
    SetSsrDebugMode {
        enabled: bool,
    },
    SetShadowTier {
        tier: String,
    },
    SetMsaaTier {
        tier: String,
    },
    SetSsaaTier {
        tier: String,
    },
    SetWorldRadius {
        radius: f32,
    },
    SetTaa {
        enabled: bool,
        #[serde(default)]
        blend: Option<f32>,
        #[serde(default)]
        jitter_scale: Option<f32>,
    },
    SetModelLod {
        enabled: bool,
        #[serde(default)]
        lod1_distance_m: Option<f32>,
        #[serde(default)]
        lod2_distance_m: Option<f32>,
    },
    SetCameraFov {
        fov_y: f32,
    },
    #[serde(rename = "set_play_editor_frustum_distance")]
    SetPlayEditorFrustumDistance {
        distance: f32,
    },
    SetEntityColision {
        id: u32,
        colision: bool,
    },
    LoadCharacter {
        path: String,
        #[serde(default)]
        track_undo: Option<bool>,
    },
    CreateEditorScene {
        name: String,
    },
    SwitchEditorScene {
        scene_id: u32,
        /// Leaves the active scene without keeping its unsaved changes.
        #[serde(default)]
        discard_changes: bool,
    },
    DeleteEditorScene {
        scene_id: u32,
    },
    NotifyProjectSaved {
        extract_dir: String,
    },
    ClearEditorUndoRedo,
    /// Puts the edited scene back as it was before playing.
    ResetPlayedScene,
    MergeEntities {
        ids: Vec<u32>,
    },
    /// Boolean union of figures into one entity (one undo step).
    FuseEntities {
        ids: Vec<u32>,
    },
    CopyEntities {
        ids: Vec<u32>,
    },
    /// `screen` is the target pixel of the viewport; without it the copies
    /// are offset from the originals.
    PasteEntities {
        #[serde(default)]
        screen: Option<[f32; 2]>,
    },
    /// Hides or restores the sun (undoable).
    SetSunHidden {
        hidden: bool,
    },
    /// Asks for the geometry of a figure or merged entity turned into a blueprint.
    CaptureBlueprintGeometry {
        id: u32,
        blueprint_id: String,
    },
    /// Captures the relative layout, geometry and metadata of several entities
    /// for a group blueprint.
    CaptureBlueprintGroup {
        blueprint_id: String,
        ids: Vec<u32>,
    },
    /// Instantiates a single or group blueprint at the given world position
    /// without activating the quick build tool.
    SpawnBlueprintInstance {
        blueprint: Box<BlueprintPlacementMeta>,
        #[serde(default)]
        position: [f32; 3],
        #[serde(default)]
        rotation: Option<[f32; 4]>,
        #[serde(default)]
        scale: Option<[f32; 3]>,
        /// Root entity name override; omitted keeps the blueprint's numbered label.
        #[serde(default)]
        name: Option<String>,
        /// Collision override for every created part (same as set_entity_colision).
        #[serde(default)]
        collision: Option<bool>,
        /// Physics override for every created part (same as set_physics).
        #[serde(default)]
        physics_enabled: Option<bool>,
        #[serde(default)]
        physics_type: Option<String>,
        /// Optional interaction setup on the root entity (same fields as set_interactable).
        #[serde(default)]
        interactable: Option<crate::engine3d::ipc::InteractableConfig>,
    },
    /// Removes several entities as one undo step.
    DeleteEntities {
        ids: Vec<u32>,
    },
    /// Activa/desactiva el root motion de un clip embebido (checkbox del inspector).
    SetAnimationRootMotion {
        id: u32,
        animation_id: String,
        enabled: bool,
    },
    /// Envía una animación de un personaje a otro: fija la fuente de
    /// retarget humanoid de la entidad destino por clave durable de modelo
    /// (`source_model_id`), de modo que los clips de la fuente (también los
    /// que el destino no tiene) se reproducen retargeteados. El resultado
    /// llega como `animation_retarget_result`.
    SetRetargetSource {
        target_id: u32,
        source_model_id: String,
        clip_id: String,
        #[serde(default)]
        clip_root_motion: Option<bool>,
    },
    /// Quita un clip transferido por retarget de la entidad destino, o todos
    /// sus envíos retarget cuando `clip_id` es `None`/vacío. `source_model_id`
    /// se acepta por simetría de identificación (opcional, no filtra: el clip
    /// enviado es único por nombre en la entidad). Responde por
    /// `animation_retarget_result`.
    RemoveRetargetSource {
        target_id: u32,
        #[serde(default)]
        source_model_id: Option<String>,
        #[serde(default)]
        clip_id: Option<String>,
    },
    ListEntityBones {
        entity_id: u32,
    },
    ListEntitySockets {
        entity_id: u32,
    },
    UpsertEntitySocket {
        entity_id: u32,
        /// Stable id of the socket; absent creates a new one.
        #[serde(default)]
        id: Option<String>,
        /// Display label.
        #[serde(default)]
        name: String,
        bone_name: String,
        #[serde(default)]
        local_position: [f32; 3],
        #[serde(default = "default_unit_quat")]
        local_rotation: [f32; 4],
    },
    RemoveEntitySocket {
        entity_id: u32,
        socket_id: String,
    },
    AttachToSocket {
        child_ids: Vec<u32>,
        host_id: u32,
        socket_id: String,
    },
    DetachFromSocket {
        child_id: u32,
    },
    SetSocketBonePickMode {
        entity_id: u32,
        active: bool,
    },
    SetBonePhysicsEditorEntity {
        entity_id: u32,
        active: bool,
    },
    SetBonePhysicsPickMode {
        entity_id: u32,
        active: bool,
    },
    SetBonePhysics {
        entity_id: u32,
        bone_name: String,
        mode: String,
    },
    RemoveBonePhysics {
        entity_id: u32,
        bone_name: String,
    },
    ListEntityBonePhysics {
        entity_id: u32,
    },
    SetProjectileConfig {
        id: u32,
        speed: f32,
        lifetime_s: f32,
        #[serde(default)]
        affected_by_gravity: Option<bool>,
        #[serde(default)]
        gravity_scale: Option<f32>,
        #[serde(default)]
        align_to_velocity: Option<bool>,
        #[serde(default)]
        model_rotation: Option<[f32; 4]>,
        #[serde(default)]
        muzzle_socket: Option<String>,
        #[serde(default)]
        max_bounces: Option<u32>,
        #[serde(default)]
        bounce_speed_loss: Option<f32>,
        #[serde(default)]
        hardness: Option<u32>,
    },
    FireProjectile {
        template_id: u32,
        #[serde(default)]
        from_id: Option<u32>,
        dir_x: f32,
        dir_y: f32,
        dir_z: f32,
    },
    SetEntityHardness {
        id: u32,
        hardness: u32,
    },
    /// Blends the lower part of a model into the terrain under it. `height` is
    /// in metres at scale 1, 0 turns it off. Give the entity `id`, or
    /// `blueprint_id` for every instance of a blueprint.
    SetGroundBlend {
        #[serde(default)]
        id: Option<u32>,
        #[serde(default)]
        blueprint_id: Option<String>,
        height: f32,
    },
    /// Marks an entity as an NPC (gameplay-agnostic role flag).
    SetEntityNpc {
        id: u32,
        is_npc: bool,
    },
    /// Play-mode behaviour of an NPC; also marks the entity as NPC.
    SetNpcAi {
        id: u32,
        config: crate::engine3d::config_3d::npc_ai::NpcAiConfig,
    },
    /// Configura el prompt/tooltip de interacción de una entidad.
    SetInteractable {
        id: u32,
        #[serde(default)]
        enabled: Option<bool>,
        #[serde(default)]
        key: Option<String>,
        #[serde(default)]
        once: Option<bool>,
        #[serde(default)]
        max_distance: Option<f32>,
        #[serde(default)]
        tooltip_id: Option<String>,
        #[serde(default)]
        tooltip_distance: Option<f32>,
        #[serde(default)]
        trigger: Option<String>,
        #[serde(default)]
        action: Option<String>,
        #[serde(default)]
        action_name: Option<String>,
        #[serde(default)]
        highlight: Option<bool>,
        #[serde(default)]
        highlight_color: Option<[u8; 3]>,
    },
    /// Registro compartido de tooltips: cada entidad resuelve el suyo por id.
    SyncInteractionTooltips {
        tooltips: Vec<serde_json::Value>,
    },
    /// Partículas GPU-driven: alta de un emisor con preset del material + overrides.
    AddParticleEmitter {
        /// `fire | smoke | fog | rain | snow | sand | water | light`.
        #[serde(default = "default_particle_material")]
        material: String,
        #[serde(default)]
        position: [f32; 3],
        /// `false` hides the orb, particles, light and shadows but keeps settings.
        #[serde(default)]
        enabled: Option<bool>,
        #[serde(default)]
        radius: Option<f32>,
        #[serde(default)]
        rate: Option<f32>,
        #[serde(default)]
        max_particles: Option<u32>,
        #[serde(default)]
        velocity: Option<[f32; 3]>,
        #[serde(default)]
        spread: Option<f32>,
        #[serde(default)]
        size: Option<f32>,
        #[serde(default)]
        size_variation: Option<f32>,
        #[serde(default)]
        life: Option<f32>,
        #[serde(default)]
        life_variation: Option<f32>,
        #[serde(default)]
        gravity: Option<f32>,
        #[serde(default)]
        drag: Option<f32>,
        #[serde(default)]
        turbulence: Option<f32>,
        #[serde(default)]
        ground_y: Option<f32>,
        #[serde(default)]
        spin: Option<f32>,
        /// 0 = billboard a cámara, 1 = orientado a velocidad.
        #[serde(default)]
        billboard: Option<u32>,
        /// F4: cohesión de flujo (0–1).
        #[serde(default)]
        cohesion: Option<f32>,
        /// F4: viento horizontal (m/s).
        #[serde(default)]
        wind: Option<[f32; 2]>,
        /// F4: flags granulares.
        #[serde(default)]
        ground_collision: Option<bool>,
        #[serde(default)]
        accumulate: Option<bool>,
        #[serde(default)]
        splash: Option<bool>,
        #[serde(default)]
        bounciness: Option<f32>,
        #[serde(default)]
        friction: Option<f32>,
        #[serde(default)]
        size_end: Option<f32>,
        #[serde(default)]
        stretch: Option<f32>,
        /// Color RGB base de los líquidos (`water`) o de la luz (`light`); el
        /// motor conserva el gradiente alfa del preset.
        #[serde(default)]
        color: Option<[f32; 3]>,
        /// Light only: point light intensity.
        #[serde(default)]
        intensity: Option<f32>,
        /// Light only: reach of the light in metres (smooth to zero at range).
        #[serde(default)]
        range: Option<f32>,
        /// Light only: render an omnidirectional shadow map.
        #[serde(default)]
        cast_shadows: Option<bool>,
        /// Soft particles and their fade band.
        #[serde(default)]
        soft: Option<bool>,
        #[serde(default)]
        softness: Option<f32>,
        /// F5: id asignado por la UI (ids altos) para poder borrar el emisor después.
        #[serde(default)]
        id: Option<u64>,
    },
    /// Updates only the given keys of an existing emitter (by id).
    SetParticleEmitter {
        id: u64,
        #[serde(default)]
        enabled: Option<bool>,
        #[serde(default)]
        position: Option<[f32; 3]>,
        #[serde(default)]
        radius: Option<f32>,
        #[serde(default)]
        rate: Option<f32>,
        #[serde(default)]
        max_particles: Option<u32>,
        #[serde(default)]
        velocity: Option<[f32; 3]>,
        #[serde(default)]
        spread: Option<f32>,
        #[serde(default)]
        size: Option<f32>,
        #[serde(default)]
        size_variation: Option<f32>,
        #[serde(default)]
        life: Option<f32>,
        #[serde(default)]
        life_variation: Option<f32>,
        #[serde(default)]
        gravity: Option<f32>,
        #[serde(default)]
        drag: Option<f32>,
        #[serde(default)]
        turbulence: Option<f32>,
        #[serde(default)]
        ground_y: Option<f32>,
        #[serde(default)]
        spin: Option<f32>,
        #[serde(default)]
        billboard: Option<u32>,
        #[serde(default)]
        cohesion: Option<f32>,
        #[serde(default)]
        wind: Option<[f32; 2]>,
        #[serde(default)]
        ground_collision: Option<bool>,
        #[serde(default)]
        accumulate: Option<bool>,
        #[serde(default)]
        splash: Option<bool>,
        #[serde(default)]
        bounciness: Option<f32>,
        #[serde(default)]
        friction: Option<f32>,
        #[serde(default)]
        size_end: Option<f32>,
        #[serde(default)]
        stretch: Option<f32>,
        #[serde(default)]
        color: Option<[f32; 3]>,
        #[serde(default)]
        intensity: Option<f32>,
        #[serde(default)]
        range: Option<f32>,
        #[serde(default)]
        cast_shadows: Option<bool>,
        #[serde(default)]
        soft: Option<bool>,
        #[serde(default)]
        softness: Option<f32>,
    },
    RemoveParticleEmitter {
        id: u64,
    },
    ClearParticleEmitters,
    /// Cubo de líquidos: añade una fuente que se expande por
    /// la rejilla de agua. `cell_size` en metros (0.5 por defecto en la UI).
    AddWaterSource {
        #[serde(default)]
        position: [f32; 3],
        #[serde(default = "default_water_cell_size")]
        cell_size: f32,
        /// Water cubes (volume); each one adds reach on open ground.
        #[serde(default = "default_water_amount")]
        amount: f32,
        /// Fill the closed basin around `position` up to this world height.
        #[serde(default)]
        fill_level: Option<f32>,
        #[serde(default = "default_water_color")]
        color: [f32; 3],
        #[serde(default = "default_water_viscosity")]
        viscosity: f32,
        #[serde(default = "default_water_cohesion")]
        cohesion: f32,
        #[serde(default)]
        id: Option<u64>,
    },
    RemoveWaterSource {
        id: u64,
    },
    ClearWater,
    /// Mass water (lake, sea): a level over an area, never simulated. Upsert
    /// by id. `size` zero reaches the limits of the world.
    AddMassWater {
        #[serde(default)]
        position: [f32; 3],
        #[serde(default)]
        size: [f32; 2],
        /// World height of the surface; defaults to 1 m above `position`.
        #[serde(default)]
        level: Option<f32>,
        #[serde(default = "default_water_color")]
        color: [f32; 3],
        #[serde(default)]
        id: Option<u64>,
    },
    RemoveMassWater {
        id: u64,
    },
    /// Emits `water_state`; `position` also reports the water at that point.
    QueryWater {
        #[serde(default)]
        position: Option<[f32; 3]>,
    },
    /// Clima global (F2/F6-bis): lluvia, nieve o niebla con seguimiento de cámara.
    /// "none" lo retira. `fall_speed` (multiplicador 0.25–3) y `wind_x` (m/s,
    /// negativo = hacia la izquierda) solo afectan a lluvia/nieve.
    SetParticleEnvironment {
        kind: String,
        #[serde(default)]
        intensity: Option<f32>,
        #[serde(default)]
        fall_speed: Option<f32>,
        #[serde(default)]
        wind_x: Option<f32>,
    },
    /// Terraforming: one signed sculpt segment (`delta_height` in metres,
    /// already scaled by duration). Applied as a standalone stroke.
    TerraformGround {
        shape: rai_engine_core::terraform::TerraformShape,
        center_x: f32,
        center_z: f32,
        size: f32,
        delta_height: f32,
        /// Brush rotation about +Y (rad); older senders omit it.
        #[serde(default)]
        rotation: f32,
    },
    /// Activates the sculpt tool with a brush (viewport: left applies, right
    /// inverts, wheel resizes, Q/E strength, Esc exits).
    SetSculptTool {
        mode: rai_engine_core::sculpt::SculptMode,
        #[serde(default)]
        radius: Option<f32>,
        #[serde(default)]
        strength: Option<f32>,
        #[serde(default)]
        falloff: Option<f32>,
        #[serde(default)]
        detail: rai_engine_core::sculpt::SculptDetail,
        /// Mirror per local axis.
        #[serde(default)]
        symmetry: [bool; 3],
    },
    /// Sculpts a figure or merged entity: all strokes are one undo step.
    SculptObject {
        id: u32,
        strokes: Vec<rai_engine_core::sculpt::SculptStroke>,
        #[serde(default)]
        detail: rai_engine_core::sculpt::SculptDetail,
        #[serde(default)]
        symmetry: [bool; 3],
    },
    /// Brings a sculpted entity back to its original shape.
    ResetSculpt {
        id: u32,
    },
    /// Boolean subtraction of a shape from a figure or merged entity. The
    /// result is one undo step and triggers `entity_cut`.
    CutEntity {
        id: u32,
        /// circle | square | rectangle | triangle
        shape: String,
        /// World position of the cut centre on the surface.
        position: [f32; 3],
        /// Cut direction, pointing into the object.
        normal: [f32; 3],
        /// Width in metres (diameter for circle, side for square).
        width: f32,
        /// Height in metres; ignored for circle and square.
        height: f32,
        /// Depth in metres; absent cuts through.
        #[serde(default)]
        depth: Option<f32>,
        /// Rotation about the cut normal in degrees.
        #[serde(default)]
        rotation_degrees: f32,
    },
    /// Activates or updates the interactive viewport cut tool (raycast on
    /// figures/merged entities, outline preview, left click cuts, Esc exits).
    SetCutTool {
        active: bool,
        #[serde(default = "default_cut_shape")]
        shape: String,
        #[serde(default = "default_cut_size")]
        width: f32,
        #[serde(default = "default_cut_size")]
        height: f32,
        #[serde(default)]
        depth: Option<f32>,
        #[serde(default)]
        rotation_degrees: f32,
    },
    /// Selects one entity as a viewport click would (answers `entity_selected`).
    SelectEntity {
        id: u32,
    },
    /// Lista entidades de la escena activa (respuesta: `entity_list`).
    ListEntities,
    /// Lista los emisores de particulas de la escena activa (respuesta:
    /// `particle_emitter_list`).
    ListParticleEmitters,
    /// Captura el último viewport 3D renderizado a PNG (respuesta: `viewport_captured`).
    CaptureViewport {
        path: String,
        /// Include the game HUD and menus.
        #[serde(default)]
        include_ui: bool,
    },
    /// Exports figures and merged/sculpted meshes to one `.glb` file
    /// (answer: `glb_exported`, with warnings for skipped entities).
    ExportGlb {
        ids: Vec<u32>,
        path: String,
        /// Longest texture side in pixels: 512, 1024 (default), 2048 or 4096.
        #[serde(default)]
        max_texture_side: Option<u32>,
    },
}

fn default_particle_material() -> String {
    "fire".to_string()
}

fn default_cut_shape() -> String {
    "circle".to_string()
}

fn default_cut_size() -> f32 {
    1.0
}

fn default_water_amount() -> f32 {
    1.0
}

fn default_water_cell_size() -> f32 {
    crate::engine3d::water::DEFAULT_CELL_SIZE
}

fn default_water_color() -> [f32; 3] {
    crate::engine3d::water::DEFAULT_LIQUID_COLOR
}

fn default_water_viscosity() -> f32 {
    crate::engine3d::water::DEFAULT_VISCOSITY
}

fn default_water_cohesion() -> f32 {
    crate::engine3d::water::DEFAULT_COHESION
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserialize_spawn_plane_area_command() {
        let json = r#"{"cmd":"spawn_plane_area","kind":"trigger","position":[1.0,2.0,3.0],"size":[4.0,5.0],"yaw_degrees":90.0,"rotation":[0.0,1.0,0.0,0.0],"name":"Exit"}"#;
        let cmd: EngineCommand = serde_json::from_str(json).expect("spawn_plane_area IPC");
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::SpawnPlaneArea {
                kind,
                position,
                size,
                yaw_degrees,
                rotation,
                name,
                ..
            }) => {
                assert_eq!(kind, "trigger");
                assert_eq!(position, [1.0, 2.0, 3.0]);
                assert_eq!(size, [4.0, 5.0]);
                assert_eq!(yaw_degrees, 90.0);
                assert_eq!(rotation, Some([0.0, 1.0, 0.0, 0.0]));
                assert_eq!(name.as_deref(), Some("Exit"));
            }
            other => panic!("expected Only3d SpawnPlaneArea, got {other:?}"),
        }
    }

    #[test]
    fn spawn_editor_box_accepts_full_configuration_and_minimal_defaults() {
        let full = r#"{"cmd":"spawn_editor_box","name":"Crate","position":[1.0,2.0,3.0],"rotation":[0.0,0.70710677,0.0,0.70710677],"scale":[2.0,1.0,3.0],"shape":"stairs","color":[1.0,0.0,0.0,0.4],"texture_path":"library:metal","texture_repeat":[2.0,3.0],"steps":8,"collision":false,"physics_enabled":true,"physics_type":"dynamic","interactable":{"enabled":true,"key":"F","once":true,"max_distance":5.0,"tooltip_id":"tip_1","tooltip_distance":7.0,"trigger":"hold","action":"animation","action_name":"open","highlight":true,"highlight_color":[1,2,3]}}"#;
        let cmd: EngineCommand = serde_json::from_str(full).expect("spawn_editor_box full IPC");
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::SpawnEditorBox {
                name,
                position,
                rotation,
                scale,
                shape,
                color,
                texture_path,
                texture_repeat,
                steps,
                collision,
                physics_enabled,
                physics_type,
                interactable,
            }) => {
                assert_eq!(name, "Crate");
                assert_eq!(position, [1.0, 2.0, 3.0]);
                assert_eq!(rotation, Some([0.0, 0.70710677, 0.0, 0.70710677]));
                assert_eq!(scale, [2.0, 1.0, 3.0]);
                assert_eq!(shape.as_deref(), Some("stairs"));
                assert_eq!(color, Some([1.0, 0.0, 0.0, 0.4]));
                assert_eq!(texture_path.as_deref(), Some("library:metal"));
                assert_eq!(texture_repeat, Some([2.0, 3.0]));
                assert_eq!(steps, Some(8));
                assert_eq!(collision, Some(false));
                assert_eq!(physics_enabled, Some(true));
                assert_eq!(physics_type.as_deref(), Some("dynamic"));
                let interactable = interactable.expect("interactable");
                assert_eq!(interactable.key.as_deref(), Some("F"));
                assert_eq!(interactable.once, Some(true));
                assert_eq!(interactable.max_distance, Some(5.0));
                assert_eq!(interactable.tooltip_id.as_deref(), Some("tip_1"));
                assert_eq!(interactable.tooltip_distance, Some(7.0));
                assert_eq!(interactable.trigger.as_deref(), Some("hold"));
                assert_eq!(interactable.action.as_deref(), Some("animation"));
                assert_eq!(interactable.action_name.as_deref(), Some("open"));
                assert_eq!(interactable.highlight, Some(true));
                assert_eq!(interactable.highlight_color, Some([1, 2, 3]));
            }
            other => panic!("expected Only3d SpawnEditorBox, got {other:?}"),
        }

        let minimal: EngineCommand =
            serde_json::from_str(r#"{"cmd":"spawn_editor_box"}"#).expect("minimal box");
        match minimal {
            EngineCommand::Only3d(EngineCommand3dOnly::SpawnEditorBox {
                name,
                position,
                scale,
                shape,
                rotation,
                physics_enabled,
                interactable,
                ..
            }) => {
                assert!(name.is_empty());
                assert_eq!(position, [0.0; 3]);
                assert_eq!(scale, [1.0; 3]);
                assert_eq!(shape, None);
                assert_eq!(rotation, None);
                assert_eq!(physics_enabled, None);
                assert_eq!(interactable, None);
            }
            other => panic!("expected Only3d SpawnEditorBox, got {other:?}"),
        }
    }

    #[test]
    fn other_spawn_commands_accept_optional_final_configuration() {
        let model = r#"{"cmd":"spawn_cached_model","model_id":"model_box","name":"Crate","position":[1.0,0.0,2.0],"scale":[2.0,2.0,2.0],"physics_enabled":true,"physics_type":"dynamic","collision":false,"interactable":{"enabled":true}}"#;
        let cmd: EngineCommand = serde_json::from_str(model).expect("spawn_cached_model IPC");
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::SpawnCachedModel {
                model_id,
                position,
                scale,
                physics_enabled,
                physics_type,
                collision,
                interactable,
                ..
            }) => {
                assert_eq!(model_id, "model_box");
                assert_eq!(position, [1.0, 0.0, 2.0]);
                assert_eq!(scale, [2.0, 2.0, 2.0]);
                assert_eq!(physics_enabled, Some(true));
                assert_eq!(physics_type.as_deref(), Some("dynamic"));
                assert_eq!(collision, Some(false));
                assert_eq!(interactable.and_then(|cfg| cfg.enabled), Some(true));
            }
            other => panic!("expected Only3d SpawnCachedModel, got {other:?}"),
        }

        let plan = r#"{"cmd":"spawn_plane_area","kind":"wall","interactable":{"key":"G"}}"#;
        let cmd: EngineCommand = serde_json::from_str(plan).expect("spawn_plane_area IPC");
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::SpawnPlaneArea {
                kind,
                position,
                size,
                interactable,
                ..
            }) => {
                assert_eq!(kind, "wall");
                assert_eq!(position, [0.0; 3]);
                assert_eq!(size, [4.0, 3.0]);
                assert_eq!(interactable.and_then(|cfg| cfg.key).as_deref(), Some("G"));
            }
            other => panic!("expected Only3d SpawnPlaneArea, got {other:?}"),
        }

        let blueprint = r#"{"cmd":"spawn_blueprint_instance","blueprint":{"blueprint_id":"bp_1","model":"model_box"},"name":"House","collision":false,"physics_enabled":true,"physics_type":"static","interactable":{"tooltip_id":"tip_1"}}"#;
        let cmd: EngineCommand =
            serde_json::from_str(blueprint).expect("spawn_blueprint_instance IPC");
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::SpawnBlueprintInstance {
                position,
                name,
                collision,
                physics_enabled,
                physics_type,
                interactable,
                ..
            }) => {
                assert_eq!(position, [0.0; 3]);
                assert_eq!(name.as_deref(), Some("House"));
                assert_eq!(collision, Some(false));
                assert_eq!(physics_enabled, Some(true));
                assert_eq!(physics_type.as_deref(), Some("static"));
                assert_eq!(
                    interactable.and_then(|cfg| cfg.tooltip_id).as_deref(),
                    Some("tip_1")
                );
            }
            other => panic!("expected Only3d SpawnBlueprintInstance, got {other:?}"),
        }
    }

    #[test]
    fn deserialize_set_reflection_tier_command() {
        let json = r#"{"cmd":"set_reflection_tier","tier":"medium"}"#;
        let cmd: EngineCommand = serde_json::from_str(json).expect("set_reflection_tier IPC");
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::SetReflectionTier { tier }) => {
                assert_eq!(tier, "medium");
            }
            other => panic!("expected Only3d SetReflectionTier, got {other:?}"),
        }
    }

    #[test]
    fn deserialize_set_taa_command() {
        let json = r#"{"cmd":"set_taa","enabled":true}"#;
        let cmd: EngineCommand = serde_json::from_str(json).expect("set_taa IPC");
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::SetTaa { enabled, .. }) => {
                assert!(enabled);
            }
            other => panic!("expected Only3d SetTaa, got {other:?}"),
        }
    }

    #[test]
    fn deserialize_set_taa_command_with_params() {
        let json = r#"{"cmd":"set_taa","enabled":true,"blend":0.7,"jitter_scale":0.8}"#;
        let cmd: EngineCommand = serde_json::from_str(json).expect("set_taa IPC with params");
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::SetTaa {
                enabled,
                blend,
                jitter_scale,
            }) => {
                assert!(enabled);
                assert_eq!(blend, Some(0.7));
                assert_eq!(jitter_scale, Some(0.8));
            }
            other => panic!("expected Only3d SetTaa, got {other:?}"),
        }
    }

    #[test]
    fn deserialize_set_model_lod_command() {
        let json = r#"{"cmd":"set_model_lod","enabled":true,"lod1_distance_m":35.0,"lod2_distance_m":90.0}"#;
        let cmd: EngineCommand = serde_json::from_str(json).expect("set_model_lod IPC");
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::SetModelLod {
                enabled,
                lod1_distance_m,
                lod2_distance_m,
            }) => {
                assert!(enabled);
                assert_eq!(lod1_distance_m, Some(35.0));
                assert_eq!(lod2_distance_m, Some(90.0));
            }
            other => panic!("expected Only3d SetModelLod, got {other:?}"),
        }
    }

    #[test]
    fn deserialize_set_retarget_source_command() {
        let json = r#"{"cmd":"set_retarget_source","target_id":7,"source_model_id":"model_hero","clip_id":"wave","clip_root_motion":true}"#;
        let cmd: EngineCommand = serde_json::from_str(json).expect("set_retarget_source IPC");
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::SetRetargetSource {
                target_id,
                source_model_id,
                clip_id,
                clip_root_motion,
            }) => {
                assert_eq!(target_id, 7);
                assert_eq!(source_model_id, "model_hero");
                assert_eq!(clip_id, "wave");
                assert_eq!(clip_root_motion, Some(true));
            }
            other => panic!("expected Only3d SetRetargetSource, got {other:?}"),
        }
    }

    #[test]
    fn deserialize_remove_retarget_source_command() {
        let json = r#"{"cmd":"remove_retarget_source","target_id":7,"clip_id":"wave"}"#;
        let cmd: EngineCommand = serde_json::from_str(json).expect("remove_retarget_source IPC");
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::RemoveRetargetSource {
                target_id,
                source_model_id,
                clip_id,
            }) => {
                assert_eq!(target_id, 7);
                assert_eq!(source_model_id, None);
                assert_eq!(clip_id.as_deref(), Some("wave"));
            }
            other => panic!("expected Only3d RemoveRetargetSource, got {other:?}"),
        }

        let all_json = r#"{"cmd":"remove_retarget_source","target_id":9,"source_model_id":"hero","clip_id":null}"#;
        let all_cmd: EngineCommand =
            serde_json::from_str(all_json).expect("remove all retarget IPC");
        match all_cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::RemoveRetargetSource {
                target_id,
                source_model_id,
                clip_id,
            }) => {
                assert_eq!(target_id, 9);
                assert_eq!(source_model_id.as_deref(), Some("hero"));
                assert_eq!(clip_id, None);
            }
            other => panic!("expected Only3d RemoveRetargetSource, got {other:?}"),
        }
    }

    #[test]
    fn deserialize_spawn_reflection_probe_command() {
        let json = r#"{"cmd":"spawn_reflection_probe"}"#;
        let cmd: EngineCommand = serde_json::from_str(json).expect("spawn_reflection_probe IPC");
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::SpawnReflectionProbe { position }) => {
                assert_eq!(position, None);
            }
            other => panic!("expected Only3d SpawnReflectionProbe, got {other:?}"),
        }
    }

    #[test]
    fn deserialize_set_reflection_debug_view_command() {
        let json = r#"{"cmd":"set_reflection_debug_view","view":"ssr_debug"}"#;
        let cmd: EngineCommand = serde_json::from_str(json).expect("set_reflection_debug_view IPC");
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::SetReflectionDebugView { view }) => {
                assert_eq!(view, "ssr_debug");
            }
            other => panic!("expected Only3d SetReflectionDebugView, got {other:?}"),
        }
    }

    #[test]
    fn deserialize_list_entities_command() {
        let json = r#"{"cmd":"list_entities"}"#;
        let cmd: EngineCommand = serde_json::from_str(json).expect("list_entities IPC");
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::ListEntities) => {}
            other => panic!("expected Only3d ListEntities, got {other:?}"),
        }
    }

    #[test]
    fn deserialize_capture_viewport_command() {
        let json = r#"{"cmd":"capture_viewport","path":"C:\\tmp\\shot.png"}"#;
        let cmd: EngineCommand = serde_json::from_str(json).expect("capture_viewport IPC");
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::CaptureViewport { path, include_ui }) => {
                assert!(!include_ui);
                assert_eq!(path, "C:\\tmp\\shot.png");
            }
            other => panic!("expected Only3d CaptureViewport, got {other:?}"),
        }
    }

    #[test]
    fn deserialize_export_glb_command() {
        let json = r#"{"cmd":"export_glb","ids":[1,2],"path":"C:\\tmp\\model.glb"}"#;
        let cmd: EngineCommand = serde_json::from_str(json).expect("export_glb IPC");
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::ExportGlb {
                ids,
                path,
                max_texture_side,
            }) => {
                assert_eq!(ids, vec![1, 2]);
                assert_eq!(path, "C:\\tmp\\model.glb");
                assert_eq!(max_texture_side, None);
            }
            other => panic!("expected Only3d ExportGlb, got {other:?}"),
        }

        let json =
            r#"{"cmd":"export_glb","ids":[3],"path":"C:\\tmp\\model.glb","max_texture_side":2048}"#;
        let cmd: EngineCommand = serde_json::from_str(json).expect("export_glb IPC side");
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::ExportGlb {
                ids,
                max_texture_side,
                ..
            }) => {
                assert_eq!(ids, vec![3]);
                assert_eq!(max_texture_side, Some(2048));
            }
            other => panic!("expected Only3d ExportGlb, got {other:?}"),
        }
    }

    #[test]
    fn deserialize_list_blueprints_command() {
        let cmd: EngineCommand =
            serde_json::from_str(r#"{"cmd":"list_blueprints"}"#).expect("list_blueprints IPC");
        assert!(matches!(
            cmd,
            EngineCommand::Only3d(EngineCommand3dOnly::ListBlueprints)
        ));
    }

    #[test]
    fn deserialize_update_blueprint_command() {
        let json = r#"{
            "cmd":"update_blueprint",
            "blueprint_id":"worldgen:biome:forest:fir_tree_01:0",
            "name":"Pine",
            "category":"environment",
            "colision":true,
            "physics_enabled":true,
            "physics_type":"static",
            "scale":[1.0,2.0,1.0],
            "rotation":[0.0,0.0,0.0,1.0],
            "ground_blend":0.4
        }"#;
        let cmd: EngineCommand = serde_json::from_str(json).expect("update_blueprint IPC");
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::UpdateBlueprint {
                blueprint_id,
                name,
                category,
                colision,
                physics_enabled,
                physics_type,
                scale,
                rotation,
                scripts,
                ground_blend,
            }) => {
                assert_eq!(blueprint_id, "worldgen:biome:forest:fir_tree_01:0");
                assert_eq!(name.as_deref(), Some("Pine"));
                assert_eq!(category.as_deref(), Some("environment"));
                assert_eq!(colision, Some(true));
                assert_eq!(physics_enabled, Some(true));
                assert_eq!(physics_type.as_deref(), Some("static"));
                assert_eq!(scale, Some([1.0, 2.0, 1.0]));
                assert_eq!(rotation, Some([0.0, 0.0, 0.0, 1.0]));
                assert!(scripts.is_none());
                assert_eq!(ground_blend, Some(0.4));
            }
            other => panic!("expected Only3d UpdateBlueprint, got {other:?}"),
        }
    }
}
