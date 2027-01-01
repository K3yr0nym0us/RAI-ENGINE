//! Command schema read from the IPC source files themselves, so `describe_command`
//! covers every command and unknown fields can be rejected without a hand-kept table.
use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde_json::{Map, Value, json};

const COMMON: &str = include_str!("../../../../../crates/core/src/ipc/commands.rs");
const ONLY_3D: &[(&str, &str)] = &[
    (
        "ModelsCommand",
        include_str!("../../../../../crates/engine-3d/src/engine3d/engine_command/models.rs"),
    ),
    (
        "BuildCommand",
        include_str!("../../../../../crates/engine-3d/src/engine3d/engine_command/build.rs"),
    ),
    (
        "WorldGenCommand",
        include_str!("../../../../../crates/engine-3d/src/engine3d/engine_command/world_gen.rs"),
    ),
    (
        "SceneCommand",
        include_str!("../../../../../crates/engine-3d/src/engine3d/engine_command/scene.rs"),
    ),
    (
        "EntitiesCommand",
        include_str!("../../../../../crates/engine-3d/src/engine3d/engine_command/entities.rs"),
    ),
    (
        "AnimationCommand",
        include_str!("../../../../../crates/engine-3d/src/engine3d/engine_command/animation.rs"),
    ),
    (
        "SocketsCommand",
        include_str!("../../../../../crates/engine-3d/src/engine3d/engine_command/sockets.rs"),
    ),
    (
        "RenderingCommand",
        include_str!("../../../../../crates/engine-3d/src/engine3d/engine_command/rendering.rs"),
    ),
    (
        "ParticlesCommand",
        include_str!("../../../../../crates/engine-3d/src/engine3d/engine_command/particles.rs"),
    ),
    (
        "TerrainCommand",
        include_str!("../../../../../crates/engine-3d/src/engine3d/engine_command/terrain.rs"),
    ),
];
const ONLY_2D: &str =
    include_str!("../../../../../crates/engine-2d/src/engine2d/engine_command.rs");
