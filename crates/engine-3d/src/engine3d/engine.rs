use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use glam::Vec3 as GlamVec3;
use winit::{dpi::PhysicalSize, window::Window};

use super::{ActiveAnimation, AnimationState, AudioSlot};
use crate::engine3d::config_3d::model_animation::{
    ActiveModelClip, GpuSkinnedMeshEntry, ModelAnimationBinding,
};
use crate::engine3d::config_3d::model_asset::ModelAsset;
use crate::engine3d::config_3d::physics_3d::PhysicsWorld;
use crate::engine3d::config_3d::{Camera, WorldBounds3D};
use crate::engine3d::config_compat::{ActiveTool, GridConfig};
use crate::engine3d::ecs::{EntityId, NameComponent, World};
use crate::engine3d::entity_save_meta::EntitySaveRegistry;
use crate::engine3d::gizmo::GizmoBuffer;
use crate::engine3d::ipc::PlayCameraFollowMode;
use crate::engine3d::mesh::Mesh;
use crate::engine3d::scripting::{EntitySnapshot, ScriptEngine};
use crate::i18n::I18nRuntime;

#[path = "engine/inner/texture_arrays.rs"]
mod texture_arrays;
#[path = "engine/inner/texture_packing.rs"]
mod texture_packing;
#[path = "engine/ui_capture.rs"]
mod ui_capture;

/// Qué puede hacer el empaquetado de una cadena de textura ya cacheada.
///
/// Una carga normal puede recodificar una vez (un import en caliente no trae
/// bloques). Un cambio de tier **nunca**: BC7 a 4K son segundos por textura en
/// el hilo del motor, y el bake por tier ya deja la cadena al lado del array.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChainPackMode {
    Load,
    TierSwitch,
}

pub struct State {
    /// Contexto Ash (Vulkan) del motor 3D. Es dueño del swapchain y presenta el frame.
    pub vulkan: crate::engine3d::vulkan::SharedGpu,
    /// Renderizador de frame en Ash (sombras, forward, TAA, SSR, reflejos RT/BVH, gizmo, HUD).
    pub frame_renderer: Option<crate::engine3d::vulkan::FrameRenderer>,
    /// Separate offscreen renderer for the agent camera, created on demand so
    /// snapshots never disturb the editor/player render state.
    pub agent_snapshot_renderer: Option<crate::engine3d::vulkan::FrameRenderer>,
    /// Deferred offscreen capture pipeline for the agent camera.
    pub(crate) agent_snapshot: crate::engine3d::engine::render::AgentSnapshotState,
    /// BVH software memoizado: `(hash de escena, blob con nodos/triángulos/materiales)`.
    pub rt_scene_cache: Option<(u64, std::sync::Arc<crate::engine3d::bvh::RtSceneBlob>)>,
    pub size: PhysicalSize<u32>,
    pub clear_color: [f32; 4],
    pub vsync_enabled: bool,
    pub prev_view_proj: [[f32; 4]; 4],
    /// Nivel de calidad de sombras (resolución del shadow map por tier).
    pub shadow_tier: crate::engine3d::config_3d::shadow_graphics::ShadowTier,
    /// Resolución actual del shadow map (px por lado); se recrea al cambiar de tier.
    pub shadow_map_size: u32,
    /// Culling de casters dependiente de la cámara: amplía el frustum hacia el sol
    /// para que objetos fuera de pantalla sigan proyectando sombra dentro de la vista.
    pub shadow_caster_culling_enabled: bool,
    /// Margen explicitado para el culling de casters; `None` lo deriva de los bounds y el sol.
    pub shadow_caster_margin_override_m: Option<f32>,
    /// Nivel MSAA del pase forward (Low = Off).
    pub msaa_tier: crate::engine3d::config_3d::msaa_graphics::MsaaTier,
    /// `sample_count` efectivo tras clamp al soporte del dispositivo.
    pub msaa_sample_count: u32,
    /// Nivel de SSAA (supersampling): escala del G-buffer antes de reducir al presentar.
    pub ssaa_tier: crate::engine3d::config_3d::ssaa_graphics::SsaaTier,
    /// Escala de supersampling efectiva tras recortarla al límite del adaptador (1 = desactivado).
    pub ssaa_scale: f32,
    /// TAA del pase de escena (historial + velocity).
    pub taa_enabled: bool,
    pub taa_blend: f32,
    /// Escala del jitter subpíxel Halton de TAA (0 = sin jitter).
    pub taa_jitter_scale: f32,
    /// Contador de frames para la secuencia Halton del jitter.
    pub taa_frame: u32,

