use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use rai_engine_core::backend_policy::GpuInitError;
use winit::dpi::PhysicalSize;
use winit::window::Window;

use crate::engine2d::config_2d::{ActiveTool, GridConfig, PhysicsWorld2D};
use crate::engine2d::config_compat::Camera;
use crate::engine2d::ecs::{MeshComponent, World};
use crate::engine2d::entity_save_meta::EntitySaveRegistry;
use crate::engine2d::gizmo;
use crate::engine2d::mesh;
use crate::engine2d::scripting::{ScriptEngine, ScriptEngineProfile};
use crate::i18n::I18nRuntime;

use super::State;
use super::audio::start_audio_thread;

impl State {
    /// Inicializa el contexto Vulkan (Ash) y los recursos CPU del motor.
    pub fn new(window: Arc<Window>) -> Result<Self, GpuInitError> {
        let size = window.inner_size();
        let vulkan2d = Arc::new(
            crate::engine2d::vulkan::Vulkan2d::new(window.as_ref()).map_err(|error| {
                GpuInitError {
                    message: error.to_string(),
                }
            })?,
        );
        Self::with_vulkan(window, vulkan2d, size)
    }

    /// Construye el estado sobre un contexto ya creado (el `SharedGpu` del editor).
    pub fn with_vulkan(
        window: Arc<Window>,
        vulkan2d: Arc<crate::engine2d::vulkan::Vulkan2d>,
        size: PhysicalSize<u32>,
    ) -> Result<Self, GpuInitError> {
        // ── Atlas de sprites ──────────────────────────────────────────────────
        let mut atlas = crate::engine2d::texture::TextureAtlas::new(vulkan2d.clone());
        let fallback_uv = crate::engine2d::texture::TextureAtlas::fallback_uv();

        // Checkerboard para el plano de suelo (tex_idx=0).
        // Patrón bakeado 128×128 con tiles de 8px para no depender del tiling con Repeat.
        let checker_pixels = {
            const S: u32 = 128;
            const TILE: u32 = 8;
            let mut px: Vec<u8> = Vec::with_capacity((S * S * 4) as usize);
            for y in 0..S {
                for x in 0..S {
                    let light = (x / TILE + y / TILE).is_multiple_of(2);
                    let (r, g, b): (u8, u8, u8) = if light { (58, 61, 80) } else { (30, 32, 48) };
                    px.extend_from_slice(&[r, g, b, 255]);
                }
            }
            px
        };
        let checker_uv = atlas.pack(&checker_pixels, 128, 128);
        let uv_rects = vec![checker_uv]; // idx 0 = checkerboard (plano de suelo)

        // ── Escenario base del editor 2D ─────────────────────────────────────
        let ground_plane = crate::engine2d::config_compat::mesh::create_ground_plane();
        let meshes = vec![ground_plane];
        let mut world = World::new();
        // Entidad del plano
        let plane_id = world.spawn(Some("Ground"));
        world.insert(
            plane_id,
            MeshComponent {
                mesh_idx: 0,
                tex_idx: 0,
            },
        );
        // Cámara base del editor para estados sin cámara ortográfica inicializada.
        let mut camera = Camera::new();
        camera.target = glam::Vec3::new(0.0, 1.75, 5.0);
        camera.pitch = 0.0;
        camera.yaw = -std::f32::consts::FRAC_PI_2;
        camera.distance = 0.01; // muy cerca — simula la posición del ojo

        // ── Overlays (CPU): el renderer Ash los sube cada frame ───────────────
        let tool_overlay_buffer_init = gizmo::build_from_vertices(&[]);
        let ui_work_grid_buffer = gizmo::build_from_vertices(&[]);
        let player_ui_text_overlay_buffer = gizmo::build_from_vertices(&[]);
        let player_ui_caret_buffer = gizmo::build_from_vertices(&[]);
        let player_ui_object_draw_overlay = gizmo::build_from_vertices(&[]);

        let grid_config = GridConfig::default();

        // ── Atlas HUD de pantalla + quad instanciado ──────────────────────────
        let player_ui_text_atlas =
            crate::engine2d::screen_hud_image::ScreenHudAtlas::new(vulkan2d.clone());
        let hud_quad_mesh = mesh::create_unit_quad_xy();

        // ── Audio: thread dedicado ──────────────────────────────────────────────
        // El thread de audio vive independiente del render thread para que la
        // creación/destrucción de Sinks de rodio (que puede bloquear en ALSA/PulseAudio)
        // nunca detenga el render loop ni cause drift en el timing de animaciones.
        let audio_slot = start_audio_thread();
        let i18n = I18nRuntime::new();
        let script_engine = ScriptEngine::new(ScriptEngineProfile::Engine2d)
            .expect("Error al inicializar el motor de scripting Rhai");
        let i18n_snapshot = i18n.snapshot();
        script_engine.set_i18n(
            i18n_snapshot.catalogs,
            i18n_snapshot.active_language,
            i18n_snapshot.formatting_locale,
        );

        Ok(Self {
            window,
            size,
            embedded: false,
            clear_color: [0.06, 0.06, 0.10, 1.0],
            vulkan2d,
            atlas,
            uv_rects,
            fallback_uv,
            static_tex_cache: std::collections::HashMap::new(),
            canonical_quad_idx: 0,
            camera,
            camera_2d: None, // se activa al recibir SetScene { scene: "2D" }

            meshes,
            world,
            last_frame: Instant::now(),
            delta_time: 0.0,
            physics_2d: PhysicsWorld2D::new(),
            selected_entity: None,
            selected_entities: Vec::new(),
            hovered_entity: None,
            hovered_gizmo_axis: None,
            active_gizmo_axis: None,
            spatial_grid: crate::engine2d::spatial::SpatialGrid::new(),
            scenario_entities: Vec::new(),
            character_entities: Vec::new(),
            player_entity: None,
            projectile_entities: Vec::new(),
            entity_projectile_config: std::collections::HashMap::new(),
            entity_hardness: std::collections::HashMap::new(),
            active_projectiles: Vec::new(),
            background_entity: None,
            background_path: None,
            grid_config,
            ctrl_held: false,
            shift_held: false,
            active_tool: ActiveTool::None,
            quick_build_ghost_id: None,
            quick_build_preview_path: None,
            quick_build_preview_kind: None,
            quick_build_preview_scale: None,
            preview_playing: false,
            play_mouse_px: None,
            player_ui_edit_active: false,
            egui_hud: None,
            egui_hud_unavailable: false,
            egui_hud_input: Default::default(),
            ui_work_grid_buffer,
            player_ui_edit_scope: None,
            player_ui_edit_screen_id: None,
            player_ui_active_player_screen_id: None,
            player_ui_player_screen_names: HashMap::new(),
            player_ui_menu_screen_names: HashMap::new(),
            player_ui_menu_screen_scripts: HashMap::new(),
            player_ui_menu_screen_open_keys: HashMap::new(),
            player_ui_menu_screen_enabled: HashMap::new(),
            player_ui_active_menu_screen_id: None,
            player_ui_menu_focused_id: None,
            player_ui_menu_pressed_id: None,
            player_ui_focused_text_input_id: None,
            player_ui_text_boxes: HashMap::new(),
            player_ui_buttons: HashMap::new(),
            player_ui_images: HashMap::new(),
            player_ui_objects: HashMap::new(),
            player_ui_text_inputs: HashMap::new(),
            player_ui_ranges: HashMap::new(),
            player_ui_selects: HashMap::new(),
            player_ui_radios: HashMap::new(),
            player_ui_life_bars: HashMap::new(),
            ui_scopes: Default::default(),
            player_life: Default::default(),
            player_ui_life_callback_active: false,
            player_ui_object_draw: None,
            player_ui_object_draw_overlay,
            script_hud: Default::default(),
            player_ui_text_next_id: 1,
            player_ui_text_overlay_buffer,
            player_ui_text_atlas,
            player_ui_hud_texture_cache: HashMap::new(),
            player_ui_text_cache: HashMap::new(),
            player_ui_glyph_instances: Vec::new(),
            player_ui_selected_text_id: None,
            game_menu: Default::default(),
            play_start: Vec::new(),
            player_ui_selected_button_id: None,
            player_ui_selected_image_id: None,
            player_ui_selected_object_id: None,
            player_ui_selected_text_input_id: None,
            player_ui_selected_range_id: None,
            player_ui_selected_select_id: None,
            player_ui_selected_radio_id: None,
            player_ui_selected_life_bar_id: None,
            player_ui_marked_elements: Vec::new(),
            player_ui_text_editing_id: None,
            player_ui_text_caret: 0,
            player_ui_caret_blink_epoch: Instant::now(),
            player_ui_animation_epoch: Instant::now(),
            player_ui_anim_states: std::collections::HashMap::new(),
            player_ui_anim_last_tick: Instant::now(),
            player_ui_pending_remove: std::collections::HashSet::new(),
            player_ui_edit_preview: None,
            player_ui_caret_buffer,
            player_ui_text_drag: None,
            player_ui_last_text_click: None,
            hud_quad_mesh,
            template_content: Default::default(),
            hud_image_store: HashMap::new(),
            debug_mode: false,
            vsync_enabled: false,
            tool_overlay_buffer: tool_overlay_buffer_init,
            i18n,
            show_snap_hint: false,
            collider_entities: Vec::new(),
            execution_area_entities: Vec::new(),
            execution_overlaps: HashSet::new(),
            anim_saved_transforms: std::collections::HashMap::new(),
            visual_offsets: std::collections::HashMap::new(),
            pivot_edit_mode: None,
            logical_area_mode: None,
            audio_slot,
            anim_texture_cache: std::collections::HashMap::new(),
            anim_overrides: std::collections::HashMap::new(),
            animations: HashMap::new(),
            active_animations: HashMap::new(),
            default_animation_by_entity: HashMap::new(),
            anim_flip_overrides: HashMap::new(),
            entity_facing_right: HashMap::new(),
            script_engine,
            script_snapshots: HashMap::new(),
            script_anim_names: HashMap::new(),
            control_bindings_by_entity: HashMap::new(),
            script_pressed_keys: Vec::new(),
            sprite_store: HashMap::new(),
            sound_store: HashMap::new(),
            font_store: HashMap::new(),
            background_store: HashMap::new(),
            undo_stack: Default::default(),
            redo_stack: Default::default(),
            is_applying_undo: false,
            process_metrics_sampler: rai_engine_core::process_metrics::ProcessMetricsSampler::new(),
            metrics_last_emit: Instant::now(),
            metrics_frame_count: 0,
            invalid_transform_warned: HashSet::new(),
            last_draw_calls: 0,
            live_fps: 0.0,
            autosave_enabled: false,
            autosave_last_tick: Instant::now(),
            target_fps: 0,
            blocked_on_keep_horizontal: HashMap::new(),
            pending_slides: HashMap::new(),
            save_registry: EntitySaveRegistry::new(),
            suppress_scene_setup_logs: false,
            editor_scenes: super::editor_scenes::EditorSceneStore::new(),
        })
    }
}
