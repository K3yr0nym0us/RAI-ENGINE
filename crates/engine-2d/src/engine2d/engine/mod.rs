use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use glam::Vec3 as GlamVec3;
use winit::{dpi::PhysicalSize, window::Window};

#[path = "../save_snapshot.rs"]
pub mod save_snapshot;

pub mod animation_play_state;
pub mod animations;
pub mod audio;
pub mod commands;
pub mod editor_scenes;
pub mod entity_restore;
pub mod import_scene;
pub mod init;
pub mod load_proyect;
pub mod render;
pub mod render_helpers;
pub mod scene_scripts;
pub mod scripts;
mod texture_purge;
pub mod tick;
pub mod types;
pub mod undo_entity;
pub mod undo_history;
pub mod vulkan_render;

use audio::AudioSlot;
#[allow(unused_imports)]
pub use audio::{AudioCmd, DecodedAudio};
#[allow(unused_imports)]
pub use render_helpers::is_visible_2d;
pub use types::{ActiveAnimation, AnimTextureCacheEntry, AnimationState};
pub use types::{EntityTransformSnapshot, PendingSlide, UndoAction};

use crate::engine2d::config_2d::ActiveTool;
use crate::engine2d::config_2d::GridConfig;

use crate::engine2d::config_2d::Camera2D;
use crate::engine2d::config_2d::PhysicsWorld2D;
use crate::engine2d::config_compat::Camera;
use crate::engine2d::ecs::{NameComponent, Transform, World};
use crate::engine2d::entity_save_meta::EntitySaveRegistry;
use crate::engine2d::gizmo::GizmoBuffer;
use crate::engine2d::ipc::{EngineCommand, EngineCommandCommon, EngineEvent, send_event};
use crate::engine2d::mesh::Mesh;
use crate::engine2d::scripting::{EntitySnapshot, ScriptEngine};
use crate::i18n::I18nRuntime;

use crate::engine2d::ecs::EntityId;

