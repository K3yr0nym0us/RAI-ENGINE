use serde_json::{Value, json};

use crate::editor::mcp::schema;

#[derive(Clone, Copy)]
struct FieldSpec {
    name: &'static str,
    note: &'static str,
}

#[derive(Clone, Copy)]
struct CommandSpec {
    cmd: &'static str,
    scope: &'static str, // "common" | "2d" | "3d"
    summary: &'static str,
    fields: &'static [FieldSpec],
    example: fn() -> Value,
}

const fn f(name: &'static str, note: &'static str) -> FieldSpec {
    FieldSpec { name, note }
}

fn specs() -> &'static [CommandSpec] {
    const SPECS: &[CommandSpec] = &[
        CommandSpec {
            cmd: "ping",
            scope: "common",
            summary: "Health check.",
            fields: &[],
            example: || json!({"cmd":"ping"}),
        },
        CommandSpec {
            cmd: "export_save_snapshot",
            scope: "common",
            summary: "Request a save snapshot from the running engine.",
            fields: &[],
            example: || json!({"cmd":"export_save_snapshot"}),
        },
        CommandSpec {
            cmd: "set_transform",
            scope: "common",
            summary: "Set entity transform (partial updates allowed).",
            fields: &[
                f("id", "Entity id."),
                f("position", "World position."),
                f("rotation", "Quaternion xyzw."),
                f("scale", "Scale."),
                f("position_axis", "Single-axis position."),
                f("scale_axis", "Single-axis scale."),
                f("rotation_euler_delta", "Euler delta (3D)."),
                f("rotation_euler_degrees", "Absolute euler degrees (3D)."),
            ],
            example: || json!({"cmd":"set_transform","id":1,"position":[0.0,0.0,0.0]}),
        },
        CommandSpec {
            cmd: "set_entity_name",
            scope: "common",
            summary: "Rename an entity.",
            fields: &[
                f("id", "Entity id."),
                f("name", "New name."),
                f("force", "Force rename."),
            ],
            example: || json!({"cmd":"set_entity_name","id":1,"name":"Player"}),
        },
        CommandSpec {
            cmd: "remove_entity",
            scope: "common",
            summary: "Remove an entity by id.",
            fields: &[f("id", "Entity id.")],
            example: || json!({"cmd":"remove_entity","id":1}),
        },
        CommandSpec {
            cmd: "deselect_entity",
            scope: "common",
            summary: "Clear entity selection.",
            fields: &[],
            example: || json!({"cmd":"deselect_entity"}),
        },
        CommandSpec {
            cmd: "set_physics",
            scope: "common",
            summary: "Enable/configure entity physics.",
            fields: &[
                f("id", "Entity id."),
                f("enabled", "Physics enabled."),
                f("body_type", "Body type (engine-specific)."),
            ],
            example: || json!({"cmd":"set_physics","id":1,"enabled":true,"body_type":"dynamic"}),
        },
        CommandSpec {
            cmd: "eval_rhai_snippet",
            scope: "common",
            summary: "Evaluate Rhai source in the live engine (engine.* API).",
            fields: &[f("source", "Rhai source code.")],
            example: || json!({"cmd":"eval_rhai_snippet","source":"1 + 1"}),
        },
        CommandSpec {
            cmd: "set_debug_mode",
            scope: "common",
            summary: "Toggle debug rendering mode.",
            fields: &[f("show", "Enable debug mode.")],
            example: || json!({"cmd":"set_debug_mode","show":true}),
        },
        CommandSpec {
            cmd: "set_preview_playing",
            scope: "common",
            summary: "Start/stop editor preview play mode.",
            fields: &[f("playing", "Playing state.")],
            example: || json!({"cmd":"set_preview_playing","playing":true}),
        },
        CommandSpec {
            cmd: "list_entities",
            scope: "3d",
            summary: "Request the 3D entity list (engine responds with entity_list event). Prefer the list_entities MCP tool.",
            fields: &[],
            example: || json!({"cmd":"list_entities"}),
        },
        CommandSpec {
            cmd: "list_particle_emitters",
            scope: "3d",
            summary: "Request the live particle emitter list (engine responds with particle_emitter_list event). Prefer the list_particle_emitters MCP tool.",
            fields: &[],
            example: || json!({"cmd":"list_particle_emitters"}),
        },
        CommandSpec {
            cmd: "capture_viewport",
            scope: "3d",
            summary: "Capture viewport to a PNG path (engine responds with viewport_captured). Prefer the screenshot MCP tool; raw engine_command rejects this.",
            fields: &[f("path", "Absolute output PNG path chosen by editor.")],
            example: || json!({"cmd":"capture_viewport","path":"C:/tmp/viewport.png"}),
        },
        CommandSpec {
            cmd: "export_glb",
            scope: "3d",
            summary: "Export figures and merged/sculpted meshes to one .glb file in the background (background_task progress; engine responds with glb_exported, including warnings for skipped entities). Imported/skinned models are skipped. With fused=true the selection is boolean-unioned in memory for the export only (matches fuse then export; scene, undo, dirty, ids, saves and physics stay untouched; two or more fusible pieces required and non-fusible pieces fail explicitly).",
            fields: &[
                f(
                    "ids",
                    "Entity ids to export together (relative placement preserved).",
                ),
                f(
                    "path",
                    "Absolute output .glb path; source assets are never overwritten.",
                ),
                f(
                    "max_texture_side",
                    "Longest texture side in px: 512, 1024 (default), 2048 or 4096.",
                ),
                f(
                    "fused",
                    "true = export as if fused (temporary in-memory union, scene untouched); false/omitted = separate nodes per piece.",
                ),
            ],
            example: || json!({"cmd":"export_glb","ids":[1,2],"path":"C:/tmp/model.glb"}),
        },
        CommandSpec {
            cmd: "set_piece_animation",
            scope: "3d",
            summary: "Upsert a piece animation clip (keyframed TRS over separate scene pieces). Edits are undoable and saved with the project.",
            fields: &[
                f(
                    "clip",
                    "Clip object: {id,name,duration,loop,reverse,tracks:[{entity_id,pivot,rest_position,rest_rotation,rest_scale,keyframes:[{time,position,rotation,scale,interpolation}]}]}.",
                ),
                f("track_undo", "Record undo (default true)."),
            ],
            example: || json!({"cmd":"set_piece_animation","clip":{"id":"anim_door","name":"Door","duration":1.0,"loop":false,"reverse":false,"tracks":[{"entity_id":1,"pivot":[-0.5,0.0,0.0],"rest_position":[0.0,0.0,0.0],"rest_rotation":[0.0,0.0,0.0,1.0],"rest_scale":[1.0,1.0,1.0],"keyframes":[{"time":0.0,"position":[0.0,0.0,0.0],"rotation":[0.0,0.0,0.0,1.0],"scale":[1.0,1.0,1.0],"interpolation":"linear"},{"time":1.0,"position":[0.0,0.0,0.0],"rotation":[0.0,0.0,0.70710677,0.70710677],"scale":[1.0,1.0,1.0],"interpolation":"ease"}]}]}}),
        },
        CommandSpec {
            cmd: "remove_piece_animation",
            scope: "3d",
            summary: "Remove a piece animation clip by stable id.",
            fields: &[
                f("id", "Clip id."),
                f("track_undo", "Record undo (default true)."),
            ],
            example: || json!({"cmd":"remove_piece_animation","id":"anim_door"}),
        },
        CommandSpec {
            cmd: "play_piece_animation",
            scope: "3d",
            summary: "Play a piece animation clip by stable id (forward or reverse). preview=true restores transforms on stop.",
            fields: &[
                f("clip_id", "Stable clip id."),
                f(
                    "entity_id",
                    "Optional entity id that must belong to the clip.",
                ),
                f("reverse", "Play backwards (default false)."),
                f(
                    "preview",
                    "Editor preview; restored on stop (default false).",
                ),
            ],
            example: || json!({"cmd":"play_piece_animation","clip_id":"anim_door","reverse":false}),
        },
        CommandSpec {
            cmd: "stop_piece_animation",
            scope: "3d",
            summary: "Stop one piece animation clip or all active piece clips.",
            fields: &[
                f("clip_id", "Clip id; omit to stop all."),
                f("preview", "Restore preview transforms (default false)."),
            ],
            example: || json!({"cmd":"stop_piece_animation","clip_id":"anim_door"}),
        },
        CommandSpec {
            cmd: "scrub_piece_animation",
            scope: "3d",
            summary: "Hold a piece animation clip at a time (seconds) for timeline scrubbing.",
            fields: &[
                f("clip_id", "Stable clip id."),
                f("time", "Time in seconds, clamped to clip duration."),
            ],
            example: || json!({"cmd":"scrub_piece_animation","clip_id":"anim_door","time":0.5}),
        },
        CommandSpec {
            cmd: "spawn_editor_box",
            scope: "3d",
            summary: "Create a placed primitive (shape/size/rotation/color/texture/collision/physics/interactable) in one call. Backward compatible with cube spawn.",
            fields: &[
                f("name", "Entity name; omitted picks a numbered default."),
                f("position", "Position (default origin)."),
                f("scale", "Scale (width,height,depth), default 1."),
                f(
                    "shape",
                    "cube|cylinder|sphere|ramp|stairs|cone|pyramid|triangular_prism|hexagonal_prism|capsule|hemisphere|torus|tube|arch (default cube).",
                ),
                f("rotation", "Quaternion [x,y,z,w]."),
                f("color", "RGBA 0..1 skin color; alpha < 0.98 is glass."),
                f(
                    "texture_path",
                    "Image file, or library:<id> from list_textures.",
                ),
                f("texture_repeat", "UV tiling/repeat [u,v]."),
                f("steps", "Stairs step count."),
                f("collision", "Collision enabled (default true)."),
                f(
                    "physics_enabled",
                    "Physics body on/off (default follows collision).",
                ),
                f("physics_type", "static|dynamic|kinematic (default static)."),
                f(
                    "interactable",
                    "{enabled, key, once, max_distance, tooltip_id, tooltip_distance, trigger, action, action_name, highlight, highlight_color}; same fields as set_interactable.",
                ),
                f(
                    "edge_radii",
                    "Optional cube edge fillet radii [f32;12] in world metres (order: 0 front_left,1 front_right,2 back_right,3 back_left, 4 top_front,5 top_right,6 top_back,7 top_left, 8 bottom_front,9 bottom_right,10 bottom_back,11 bottom_left). Cube only; 0 = sharp.",
                ),
            ],
            example: || json!({"cmd":"spawn_editor_box","name":"Box","position":[0.0,0.0,0.0],"scale":[2.0,1.0,2.0],"shape":"cube","collision":true}),
        },
        CommandSpec {
            cmd: "set_npc_ai",
            scope: "3d",
            summary: "Set how an NPC behaves in play mode: stand still, patrol or chase the player and hurt them on contact. Marks the entity as NPC.",
            fields: &[
                f("id", "Entity id."),
                f(
                    "config",
                    "{behavior: idle|patrol|chase, speed m/s, vision_range m, patrol_radius m, damage per hit}. Missing fields take defaults.",
                ),
            ],
            example: || json!({"cmd":"set_npc_ai","id":1,"config":{"behavior":"chase","speed":2.5,"vision_range":10.0,"damage":10.0}}),
        },
        CommandSpec {
            cmd: "set_box_shape",
            scope: "3d",
            summary: "Update a placed shape entity (shape/size/color/texture/tiling/steps/collision). color[3] (alpha) is the glass transparency: 1 = solid, lower = see-through crystal tinted by color[0..3] with glossy edges (capped at min 0.10 so it stays visible). Rebuilds mesh and collider live.",
            fields: &[
                f("id", "Entity id."),
                f(
                    "shape",
                    "BoxShapeSnapshot payload (shape,width,height,depth,color,texture_path,texture_repeat,steps,collision,edge_radii?). Send it complete: missing fields take defaults. texture_path accepts library:<id> from list_textures. color is RGBA 0..1: alpha below 0.98 makes the figure glass (blend pass, Fresnel edges, no shadows). edge_radii are cube-only per-edge fillet radii in world metres.",
                ),
            ],
            example: || json!({"cmd":"set_box_shape","id":1,"shape":{"shape":"cube","width":1.0,"height":1.0,"depth":1.0,"color":[0.8,0.8,0.8,1.0],"texture_path":null,"texture_repeat":[1.0,1.0],"steps":6,"collision":true}}),
        },
        CommandSpec {
            cmd: "set_entity_material",
            scope: "3d",
            summary: "Set texture, color and/or tiling of a figure or merged entity in one undoable step, on chosen material indices or all, or copy the material of another entity. Keeps real-size UV tiling when texture_repeat changes.",
            fields: &[
                f("id", "Entity id (figure or merged entity)."),
                f(
                    "texture_path",
                    "Image path or library:<id> from list_textures; null or empty clears it; omit to keep.",
                ),
                f("color", "RGBA 0..1 (alpha below 0.98 = glass)."),
                f("texture_repeat", "UV tiling [u,v] >= 0.01."),
                f(
                    "material_indices",
                    "Material indices from list_entities material.materials (stable index); omitted = all. Figures only accept 0.",
                ),
                f(
                    "copy_material",
                    "{id, material_index?} entity to copy texture, color and repeat from (material_index defaults 0). Explicit fields override it.",
                ),
            ],
            example: || json!({"cmd":"set_entity_material","id":1,"texture_path":"library:brick","color":[1.0,1.0,1.0,1.0],"texture_repeat":[2.0,2.0]}),
        },
        CommandSpec {
            cmd: "set_edge_radius",
            scope: "3d",
            summary: "Set fillet radius on cube figure edges (0 removes); only listed edges change. Undoable. Cube figures only; radii are clamped so adjacent edges never overlap.",
            fields: &[
                f("id", "Cube figure entity id."),
                f(
                    "edges",
                    "Edge name array (front_left, front_right, back_right, back_left, top_front, top_right, top_back, top_left, bottom_front, bottom_right, bottom_back, bottom_left) or preset: all | vertical | top | bottom.",
                ),
                f("radius", "World metres >= 0 (0 removes rounding)."),
            ],
            example: || json!({"cmd":"set_edge_radius","id":1,"edges":"all","radius":0.05}),
        },
        CommandSpec {
            cmd: "fuse_entities",
            scope: "3d",
            summary: "Boolean union of two or more figures or already-merged entities into one entity, removing hidden/internal faces, on a background thread: background_task progress, then entities_pasted/entities_merged; wait_for entities_merged and read parent_id (createdIds stays empty at dispatch). Imported/skinned models and characters are rejected.",
            fields: &[f(
                "ids",
                "Entity ids; the first one keeps name and scripts.",
            )],
            example: || json!({"cmd":"fuse_entities","ids":[1,2]}),
        },
        CommandSpec {
            cmd: "copy_entities",
            scope: "3d",
            summary: "Copy figures, merged entities or imported models to the engine clipboard.",
            fields: &[f("ids", "Entity ids.")],
            example: || json!({"cmd":"copy_entities","ids":[1]}),
        },
        CommandSpec {
            cmd: "paste_entities",
            scope: "3d",
            summary: "Paste the clipboard as new entities keeping their layout.",
            fields: &[f(
                "screen",
                "Viewport pixel; omitted = offset from the originals.",
            )],
            example: || json!({"cmd":"paste_entities"}),
        },
        CommandSpec {
            cmd: "delete_entities",
            scope: "3d",
            summary: "Delete several entities as one undo step (player and camera are refused; the sun is only hidden).",
            fields: &[f("ids", "Entity ids.")],
            example: || json!({"cmd":"delete_entities","ids":[1,2]}),
        },
        CommandSpec {
            cmd: "set_sun_hidden",
            scope: "3d",
            summary: "Hide or restore the sun (no light, shadows or gizmo while hidden).",
            fields: &[f("hidden", "true hides, false restores.")],
            example: || json!({"cmd":"set_sun_hidden","hidden":false}),
        },
        CommandSpec {
            cmd: "capture_blueprint_geometry",
            scope: "3d",
            summary: "Emit the geometry of a figure or merged entity for its blueprint.",
            fields: &[
                f("id", "Source entity id."),
                f("blueprint_id", "Blueprint that stores it."),
            ],
            example: || json!({"cmd":"capture_blueprint_geometry","id":1,"blueprint_id":"bp_1"}),
        },
        CommandSpec {
            cmd: "capture_blueprint_group",
            scope: "3d",
            summary: "Emit the relative layout, parts and metadata of several entities for a group blueprint (answers blueprint_group_geometry).",
            fields: &[
                f("blueprint_id", "Blueprint that stores it."),
                f("ids", "Source entity ids; the first one is the root."),
            ],
            example: || json!({"cmd":"capture_blueprint_group","blueprint_id":"bp_1","ids":[1,2]}),
        },
        CommandSpec {
            cmd: "spawn_blueprint_instance",
            scope: "3d",
            summary: "Instantiate a single or group blueprint with final configuration in one call without activating a tool.",
            fields: &[
                f(
                    "blueprint",
                    "Blueprint placement metadata (blueprint_id, model or parts, ...).",
                ),
                f("position", "World position of the blueprint root."),
                f("rotation", "Optional root quaternion override."),
                f("scale", "Optional root scale override."),
                f("name", "Optional root entity name."),
                f("collision", "Optional collision override for every part."),
                f(
                    "physics_enabled",
                    "Optional physics override for every part.",
                ),
                f("physics_type", "Optional physics body type override."),
                f(
                    "interactable",
                    "Optional interaction setup on the root (same fields as set_interactable).",
                ),
            ],
            example: || json!({"cmd":"spawn_blueprint_instance","blueprint":{"blueprint_id":"bp_1","model":"model_box"},"position":[0.0,0.0,0.0]}),
        },
        CommandSpec {
            cmd: "sculpt_object",
            scope: "3d",
            summary: "Deform a figure or merged entity with brush strokes (world space); one call is one undo step. Imported models and characters are excluded. Answers object_sculpted; check the result with the screenshot tool.",
            fields: &[
                f("id", "Entity id."),
                f(
                    "strokes",
                    "1..256 of {mode: push|pull|smooth|flatten|inflate|pinch, position [x,y,z] on the surface, radius m (0.35), strength 0..1 (0.5), falloff 0..1 (0.75), direction [x,y,z] for push/pull/flatten (default surface normal), invert, repeat 1..32}. push/pull/inflate move strength*radius/2 per dab.",
                ),
                f(
                    "detail",
                    "low|medium|high subdivision under the brush (medium).",
                ),
                f(
                    "symmetry",
                    "[x,y,z] booleans: mirror on the entity local axes.",
                ),
            ],
            example: || json!({"cmd":"sculpt_object","id":1,"strokes":[{"mode":"pull","position":[0.0,1.0,0.0],"radius":0.4,"strength":0.6,"repeat":2}]}),
        },
        CommandSpec {
            cmd: "reset_sculpt",
            scope: "3d",
            summary: "Bring a sculpted entity back to its original shape (undoable).",
            fields: &[f("id", "Entity id.")],
            example: || json!({"cmd":"reset_sculpt","id":1}),
        },
        CommandSpec {
            cmd: "set_sculpt_tool",
            scope: "3d",
            summary: "Activate the viewport sculpt brush for the user. Agents should use sculpt_object instead.",
            fields: &[
                f("mode", "push|pull|smooth|flatten|inflate|pinch."),
                f("radius", "Metres."),
                f("strength", "0..1."),
                f("falloff", "0..1."),
                f("detail", "low|medium|high."),
                f("symmetry", "[x,y,z] booleans."),
            ],
            example: || json!({"cmd":"set_sculpt_tool","mode":"pull"}),
        },
        CommandSpec {
            cmd: "cut_entity",
            scope: "3d",
            summary: "Boolean-cut a figure or merged entity with a real hole (circle, square, rectangle or triangle), on a background thread; one undo step, entity id kept. Answers entity_cut (source_id, result_id); imported/skinned models are rejected and misses or whole-object deletions are errors.",
            fields: &[
                f("id", "Entity id (figure or merged entity)."),
                f("shape", "circle | square | rectangle | triangle."),
                f("position", "World centre of the cut on the surface."),
                f("normal", "Cut direction into the object [x,y,z]."),
                f("width", "Metres; diameter for circle, side for square."),
                f("height", "Metres; ignored for circle and square."),
                f(
                    "depth",
                    "Optional metres into the object; absent cuts through.",
                ),
                f("rotation_degrees", "Degrees about the cut normal."),
            ],
            example: || json!({"cmd":"cut_entity","id":1,"shape":"circle","position":[0.0,1.0,0.5],"normal":[0.0,0.0,-1.0],"width":0.5,"height":0.5}),
        },
        CommandSpec {
            cmd: "set_cut_tool",
            scope: "3d",
            summary: "Activate or update the interactive cut tool: the cutter volume ghost follows the cursor, left click cuts every figure/merged solid it covers in one undo step, Q/E rotate, +/- resize, wheel moves height and Esc exits (disabled in play). Agents should use cut_entity instead.",
            fields: &[
                f("active", "true activates or updates, false exits."),
                f("shape", "circle | square | rectangle | triangle."),
                f("width", "Metres; diameter for circle, side for square."),
                f("height", "Metres; ignored for circle and square."),
                f(
                    "depth",
                    "Optional metres into the object; absent cuts through.",
                ),
                f("rotation_degrees", "Degrees about the cut normal."),
                f("height_offset", "Optional vertical ghost offset in metres."),
            ],
            example: || json!({"cmd":"set_cut_tool","active":true,"shape":"circle","width":0.5,"height":0.5,"rotation_degrees":0.0,"height_offset":0.0}),
        },
        CommandSpec {
            cmd: "set_world_bounds",
            scope: "3d",
            summary: "Set world bounds.",
            fields: &[
                f("north", "North bound."),
                f("south", "South bound."),
                f("east", "East bound."),
                f("west", "West bound."),
                f("height", "Optional world height."),
            ],
            example: || json!({"cmd":"set_world_bounds","north":10.0,"south":-10.0,"east":10.0,"west":-10.0}),
        },
        CommandSpec {
            cmd: "set_player_max_life",
            scope: "common",
            summary: "Set the global maximum life of the player (play starts full). Works without any HUD life bar; ignored during play.",
            fields: &[f("max_health", "Maximum life, greater than 0.")],
            example: || json!({"cmd":"set_player_max_life","max_health":100.0}),
        },
        CommandSpec {
            cmd: "get_models_list",
            scope: "3d",
            summary: "Request loaded model assets list.",
            fields: &[],
            example: || json!({"cmd":"get_models_list"}),
        },
        CommandSpec {
            cmd: "create_editor_scene",
            scope: "3d",
            summary: "Create a new editor scene (3D).",
            fields: &[f("name", "Scene name.")],
            example: || json!({"cmd":"create_editor_scene","name":"Scene-01"}),
        },
        CommandSpec {
            cmd: "switch_editor_scene",
            scope: "3d",
            summary: "Switch active editor scene (3D).",
            fields: &[
                f("scene_id", "Target scene id."),
                f(
                    "discard_changes",
                    "Optional: drop unsaved changes of the active scene.",
                ),
            ],
            example: || json!({"cmd":"switch_editor_scene","scene_id":1}),
        },
        CommandSpec {
            cmd: "delete_editor_scene",
            scope: "3d",
            summary: "Delete an editor scene (3D).",
            fields: &[f("scene_id", "Scene id.")],
            example: || json!({"cmd":"delete_editor_scene","scene_id":1}),
        },
        CommandSpec {
            cmd: "add_particle_emitter",
            scope: "3d",
            summary: "Create or replace a particle emitter (preset of the material plus overrides). Material `light` is a stationary glowing orb; `fire` also emits a warm flickering point light from the flame body. Both light the scene and optionally cast omnidirectional shadows. Use set_particle_emitter to patch an existing one.",
            fields: &[
                f("id", "UI emitter id (upsert key)."),
                f(
                    "material",
                    "fire|smoke|fog|light|sand|water (rain/snow/fog via set_particle_environment).",
                ),
                f("position", "World position."),
                f(
                    "enabled",
                    "false hides orb, particles, light and shadows; keeps settings.",
                ),
                f("color", "RGB 0..1; light color or liquid tint."),
                f("size", "Metres; light: orb radius."),
                f(
                    "intensity",
                    "light/fire: point light intensity (0..20); fire scales with size/rate.",
                ),
                f(
                    "range",
                    "light/fire: reach in metres (0.5..60); attenuation reaches zero at range.",
                ),
                f(
                    "cast_shadows",
                    "light/fire: render omnidirectional shadows (max 4 shadowed lights).",
                ),
                f(
                    "light_enabled",
                    "fire: emit the flame light (default true; old saves turn on).",
                ),
                f("flicker", "fire: light flicker amount 0..1."),
            ],
            example: || {
                json!({
                    "cmd":"add_particle_emitter",
                    "id":6917529027641081857u64,
                    "material":"light",
                    "position":[1.0,2.0,3.0],
                    "enabled":true,
                    "color":[1.0,0.94,0.82],
                    "size":0.5,
                    "intensity":4.0,
                    "range":15.0,
                    "cast_shadows":true
                })
            },
        },
        CommandSpec {
            cmd: "set_particle_emitter",
            scope: "3d",
            summary: "Update only the given keys of an existing emitter by id (enabled, position, color, size, intensity, range, cast_shadows, light_enabled, flicker and preset parameters). Settings not named are kept.",
            fields: &[
                f("id", "Existing emitter id."),
                f(
                    "enabled",
                    "false hides orb, particles, light and shadows; keeps settings.",
                ),
                f("position", "World position."),
                f("color", "RGB 0..1; light color or liquid tint."),
                f("size", "Metres; light: orb radius."),
                f("intensity", "light/fire: point light intensity (0..20)."),
                f("range", "light/fire: reach in metres (0.5..60)."),
                f(
                    "cast_shadows",
                    "light/fire: render omnidirectional shadows.",
                ),
                f("light_enabled", "fire: emit the flame light."),
                f("flicker", "fire: light flicker amount 0..1."),
            ],
            example: || {
                json!({
                    "cmd":"set_particle_emitter",
                    "id":6917529027641081857u64,
                    "enabled":false
                })
            },
        },
    ];
    SPECS
}