/// Files declaring the types nested inside command fields.
const NESTED: &[&str] = &[
    COMMON,
    include_str!("../../../../../crates/core/src/ipc/types.rs"),
    include_str!("../../../../../crates/core/src/camera_filters.rs"),
    include_str!("../../../../../crates/core/src/terraform.rs"),
    include_str!("../../../../../crates/core/src/sculpt.rs"),
    include_str!("../../../../../crates/core/src/player_ui/animation/types.rs"),
    include_str!("../../../../../crates/core/src/player_ui/animation/preview.rs"),
    include_str!("../../../../../crates/engine-3d/src/engine3d/config_3d/npc_ai.rs"),
    include_str!("../../../../../crates/engine-3d/src/engine3d/ipc/types/editor_events.rs"),
    include_str!("../../../../../crates/engine-3d/src/engine3d/ipc/types/world_snapshots.rs"),
    include_str!("../../../../../crates/engine-2d/src/engine2d/ipc/project_loaded.rs"),
];
/// Accepted ranges or values enforced by the engine, or "unbounded" when it
/// takes any value. `"*"` applies to any command without its own entry.
const RANGES: &[(&str, &str, &str)] = &[
    ("*", "id", "id of an existing item"),
    ("*", "entity_id", "existing entity ids"),
    ("*", "host_id", "existing entity ids"),
    ("*", "child_id", "existing entity ids"),
    ("*", "child_ids", "existing entity ids"),
    ("*", "target_id", "existing entity ids"),
    ("*", "from_id", "existing entity ids"),
    ("*", "template_id", "existing entity ids"),
    ("*", "ids", "existing entity ids"),
    ("*", "scene_id", "existing scene id; null = whole project"),
    (
        "*",
        "screens.scene_id",
        "existing scene id; null = whole project",
    ),
    (
        "*",
        "screen.scene_id",
        "existing scene id; null = whole project",
    ),
    ("*", "position", "[x,y,z] world units, unbounded"),
    ("*", "local_position", "[x,y,z] world units, unbounded"),
    ("*", "strokes.position", "[x,y,z] world units, unbounded"),
    ("*", "transform.position", "[x,y,z] world units, unbounded"),
    ("*", "local_rotation", "unit quaternion [x,y,z,w]"),
    ("*", "rotation", "unit quaternion [x,y,z,w]"),
    ("*", "transform.rotation", "unit quaternion [x,y,z,w]"),
    ("*", "blueprint.rotation", "unit quaternion [x,y,z,w]"),
    ("*", "preview_rotation", "unit quaternion [x,y,z,w]"),
    ("*", "body_rotation", "unit quaternion [x,y,z,w]"),
    ("*", "scale", "per axis multiplier, unbounded"),
    ("*", "transform.scale", "per axis multiplier, unbounded"),
    ("*", "blueprint.scale", "per axis multiplier, unbounded"),
    ("*", "preview_scale", "per axis multiplier, unbounded"),
    ("*", "body_scale", "per axis multiplier, unbounded"),
    ("*", "color", "RGBA, each 0..1"),
    ("*", "fill_color", "RGBA, each 0..1"),
    ("*", "background_color", "RGBA, each 0..1"),
    ("*", "text_color", "RGBA, each 0..1"),
    ("*", "border_color", "RGBA, each 0..1"),
    ("*", "box_color", "RGBA, each 0..1"),
    ("*", "interactable.max_distance", "0.5..100 m"),
    ("*", "interactable.tooltip_distance", "0.5..100 m"),
    ("*", "interactable.highlight_color", "RGB, each 0..255"),
    ("*", "shape.color", "RGBA, each 0..1"),
    ("*", "blueprint.box_shape.color", "RGBA, each 0..1"),
    (
        "*",
        "blueprint.parts.local_position",
        "[x,y,z] relative to the group root, unbounded",
    ),
    (
        "*",
        "blueprint.parts.local_rotation",
        "unit quaternion [x,y,z,w]",
    ),
    (
        "*",
        "blueprint.parts.local_scale",
        "per axis multiplier, unbounded",
    ),
    ("*", "blueprint.ground_blend", "0..2 m, 0 = off"),
    ("*", "blueprint.parts.ground_blend", "0..2 m, 0 = off"),
    ("*", "ground_blend", "0..2 m, 0 = off"),
    ("*", "camera_filters.border_color", "RGBA, each 0..1"),
    (
        "*",
        "hover_background_color",
        "RGBA, each 0..1; null clears it",
    ),
    (
        "*",
        "pressed_background_color",
        "RGBA, each 0..1; null clears it",
    ),
    ("*", "hover_text_color", "RGBA, each 0..1; null clears it"),
    ("*", "pressed_text_color", "RGBA, each 0..1; null clears it"),
    (
        "set_footstep_setting",
        "key",
        "master_volume | pitch_variation | stride | max_distance | run_intensity | crouch_intensity",
    ),
    (
        "set_footstep_setting",
        "value",
        "range depends on key: master_volume 0..2, pitch_variation 0..0.5, stride 0.2..3 m, max_distance 2..200 m, run_intensity 0.5..2, crouch_intensity 0..1.5",
    ),
    (
        "set_footstep_entity",
        "intensity",
        "0..2 intensity multiplier",
    ),
    (
        "set_biome_footsteps",
        "sounds",
        "four built-in/project sound ids in BIOME_IDS order (grassland, forest, snow, desert); empty = default footstep",
    ),
    (
        "set_blueprint_collision",
        "collision",
        "true enables a static collider (With collision) on the blueprint's instances; false removes it",
    ),
    (
        "*",
        "hover_sound",
        "menu button: project sound id (get_sounds_list), @builtin, @none or empty",
    ),
    (
        "*",
        "select_sound",
        "menu button: project sound id (get_sounds_list), @builtin, @none or empty",
    ),
    ("*", "shape.width", "metres, unbounded"),
    ("*", "shape.height", "metres, unbounded"),
    ("*", "shape.depth", "metres, unbounded"),
    ("*", "blueprint.box_shape.width", "metres, unbounded"),
    ("*", "blueprint.box_shape.height", "metres, unbounded"),
    ("*", "blueprint.box_shape.depth", "metres, unbounded"),
    ("*", "shape.steps", "1..64 (stairs)"),
    ("*", "blueprint.box_shape.steps", "1..64 (stairs)"),
    (
        "*",
        "shape.edge_radii",
        "12 cube edge radii in world metres, each 0..half face extent",
    ),
    (
        "*",
        "blueprint.box_shape.edge_radii",
        "12 cube edge radii in world metres, each 0..half face extent",
    ),
    (
        "*",
        "edge_radii",
        "12 cube edge radii in world metres, each 0..half face extent",
    ),
    (
        "set_edge_radius",
        "edges",
        "edge name array or preset all|vertical|top|bottom",
    ),
    (
        "set_edge_radius",
        "radius",
        "world metres >= 0; 0 removes rounding",
    ),
    ("*", "shape.texture_repeat", "[u,v] tiles, unbounded"),
    (
        "*",
        "blueprint.box_shape.texture_repeat",
        "[u,v] tiles, unbounded",
    ),
    ("*", "texture_repeat", "[u,v] tiles, unbounded"),
    ("*", "box_texture_repeat", "[u,v] tiles, unbounded"),
    ("*", "frames.src_x", "sprite sheet pixels, unbounded"),
    ("*", "frames.src_y", "sprite sheet pixels, unbounded"),
    ("*", "frames.src_w", "sprite sheet pixels, unbounded"),
    ("*", "frames.src_h", "sprite sheet pixels, unbounded"),
    (
        "*",
        "animations.frames.src_x",
        "sprite sheet pixels, unbounded",
    ),
    (
        "*",
        "animations.frames.src_y",
        "sprite sheet pixels, unbounded",
    ),
    (
        "*",
        "animations.frames.src_w",
        "sprite sheet pixels, unbounded",
    ),
    (
        "*",
        "animations.frames.src_h",
        "sprite sheet pixels, unbounded",
    ),
    ("*", "frames.pivot_x", "fraction of the frame, unbounded"),
    ("*", "frames.pivot_y", "fraction of the frame, unbounded"),
    (
        "*",
        "animations.frames.pivot_x",
        "fraction of the frame, unbounded",
    ),
    (
        "*",
        "animations.frames.pivot_y",
        "fraction of the frame, unbounded",
    ),
    (
        "*",
        "blueprint.animations.fps",
        "frames per second, unbounded",
    ),
    ("*", "animations.fps", "frames per second, unbounded"),
    ("*", "blueprint.animations.logical_w", "pixels, unbounded"),
    ("*", "blueprint.animations.logical_h", "pixels, unbounded"),
    ("*", "position_axis.axis", "0=x, 1=y, 2=z"),
    ("*", "scale_axis.axis", "0=x, 1=y, 2=z"),
    ("*", "rotation_euler_delta.axis", "0=x, 1=y, 2=z"),
    ("add_water_source", "color", "RGB, each 0..1"),
    ("add_mass_water", "color", "RGB, each 0..1"),
    (
        "add_water_source",
        "amount",
        "0.1..64 water cubes (1.5 m3 each at cell 0.5); 512 in the scene, 256 sources",
    ),
    (
        "add_water_source",
        "cell_size",
        "0.25..2 m, shared by all water",
    ),
    (
        "add_water_source",
        "fill_level",
        "world Y, unbounded; fills the closed basin at `position`, reports water_limit if open",
    ),
    ("add_water_source", "viscosity", "0..1"),
    ("add_water_source", "cohesion", "0..1"),
    (
        "add_mass_water",
        "size",
        "[width, length] m around `position`, each 0..4096; 0 on either = the whole world (sea); 16 elements",
    ),
    (
        "add_mass_water",
        "level",
        "world Y of the surface, unbounded; never simulated, terrain above it stays dry",
    ),
    ("add_particle_emitter", "color", "RGB, each 0..1"),
    (
        "add_particle_emitter",
        "enabled",
        "true = visible/active; false hides orb, particles, light and shadows but keeps settings",
    ),
    ("add_particle_emitter", "radius", "metres, unbounded"),
    (
        "add_particle_emitter",
        "size",
        "metres, unbounded; light: orb radius",
    ),
    (
        "add_particle_emitter",
        "intensity",
        "0..20; light/fire: point light intensity",
    ),
    (
        "add_particle_emitter",
        "range",
        "0.5..60 m; light/fire: reach where attenuation reaches zero",
    ),
    (
        "add_particle_emitter",
        "light_enabled",
        "true = fire emits its warm light (old saves default on; false turns it off)",
    ),
    (
        "add_particle_emitter",
        "flicker",
        "0..1; fire: deterministic light flicker amount",
    ),
    (
        "add_particle_emitter",
        "rate",
        "particles per second, unbounded",
    ),
    (
        "add_particle_emitter",
        "max_particles",
        ">= 64 (raised if lower); all emitters share 32768",
    ),
    ("add_particle_emitter", "velocity", "m/s, unbounded"),
    ("add_particle_emitter", "wind", "m/s, unbounded"),
    ("add_particle_emitter", "life", "seconds, unbounded"),
    ("add_particle_emitter", "gravity", "unbounded"),
    ("add_particle_emitter", "drag", "unbounded"),
    ("add_particle_emitter", "turbulence", "unbounded"),
    ("add_particle_emitter", "ground_y", "world Y, unbounded"),
    (
        "add_particle_emitter",
        "billboard",
        "0=camera, 1=velocity, 2=stretched",
    ),
    ("add_particle_emitter", "cohesion", "0..1"),
    ("add_particle_emitter", "bounciness", ">= 0, unbounded"),
    ("add_particle_emitter", "friction", "0..1"),
    ("add_particle_emitter", "size_end", ">= 0, unbounded"),
    ("add_particle_emitter", "stretch", ">= 0, unbounded"),
    ("add_particle_emitter", "spread", "m/s, unbounded"),
    ("add_particle_emitter", "size_variation", ">= 0, unbounded"),
    ("add_particle_emitter", "life_variation", ">= 0, unbounded"),
    ("add_particle_emitter", "spin", "rad/s, unbounded"),
    ("add_particle_emitter", "softness", "metres, unbounded"),
    ("set_particle_environment", "intensity", "1..10"),
    (
        "set_particle_environment",
        "fall_speed",
        "0.25..3 (multiplier)",
    ),
    ("set_particle_environment", "wind_x", "m/s, unbounded"),
    ("set_world_size", "width", "3D: 30..2000 m; 2D: unbounded"),
    ("set_world_size", "depth", "3D: 30..2000 m; 2D: unbounded"),
    ("set_world_size", "height", "3D: 48..640 m; 2D: unbounded"),
    ("set_world_bounds", "north", "15..1000 m from the centre"),
    ("set_world_bounds", "south", "15..1000 m from the centre"),
    ("set_world_bounds", "east", "15..1000 m from the centre"),
    ("set_world_bounds", "west", "15..1000 m from the centre"),
    ("set_world_bounds", "height", "48..640 m"),
    ("set_world_radius", "radius", "15..1000 m"),
    (
        "set_gravity",
        "gravity",
        "m/s2, unbounded; 3D ignores the sign",
    ),
    ("set_grid_cell_size", "size", "0.05..100 m"),
    ("set_directional_light", "ambient", "0..1"),
    ("set_directional_light", "intensity", "0.05..4"),
    ("set_directional_light", "shadow_darkness", "0.9..1"),
    (
        "set_directional_light",
        "sun_cycle_day",
        "duration units, unbounded; a phase lasts at least 1 s",
    ),
    (
        "set_directional_light",
        "sun_cycle_night",
        "duration units, unbounded; a phase lasts at least 1 s",
    ),
    (
        "set_directional_light",
        "sun_cycle_phase",
        "unbounded, wraps into 0..1",
    ),
    ("set_clear_color", "r", "0..1"),
    ("set_clear_color", "g", "0..1"),
    ("set_clear_color", "b", "0..1"),
    ("set_target_fps", "fps", "0 (unlimited) or 1..1000"),
    ("set_taa", "blend", "0..1"),
    ("set_taa", "jitter_scale", "0..2"),
    ("set_model_lod", "lod1_distance_m", "5..1000 m"),
    (
        "set_model_lod",
        "lod2_distance_m",
        "lod1_distance_m..1000 m",
    ),
    ("render_model_thumbnail", "size", "32..128 px"),
    (
        "render_model_thumbnail",
        "request_id",
        "any; echoed back to the caller",
    ),
    (
        "resize",
        "width",
        "pixels, unbounded; ignored when the editor hosts the engine",
    ),
    (
        "resize",
        "height",
        "pixels, unbounded; ignored when the editor hosts the engine",
    ),
    ("set_camera_fov", "fov_y", "radians, 0.1..1.56"),
    ("set_play_editor_frustum_distance", "distance", "0.5..50 m"),
    (
        "set_play_character_view",
        "position",
        "[x,y,z] world units, unbounded",
    ),
    (
        "set_play_character_view",
        "camera_eye_position",
        "[x,y,z] world units, unbounded",
    ),
    (
        "set_play_character_view",
        "position_axis.value",
        "world units, unbounded",
    ),
    ("set_play_character_view", "yaw", "radians, unbounded"),
    (
        "set_play_character_view",
        "fps_camera_yaw",
        "radians, unbounded",
    ),
    (
        "set_play_character_view",
        "pitch",
        "radians, clamped to the play camera limits",
    ),
    (
        "set_play_character_view",
        "fps_camera_pitch",
        "radians, clamped to the play camera limits",
    ),
    ("set_play_character_view", "fov_y", "radians, 0.1..1.56"),
    ("set_play_character_view", "frustum_distance", "0.5..50 m"),
    ("set_play_character_view", "camera_clip_radius", "0..1 m"),
    (
        "set_play_character_view",
        "camera_view",
        "one of: first_person, over_shoulder, third_person, top_down, isometric, side_scroller, front, high_angle, fixed_tracking",
    ),
    (
        "set_play_character_view",
        "camera_filters.pixel_scale",
        "1..16",
    ),
    (
        "set_play_character_view",
        "camera_filters.vhs_intensity",
        "0..1",
    ),
    (
        "set_play_character_view",
        "camera_filters.blur_radius",
        "0..16",
    ),
    (
        "set_play_character_view",
        "camera_filters.border_thickness",
        "0..128 px",
    ),
    ("set_play_character_spawn", "yaw", "radians, unbounded"),
    ("set_play_character_spawn", "pitch", "radians, unbounded"),
    (
        "set_footstep_setting",
        "value",
        "clamped per key (0..2 gains, 0..0.5 pitch, 0.2..3 stride, 2..200 distance, 0.5..2 run, 0..1.5 crouch)",
    ),
    ("set_footstep_entity", "intensity", "0..2, non-finite = 1"),
    (
        "set_projectile_config",
        "model_rotation",
        "[x,y,z,w] quaternion, unbounded",
    ),
    ("set_camera2d", "x", "world units, unbounded"),
    ("set_camera2d", "y", "world units, unbounded"),
    ("set_camera2d", "half_h", "1..50 world units"),
    ("set_transform", "position_axis.value", "unbounded"),
    ("set_transform", "scale_axis.value", "unbounded"),
    (
        "set_transform",
        "rotation_euler_degrees",
        "[x,y,z] degrees, unbounded",
    ),
    (
        "set_transform",
        "rotation_euler_delta.degrees",
        "degrees, unbounded",
    ),
    ("set_character_scale", "scale", "0.05..20"),
    ("set_scenario_scale", "scale", "0.05..20"),
    ("set_logical_area_mode", "w", "pixels, unbounded"),
    ("set_logical_area_mode", "h", "pixels, unbounded"),
    (
        "set_pivot_edit_mode",
        "pivot_x",
        "fraction of the sprite, unbounded",
    ),
    (
        "set_pivot_edit_mode",
        "pivot_y",
        "fraction of the sprite, unbounded",
    ),
    ("set_animation", "logical_w", "pixels, unbounded"),
    ("set_animation", "logical_h", "pixels, unbounded"),
    ("play_animation_frame", "logical_w", "pixels, unbounded"),
    ("play_animation_frame", "logical_h", "pixels, unbounded"),
    (
        "play_animation_frame",
        "pivot_x",
        "fraction of the frame, unbounded",
    ),
    (
        "play_animation_frame",
        "pivot_y",
        "fraction of the frame, unbounded",
    ),
    (
        "play_animation_frame",
        "src_x",
        "sprite sheet pixels, unbounded",
    ),
    (
        "play_animation_frame",
        "src_y",
        "sprite sheet pixels, unbounded",
    ),
    (
        "play_animation_frame",
        "src_w",
        "sprite sheet pixels, unbounded",
    ),
    (
        "play_animation_frame",
        "src_h",
        "sprite sheet pixels, unbounded",
    ),
    ("set_animation", "fps", "frames per second, unbounded"),
    (
        "paste_entities",
        "screen",
        "[x,y] viewport pixels, unbounded",
    ),
    (
        "place_quick_build_at_cursor",
        "pixel_x",
        "viewport pixels, unbounded",
    ),
    (
        "place_quick_build_at_cursor",
        "pixel_y",
        "viewport pixels, unbounded",
    ),
    (
        "load_model_asset",
        "groups.parts",
        "mesh part indices of the model",
    ),
    ("*", "material_indices", "existing material indices"),
    ("*", "copy_material.id", "existing entity ids"),
    ("*", "copy_material.material_index", "material index"),
    ("set_entity_hardness", "hardness", "any integer >= 0"),
    ("set_ground_blend", "height", "0..2 m, 0 = off"),
    ("set_interactable", "max_distance", "0.5..100 m"),
    ("set_interactable", "tooltip_distance", "0.5..100 m"),
    ("set_interactable", "highlight_color", "RGB, each 0..255"),
    ("set_npc_ai", "config.speed", "0..20 m/s"),
    ("set_npc_ai", "config.vision_range", "0..200 m"),
    ("set_npc_ai", "config.patrol_radius", "0..100 m"),
    ("set_npc_ai", "config.damage", "0..10000"),
    ("set_player_max_life", "max_health", "> 0"),
    ("set_projectile_config", "speed", ">= 0 m/s"),
    ("set_projectile_config", "lifetime_s", ">= 0.05 s"),
    ("set_projectile_config", "gravity_scale", ">= 0"),
    ("set_projectile_config", "max_bounces", "0..64"),
    ("set_projectile_config", "bounce_speed_loss", "0..1"),
    ("set_projectile_config", "hardness", "any integer >= 0"),
    ("fire_projectile", "dir_x", "direction vector, unbounded"),
    ("fire_projectile", "dir_y", "direction vector, unbounded"),
    ("fire_projectile", "dir_z", "direction vector, unbounded"),
    ("spawn_editor_box", "scale", "each >= 0.05 m"),
    ("spawn_editor_box", "steps", "1..64"),
    (
        "spawn_plane_area",
        "size",
        "[width,height] in metres, each > 0 (min 0.05)",
    ),
    ("spawn_plane_area", "yaw_degrees", "degrees, unbounded"),
    (
        "create_collider_from_points",
        "points",
        "4 [x,y] points, unbounded",
    ),
    (
        "create_execution_area_from_points",
        "points",
        "4 [x,y] points, unbounded",
    ),
    (
        "set_active_tool",
        "preview_src_rect",
        "[x,y,w,h] pixels, unbounded",
    ),
    ("set_active_tool", "box_width", "metres, unbounded"),
    ("set_active_tool", "box_height", "metres, unbounded"),
    ("set_active_tool", "box_depth", "metres, unbounded"),
    ("set_active_tool", "box_steps", "1..64"),
    ("set_active_tool", "box_rotation_axis", "0=x, 1=y, 2=z"),
    ("set_active_tool", "box_yaw_deg", "degrees, unbounded"),
    ("set_active_tool", "box_rotation_deg", "degrees, unbounded"),
    ("set_sculpt_tool", "radius", "0.02..50 m"),
    ("set_sculpt_tool", "strength", "0..1"),
    ("set_sculpt_tool", "falloff", "0..1"),
    ("sculpt_object", "strokes.radius", "0.02..50 m"),
    ("sculpt_object", "strokes.strength", "0..1"),
    ("sculpt_object", "strokes.falloff", "0..1"),
    ("sculpt_object", "strokes.repeat", "1..32"),
    (
        "sculpt_object",
        "strokes.direction",
        "direction vector, unbounded",
    ),
    (
        "cut_entity",
        "normal",
        "unit cut direction [x,y,z] into the object",
    ),
    ("cut_entity", "width", "0.01..1000 m"),
    (
        "cut_entity",
        "height",
        "0.01..1000 m (ignored for circle/square)",
    ),
    (
        "cut_entity",
        "depth",
        "optional 0.01..1000 m; absent = through",
    ),
    ("cut_entity", "rotation_degrees", "degrees, unbounded"),
    ("set_cut_tool", "width", "0.01..1000 m"),
    (
        "set_cut_tool",
        "height",
        "0.01..1000 m (ignored for circle/square)",
    ),
    (
        "set_cut_tool",
        "depth",
        "optional 0.01..1000 m; absent = through",
    ),
    ("set_cut_tool", "rotation_degrees", "degrees, unbounded"),
    (
        "set_cut_tool",
        "height_offset",
        "optional -100..100 m (world Y)",
    ),
    ("terraform_ground", "size", "0.5..500 m"),
    ("terraform_ground", "center_x", "world units, unbounded"),
    ("terraform_ground", "center_z", "world units, unbounded"),
    ("terraform_ground", "rotation", "radians, unbounded"),
    (
        "terraform_ground",
        "delta_height",
        "metres, unbounded; heights stay inside the world",
    ),
    (
        "add_player_ui_button",
        "backgroundColor",
        "hex string #RRGGBB",
    ),
    ("add_player_ui_button", "textColor", "hex string #RRGGBB"),
    ("add_player_ui_button", "borderColor", "hex string #RRGGBB"),
    (
        "add_player_ui_button",
        "transparencyBackground",
        "0..100 (percent)",
    ),
    (
        "add_player_ui_button",
        "transparencyText",
        "0..100 (percent)",
    ),
    (
        "add_player_ui_button",
        "type",
        "rect|circle|diamond|triangle",
    ),
    ("add_player_ui_button", "round", "px, unbounded"),
    ("add_player_ui_button", "borderWeight", "px, unbounded"),
    (
        "set_player_ui_hud_element_props",
        "element_kind",
        "text|button|image|object|text_input|range|select|radio|life_bar",
    ),
    (
        "set_player_ui_hud_element_props",
        "shape_type",
        "rect|circle|diamond|triangle",
    ),
    (
        "set_player_ui_hud_element_props",
        "center",
        "each -2..2 (NDC, screen is -1..1, +y up)",
    ),
    (
        "set_player_ui_hud_element_props",
        "size",
        "each > 0 and <= 4 (NDC, 2 = whole screen)",
    ),
    ("set_player_ui_hud_element_props", "round", "0..64 px"),
    (
        "set_player_ui_hud_element_props",
        "border_weight",
        ">= 0 px",
    ),
    (
        "set_player_ui_hud_element_props",
        "font_size",
        "8..120 px at 1080p",
    ),
    (
        "set_player_ui_hud_element_props",
        "padding_x",
        "0..64 px at 1080p",
    ),
    (
        "set_player_ui_hud_element_props",
        "padding_y",
        "0..64 px at 1080p",
    ),
    (
        "set_player_ui_hud_element_props",
        "animation_duration",
        "0.05..10 s",
    ),
    (
        "set_player_ui_hud_element_props",
        "exit_animation_duration",
        "0.05..10 s",
    ),
    (
        "set_player_ui_hud_element_props",
        "animation_delay",
        "0..10 s",
    ),
    (
        "set_player_ui_hud_element_props",
        "exit_animation_delay",
        "0..10 s",
    ),
    (
        "set_player_ui_hud_element_props",
        "range_min",
        "unbounded; the value snaps to min..max by step",
    ),
    (
        "set_player_ui_hud_element_props",
        "range_max",
        "unbounded; the value snaps to min..max by step",
    ),
    (
        "set_player_ui_hud_element_props",
        "range_step",
        "unbounded; the value snaps to min..max by step",
    ),
    (
        "set_player_ui_hud_element_props",
        "range_value",
        "unbounded; the value snaps to min..max by step",
    ),
    (
        "set_player_ui_hud_element_props",
        "max_length",
        "characters, >= 0",
    ),
    (
        "set_player_ui_hud_element_props",
        "selected_index",
        "index of an existing option",
    ),
    (
        "set_player_ui_hud_element_props",
        "z_index",
        "any integer, higher draws on top",
    ),
    ("set_interactable", "trigger", "press|hold"),
    ("spawn_plane_area", "kind", "wall|trigger"),
    ("set_shadow_tier", "tier", "off|low|medium|high|ultra"),
    ("set_reflection_tier", "tier", "off|low|medium|high|ultra"),
    ("set_rt_tier", "tier", "off|low|medium|high|ultra"),
    ("set_msaa_tier", "tier", "low|medium|high|ultra"),
    ("set_ssaa_tier", "tier", "low|medium|high|ultra"),
    ("set_graphics_texture_tier", "tier", "low|medium|high|ultra"),
    ("set_reflection_mode", "mode", "off|ssr|rt"),
    (
        "export_glb",
        "max_texture_side",
        "512, 1024 (default), 2048 or 4096 px",
    ),
    (
        "export_glb",
        "fused",
        "true = temporary in-memory boolean union exported as one mesh (two or more fusible figures/merged entities; scene untouched; non-fusible pieces fail); false/omitted = separate nodes per piece",
    ),
    (
        "set_piece_animation",
        "clip.duration",
        "0.05..600.0 seconds",
    ),
    (
        "set_piece_animation",
        "clip.tracks",
        "max 128 tracks per clip",
    ),
    (
        "set_piece_animation",
        "clip.tracks[].keyframes",
        "max 512 keyframes per track",
    ),
    (
        "set_piece_animation",
        "clip.tracks[].keyframes[].interpolation",
        "linear|ease",
    ),
    (
        "play_piece_animation",
        "reverse",
        "boolean; reverses playback direction",
    ),
    (
        "scrub_piece_animation",
        "time",
        "seconds, clamped to 0..duration",
    ),
];
#[derive(Debug, Clone, Default)]
pub(crate) struct Field {
    pub name: String,
    pub ty: String,
    pub required: bool,
    pub doc: String,
    flatten: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Item {
    /// Wire name (after `rename`/`rename_all`).
    pub name: String,
    pub doc: String,
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone)]
enum TypeDef {
    Struct(Vec<Field>),
    UnitEnum(Vec<String>),
}

