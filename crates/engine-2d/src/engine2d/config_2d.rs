// ── Lógica exclusiva del modo 2D (plataformer, vista lateral) ────────────────
//
// Contiene:
//  · camera_2d            — Camera2D (ortográfica) con pan()
//  · grid_2d              — GridConfig, GridBuffer, build_grid
//  · setup_2d_platformer  — inicialización de la escena 2D
//  · load_scenario        — carga un PNG como fondo de escenario
//  · project_to_screen_2d — proyecta un punto de mundo a píxeles (cámara ortográfica)
//  · pick_entity_2d       — picking por AABB en el plano XY
//  · pick_gizmo_axis_2d   — eje del gizmo más cercano al cursor
//  · drag_gizmo_2d        — arrastre de entidad sobre eje X o Y
//  · update_hover_2d      — hover AABB + detección de eje de gizmo

#[path = "config_2d/camera_2d.rs"]
pub mod camera_2d;
pub use camera_2d::Camera2D;

#[path = "config_2d/world_xy.rs"]
pub mod world_xy;
pub use world_xy::{aabb_contains_point_xy, screen_pixel_to_world_xy, transform_visual_center};

#[path = "config_2d/grid_2d.rs"]
pub mod grid_2d;
pub use grid_2d::{GridConfig, grid_vertices};

#[path = "config_2d/physics_2d/mod.rs"]
pub mod physics_2d;
pub use physics_2d::PhysicsWorld2D;

#[path = "config_2d/drawing_tool.rs"]
pub mod drawing_tool;

#[path = "config_2d/assets.rs"]
pub mod assets;
#[path = "config_2d/library_textures.rs"]
pub(crate) mod library_textures;
#[path = "config_2d/overlay.rs"]
pub mod overlay;
#[path = "config_2d/projectiles.rs"]
pub mod projectiles;
#[path = "config_2d/selection.rs"]
pub mod selection;

#[path = "config_2d/player_ui/mod.rs"]
pub mod player_ui;
pub use overlay::collision_overlay_vertices;
pub(super) use overlay::create_quad_xy;

#[path = "config_2d/entity_markers.rs"]
mod entity_markers;
pub use entity_markers::{
    ActiveTool, CharacterMarker, ColliderMarker, ExecutionAreaMarker, ProjectileMarker,
    ScenarioMarker,
};

#[path = "config_2d/quickbuild_runtime.rs"]
mod quickbuild_runtime;

#[path = "config_2d/animation_runtime.rs"]
mod animation_runtime;
pub use animation_runtime::{
    character_collision_shape, compute_tight_bounds, current_character_cache_entry,
};

#[path = "config_2d/tool_runtime.rs"]
mod tool_runtime;