fn scope_matches(scope: &str, is_3d: bool) -> bool {
    match scope {
        "common" => true,
        "2d" => !is_3d,
        "3d" => is_3d,
        _ => false,
    }
}

/// Fields, types and ranges come from the IPC declarations; the curated specs
/// only add summaries, notes and examples.
pub(crate) fn describe(cmd: &str, is_3d: bool) -> Result<Value, String> {
    let cmd = cmd.trim();
    if cmd.is_empty() {
        return Err("describe_command requires a non-empty 'cmd'".into());
    }
    let engine = if is_3d { "3d" } else { "2d" };
    let spec = specs()
        .iter()
        .find(|s| s.cmd == cmd && scope_matches(s.scope, is_3d));
    let Some(item) = schema::command(cmd, is_3d) else {
        return Err(if schema::command(cmd, !is_3d).is_some() {
            format!("command '{cmd}' is not available for the active {engine} engine")
        } else {
            format!(
                "unknown command '{cmd}' for active {engine} engine. Use engine_catalog tool to list commands."
            )
        });
    };
    let fields: Vec<Value> = item
        .fields
        .iter()
        .map(|field| {
            let mut described = schema::describe_field(cmd, field);
            if let Some(curated) = spec.and_then(|s| s.fields.iter().find(|f| f.name == field.name))
            {
                described["note"] = json!(curated.note);
            }
            described
        })
        .collect();
    let example = spec.map(|s| (s.example)()).unwrap_or_else(|| {
        let mut example = json!({ "cmd": cmd });
        for field in item.fields.iter().filter(|f| f.required) {
            example[&field.name] = placeholder(&field.ty);
        }
        example
    });
    Ok(json!({
        "cmd": cmd,
        "scope": schema::scope_of(cmd, is_3d),
        "engine": engine,
        "summary": spec.map_or(item.doc.as_str(), |s| s.summary),
        "fields": fields,
        "example": example,
    }))
}