struct Schema {
    common: Vec<Item>,
    only_2d: Vec<Item>,
    only_3d: Vec<Item>,
    types: BTreeMap<String, TypeDef>,
}

fn schema() -> &'static Schema {
    static SCHEMA: OnceLock<Schema> = OnceLock::new();
    SCHEMA.get_or_init(|| {
        let mut types = BTreeMap::new();
        for source in NESTED {
            collect_types(source, &mut types);
        }
        let commands = |source, name| {
            let mut items = parse_enum(source, name);
            for item in &mut items {
                flatten_fields(&mut item.fields, &types);
            }
            items
        };
        let mut only_3d = Vec::new();
        for (name, source) in ONLY_3D {
            only_3d.extend(commands(*source, *name));
        }
        Schema {
            common: commands(COMMON, "EngineCommandCommon"),
            only_2d: commands(ONLY_2D, "EngineCommand2dOnly"),
            only_3d,
            types,
        }
    })
}

/// Every command the active engine accepts.
pub(crate) fn commands(is_3d: bool) -> impl Iterator<Item = &'static Item> {
    let schema = schema();
    let specific = if is_3d {
        &schema.only_3d
    } else {
        &schema.only_2d
    };
    schema.common.iter().chain(specific)
}

pub(crate) fn command(cmd: &str, is_3d: bool) -> Option<&'static Item> {
    commands(is_3d).find(|item| item.name == cmd)
}