    pub texture_array: crate::engine3d::texture::TextureArray,
    /// Array 4K creado bajo demanda para albedos de modelo que superan 1024².
    pub model_texture_array: Option<crate::engine3d::texture::TextureArray>,
    /// Array intermedio (2048) para las cadenas hi-res que no caben en el
    /// principal del tier (fuente 2K con tier Ultra). Nunca se escala hacia
    /// arriba: la cadena entra tal cual.
    pub mid_model_texture_array: Option<crate::engine3d::texture::TextureArray>,
    /// Array BC5 creado bajo demanda para normal maps hi-res. Los bloques del
    /// `.raiasset` van directos (sin decodificar a RGBA ni recomprimir) y la `z`
    /// se reconstruye en el shader.
    pub normal_texture_array: Option<crate::engine3d::texture::TextureArray>,
    /// Array BC5 intermedio (2048), mismo criterio que `mid_model_texture_array`.
    pub mid_normal_texture_array: Option<crate::engine3d::texture::TextureArray>,
    /// Índices planos en `tex_layers` cuyo albedo vive en `model_texture_array`.
    pub hi_res_tex_indices: HashSet<usize>,
    /// Índices planos en `tex_layers` cuyo albedo vive en `mid_model_texture_array`.
    pub mid_res_tex_indices: HashSet<usize>,
    /// `tex_idx` de `MeshComponent` → capa en `texture_array`.
    pub tex_layers: Vec<crate::engine3d::texture::TextureLayer>,
    /// Albedo promedio por `tex_idx` (paralelo a `tex_layers`).
    pub tex_layer_albedo: Vec<[f32; 3]>,
    pub fallback_layer: crate::engine3d::texture::TextureLayer,
    /// Quad para tooltips en pantalla (HUD); no usar `meshes[0]` (suelo).
    pub hud_quad_mesh: Mesh,
    pub camera: Camera,
    /// Blanco de órbita del editor 3D: no sigue al transform del jugador FP.
    pub editor_orbit_target: glam::Vec3,
    /// Yaw/pitch/distancia del viewport orbital en editor (desacoplados de `camera` y del jugador).
    pub editor_viewport_yaw: f32,
    pub editor_viewport_pitch: f32,
    pub editor_viewport_distance: f32,
    /// Profundidad del gizmo de frustum FPS en modo editor (metros).
    pub fps_editor_frustum_distance: f32,
    /// Radio de exclusión alrededor del ojo en primera persona (m). 0 = desactivado.
    pub play_camera_clip_radius: f32,
    /// Posición absoluta del ojo de la cámara FPS en editor. Independiente del transform
    /// del jugador salvo modo de seguimiento activo en el panel Cámara.
    pub play_camera_eye_position: glam::Vec3,
    /// Modo de seguimiento del ojo FPS respecto al jugador en editor.
    pub play_camera_follow_mode: PlayCameraFollowMode,
    /// Vista de cámara de juego seleccionada (solo play/preview UI).
    pub play_camera_view: crate::engine3d::ipc::PlayCameraView,
    /// Posición propia de la vista fixed_tracking (no mueve el ojo de primera persona).
    pub play_camera_fixed_position: Option<glam::Vec3>,
    /// Filtros de cámara del pase final (present). Runtime + persistido en
    /// `config_camera`; Rhai lo muta sin tocar el guardado salvo save.
    pub camera_filters: rai_engine_core::camera_filters::CameraFilters,
    /// Offset mundo ojo−cabeza (depuración).
    pub play_camera_follow_offset: glam::Vec3,
    /// Offset ojo−cabeza en espacio local del jugador (yaw del cuerpo); `FollowCharacter`.
    pub play_camera_follow_offset_local: glam::Vec3,
    pub meshes: Vec<Mesh>,
    pub world: World,
    pub last_frame: Instant,
    pub delta_time: f32,
    pub gizmo_buffer: GizmoBuffer,
    pub gizmo_rotate_buffer: GizmoBuffer,
    pub physics: PhysicsWorld,
    pub selected_entity: Option<EntityId>,
    pub selected_entities: Vec<EntityId>,
    pub entity_clipboard: Vec<crate::engine3d::merge::ops::ClipboardEntry>,
    pub hovered_entity: Option<EntityId>,
    /// Emisor de partículas bajo el cursor (resaltado del viewport, F5).
    pub hovered_emitter: Option<u64>,
    pub hovered_gizmo_axis: Option<usize>,
    pub active_gizmo_axis: Option<usize>,
    pub transform_gizmo: crate::engine3d::config_3d::transform_gizmo::TransformGizmoState,
    pub scenario_entities: Vec<EntityId>,
    pub character_entities: Vec<EntityId>,
    pub collider_entities: Vec<EntityId>,
    pub execution_area_entities: Vec<EntityId>,
    /// Pares (trigger, actor) dentro de un execution area en play (3D).
    pub execution_overlaps: std::collections::HashSet<(EntityId, EntityId)>,
    pub background_entity: Option<EntityId>,
    pub background_path: Option<String>,
    pub grid_config: GridConfig,
    pub world_bounds_3d: WorldBounds3D,
    pub world_bounds_buffer: GizmoBuffer,
    /// Buffers reutilizables de overlays dinámicos (evitan asignar Vulkan por frame).
    pub collision_overlay_buffer: GizmoBuffer,
    pub skeleton_overlay_buffer: GizmoBuffer,
    pub socket_overlay_buffer: GizmoBuffer,
    pub fps_frustum_buffer: GizmoBuffer,
    /// Independent inspection cameras of the AI agents, keyed by agent identity
    /// (not saved, never move the editor/player camera). Each draws a distinct
    /// colored frustum in edit mode.
    pub agent_cameras: crate::engine3d::config_3d::agent_camera::AgentCameraBook,
    pub agent_camera_frustum_buffer: GizmoBuffer,
    /// Temporary camera override used only while recording an agent snapshot.
    pub snapshot_camera: Option<crate::engine3d::config_3d::agent_camera::AgentCamera>,
    pub snapshot_mode: bool,
    /// Masks mouse-hover-driven visuals during capture renders without touching
    /// the user's stored hover state.
    pub suppress_mouse_hover: bool,
    /// True while recording an offscreen viewport capture (skips frame-loop
    /// side effects while keeping normal visual settings).
    pub(crate) capture_frame: bool,
    /// Whether the offscreen viewport capture includes gizmos and the game HUD.
    pub(crate) capture_include_ui: bool,
    pub probe_gizmo_buffer: GizmoBuffer,
    pub ctrl_held: bool,
    pub shift_held: bool,
    pub active_tool: ActiveTool,
    pub quick_build_ghost_id: Option<EntityId>,
    /// Group blueprint ghost entities with their part index.
    pub quick_build_group_ghosts: Vec<(usize, EntityId)>,
    pub plane_tool_ghost_id: Option<EntityId>,
    pub plane_tool_preview_scale: Option<[f32; 3]>,
    pub plane_tool_tex_cache: std::collections::HashMap<[u8; 4], usize>,
    /// Reservado: rotación Q/E solo vía polling OS en el tick del motor.
    /// Q/E held while placing a figure.
    pub box_shape_rotate_held: rai_engine_core::terraform::TerraformRotateHeld,
    pub sculpt_stroke: Option<crate::engine3d::config_3d::sculpt::SculptStrokeInProgress>,
    pub plane_tool_rotate_left: bool,
    pub plane_tool_rotate_right: bool,
    /// Ventana nativa con foco: rotación vía OS. Sin foco: flags IPC (sidebar nativa).
    pub engine_window_focused: bool,
    /// El motor se hospeda en el editor (swapchain compartido): ignora resize/bounds.
    pub embedded: bool,
    /// Última posición del cursor en píxeles del viewport (ghost de herramientas).
    pub tool_cursor_pixels: Option<(f32, f32)>,
    /// Scratch reutilizable de la fase amplia de picking (sin asignaciones por pick).
    pub(crate) pick_scratch: crate::engine3d::config_3d::pick_accel::PickScratch,
    /// Coalescencia por frame de hover y previews de herramienta.
    pub(crate) cursor_pick: crate::engine3d::config_3d::pick_cursor::CursorPickState,
    pub quick_build_preview_path: Option<String>,
    pub quick_build_preview_kind: Option<String>,
    pub quick_build_preview_scale: Option<[f32; 3]>,
    /// Pending user box/shape placement (shape builder tool).
    pub pending_box_shape: Option<crate::engine3d::ipc::BoxShapeSnapshot>,
    pub pending_box_shape_name: String,
    pub pending_box_shape_yaw_deg: f32,
    pub pending_box_shape_rotation_deg: [f32; 3],
    pub pending_box_shape_rotation_axis: u8,
    pub pending_box_shape_snap: bool,
    /// `true` si la herramienta de colocación viene de «Crear entidad»: tras
    /// colocar una entidad se desactiva. Quick Build mantiene el ghost activo.
    pub quick_build_place_once: bool,
    /// `kind` de la entidad creada por «Crear entidad» con ghost.
    pub quick_build_spawn_kind: Option<String>,
    /// Metadatos del blueprint activo (nombre, física, rotación…) para colocar instancias.
    pub quick_build_blueprint: Option<crate::engine3d::config_3d::quick_build::QuickBuildBlueprint>,
    /// Registro IPC de blueprints (`register_blueprint`) por id.
    pub blueprint_registry:
        std::collections::HashMap<String, crate::engine3d::ipc::BlueprintPlacementMeta>,
    /// Shared GPU geometry per group blueprint part (`(blueprint id, part)`).
    pub blueprint_part_assets: std::collections::HashMap<
        (String, u32),
        crate::engine3d::config_3d::blueprint_group::BlueprintPartAssets,
    >,
    /// Blueprint de origen por entidad (construcción rápida u otras vías del motor).
    pub entity_blueprint_ids: std::collections::HashMap<EntityId, String>,
    /// Colisión de malla Rapier on/off por entidad (`docs/yaml/gameplay/Entities_Model_3D.yaml`).
    pub entity_colision: std::collections::HashMap<EntityId, bool>,
    /// Dureza de gameplay por entidad (0 = no afecta proyectiles).
    pub entity_hardness: std::collections::HashMap<EntityId, u32>,
    /// Marks this entity as an NPC (gameplay-agnostic role flag).
    pub entity_is_npc: std::collections::HashMap<EntityId, bool>,
    /// Behaviour of NPC entities (persisted).
    pub entity_npc_ai:
        std::collections::HashMap<EntityId, crate::engine3d::config_3d::npc_ai::NpcAiConfig>,
    /// Live NPC state, only while playing.
    pub npc_runtime:
        std::collections::HashMap<EntityId, crate::engine3d::config_3d::npc_ai::NpcRuntime>,
    /// Hijo → ancla + transform local (fusión de entidades o socket en editor).
    pub entity_attachments: std::collections::HashMap<
        EntityId,
        crate::engine3d::config_3d::entity_attachments::EntityAttachmentLocal,
    >,
    /// Sockets nombrados por entidad host con esqueleto.
    pub entity_sockets: std::collections::HashMap<
        EntityId,
        Vec<crate::engine3d::config_3d::entity_sockets::EntitySocket>,
    >,
    /// Cache hueso → índice joint (invalidar al cambiar modelo).
    pub bone_index_cache: std::collections::HashMap<(EntityId, String), usize>,
    /// Sistema de partículas GPU-driven (F1: fuego) del lado CPU del motor.
    pub particles: crate::engine3d::particles::ParticleSystem,
    /// Cubo de líquidos (autómata celular, independiente del GPU).
    pub water: crate::engine3d::water::WaterSystem,
    /// Índice en `tex_layers` de la textura de ladrillo de los muros de parkour.
    pub parkour_wall_tex_idx: Option<usize>,
    /// Capa GPU de esa textura; se conserva al limpiar la demo para reutilizarla.
    pub parkour_wall_layer: Option<crate::engine3d::texture::TextureLayer>,
    /// Malla cilíndrica compartida de los obstáculos de la pista.
    pub parkour_cylinder_mesh_idx: Option<usize>,
    /// Textura de la pelota física (`FootBall_BaseColor.jpg`).
    pub ball_tex_idx: Option<usize>,
    pub ball_layer: Option<crate::engine3d::texture::TextureLayer>,