/// Stand-in value of a field type for generated examples.
fn placeholder(ty: &str) -> Value {
    if let Some(inner) = ty.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
        let (item, len) = inner.split_once(';').unwrap_or((inner, "0"));
        return Value::Array(vec![
            placeholder(item.trim());
            len.trim().parse().unwrap_or(0)
        ]);
    }
    if ty.starts_with("Vec<") {
        return json!([]);
    }
    match ty {
        "String" => json!("text"),
        "bool" => json!(true),
        "u8" | "u16" | "u32" | "u64" | "usize" | "i32" | "i64" => json!(1),
        "f32" | "f64" => json!(1.0),
        _ => json!({}),
    }
}

#[cfg(test)]
mod tests {
    use super::{describe, specs};
    use crate::editor::mcp::validate::validate_engine_command;
    use rai_engine_2d::ipc::EngineCommand2dOnly;
    use rai_engine_3d::ipc::EngineCommand3dOnly;
    use rai_engine_core::ipc::EngineCommandCommon;
    use serde_json::Value;

    fn is_3d_scope(scope: &str) -> bool {
        matches!(scope, "3d")
    }
    fn is_2d_scope(scope: &str) -> bool {
        matches!(scope, "2d")
    }

    #[test]
    fn every_spec_example_deserializes_for_declared_scope() {
        for spec in specs() {
            let example = (spec.example)();
            assert_eq!(example.get("cmd").and_then(Value::as_str), Some(spec.cmd));
            match spec.scope {
                "common" => {
                    let c: Result<EngineCommandCommon, _> = serde_json::from_value(example.clone());
                    assert!(
                        c.is_ok(),
                        "common example failed for {}: {:?}",
                        spec.cmd,
                        c.err()
                    );
                    assert!(
                        validate_engine_command(true, &example).is_ok(),
                        "3d validate {}",
                        spec.cmd
                    );
                    assert!(
                        validate_engine_command(false, &example).is_ok(),
                        "2d validate {}",
                        spec.cmd
                    );
                }
                "3d" => {
                    let p: Result<EngineCommand3dOnly, _> = serde_json::from_value(example.clone());
                    assert!(
                        p.is_ok(),
                        "3d example failed for {}: {:?}",
                        spec.cmd,
                        p.err()
                    );
                    assert!(
                        validate_engine_command(true, &example).is_ok(),
                        "3d validate {}",
                        spec.cmd
                    );
                }
                "2d" => {
                    let p: Result<EngineCommand2dOnly, _> = serde_json::from_value(example.clone());
                    assert!(
                        p.is_ok(),
                        "2d example failed for {}: {:?}",
                        spec.cmd,
                        p.err()
                    );
                    assert!(
                        validate_engine_command(false, &example).is_ok(),
                        "2d validate {}",
                        spec.cmd
                    );
                }
                other => panic!("unknown scope {other} for {}", spec.cmd),
            }
        }
    }