pub struct State {
    pub size: PhysicalSize<u32>,
    /// El motor se hospeda en el editor (swapchain compartido): ignora resize/bounds.
    pub embedded: bool,
    /// Color de fondo en 0..=1 (r, g, b, a).
    pub clear_color: [f32; 4],
    /// Contexto Ash del 2D: swapchain, escena fuera de pantalla y todos los pipelines. En `Arc`
    /// porque `resize()` y `render()` comparten los mismos objetivos.
    pub vulkan2d: Arc<crate::engine2d::vulkan::Vulkan2d>,
    /// Atlas de texturas: una sola imagen GPU 4096×4096 que empaca todos los sprites.
    pub atlas: crate::engine2d::texture::TextureAtlas,
    /// UV rects de cada textura en el atlas, indexados por `MeshComponent.tex_idx`.
    pub uv_rects: Vec<[f32; 4]>,
    /// UV del pixel blanco 1×1 en (0,0) del atlas — fallback cuando tex_idx es inválido.
    pub fallback_uv: [f32; 4],
    /// Caché de texturas estáticas PNG: path → UV rect en el atlas.
    pub static_tex_cache: std::collections::HashMap<String, [f32; 4]>,
    /// Índice en `meshes[]` del quad unitario canónico (1×1 en origen).
    /// Todos los sprites 2D apuntan a este mesh; sus texturas individuales
    /// se almacenan en `textures[]` indexadas por `MeshComponent.tex_idx`.
    pub canonical_quad_idx: usize,
    // Cámara
    pub camera: Camera,
    /// Cámara 2D ortográfica activa cuando se carga una escena 2D.
    /// Si es `None`, se usa la cámara base del editor.
    pub camera_2d: Option<Camera2D>,
    // Escena y mallas
    pub meshes: Vec<Mesh>,
    pub world: World,
    // Tiempo
    pub last_frame: Instant,
    pub delta_time: f32,
    // Física
    pub physics_2d: PhysicsWorld2D,
    // Selección
    pub selected_entity: Option<EntityId>,
    pub selected_entities: Vec<EntityId>,
    pub hovered_entity: Option<EntityId>,
    pub hovered_gizmo_axis: Option<usize>,
    pub active_gizmo_axis: Option<usize>,
    // Spatial partitioning para picking/queries
    pub spatial_grid: crate::engine2d::spatial::SpatialGrid,
    // Escenario 2D: lista de entidades ECS que actúan como fondos PNG.
    pub scenario_entities: Vec<EntityId>,
    // Personajes 2D: lista de entidades ECS que actúan como sprites de personaje.
    pub character_entities: Vec<EntityId>,
    /// Entidad jugador real de la escena 2D (contrato first-class, análogo a 3D).
    pub player_entity: Option<EntityId>,
    // Plantillas de proyectil 2D.
    pub projectile_entities: Vec<EntityId>,
    pub entity_projectile_config: std::collections::HashMap<
        EntityId,
        crate::engine2d::config_2d::projectiles::ProjectileConfig,
    >,
    /// Dureza de gameplay por entidad (0 = proyectiles la ignoran).
    pub entity_hardness: HashMap<EntityId, u32>,
    pub active_projectiles: Vec<crate::engine2d::config_2d::projectiles::ActiveProjectile>,
    // Fondo del mundo 2D: entidad especial no seleccionable que cubre todo el área.
    pub background_entity: Option<EntityId>,
    pub background_path: Option<String>,
    // Grid 2D: cuadrícula y límites del mundo.
    pub grid_config: GridConfig,
    /// Estado de la tecla Ctrl. El motor también consulta el estado real del
    /// sistema (`query_ctrl_held_os`), porque el viewport puede no recibir los
    /// eventos de teclado.
    pub ctrl_held: bool,
    pub shift_held: bool,
    /// Herramienta de dibujo activa en modo 2D.
    pub active_tool: ActiveTool,
    /// Entidad fantasma para previsualizar el blueprint a colocar (Quick Build mode).
    pub quick_build_ghost_id: Option<EntityId>,
    /// Ruta de asset de la blueprint activa en Quick Build (para snap por igualdad de blueprint).
    pub quick_build_preview_path: Option<String>,
    /// Tipo de blueprint activa en Quick Build ("scenario" | "character").
    pub quick_build_preview_kind: Option<String>,
    /// Escala base de la blueprint activa (sin ajuste dinámico por Ctrl).
    pub quick_build_preview_scale: Option<[f32; 3]>,
    /// true = modo juego (simulación), false = modo editor.
    pub preview_playing: bool,
    /// Última posición del cursor en píxeles durante play (para aim en scripts de control).
    pub play_mouse_px: Option<(f32, f32)>,
    /// Edición de UI del jugador (cuadrícula de trabajo NDC).
    pub player_ui_edit_active: bool,
    /// HUD egui compartido (mismo pase que 3D). `None` hasta el primer frame con HUD visible.
    pub egui_hud: Option<rai_engine_player_ui::egui_hud::EguiHud>,
    /// Si el renderer egui del HUD no pudo crearse, no reintentar cada frame.
    pub egui_hud_unavailable: bool,
    /// Input/estado del pase egui del HUD.
    pub egui_hud_input: rai_engine_player_ui::egui_hud::EguiHudInput,
    pub ui_work_grid_buffer: GizmoBuffer,
    pub player_ui_edit_scope: Option<String>,
    pub player_ui_edit_screen_id: Option<String>,
    pub player_ui_active_player_screen_id: Option<String>,
    pub player_ui_player_screen_names: HashMap<String, String>,
    /// Catálogo de pantallas UI Menu en play (id → nombre/script/tecla).
    pub player_ui_menu_screen_names: HashMap<String, String>,
    pub player_ui_menu_screen_scripts: HashMap<String, String>,
    pub player_ui_menu_screen_open_keys: HashMap<String, String>,
    /// Habilitación por pantalla de menú (Inventory deshabilitada no abre).
    pub player_ui_menu_screen_enabled: HashMap<String, bool>,
    /// Pantalla de menú abierta en play (`menu:{id}` es su clave de elementos).
    pub player_ui_active_menu_screen_id: Option<String>,
    pub player_ui_menu_focused_id: Option<u32>,
    pub player_ui_menu_pressed_id: Option<u32>,
    pub game_menu: rai_engine_core::player_ui::game_menu::GameMenu,
    /// Where every entity stood when play began, for "Restart level".
    pub(crate) play_start: Vec<(EntityId, crate::engine2d::ecs::Transform)>,
    /// Text input común enfocado en play.
    pub player_ui_focused_text_input_id: Option<u32>,
    pub player_ui_text_boxes:
        HashMap<String, Vec<crate::engine2d::config_2d::player_ui::PlayerUiTextBox>>,
    pub player_ui_buttons:
        HashMap<String, Vec<crate::engine2d::config_2d::player_ui::PlayerUiButton>>,
    pub player_ui_images:
        HashMap<String, Vec<crate::engine2d::config_2d::player_ui::PlayerUiImage>>,
    pub player_ui_objects:
        HashMap<String, Vec<crate::engine2d::config_2d::player_ui::PlayerUiObject>>,
    pub player_ui_text_inputs:
        HashMap<String, Vec<crate::engine2d::config_2d::player_ui::PlayerUiTextInput>>,
    pub player_ui_ranges:
        HashMap<String, Vec<crate::engine2d::config_2d::player_ui::PlayerUiRange>>,
    pub player_ui_selects:
        HashMap<String, Vec<crate::engine2d::config_2d::player_ui::PlayerUiSelect>>,
    pub player_ui_radios:
        HashMap<String, Vec<crate::engine2d::config_2d::player_ui::PlayerUiRadioGroup>>,
    pub ui_scopes: rai_engine_core::player_ui::scope::UiScopes,
    pub player_ui_life_bars:
        HashMap<String, Vec<crate::engine2d::config_2d::player_ui::PlayerUiLifeBar>>,
    /// Global player life; the HUD life bars only display it.
    pub player_life: rai_engine_core::player_ui::PlayerLife,
    /// Guardia anti-recursión del callback `on_life_change`; transitorio.
    pub player_ui_life_callback_active: bool,
    pub player_ui_object_draw:
        Option<crate::engine2d::config_2d::player_ui::object::PlayerUiObjectDrawSession>,
    pub player_ui_object_draw_overlay: GizmoBuffer,
    pub player_ui_text_next_id: u32,
    /// HUD changes made by scripts during play.
    pub script_hud: rai_engine_core::player_ui::script_hud::ScriptHud,
    pub player_ui_text_overlay_buffer: GizmoBuffer,
    pub player_ui_text_atlas: crate::engine2d::screen_hud_image::ScreenHudAtlas,
    pub player_ui_hud_texture_cache:
        HashMap<String, crate::engine2d::screen_hud_image::ScreenHudPackedImage>,
    /// Glifos de texto HUD empaquetados por clave (texto+estilo+tamaño).
    pub player_ui_text_cache:
        HashMap<String, crate::engine2d::screen_hud_image::ScreenHudPackedImage>,
    pub player_ui_glyph_instances: Vec<crate::engine2d::mesh::InstanceData>,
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
    pub player_ui_text_caret: usize,
    pub player_ui_caret_blink_epoch: Instant,
    /// Reloj de animaciones HUD: se reinicia al entrar en play/edición y
    /// al cambiar props de animación (ver `player_ui::animation` en core).
    pub player_ui_animation_epoch: Instant,
    /// Estados runtime de animación entrada/salida por elemento HUD.
    pub player_ui_anim_states: rai_engine_core::player_ui::HudAnimationStates,
    /// Último instante en que se avanzaron las animaciones HUD (dt por frame).
    pub player_ui_anim_last_tick: Instant,
    /// Elementos GUI en espera de eliminar cuando acabe su animación de salida.
    pub player_ui_pending_remove:
        std::collections::HashSet<rai_engine_core::player_ui::HudAnimationKey>,
    /// Preview puntual de animación entrada/salida en modo edición HUD.
    pub player_ui_edit_preview: Option<rai_engine_core::player_ui::HudEditAnimationPreview>,
    pub player_ui_caret_buffer: GizmoBuffer,
    pub player_ui_text_drag: Option<crate::engine2d::config_2d::player_ui::PlayerUiTextDrag>,
    pub player_ui_last_text_click: Option<(u32, Instant)>,
    pub hud_quad_mesh: Mesh,
    /// Demo objects of a new project, never saved.
    pub template_content: rai_engine_core::template_content::TemplateContent,
    pub hud_image_store: HashMap<String, crate::engine2d::hud_image_asset::HudImageAssetMeta>,
    /// Muestra los colliders overlay incluso en modo juego (debug toggle).
    pub debug_mode: bool,
    /// V-Sync activado en el swapchain.
    pub vsync_enabled: bool,
    /// Buffer de overlay de la herramienta activa (cruces + líneas de construcción).
    pub tool_overlay_buffer: GizmoBuffer,
    /// Runtime de catálogos, idioma activo, formato y shaping de texto.
    pub i18n: I18nRuntime,
    /// Controla visibilidad del aviso textual de snap (solo editor 2D).
    pub show_snap_hint: bool,
    /// Entidades creadas por herramientas de dibujo (colisionadores).
    pub collider_entities: Vec<EntityId>,
    /// Entidades creadas por herramientas de dibujo (áreas de ejecución).
    pub execution_area_entities: Vec<EntityId>,
    /// Pares activos (trigger, actor) detectados en el frame anterior.
    pub execution_overlaps: HashSet<(EntityId, EntityId)>,
    /// Transforms originales guardados antes de aplicar un frame de animación
    /// (posición, escala). Se restauran con RestoreAnimationFrame.
    pub anim_saved_transforms: std::collections::HashMap<u32, (GlamVec3, GlamVec3)>,
    /// Offset visual acumulado por pivot de animación: entidades con física
    /// mantienen t.position = body position; este offset se suma al renderizar.
    pub visual_offsets: std::collections::HashMap<u32, GlamVec3>,
    /// Estado del modo edición de pivot: (entity_id, frame_path, img_w, img_h).
    /// Cuando es Some, el siguiente click izquierdo en el viewport calcula el pivot.
    pub pivot_edit_mode: Option<(u32, String, u32, u32)>,
    /// Modo visualización del área lógica: Some(entity_id) cuando el overlay naranja está activo.
    pub logical_area_mode: Option<u32>,
    /// Canal para enviar comandos de audio al thread dedicado.
    /// El thread de audio vive independiente del render thread para que
    /// la creaci\u00f3n/destrucci\u00f3n de Sinks de rodio (que puede bloquear en ALSA/PulseAudio)
    /// nunca detenga el render loop ni cause drift en el timing de animaciones.
    pub audio_slot: Option<AudioSlot>,
    /// Caché de texturas GPU para frames de animación, indexada por ruta absoluta.
    /// Almacena (uv_rect_en_atlas, img_width, img_height) para evitar recargar de disco.
    /// Se limpia al cambiar de escena.
    pub anim_texture_cache: std::collections::HashMap<String, AnimTextureCacheEntry>,
    /// Overrides de UV rect para animaciones activas: tex_idx → uv_rect en el atlas.
    /// play_animation_frame escribe aquí; restore_animation_frame borra la entrada;
    /// el render loop lo lee con prioridad sobre uv_rects[].
    pub anim_overrides: std::collections::HashMap<usize, [f32; 4]>,
    /// Animaciones guardadas: entity_id → (name → AnimationState).
    /// Permite almacenar TODAS las animaciones de una entidad y reproducir
    /// cualquiera por nombre sin reenviar datos desde el frontend.
    pub animations: HashMap<u32, HashMap<String, AnimationState>>,
    /// Animación actualmente en reproducción: entity_id → ActiveAnimation.
    pub active_animations: HashMap<u32, ActiveAnimation>,
    /// Nombre de animación predeterminada por entidad.
    pub default_animation_by_entity: HashMap<u32, String>,
    /// Override de flip horizontal por entidad para el playback actual.
    /// Reservado para forzados internos del motor; por defecto el flip se resuelve automáticamente.
    pub anim_flip_overrides: HashMap<u32, bool>,
    /// Dirección actual de mirada por entidad (true = derecha, false = izquierda).
    /// Se actualiza automáticamente con movimiento horizontal en scripts.
    pub entity_facing_right: HashMap<u32, bool>,
    /// Sistema de scripting Rhai. Contiene la VM y los scripts adjuntos a entidades.
    pub script_engine: ScriptEngine,
    /// Snapshots de play reutilizados entre ticks (B9).
    pub script_snapshots: HashMap<u32, EntitySnapshot>,
    /// Nombres de clip cacheados por entidad; el `Arc` se reusa si las keys no cambian.
    pub script_anim_names: HashMap<u32, Arc<[String]>>,
    /// Mapa de bindings de control runtime. El frontend solo sincroniza esta
    /// configuración; el motor resuelve y ejecuta los scripts al detectar input.
    pub control_bindings_by_entity: HashMap<u32, crate::engine2d::ipc::ControlBindingsData>,
    /// Keys that went down since the last frame, for `engine.key_pressed`.
    pub script_pressed_keys: Vec<String>,
    /// Almacén de sprites cargados (PNGs) para reutilización en el editor.
    /// No se renderizan directamente; actúan como biblioteca de imágenes.
    /// id -> (path, name, width, height)
    pub sprite_store: HashMap<String, (String, String, u32, u32)>,
    /// Almacén de sonidos registrados para reutilización en el editor.
    /// path → name; la reproducción se hace directamente con play_audio.
    pub sound_store: HashMap<String, (String, String)>, // id → (path, name)
    /// Almacén de fuentes registradas para reutilización en el editor.
    pub font_store: rai_engine_core::resource_id::AssetStore,
    /// Almacén de fondos registrados para reutilización en el editor.
    pub background_store: rai_engine_core::resource_id::AssetStore,
    /// Historial simple para deshacer cambios del editor.
    pub undo_stack: undo_history::UndoStack,
    /// Historial para rehacer (Ctrl+Y). Se limpia al registrar una acción nueva.
    pub redo_stack: undo_history::UndoStack,
    /// Evita registrar nuevas entradas de undo mientras se está aplicando una.
    pub is_applying_undo: bool,
    // ── Debug metrics ────────────────────────────────────────────────────────
    process_metrics_sampler: rai_engine_core::process_metrics::ProcessMetricsSampler,
    metrics_last_emit: Instant,
    metrics_frame_count: u32,
    /// Entidades ya avisadas por un transform NaN/Inf (se limpia al corregirse).
    invalid_transform_warned: HashSet<EntityId>,
    last_draw_calls: u32,
    /// FPS suavizados en caliente para el overlay del editor (sin esperar al evento 1 Hz).
    live_fps: f32,
    autosave_enabled: bool,
    autosave_last_tick: Instant,
    /// Límite de FPS del bucle (sincronizado con `set_target_fps`). `0` = «Sin límite»
    /// visual, acotado internamente al refresco del monitor.
    pub target_fps: u64,
    /// Bloqueo persistente de input horizontal para `on_keep`.
    /// Mientras exista, la misma dirección no vuelve a ejecutar el callback de control.
    pub blocked_on_keep_horizontal: HashMap<u32, f32>,
    /// Deslizamientos suaves en curso iniciados desde `on_press`.
    /// Cada frame, la entidad avanza hacia su destino a la velocidad indicada
    /// usando el shape-cast kinematic (colisiones incluidas).
    pub pending_slides: HashMap<u32, PendingSlide>,
    pub save_registry: EntitySaveRegistry,
    /// Suprime logs de plantilla/setup durante `import_scene` (carga de proyecto o cambio de escena).
    pub suppress_scene_setup_logs: bool,
    pub editor_scenes: editor_scenes::EditorSceneStore,
    /// Kept last: fields drop in declaration order, so the native window must
    /// outlive `vulkan2d`, the atlas and every other GPU/render resource.
    pub window: Arc<Window>,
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