    /// Modo editor: seleccionar hueso con click para un socket.
    pub socket_bone_pick_entity: Option<EntityId>,
    pub socket_bone_pick_hovered_joint: Option<usize>,
    /// Entidad con esqueleto visible en editor de física por hueso.
    pub bone_physics_editor_entity: Option<EntityId>,
    pub bone_physics_pick_entity: Option<EntityId>,
    pub bone_physics_pick_hovered_joint: Option<usize>,
    /// Configuración persistida de física por hueso.
    pub entity_bone_physics: std::collections::HashMap<
        EntityId,
        Vec<crate::engine3d::config_3d::bone_physics::BonePhysicsEntry>,
    >,
    /// Config de proyectil (plantillas categoría `projectile`).
    pub entity_projectile_config: std::collections::HashMap<
        EntityId,
        crate::engine3d::config_3d::projectiles::ProjectileConfig,
    >,
    /// Instancias de proyectil en play (no persistidas).
    pub active_projectiles: Vec<crate::engine3d::config_3d::projectiles::ActiveProjectile>,
    /// Estado de simulación jiggle (no persistido).
    pub bone_physics_sim: std::collections::HashMap<
        (EntityId, usize),
        crate::engine3d::config_3d::bone_physics::BonePhysicsSimState,
    >,
    pub bone_physics_entity_motion: std::collections::HashMap<
        EntityId,
        crate::engine3d::config_3d::bone_physics::BonePhysicsEntityMotion,
    >,
    pub preview_playing: bool,
    /// Edición de UI del jugador (vista play + cuadrícula de trabajo).
    pub player_ui_edit_active: bool,
    pub player_ui_edit_restore:
        Option<crate::engine3d::config_3d::player_ui::edit::PlayerUiEditViewportRestore>,
    pub ui_work_grid_buffer: GizmoBuffer,
    pub player_ui_edit_scope: Option<String>,
    pub player_ui_edit_screen_id: Option<String>,
    /// Pantalla Player UI marcada como activa (play y scripts Rhai).
    pub player_ui_active_player_screen_id: Option<String>,
    /// id → nombre de pantallas Player UI (sincronizado desde el editor).
    pub player_ui_player_screen_names: HashMap<String, String>,
    /// Catálogo de pantallas UI Menu (sincronizado desde el editor/manifest).
    pub player_ui_menu_screen_names: HashMap<String, String>,
    /// Script Rhai por pantalla de menú.
    pub player_ui_menu_screen_scripts: HashMap<String, String>,
    /// Tecla que abre/cierra cada menú en play.
    pub player_ui_menu_screen_open_keys: HashMap<String, String>,
    /// Habilitación por pantalla de menú (Inventory deshabilitada no abre).
    pub player_ui_menu_screen_enabled: HashMap<String, bool>,
    /// Menú abierto durante play.
    pub player_ui_active_menu_screen_id: Option<String>,
    /// Clave del botón enfocado/resaltado con ratón o teclado.
    pub player_ui_menu_focused_id: Option<u32>,
    /// Clave del botón activado en el último click/Enter (ver `menu.rs`:
    /// el host dispara el click al soltar, sin hook de pulsación mantenida).
    pub player_ui_menu_pressed_id: Option<u32>,
    pub game_menu: crate::engine3d::config_3d::player_ui::game_menu::GameMenu,
    /// HUD egui del juego: contexto + renderer propios del motor, creados
    /// en el primer frame con HUD visible. Único camino de dibujo e
    /// interacción de los tipos del HUD (salvo Object, en su pase NDC).
    pub egui_hud: Option<crate::engine3d::config_3d::player_ui::egui_hud::EguiHud>,
    /// `true` si crear el HUD egui falló: no reintentar (sin capa HUD egui).
    pub egui_hud_unavailable: bool,
    /// Cola de input del HUD egui (existe antes que el contexto).
    pub egui_hud_input: crate::engine3d::config_3d::player_ui::egui_hud::EguiHudInput,
    pub player_ui_text_boxes: std::collections::HashMap<
        String,
        Vec<crate::engine3d::config_3d::player_ui::PlayerUiTextBox>,
    >,
    pub player_ui_buttons: std::collections::HashMap<
        String,
        Vec<crate::engine3d::config_3d::player_ui::PlayerUiButton>,
    >,
    pub player_ui_images: std::collections::HashMap<
        String,
        Vec<crate::engine3d::config_3d::player_ui::PlayerUiImage>,
    >,
    pub player_ui_objects: std::collections::HashMap<
        String,
        Vec<crate::engine3d::config_3d::player_ui::PlayerUiObject>,
    >,
    pub player_ui_text_inputs: std::collections::HashMap<
        String,
        Vec<crate::engine3d::config_3d::player_ui::PlayerUiTextInput>,
    >,
    pub player_ui_ranges: std::collections::HashMap<
        String,
        Vec<crate::engine3d::config_3d::player_ui::PlayerUiRange>,
    >,
    pub player_ui_selects: std::collections::HashMap<
        String,
        Vec<crate::engine3d::config_3d::player_ui::PlayerUiSelect>,
    >,
    pub player_ui_radios: std::collections::HashMap<
        String,
        Vec<crate::engine3d::config_3d::player_ui::PlayerUiRadioGroup>,
    >,
    pub ui_scopes: rai_engine_core::player_ui::scope::UiScopes,
    pub player_ui_life_bars: std::collections::HashMap<
        String,
        Vec<crate::engine3d::config_3d::player_ui::PlayerUiLifeBar>,
    >,
    /// Global player life; the HUD life bars only display it.
    pub player_life: rai_engine_core::player_ui::PlayerLife,
    /// Guardia anti-recursión del callback `on_life_change`; transitorio.
    pub player_ui_life_callback_active: bool,
    /// TextEdit egui enfocado en play (menú 3D); transitorio, lo sincroniza
    /// el pase egui desde la Response del widget.
    pub player_ui_focused_text_input_id: Option<u32>,
    pub player_ui_object_draw:
        Option<crate::engine3d::config_3d::player_ui::object::PlayerUiObjectDrawSession>,
    pub player_ui_object_draw_overlay: GizmoBuffer,
    pub player_ui_text_next_id: u32,
    /// HUD changes made by scripts during play.
    pub script_hud: rai_engine_core::player_ui::script_hud::ScriptHud,
    pub(crate) item_icons: crate::engine3d::config_3d::item_icons::ItemIcons,
    /// Level changes requested by scripts and the way back to the edited scene.
    pub play_scenes: crate::engine3d::engine::play_scenes::PlayScenes,
    /// Set while a scene is loaded during play: it loads synchronously.
    pub synchronous_scene_mount: bool,
    pub player_ui_text_overlay_buffer: crate::engine3d::gizmo::GizmoBuffer,