pub(crate) fn scope_of(cmd: &str, is_3d: bool) -> &'static str {
    if schema().common.iter().any(|item| item.name == cmd) {
        "common"
    } else if is_3d {
        "3d"
    } else {
        "2d"
    }
}

/// Type name without `Option`/`Box`/`Vec` wrappers or module path.
fn base_type(ty: &str) -> &str {
    let mut ty = ty.trim();
    while let Some(inner) = ["Option<", "Box<", "Vec<"]
        .iter()
        .find_map(|wrapper| ty.strip_prefix(wrapper))
    {
        ty = inner.strip_suffix('>').unwrap_or(inner).trim();
    }
    ty.rsplit("::").next().unwrap_or(ty)
}

pub(crate) fn describe_field(cmd: &str, field: &Field) -> Value {
    describe_nested(cmd, &field.name, field, 0)
}

fn describe_nested(cmd: &str, path: &str, field: &Field, depth: u8) -> Value {
    let mut out = Map::new();
    out.insert("name".into(), json!(field.name));
    out.insert("type".into(), json!(field.ty));
    if field.required {
        out.insert("required".into(), json!(true));
    }
    if !field.doc.is_empty() {
        out.insert("note".into(), json!(field.doc));
    }
    let range = RANGES
        .iter()
        .find(|(c, f, _)| *c == cmd && *f == path)
        .or_else(|| {
            (cmd == "set_particle_emitter")
                .then(|| {
                    RANGES
                        .iter()
                        .find(|(c, f, _)| *c == "add_particle_emitter" && *f == path)
                })
                .flatten()
        })
        .or_else(|| RANGES.iter().find(|(c, f, _)| *c == "*" && *f == path));
    if let Some((_, _, range)) = range {
        out.insert("range".into(), json!(range));
    }
    match schema().types.get(base_type(&field.ty)) {
        Some(TypeDef::Struct(fields)) if depth < 2 => {
            let nested: Vec<Value> = fields
                .iter()
                .map(|f| describe_nested(cmd, &format!("{path}.{}", f.name), f, depth + 1))
                .collect();
            out.insert("fields".into(), json!(nested));
        }
        Some(TypeDef::UnitEnum(values)) => {
            out.insert("values".into(), json!(values));
        }
        _ => {}
    }
    Value::Object(out)
}