    // ── Accesores ─────────────────────────────────────────────────────────────

    pub fn window(&self) -> &Arc<Window> {
        &self.window
    }
    pub fn size(&self) -> PhysicalSize<u32> {
        self.size
    }
    pub fn is_preview_playing(&self) -> bool {
        self.preview_playing
    }

    /// Sincroniza el body 2D con una mutacion externa del `Transform`.
    /// No reemplaza el movimiento de gameplay: ese debe pasar por
    /// `move_physics_entity()` o por las rutas kinematic del runtime.
    pub fn sync_physics_2d_body_from_transform(&mut self, id: u32) {
        let Some((x, y)) = self
            .world
            .get::<Transform>(id)
            .map(|t| (t.position.x, t.position.y))
        else {
            return;
        };
        self.physics_2d.sync_body_from_transform(id, x, y);
    }

    /// Variante directa para los casos donde ya se conocen las coordenadas.
    pub fn sync_physics_2d_body_from_xy(&mut self, id: u32, x: f32, y: f32) {
        self.physics_2d.sync_body_from_transform(id, x, y);
    }

    pub fn push_undo_transform(
        &mut self,
        id: u32,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    ) {
        if !self.is_applying_undo {
            self.redo_stack.clear();
        }
        self.undo_stack.push(UndoAction::RestoreTransform {
            id,
            position,
            rotation,
            scale,
        });
        self.sync_editor_scenes_undo_dirty_to_renderer();
    }