    /// Atlas Vulkan compartido por texto, botones, imágenes y objetos del HUD.
    pub player_ui_text_atlas: crate::engine3d::screen_hud_image::HudAtlas,
    /// UV empaquetados en `player_ui_text_atlas` por ruta de imagen (evita releer disco en cada frame).
    pub player_ui_hud_texture_cache:
        std::collections::HashMap<String, crate::engine3d::screen_hud_image::ScreenHudPackedImage>,
    /// Glifos de texto HUD empaquetados por clave (texto+estilo+tamaño).
    pub player_ui_text_cache:
        std::collections::HashMap<String, crate::engine3d::screen_hud_image::ScreenHudPackedImage>,
    pub player_ui_glyph_instances: Vec<crate::engine3d::mesh::InstanceData>,
    /// Glifos del prompt de interacción (se reconstruyen cada frame en play).
    pub interaction_prompt_glyph_instances: Vec<crate::engine3d::mesh::InstanceData>,
    /// Tecla pulsada este frame (la resuelve la entidad mirada, no el host).
    pub interaction_key_pressed: Option<String>,
    /// Objetivo de interacción del frame anterior (para el estado «mantener»).
    pub interaction_target: Option<EntityId>,
    /// Registro de tooltips con nombre; las entidades resuelven el suyo por id.
    pub interaction_tooltip_registry: std::collections::HashMap<
        String,
        crate::engine3d::config_3d::interaction::InteractionTooltip,
    >,
    /// Alpha actual del tooltip (se interpola para fade in/out).
    pub interaction_prompt_alpha: f32,
    /// Progreso 0..1 de la interacción «mantener».
    pub interaction_hold_progress: f32,
    /// Ya se disparó la acción en este ciclo de mantenimiento.
    pub interaction_hold_fired: bool,
    /// Tras completarse, exige soltar la tecla antes de permitir otro ciclo.
    pub interaction_hold_wait_release: bool,
    /// Entidad a la que pertenece el progreso (se reinicia al cambiar de objetivo).
    pub interaction_hold_target: Option<EntityId>,
    /// Centro NDC y radio del anillo de progreso del botón.
    pub interaction_ring_center: Option<[f32; 2]>,
    pub interaction_ring_radius_px: f32,
    /// Geometría del anillo de progreso (NDC).
    pub interaction_ring_buffer: GizmoBuffer,
    /// Entidad interactuable mirada: recibe el mismo resaltado que el hover del editor.
    pub interaction_highlight_target: Option<EntityId>,
    /// Índice de color del aura configurado en la entidad.
    pub interaction_highlight_color: [u8; 3],
    /// Tecla de interacción mantenida (modo «Hold»).
    pub interaction_held: bool,
    /// Cadencia del disparo mientras se mantiene la tecla.
    pub interaction_hold_cooldown: f32,
    /// UV en caché de los prompts ya empaquetados en `player_ui_text_atlas`.
    pub interaction_prompt_cache:
        std::collections::HashMap<String, crate::engine3d::screen_hud_image::ScreenHudPackedImage>,
    /// Fondo oscuro recortado del botón de tecla del prompt.
    pub interaction_key_box: Option<crate::engine3d::screen_hud_image::ScreenHudPackedImage>,
    /// Entidades `once` ya consumidas en la sesión de play actual.
    pub interaction_consumed: std::collections::HashSet<EntityId>,
    /// Flanco de pulsación de la tecla de interacción (lo marca el host).
    pub interact_queued: bool,
    /// Para detectar la transición a play y limpiar el estado de interacción.
    pub interaction_was_playing: bool,
    pub player_ui_selected_text_id: Option<u32>,
    pub player_ui_selected_button_id: Option<u32>,
    pub player_ui_selected_image_id: Option<u32>,
    pub player_ui_selected_object_id: Option<u32>,
    pub player_ui_selected_text_input_id: Option<u32>,
    pub player_ui_selected_range_id: Option<u32>,
    pub player_ui_selected_select_id: Option<u32>,
    pub player_ui_selected_radio_id: Option<u32>,
    pub player_ui_selected_life_bar_id: Option<u32>,
    /// Marcas múltiples de edición HUD (Ctrl+click): elementos marcados
    /// entre todos los tipos; arrastrar uno marcado mueve el grupo.
    pub player_ui_marked_elements:
        Vec<rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget>,
    pub player_ui_text_editing_id: Option<u32>,
    /// Índice de carácter (UTF-8) del cursor en el cuadro en edición.
    pub player_ui_text_caret: usize,
    pub player_ui_caret_blink_epoch: std::time::Instant,
    /// Reloj de animaciones HUD: se reinicia al entrar en play/edición y
    /// al cambiar props de animación (ver `player_ui::animation` en core).
    pub player_ui_animation_epoch: std::time::Instant,
    /// Estados runtime de animación entrada/salida por elemento HUD.
    pub player_ui_anim_states: rai_engine_core::player_ui::HudAnimationStates,
    /// Último instante en que se avanzaron las animaciones HUD (dt por frame).
    pub player_ui_anim_last_tick: std::time::Instant,
    /// Elementos GUI en espera de eliminar cuando acabe su animación de salida.
    pub player_ui_pending_remove:
        std::collections::HashSet<rai_engine_core::player_ui::HudAnimationKey>,
    /// Preview puntual de animación entrada/salida en modo edición HUD.
    pub player_ui_edit_preview: Option<rai_engine_core::player_ui::HudEditAnimationPreview>,
    pub player_ui_caret_buffer: crate::engine3d::gizmo::GizmoBuffer,
    pub player_ui_text_drag: Option<crate::engine3d::config_3d::player_ui::PlayerUiTextDrag>,
    pub player_ui_last_text_click: Option<(u32, std::time::Instant)>,
    /// Wireframes de colisión en editor (IPC `set_debug_mode`).
    pub debug_mode: bool,
    pub preview_entity_transform_snapshots:
        HashMap<EntityId, crate::engine3d::config_3d::preview_editor::PreviewEntityTransform>,
    pub play_session: Option<Box<crate::engine3d::config_3d::play_session::PlaySession>>,
    pub preview_fp_view_snapshot:
        Option<crate::engine3d::config_3d::preview_editor::PreviewFpEditorView>,
    /// Velocidad del personaje (m/s), patrón character controller.
    pub play_controller_velocity: GlamVec3,
    pub play_controller_on_floor: bool,
    pub play_controller_jump_queued: bool,
    /// Detección de flanco de input: true mientras el script SPACE
    /// está pulsando este frame; comparado con `_prev` para detectar la transición.
    pub play_controller_jump_request_active: bool,
    pub play_controller_jump_request_prev: bool,
    /// Teclas acumuladas por scripts de control en el frame actual (play).
    pub play_controller_script_input: HashSet<String>,
    /// Actions the scripts asked for by name in the current frame.
    pub play_controller_script_intent: crate::engine3d::config_3d::play_controller::MoveIntent,
    /// Parámetros opcionales fijados por scripts Rhai de control (play).
    pub play_controller_script_walk_speed: Option<f32>,
    pub play_controller_script_sprint_multiplier: Option<f32>,
    pub play_controller_script_jump_speed: Option<f32>,
    pub play_controller_script_crouch_speed: Option<f32>,
    /// What the player did in the last controller step, read by the scripts.
    pub play_character_motion: rai_engine_core::scripting::PlayCharacterMotion,
    /// Metres the camera is lowered while crouching.
    pub play_crouch_drop: f32,
    /// How far the animated neck carries the first person eye.
    pub first_person_eye_follow: glam::Vec3,
    pub first_person_rig: Option<crate::engine3d::config_3d::model_animation::FirstPersonRig>,
    pub animation_arbiter: crate::engine3d::config_3d::player_animation::AnimationArbiter,
    /// Entidad `[Player]` principal de la escena 3D.
    pub play_character_entity: Option<EntityId>,
    /// Cámara orbital del editor 3D (ECS separada del jugador FP).
    pub editor_camera_entity: Option<EntityId>,
    /// Forward local (plano XZ) del mesh del jugador; se recalcula al reemplazar el modelo.
    pub play_character_mesh_forward_xz: glam::Vec2,
    /// AABB de la malla visual del jugador (pies en `local_min_y`, típ. 0 tras normalizar).
    pub play_character_mesh_extents:
        Option<crate::engine3d::config_3d::character_anchor::PlayCharacterMeshExtents>,
    pub play_session_body_yaw_baseline: f32,
    pub play_session_camera_yaw_baseline: f32,
    pub tool_overlay_buffer: GizmoBuffer,
    /// Anillo que marca la zona clickeable del emisor bajo el cursor.
    pub emitter_hover_overlay: GizmoBuffer,
    /// Runtime de catálogos, idioma activo, formato y shaping de texto.
    pub i18n: I18nRuntime,
    pub anim_saved_transforms: std::collections::HashMap<u32, (GlamVec3, GlamVec3)>,
    pub pivot_edit_mode: Option<(u32, String, u32, u32)>,
    pub logical_area_mode: Option<u32>,
    pub audio_slot: Option<AudioSlot>,
    pub animations: HashMap<u32, HashMap<String, AnimationState>>,
    pub active_animations: HashMap<u32, ActiveAnimation>,
    pub default_animation_by_entity: HashMap<u32, String>,
    pub entity_facing_right: HashMap<u32, bool>,
    pub script_engine: ScriptEngine,
    /// Snapshots de play reutilizados entre ticks (B9).
    pub script_snapshots: HashMap<u32, EntitySnapshot>,
    /// Nombres de clip cacheados por entidad; el `Arc` se reusa si las keys no cambian.
    pub script_anim_names: HashMap<u32, Arc<[String]>>,
    pub control_bindings_by_entity: HashMap<u32, crate::engine3d::ipc::ControlBindingsData>,
    /// Keys that went down since the last frame, for `engine.key_pressed`.
    pub script_pressed_keys: Vec<String>,
    /// Orientation a script gave to an attached entity.
    pub script_rotations: std::collections::HashMap<crate::engine3d::ecs::EntityId, glam::Quat>,
    /// Entities attached by a script during this play.
    pub script_attached: HashSet<crate::engine3d::ecs::EntityId>,
    /// Script mistakes already logged.
    pub script_warnings: HashSet<String>,
    /// Upward tilt scripts give to attached entities, on top of their socket.
    pub script_tilts: std::collections::HashMap<crate::engine3d::ecs::EntityId, glam::Quat>,
    /// id -> (path, name, width, height)
    pub sprite_store: HashMap<String, (String, String, u32, u32)>,
    /// Modelos 3D precargados: clave de ruta normalizada → nombre + categoría de biblioteca.
    pub model_store: HashMap<String, crate::engine3d::ipc::ModelStoreEntry>,
    /// Assets importados indexados por `model_id` (.raiasset).
    pub imported_model_registry: crate::engine3d::assets::ImportedModelRegistry,
    /// `model_id` → (`material_index` → `texture_chunk`) del último `.raiasset` cargado.
    pub raiasset_material_tex:
        std::collections::HashMap<String, std::collections::HashMap<u32, u32>>,
    /// Mallas estáticas en GPU indexadas por ruta (precarga al registrar recurso).
    pub static_model_cache: crate::engine3d::config_3d::static_model_cache::StaticModelCache,
    /// `model cache key` → AABB local de colisión (huella del suelo, altura completa).
    /// Distinto del AABB visual (`cached_model_bounds`) para no generar muros con la copa.
    pub model_collision_bounds: HashMap<String, ([f32; 3], [f32; 3])>,
    /// Recursos por escena: `model_id` → escena dueña. Ausente = biblioteca global.
    pub model_scene_ids: HashMap<String, u32>,
    /// Miniaturas de modelo pedidas por el editor; se atiende una por frame.
    pub model_thumbnail_queue: crate::engine3d::engine::model_thumbnail::ModelThumbnailQueue,
    /// Modelos que el usuario globalizó: se guardan sin `scene_id` aunque solo
    /// los use una escena (override del enrutado automático del manifest).
    pub globalized_models: std::collections::HashSet<String>,
    /// Plugin de generación procedural de terreno (`rai_worldgen_plugin.dll`).
    pub worldgen: crate::engine3d::config_3d::worldgen::StateWorldgenState,
    pub model_preload_rx: crate::engine3d::config_3d::static_model_cache::ModelPreloadRx,
    pub model_preload_tx: crate::engine3d::config_3d::static_model_cache::ModelPreloadTx,
    pub model_preload_inflight: std::collections::HashSet<String>,
    pub raiasset_reload: crate::engine3d::assets::import::RaiassetReloadChannel,
    /// `model_id`s whose `ModelAssetPreloadStarted` was already emitted and are
    /// still in flight (see [`crate::engine3d::assets::import::PreloadAnnouncements`]).
    pub model_preload_announced: crate::engine3d::assets::import::PreloadAnnouncements,
    /// Resultados del horneado de tiers superiores (hilo de importación → motor).
    pub tier_bake_tx: crate::engine3d::assets::tier_bake::TierBakeTx,
    pub tier_bake_rx: crate::engine3d::assets::tier_bake::TierBakeRx,
    /// Lotes de horneado en vuelo y tier encolado mientras comprimen.
    pub tier_bake_tracker: crate::engine3d::assets::tier_bake::TierBakeTracker,
    /// Cola global y autoritativa del trabajo de texturas (bake, subida GPU,
    /// cambio de tier). El selector de resolución del editor se bloquea con ella.
    pub texture_work_queue: crate::engine3d::assets::texture_work::TextureWorkQueue,
    /// Último valor del flag global enviado al editor (`models_list`).
    pub texture_work_last_busy: bool,
    pub model_preload_gpu_queue:
        Vec<crate::engine3d::config_3d::static_model_cache::PendingGpuModelPreload>,
    pub pending_load_models: Vec<crate::engine3d::config_3d::static_model_cache::PendingLoadModel>,
    pub pending_entity_model_replaces:
        Vec<crate::engine3d::config_3d::static_model_cache::PendingEntityModelReplace>,
    /// Reemplazo del modelo del jugador aplazado hasta tener el mesh en GPU.
    pub pending_play_character_swap:
        Option<crate::engine3d::config_3d::play_character_swap::PendingPlayCharacterSwap>,
    /// Variantes `::play_character` cuya lectura CPU está en un hilo de precarga.
    pub play_character_variant_loads: std::collections::HashSet<String>,
    pub sound_store: HashMap<String, (String, String)>, // id → (path, name)
    /// Footstep mix, per-entity state and decoded footstep clips (3D play).
    pub footsteps: crate::engine3d::config_3d::footsteps::FootstepsRuntime,
    pub font_store: rai_engine_core::resource_id::AssetStore,
    /// Imágenes HUD (Resources → Images): path → metadatos para UI del jugador.
    /// Demo objects of a new project, never saved.
    pub template_content: rai_engine_core::template_content::TemplateContent,
    pub hud_image_store: HashMap<String, crate::engine3d::hud_image_asset::HudImageAssetMeta>,
    pub background_store: rai_engine_core::resource_id::AssetStore,
    pub undo_stack: crate::engine3d::engine::undo_history::UndoStack,
    pub redo_stack: crate::engine3d::engine::undo_history::UndoStack,
    pub is_applying_undo: bool,
    pub process_metrics_sampler: rai_engine_core::process_metrics::ProcessMetricsSampler,
    pub metrics_last_emit: Instant,
    pub metrics_frame_count: u32,
    /// Entidades ya avisadas por un transform NaN/Inf (se limpia al corregirse).
    pub invalid_transform_warned: std::collections::HashSet<crate::engine3d::ecs::EntityId>,
    pub last_draw_calls: u32,
    /// FPS suavizados en caliente para el overlay del editor (sin esperar al evento 1 Hz).
    pub live_fps: f32,
    pub autosave_enabled: bool,
    pub autosave_last_tick: Instant,
    /// Metadatos de persistencia (rutas, tipo) y fuentes de scripts por entidad.
    pub save_registry: EntitySaveRegistry,
    /// Próximo `load_proyect` monta el manifest sin vaciar (arranque con proyecto).
    pub mount_save_on_empty_world: bool,
    /// Carga 3D desde manifest: el jugador no usa pipeline editor (`sync_scale` / `align`).
    pub restoring_save_manifest: bool,
    /// Entities of the current scene still streaming in, and what waits for them.
    pub scene_stream: crate::engine3d::engine::scene_stream::SceneStreamState,
    /// Tras `set_directional_light` en cambio de escena activa: 1 frame para ver si llegan spawns del front.
    /// Registro multi-escena del editor (baselines, dirty, cambio de escena activa).
    pub editor_scenes: crate::engine3d::engine::editor_scenes::EditorSceneStore,
    /// Límite de FPS del bucle (sincronizado con `set_target_fps`). `0` = «Sin límite»
    /// visual, acotado internamente al refresco del monitor.
    pub target_fps: u64,
    /// Nivel gráfico global de texturas GLB embebidas.
    pub graphics_texture_tier: crate::engine3d::config_3d::texture_graphics::TextureGraphicsTier,
    /// Tier de SSR.
    pub reflection_tier: crate::engine3d::config_3d::reflection_graphics::ReflectionTier,
    /// Sistema de reflejos activo: Off / SSR / RT (mutuamente excluyentes).
    pub reflection_mode: crate::engine3d::config_3d::reflection_graphics::ReflectionMode,
    /// Tier de RTX. Sus parámetros reales viven en `RtxPreset::for_tier`.
    pub rt_tier: crate::engine3d::config_3d::reflection_graphics::ReflectionTier,
    /// Captura y muestreo de reflection probes (toggle editor, sin cambios de comportamiento).
    pub reflection_probes_enabled: bool,
    /// Vista debug de reflejos (editor).
    pub reflection_debug_view: crate::engine3d::config_3d::reflection_graphics::ReflectionDebugView,