/// Rejects keys that no command or nested struct field would read.
pub(crate) fn check_unknown_fields(is_3d: bool, value: &Value) -> Result<(), String> {
    let Some(object) = value.as_object() else {
        return Ok(());
    };
    let Some(cmd) = object.get("cmd").and_then(Value::as_str) else {
        return Ok(());
    };
    let Some(item) = command(cmd, is_3d) else {
        return Ok(());
    };
    check_object(cmd, "", object, &item.fields)
}

fn check_object(
    cmd: &str,
    path: &str,
    object: &Map<String, Value>,
    fields: &[Field],
) -> Result<(), String> {
    for (key, value) in object {
        if path.is_empty() && key == "cmd" {
            continue;
        }
        let Some(field) = fields.iter().find(|f| f.name == *key) else {
            let expected: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
            return Err(format!(
                "unknown field '{path}{key}' for command '{cmd}'; expected: {}",
                if expected.is_empty() {
                    "no fields".to_string()
                } else {
                    expected.join(", ")
                }
            ));
        };
        let Some(TypeDef::Struct(nested)) = schema().types.get(base_type(&field.ty)) else {
            continue;
        };
        if field.ty.contains("HashMap") {
            continue;
        }
        let nested_path = format!("{path}{key}.");
        match value {
            Value::Object(map) => check_object(cmd, &nested_path, map, nested)?,
            Value::Array(items) => {
                for map in items.iter().filter_map(Value::as_object) {
                    check_object(cmd, &nested_path, map, nested)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn flatten_fields(fields: &mut Vec<Field>, types: &BTreeMap<String, TypeDef>) {
    let mut out = Vec::new();
    for field in fields.drain(..) {
        match types.get(base_type(&field.ty)) {
            Some(TypeDef::Struct(inner)) if field.flatten => out.extend(inner.iter().cloned()),
            _ => out.push(field),
        }
    }
    *fields = out;
}

// ---- Minimal parser for the serde declarations used by the IPC contract ----

/// One comma-separated member of a braced body, with its attributes and docs.
#[derive(Default)]
struct Member {
    docs: String,
    attrs: String,
    text: String,
}

fn split_members(body: &str) -> Vec<Member> {
    let mut members = Vec::new();
    let mut current = Member::default();
    let mut depth = 0i32;
    let mut chars = body.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            current.text.push(c);
            if c == '\\' {
                current.text.extend(chars.next());
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '/' if chars.peek() == Some(&'/') => {
                let mut line = String::new();
                for next in chars.by_ref() {
                    if next == '\n' {
                        break;
                    }
                    line.push(next);
                }
                if let Some(doc) = line.strip_prefix("//")
                    && depth == 0
                {
                    if !current.docs.is_empty() {
                        current.docs.push(' ');
                    }
                    current.docs.push_str(doc.trim());
                }
            }
            '#' if chars.peek() == Some(&'[') && depth == 0 => {
                let mut brackets = 0;
                for next in chars.by_ref() {
                    current.attrs.push(next);
                    match next {
                        '[' => brackets += 1,
                        ']' => {
                            brackets -= 1;
                            if brackets == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
            }
            ',' if depth == 0 => {
                members.push(std::mem::take(&mut current));
            }
            _ => {
                match c {
                    '{' | '(' | '[' | '<' => depth += 1,
                    '}' | ')' | ']' | '>' => depth -= 1,
                    '"' => in_string = true,
                    _ => {}
                }
                current.text.push(c);
            }
        }
    }
    members.push(current);
    members.retain(|m| !m.text.trim().is_empty());
    members
}

/// Text between the brace that opens at or after `from` and its match.
fn braced(source: &str, from: usize) -> Option<&str> {
    let open = from + source[from..].find('{')?;
    let mut depth = 0i32;
    let mut in_comment = false;
    let mut previous = ' ';
    for (offset, c) in source[open..].char_indices() {
        if in_comment {
            in_comment = c != '\n';
        } else if c == '/' && previous == '/' {
            in_comment = true;
        } else if c == '{' {
            depth += 1;
        } else if c == '}' {
            depth -= 1;
            if depth == 0 {
                return Some(&source[open + 1..open + offset]);
            }
        }
        previous = c;
    }
    None
}

/// Value of `key = "..."` inside serde attributes.
fn attr_values(attrs: &str, key: &str) -> Vec<String> {
    let needle = format!("{key} = \"");
    attrs
        .match_indices(&needle)
        .filter(|(at, _)| {
            !attrs[..*at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
        })
        .filter_map(|(at, _)| {
            let rest = &attrs[at + needle.len()..];
            rest.find('"').map(|end| rest[..end].to_string())
        })
        .collect()
}

fn has_flag(attrs: &str, flag: &str) -> bool {
    attrs
        .split(['(', ')', ',', '[', ']'])
        .any(|part| part.trim() == flag || part.trim().starts_with(&format!("{flag} =")))
}

fn snake_case(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_uppercase() && !out.is_empty() {
            out.push('_');
        }
        out.extend(c.to_lowercase());
    }
    out
}

fn apply_case(name: &str, rule: Option<&str>) -> String {
    match rule {
        Some("snake_case") => snake_case(name),
        Some("lowercase") => name.to_lowercase(),
        Some("camelCase") => {
            let mut parts = name.split('_');
            let mut out = parts.next().unwrap_or_default().to_string();
            if let Some(first) = out.get(0..1).map(str::to_lowercase) {
                out.replace_range(0..1, &first);
            }
            for part in parts {
                let mut chars = part.chars();
                if let Some(first) = chars.next() {
                    out.extend(first.to_uppercase());
                    out.push_str(chars.as_str());
                }
            }
            out
        }
        _ => name.to_string(),
    }
}

fn parse_fields(body: &str, container_default: bool, rule: Option<&str>) -> Vec<Field> {
    split_members(body)
        .into_iter()
        .filter_map(|member| {
            let text = member.text.trim();
            let (name, ty) = text.split_once(':')?;
            let name = name.split_whitespace().last()?.trim_start_matches("r#");
            let ty = ty.split_whitespace().collect::<Vec<_>>().join(" ");
            if has_flag(&member.attrs, "skip") || has_flag(&member.attrs, "skip_deserializing") {
                return None;
            }
            let renamed = attr_values(&member.attrs, "rename").pop();
            let custom = member.attrs.contains("deserialize_with");
            let required = !container_default
                && !has_flag(&member.attrs, "default")
                && (custom || !ty.starts_with("Option<"));
            Some(Field {
                name: renamed.unwrap_or_else(|| apply_case(name, rule)),
                required,
                doc: member.docs,
                flatten: has_flag(&member.attrs, "flatten"),
                ty,
            })
        })
        .collect()
}

fn parse_enum(source: &str, name: &str) -> Vec<Item> {
    let Some(start) = source.find(&format!("pub enum {name} {{")) else {
        return Vec::new();
    };
    let Some(body) = braced(source, start) else {
        return Vec::new();
    };
    split_members(body)
        .into_iter()
        .filter_map(|member| {
            let text = member.text.trim();
            let variant: String = text
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if variant.is_empty() {
                return None;
            }
            let fields = braced(text, 0)
                .map(|body| parse_fields(body, false, None))
                .unwrap_or_default();
            let renamed = attr_values(&member.attrs, "rename").pop();
            Some(Item {
                name: renamed.unwrap_or_else(|| snake_case(&variant)),
                doc: member.docs,
                fields,
            })
        })
        .collect()
}

/// Collects structs and plain enums declared at the top level of `source`.
fn collect_types(source: &str, types: &mut BTreeMap<String, TypeDef>) {
    let mut offset = 0;
    let mut attrs = String::new();
    for line in source.split_inclusive('\n') {
        let trimmed = line.trim();
        let is_struct = trimmed.strip_prefix("pub struct ");
        let is_enum = trimmed.strip_prefix("pub enum ");
        if trimmed.starts_with("#[") {
            attrs.push_str(trimmed);
        } else if let Some(rest) = is_struct.or(is_enum)
            && trimmed.ends_with('{')
            && let Some(body) = braced(source, offset)
        {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            let rule = attr_values(&attrs, "rename_all").pop();
            if is_struct.is_some() {
                let default = attrs.contains("#[serde(default)]");
                let fields = parse_fields(body, default, rule.as_deref());
                types.insert(name, TypeDef::Struct(fields));
            } else {
                let members = split_members(body);
                if members.iter().all(|m| !m.text.contains(['{', '('])) {
                    let values = members
                        .iter()
                        .map(|m| {
                            attr_values(&m.attrs, "rename")
                                .pop()
                                .unwrap_or_else(|| apply_case(m.text.trim(), rule.as_deref()))
                        })
                        .collect();
                    types.insert(name, TypeDef::UnitEnum(values));
                }
            }
            attrs.clear();
        } else if !trimmed.starts_with("//") {
            attrs.clear();
        }
        offset += line.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_command_enum() {
        assert!(commands(true).count() > 150);
        assert!(commands(false).count() > 90);
        let transform = command("set_transform", true).expect("set_transform");
        assert!(
            transform
                .fields
                .iter()
                .any(|f| f.name == "id" && f.required)
        );
        assert!(
            transform
                .fields
                .iter()
                .any(|f| f.name == "position" && !f.required)
        );
    }

    #[test]
    fn flattens_payloads() {
        let button = command("add_player_ui_button", true).expect("button");
        let field = button
            .fields
            .iter()
            .find(|f| f.name == "transparencyBackground")
            .expect("flattened field");
        let described = describe_field("add_player_ui_button", field);
        assert_eq!(described["range"], "0..100 (percent)");
    }

    #[test]
    fn describes_nested_structs_and_enum_values() {
        let ai = command("set_npc_ai", true).expect("set_npc_ai");
        let config = ai.fields.iter().find(|f| f.name == "config").unwrap();
        let described = describe_field("set_npc_ai", config);
        let nested = described["fields"].as_array().expect("nested");
        assert!(
            nested
                .iter()
                .any(|f| f["values"] == json!(["idle", "patrol", "chase"]))
        );
    }

    #[test]
    fn rejects_unknown_top_level_and_nested_fields() {
        let typo = json!({"cmd":"set_transform","id":1,"postion":[0.0,0.0,0.0]});
        assert!(
            check_unknown_fields(true, &typo)
                .unwrap_err()
                .contains("postion")
        );
        let nested = json!({"cmd":"set_npc_ai","id":1,"config":{"sped":1.0}});
        assert!(
            check_unknown_fields(true, &nested)
                .unwrap_err()
                .contains("config.sped")
        );
        let renamed = json!({"cmd":"play_animation","id":1,"animation_id":"a","loop":true});
        assert!(check_unknown_fields(true, &renamed).is_ok());
    }

    #[test]
    fn ranges_point_at_real_fields() {
        for (cmd, path, _) in RANGES.iter().filter(|(c, _, _)| *c != "*") {
            let item = command(cmd, true)
                .or_else(|| command(cmd, false))
                .unwrap_or_else(|| panic!("command {cmd}"));
            let root = path.split('.').next().unwrap();
            assert!(
                item.fields.iter().any(|f| f.name == root),
                "{cmd} has no field {root}"
            );
        }
    }

    fn is_numeric(ty: &str) -> bool {
        ty.split(|c: char| !c.is_alphanumeric()).any(|part| {
            matches!(
                part,
                "f32"
                    | "f64"
                    | "u8"
                    | "u16"
                    | "u32"
                    | "u64"
                    | "usize"
                    | "i8"
                    | "i16"
                    | "i32"
                    | "i64"
                    | "isize"
            )
        })
    }

    fn missing_ranges(cmd: &str, described: &Value, path: &str, out: &mut Vec<String>) {
        let ty = described["type"].as_str().unwrap_or_default();
        if is_numeric(ty) && described.get("range").is_none() {
            out.push(format!("{cmd} {path}: {ty}"));
        }
        for nested in described["fields"].as_array().into_iter().flatten() {
            let name = nested["name"].as_str().unwrap_or_default();
            missing_ranges(cmd, nested, &format!("{path}.{name}"), out);
        }
    }

    /// A new numeric field needs its engine limit, or "unbounded", in `RANGES`.
    #[test]
    fn every_numeric_field_documents_its_range() {
        let mut missing = Vec::new();
        for is_3d in [true, false] {
            for item in commands(is_3d) {
                for field in &item.fields {
                    let described = describe_field(&item.name, field);
                    missing_ranges(&item.name, &described, &field.name, &mut missing);
                }
            }
        }
        assert!(missing.is_empty(), "no range for:\n{}", missing.join("\n"));
    }
}