    pub fn push_undo_transforms(&mut self, items: Vec<EntityTransformSnapshot>) {
        if items.is_empty() {
            return;
        }
        if !self.is_applying_undo {
            self.redo_stack.clear();
        }
        self.undo_stack
            .push(UndoAction::RestoreTransforms { items });
        self.sync_editor_scenes_undo_dirty_to_renderer();
    }

    pub fn apply_undo(&mut self) {
        let Some((action, before, after)) = self.undo_stack.pop_with_boundary() else {
            return;
        };
        self.is_applying_undo = true;
        self.redo_stack.set_replay(before, after);
        match action {
            UndoAction::RestoreTransform {
                id,
                position,
                rotation,
                scale,
            } => {
                if let Some(t) = self.world.get::<Transform>(id) {
                    self.redo_stack.push(UndoAction::RestoreTransform {
                        id,
                        position: t.position.to_array(),
                        rotation: [t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w],
                        scale: t.scale.to_array(),
                    });
                }
                self.handle_command(EngineCommand::Common(EngineCommandCommon::SetTransform {
                    id,
                    position: Some(position),
                    rotation: Some(rotation),
                    scale: Some(scale),
                    track_undo: Some(false),
                    position_axis: None,
                    scale_axis: None,
                    body_rotation_only: None,
                    rotation_euler_delta: None,
                    rotation_euler_degrees: None,
                }));
            }
            UndoAction::RestoreTransforms { items } => {
                let mut redo_items: Vec<EntityTransformSnapshot> = Vec::new();
                for (id, _, _, _) in &items {
                    if let Some(t) = self.world.get::<Transform>(*id) {
                        redo_items.push((
                            *id,
                            t.position.to_array(),
                            [t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w],
                            t.scale.to_array(),
                        ));
                    }
                }
                if !redo_items.is_empty() {
                    self.redo_stack
                        .push(UndoAction::RestoreTransforms { items: redo_items });
                }
                for (id, position, rotation, scale) in items {
                    self.handle_command(EngineCommand::Common(EngineCommandCommon::SetTransform {
                        id,
                        position: Some(position),
                        rotation: Some(rotation),
                        scale: Some(scale),
                        track_undo: Some(false),
                        position_axis: None,
                        scale_axis: None,
                        body_rotation_only: None,
                        rotation_euler_delta: None,
                        rotation_euler_degrees: None,
                    }));
                }
            }
            UndoAction::RemoveEntity { snapshot } => {
                let id = snapshot.id;
                self.handle_command(EngineCommand::Common(EngineCommandCommon::RemoveEntity {
                    id,
                }));
                self.redo_stack.push(UndoAction::RestoreEntity { snapshot });
            }
            UndoAction::RestoreEntity { snapshot } => {
                self.restore_entity_from_undo_snapshot(&snapshot);
                self.redo_stack.push(UndoAction::RemoveEntity { snapshot });
            }
            UndoAction::UiCopy { copy } => {
                let inverse = self.toggle_ui_copy(*copy);
                self.redo_stack.push(UndoAction::UiCopy {
                    copy: Box::new(inverse),
                });
            }
            UndoAction::RestorePlayerUiHud { snapshot } => {
                if let Some(current) =
                    self.capture_player_ui_hud_undo_snapshot_with_key(&snapshot.key)
                {
                    self.redo_stack.push(UndoAction::RestorePlayerUiHud {
                        snapshot: Box::new(current),
                    });
                }
                self.restore_player_ui_hud_undo_snapshot(*snapshot);
            }
        }
        self.redo_stack.clear_replay();
        self.is_applying_undo = false;
        self.sync_editor_scenes_undo_dirty_to_renderer();
    }