    /// Modo depuración SSR: emite logs del pipeline cada frame.

    /// GPU expone `EXPERIMENTAL_RAY_QUERY` (para UI / IPC).

    /// BVH CPU + TLAS hardware (actualizado cuando RT está activo).

    /// Último tier emitido por IPC (evita spam).
    pub probe_capture_cursor: usize,
    pub probe_capture_burst_all: bool,
    /// Sondas que faltan por capturar tras un cambio de conjunto (una por frame).
    pub probe_capture_catchup: usize,
    pub probe_entity_slots: std::collections::HashMap<crate::engine3d::ecs::EntityId, usize>,
    pub last_probe_capture_ids: Option<Vec<crate::engine3d::ecs::EntityId>>,
    /// Frames que faltan para volver a capturar una probe (evita capturar cada frame).
    pub probe_capture_cooldown: u32,
    /// Triángulos trazables de las entidades skinned, ya deformados a espacio mundo.
    ///
    /// Se cachean en el `State` en vez de recalcularse cada frame: reconstruir el BVH por frame con
    /// un personaje animado cuesta más de lo que aporta a un reflejo.
    pub rt_skinned_triangles: Vec<crate::engine3d::bvh::RtTriangle>,
    /// Materiales de `rt_skinned_triangles`, en el mismo orden (se añaden tras los estáticos).
    pub rt_skinned_materials: Vec<crate::engine3d::bvh::RtMaterialGpu>,
    /// Posiciones locales ya poseadas por pieza skinned (stride 12 B), para el BLAS del camino de
    /// hardware. Clave = índice en `skinned_gpu_meshes`, que ya es único por entidad+pieza.
    pub rt_skinned_vertices: std::collections::HashMap<usize, crate::engine3d::vulkan::GpuBuffer>,
    /// Instancias skinned listas para el TLAS (una por entidad+pieza), en el mismo orden que
    /// `rt_skinned_materials`.
    pub rt_skinned_instances: Vec<crate::engine3d::bvh::SkinnedRtInstance>,
    /// Cierto solo en el frame en que se reescribieron las posiciones poseídas: ese frame fuerza el
    /// rebuild del BLAS; en los demás se reutiliza el cacheado.
    pub rt_skinned_rebuild: bool,
    /// Contador de frames para el refresco periódico de la geometría skinned trazable.
    pub rt_skinned_tick: u32,
    /// Distancia (m) a la cámara con textura al tope del tier activo.
    /// LOD de mallas estáticas GLB por distancia (`set_model_lod`).
    pub model_lod_enabled: bool,
    /// Distancia (m) desde la que una entidad usa su variante LOD1.
    pub model_lod1_distance_m: f32,
    /// Distancia (m) desde la que una entidad usa su variante LOD2.
    pub model_lod2_distance_m: f32,
    /// `mesh_idx` LOD0 → variantes simplificadas `[LOD1, LOD2]` en `self.meshes`.
    pub mesh_lod_variants: HashMap<usize, [Option<usize>; 3]>,
    /// Billboard of each vegetation model, keyed by its LOD0 mesh.
    pub billboards: HashMap<usize, crate::engine3d::config_3d::billboard::Billboard>,
    /// Billboards waiting to be uploaded again after a texture tier change.
    pub billboard_reuploads: Vec<usize>,
    pub lod_transitions: crate::engine3d::config_3d::lod_transition::LodTransitions,
    /// Reused buffers of the per-frame scene batching pass.
    pub(crate) scene_batch_scratch: crate::engine3d::engine::render::batches::SceneBatchScratch,
    /// Instances of the static entities, kept between frames.
    pub(crate) static_scene: crate::engine3d::engine::render::static_scene::StaticSceneCache,
    /// Lazy index LODs of every other mesh (terrain, primitives, merged...).
    pub runtime_lods: HashMap<usize, crate::engine3d::config_3d::runtime_lod::RuntimeLod>,
    pub glb_texture_catalog_cache:
        HashMap<String, Vec<crate::engine3d::config_3d::entity_textures::MaterialTexturesCatalog>>,
    /// Entidad icono del sol (luz direccional).
    pub sun_entity: Option<EntityId>,
    /// The sun was "deleted": no light, shadows or gizmo.
    pub sun_hidden: bool,
    /// Ciclo día/noche activo: el sol orbita automáticamente la esfera del cielo.
    pub sun_cycle_enabled: bool,
    /// Cardinal por el que sale el sol (la puesta es el opuesto).
    pub sun_rise_cardinal: crate::engine3d::config_3d::directional_light::SunRiseCardinal,
    /// Segundos que tarda la parte diurna (fase [0,0.5)); 1000 UI = 1 h = 3600 s.
    pub sun_cycle_day_secs: f32,
    /// Segundos que tarda la parte nocturna (fase [0.5,1)); 1000 UI = 1 h.
    pub sun_cycle_night_secs: f32,
    /// Fase actual del ciclo [0,1).
    pub sun_cycle_phase: f32,
    /// Phase set by the author, the one saved: the running cycle does not move it.
    pub sun_authored_phase: f32,
    /// Mesh y textura compartidos del icono esférico del sol.
    pub sun_icon_mesh_idx: Option<usize>,
    pub sun_icon_tex_idx: Option<usize>,
    /// Cubo blanco compartido para `[EditorBox]` (plantilla y manifiesto).
    pub editor_box_mesh_idx: Option<usize>,
    pub editor_box_tex_idx: Option<usize>,
    /// Figure meshes shared by geometry identity (kind, size, radii, tiling).
    pub box_shape_mesh_cache: HashMap<crate::engine3d::mesh::ShapeMeshKey, usize>,
    /// Quad + texturas cacheadas para la escena MatVal.
    pub mat_val_label_mesh_idx: Option<usize>,
    pub mat_val_texture_cache: HashMap<String, usize>,
    /// Quad delgado compartido para muros/triggers 3D (colisionador / execution area).
    pub plane_tool_wall_mesh_idx: Option<usize>,
    pub directional_light_dir: GlamVec3,
    pub directional_light_color: GlamVec3,
    pub directional_light_ambient: f32,
    pub light_intensity: f32,
    pub shadow_darkness: f32,
    /// path absoluto de imagen → capa en `texture_array` (dedup).
    pub texture_path_layers: HashMap<String, crate::engine3d::texture::TextureLayer>,
    /// Figure textures by project path; their `tex_idx` never changes.
    pub(crate) figure_textures:
        HashMap<String, crate::engine3d::config_3d::figure_textures::FigureTexture>,
    /// Material maps of the figure textures that have them, by albedo `tex_idx`.
    pub(crate) figure_maps: HashMap<usize, crate::engine3d::config_3d::figure_textures::FigureMaps>,
    /// `tex_idx` of the shared white layer used by every flat-coloured figure.
    pub(crate) shared_white_tex_idx: Option<usize>,
    /// `tex_idx` values whose albedo is the shared white layer or a pending
    /// library placeholder; their colour travels per instance.
    pub(crate) flat_figure_tex_indices: HashSet<usize>,
    /// Lado de origen por clave de caché (para saber si el tier pide re-subir).
    pub texture_cache_source_side: HashMap<String, u32>,
    /// Lado efectivo ya subido por clave de caché (mip elegido por el tier).
    pub texture_cache_effective_side: HashMap<String, u32>,
    /// Job asíncrono de re-subida de texturas al cambiar de tier.
    pub texture_tier_job: Option<crate::engine3d::config_3d::entity_textures::TextureTierRepackJob>,
    /// Modelos que cubre el repack del tier en curso. `poll_texture_tier_job`
    /// saca el job de `texture_tier_job` mientras lo procesa, así que el refresh
    /// diferido no puede consultarlo ahí: esta copia dura lo que dura el job.
    pub texture_tier_models: HashSet<String>,
    /// Generación del job; al cambiar de tier se invalida el anterior.
    pub texture_tier_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// Assets de animación 3D por ruta de archivo (parseo aparte de mesh_3d).
    pub model_assets: std::collections::HashMap<String, Arc<ModelAsset>>,
    pub model_animation_bindings: std::collections::HashMap<u32, ModelAnimationBinding>,
    /// Estado de retarget humanoid por entidad: lista acumulada de
    /// (clip, clave durable del modelo origen) enviada por el editor más
    /// una posible fuente model-wide. Vive en sesión además del
    /// binding: el restore la registra antes de que el binding exista
    /// (swap diferido del jugador) y `finish_model_animation_binding` la
    /// recoge al cerrar el binding.
    pub retarget_source_by_entity:
        std::collections::HashMap<u32, crate::engine3d::config_3d::model_animation::EntityRetarget>,
    /// Async CPU loads of retarget source assets (restore without a live
    /// source entity): worker → engine channel and in-flight keys.
    pub retarget_source_load_tx: std::sync::mpsc::Sender<
        crate::engine3d::config_3d::model_animation::RetargetSourceLoadResult,
    >,
    pub retarget_source_load_rx: std::sync::mpsc::Receiver<
        crate::engine3d::config_3d::model_animation::RetargetSourceLoadResult,
    >,
    pub retarget_source_loads_inflight: std::collections::HashSet<String>,
    pub active_model_clips: std::collections::HashMap<u32, ActiveModelClip>,
    pub model_clip_defaults: std::collections::HashMap<u32, String>,
    /// Root motion activado por clip (`entidad -> nombre del clip -> enabled`).
    pub root_motion_by_clip:
        std::collections::HashMap<u32, std::collections::HashMap<String, bool>>,
    pub skinned_gpu_meshes: Vec<GpuSkinnedMeshEntry>,
    /// Entidades con la pose bind ya subida a `skinned_gpu_meshes`. Evita recalcular
    /// toda la paleta de joints cada frame cuando no hay clip ni física de huesos.
    pub bind_pose_uploaded: std::collections::HashSet<u32>,
    /// Scene piece animation clips (doors, lids, drawers...).
    pub piece_clips: Vec<crate::engine3d::config_3d::piece_animation::PieceAnimationClip>,
    /// Active piece clip playback (preview timeline or play mode).
    pub piece_playbacks: std::collections::HashMap<
        String,
        crate::engine3d::config_3d::piece_animation::PieceClipPlayback,
    >,
    /// Transforms saved before an editor timeline preview so stopping restores them.
    pub piece_preview_snapshot: Option<
        std::collections::HashMap<
            EntityId,
            crate::engine3d::config_3d::piece_animation::SavedPieceTransform,
        >,
    >,
    /// Background `.glb` export (one at a time; joined on scene change/shutdown).
    pub(crate) glb_export: crate::engine3d::export::ExportJob,
    /// Background boolean fusion (one at a time; joined on scene/play/shutdown).
    pub(crate) fuse_job: crate::engine3d::merge::FuseJob,
    /// Background boolean cut (one at a time; joined on scene/play/shutdown).
    pub(crate) cut_job: crate::engine3d::config_3d::cut::CutJob,
    /// Kept last: fields drop in declaration order, so the native window must
    /// outlive every Vulkan object that may touch its surface/device.
    pub window: Arc<Window>,
}