    #[test]
    fn describe_returns_example_and_fields() {
        let v = describe("set_transform", true).expect("describe");
        assert_eq!(v["cmd"], "set_transform");
        assert!(
            v["fields"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["name"] == "id" && f["required"] == true)
        );
        let example = v["example"].clone();
        assert!(validate_engine_command(true, &example).is_ok());
    }

    #[test]
    fn describe_rejects_wrong_engine_scope() {
        let err = describe("list_entities", false).unwrap_err();
        assert!(err.contains("not available"));
    }

    #[test]
    fn describe_unknown_command_points_to_catalog() {
        let err = describe("definitely_not_real", true).unwrap_err();
        assert!(err.contains("engine_catalog"));
    }

    #[test]
    fn minimal_probe_works_for_no_field_common_command() {
        // Sanity: fallback path should accept a real no-field command if not in specs.
        let v: Value = describe("undo", true).expect("undo");
        assert_eq!(v["cmd"], "undo");
        assert!(validate_engine_command(true, &v["example"]).is_ok());
    }

    #[test]
    fn curated_fields_exist_in_the_ipc_declarations() {
        for spec in specs() {
            let item = crate::editor::mcp::schema::command(spec.cmd, spec.scope != "2d")
                .unwrap_or_else(|| panic!("schema for {}", spec.cmd));
            for field in spec.fields {
                assert!(
                    item.fields.iter().any(|f| f.name == field.name),
                    "{}.{}",
                    spec.cmd,
                    field.name
                );
            }
        }
    }

    #[test]
    fn every_catalog_command_has_a_schema() {
        let catalog = crate::editor::mcp::catalog::engine_catalog(None, None);
        let mut missing = Vec::new();
        for (key, engines) in [
            ("common", &[true, false][..]),
            ("only2d", &[false][..]),
            ("only3d", &[true][..]),
        ] {
            for cmd in catalog[key].as_array().unwrap() {
                let cmd = cmd.as_str().unwrap();
                for is_3d in engines {
                    if describe(cmd, *is_3d).is_err() {
                        missing.push(format!("{key}:{cmd}"));
                    }
                }
            }
        }
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn scope_helpers_match() {
        assert!(is_3d_scope("3d"));
        assert!(is_2d_scope("2d"));
    }
}