    pub fn apply_redo(&mut self) {
        let Some((action, before, after)) = self.redo_stack.pop_with_boundary() else {
            return;
        };
        self.is_applying_undo = true;
        self.undo_stack.set_current(after);
        self.undo_stack.set_replay(before, after);
        match action {
            UndoAction::RestoreTransform {
                id,
                position,
                rotation,
                scale,
            } => {
                if let Some(t) = self.world.get::<Transform>(id) {
                    self.undo_stack.push(UndoAction::RestoreTransform {
                        id,
                        position: t.position.to_array(),
                        rotation: [t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w],
                        scale: t.scale.to_array(),
                    });
                }
                self.handle_command(EngineCommand::Common(EngineCommandCommon::SetTransform {
                    id,
                    position: Some(position),
                    rotation: Some(rotation),
                    scale: Some(scale),
                    track_undo: Some(false),
                    position_axis: None,
                    scale_axis: None,
                    body_rotation_only: None,
                    rotation_euler_delta: None,
                    rotation_euler_degrees: None,
                }));
            }
            UndoAction::RestoreTransforms { items } => {
                let mut undo_items: Vec<EntityTransformSnapshot> = Vec::new();
                for (id, _, _, _) in &items {
                    if let Some(t) = self.world.get::<Transform>(*id) {
                        undo_items.push((
                            *id,
                            t.position.to_array(),
                            [t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w],
                            t.scale.to_array(),
                        ));
                    }
                }
                if !undo_items.is_empty() {
                    self.undo_stack
                        .push(UndoAction::RestoreTransforms { items: undo_items });
                }
                for (id, position, rotation, scale) in items {
                    self.handle_command(EngineCommand::Common(EngineCommandCommon::SetTransform {
                        id,
                        position: Some(position),
                        rotation: Some(rotation),
                        scale: Some(scale),
                        track_undo: Some(false),
                        position_axis: None,
                        scale_axis: None,
                        body_rotation_only: None,
                        rotation_euler_delta: None,
                        rotation_euler_degrees: None,
                    }));
                }
            }
            UndoAction::RestoreEntity { snapshot } => {
                self.restore_entity_from_undo_snapshot(&snapshot);
                self.undo_stack.push(UndoAction::RemoveEntity { snapshot });
            }
            UndoAction::RemoveEntity { snapshot } => {
                let id = snapshot.id;
                self.handle_command(EngineCommand::Common(EngineCommandCommon::RemoveEntity {
                    id,
                }));
                self.undo_stack.push(UndoAction::RestoreEntity { snapshot });
            }
            UndoAction::UiCopy { copy } => {
                let inverse = self.toggle_ui_copy(*copy);
                self.undo_stack.push(UndoAction::UiCopy {
                    copy: Box::new(inverse),
                });
            }
            UndoAction::RestorePlayerUiHud { snapshot } => {
                if let Some(current) =
                    self.capture_player_ui_hud_undo_snapshot_with_key(&snapshot.key)
                {
                    self.undo_stack.push(UndoAction::RestorePlayerUiHud {
                        snapshot: Box::new(current),
                    });
                }
                self.restore_player_ui_hud_undo_snapshot(*snapshot);
            }
        }
        self.undo_stack.clear_replay();
        self.is_applying_undo = false;
        self.sync_editor_scenes_undo_dirty_to_renderer();
    }