/// Resolución realmente subida: si el array de bloques no pudo crearse y la capa
/// cayó al array estándar, se registra 1K para reintentar en otro cambio de tier.
fn uploaded_effective_side(layer: u32, desired: u32) -> u32 {
    use crate::engine3d::texture::{TextureArray, layer_block_array_slot};
    if desired > TextureArray::TEXTURE_SIZE && layer_block_array_slot(layer).is_none() {
        TextureArray::TEXTURE_SIZE
    } else {
        desired
    }
}

impl State {
    pub fn is_entity_name_taken(&self, name: &str, except_id: Option<u32>) -> bool {
        let target = name.trim().to_lowercase();
        if target.is_empty() {
            return false;
        }

        self.world.query::<NameComponent>().any(|(id, c)| {
            if except_id == Some(id) {
                return false;
            }
            c.name.trim().eq_ignore_ascii_case(&target)
        })
    }

    pub fn next_numbered_entity_name(&self, base: &str) -> String {
        let names = self
            .world
            .query::<NameComponent>()
            .map(|(_, c)| c.name.clone());
        rai_engine_core::editor_defaults::next_numbered_entity_label(base, names)
    }

    pub fn resolve_entity_display_name(&self, requested: &str, default_base: &str) -> String {
        let names = self
            .world
            .query::<NameComponent>()
            .map(|(_, c)| c.name.clone());
        rai_engine_core::editor_defaults::resolve_entity_display_name(
            requested,
            default_base,
            names,
        )
    }