    // ── Resize ───────────────────────────────────────────────────────────────

    pub fn resize(&mut self, new_size: PhysicalSize<u32>) {
        if new_size.width == 0 || new_size.height == 0 {
            return;
        }
        // En el editor el tamaño lo fija `set_viewport_size`; no tocar el swapchain compartido.
        if self.embedded {
            return;
        }
        self.size = new_size;
        if let Err(error) = self.vulkan2d.resize(new_size.width, new_size.height) {
            log::warn!("[2d-vulkan] no se pudo recrear el swapchain: {error}");
        }
        if self.player_ui_edit_active {
            self.rebuild_player_ui_screen_grid();
        }
        // The render-time Y transform reads the new size, so a live
        // rebuild shows the preserved layout on the very next frame.
        if !self.player_ui_render_screen_layers().is_empty() {
            self.rebuild_player_ui_overlay_live();
        }
    }

    /// Fija el tamaño lógico del viewport sin tocar el swapchain.
    ///
    /// Lo usa el editor: el swapchain es de la ventana completa y la escena 2D se dibuja
    /// en un sub-rectángulo, así que solo hay que redimensionar el scene target.
    pub fn set_viewport_size(&mut self, new_size: PhysicalSize<u32>) {
        if new_size.width == 0 || new_size.height == 0 || self.size == new_size {
            return;
        }
        self.size = new_size;
        if let Err(error) = self.vulkan2d.resize_scene(new_size.width, new_size.height) {
            log::warn!("[2d-vulkan] no se pudo recrear el scene target: {error}");
        }
        if self.player_ui_edit_active {
            self.rebuild_player_ui_screen_grid();
        }
        // Embedded preview resized: same render-time transform as standalone.
        if !self.player_ui_render_screen_layers().is_empty() {
            self.rebuild_player_ui_overlay_live();
        }
    }

    /// Activa o desactiva V-Sync recreando el swapchain con el present mode adecuado.
    pub fn set_vsync(&mut self, enabled: bool) {
        self.vsync_enabled = enabled;
        // En el editor el swapchain es de la ventana compartida: no se recrea aquí.
        if self.embedded {
            return;
        }
        if let Err(error) = self.vulkan2d.set_vsync(enabled) {
            log::warn!("[vsync] no se pudo recrear el swapchain: {error}");
        }
        log::info!(
            "[vsync] V-Sync {}",
            if enabled { "activado" } else { "desactivado" }
        );
    }

    /// La cuadrícula se calcula por frame desde `grid_config` en `render_vulkan`; no hay buffer
    /// que reconstruir. Se mantiene el punto de entrada para los comandos del editor.
    pub fn rebuild_grid(&mut self) {}

    /// Notifica al State qué eje del gizmo está siendo arrastrado (None = sin drag).
    pub fn set_active_gizmo_axis(&mut self, axis: Option<usize>) {
        self.active_gizmo_axis = axis;
    }

    /// Muestra/oculta el aviso textual de snap a cuadrícula en el viewport 2D.
    pub fn set_snap_hint_visible(&mut self, visible: bool) {
        if self.show_snap_hint == visible {
            return;
        }
        self.show_snap_hint = visible;
        send_event(&EngineEvent::SnapHintChanged { visible });
    }