    /// Activa o desactiva V-Sync reconfigurando el swapchain de Ash.
    pub fn set_vsync(&mut self, enabled: bool) {
        self.vsync_enabled = enabled;
        self.script_engine.sync_vsync_readback(enabled);
        // En el editor el swapchain es de la ventana compartida: no se recrea aquí.
        if self.embedded {
            return;
        }
        if let Err(e) = self.vulkan.set_vsync(enabled) {
            log::warn!("[vsync] no se pudo reconfigurar el swapchain: {e}");
        } else {
            log::info!(
                "[vsync] V-Sync {}",
                if enabled { "activado" } else { "desactivado" }
            );
        }
    }

    /// Activa o desactiva TAA (sombra + escena) y opcionalmente ajusta blend/jitter.
    pub fn set_taa(&mut self, enabled: bool, blend: Option<f32>, jitter_scale: Option<f32>) {
        if let Some(blend) = blend {
            self.taa_blend = blend.clamp(0.0, 1.0);
        }
        if let Some(jitter_scale) = jitter_scale {
            self.taa_jitter_scale = jitter_scale.clamp(0.0, 2.0);
        }
        self.taa_enabled = enabled;
        self.script_engine.sync_taa_readback(enabled);
        log::info!(
            "[taa] TAA: enabled={enabled}, blend={:.2}, jitter={:.2}",
            self.taa_blend,
            self.taa_jitter_scale
        );
    }
}