    /// Centro de selección para gizmo/grupo. Si no hay grupo, usa selected_entity.
    pub fn selection_center(&self) -> Option<glam::Vec3> {
        if !self.selected_entities.is_empty() {
            let mut sum = glam::Vec3::ZERO;
            let mut count = 0usize;
            for &id in &self.selected_entities {
                if let Some(t) = self.world.get::<Transform>(id) {
                    sum += t.position;
                    count += 1;
                }
            }
            if count > 0 {
                return Some(sum / count as f32);
            }
        }
        self.selected_entity
            .and_then(|id| self.world.get::<Transform>(id).map(|t| t.position))
    }

    pub fn selection_max_extent_2d(&self) -> Option<f32> {
        let ids: Vec<u32> = if !self.selected_entities.is_empty() {
            self.selected_entities.clone()
        } else {
            self.selected_entity.into_iter().collect()
        };
        if ids.is_empty() {
            return None;
        }
        let mut max_extent = 0.0f32;
        for id in ids {
            let t = self.world.get::<Transform>(id)?;
            let extent = t.scale.x.abs().max(t.scale.y.abs());
            max_extent = max_extent.max(extent);
        }
        Some(max_extent.max(1e-4))
    }

    pub fn transform_gizmo_world_scale_2d(&self) -> Option<f32> {
        let cam = self.camera_2d.as_ref()?;
        let _ = self.selection_center()?;
        let screen = rai_engine_core::gizmo::world_scale_ortho_2d(cam.half_h, self.size.height);
        Some(rai_engine_core::gizmo::clamp_scale_for_selection(
            screen,
            self.selection_max_extent_2d(),
        ))
    }
}
