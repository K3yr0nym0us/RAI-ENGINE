use serde_json::{Value, json};

#[derive(Clone, Copy)]
struct FieldSpec {
    name: &'static str,
    ty: &'static str,
    required: bool,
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

const fn f(name: &'static str, ty: &'static str, required: bool, note: &'static str) -> FieldSpec {
    FieldSpec {
        name,
        ty,
        required,
        note,
    }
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
                f("id", "u32", true, "Entity id."),
                f("position", "[f32;3]", false, "World position."),
                f("rotation", "[f32;4]", false, "Quaternion xyzw."),
                f("scale", "[f32;3]", false, "Scale."),
                f(
                    "position_axis",
                    "{axis:u8,value:f32}",
                    false,
                    "Single-axis position.",
                ),
                f(
                    "scale_axis",
                    "{axis:u8,value:f32}",
                    false,
                    "Single-axis scale.",
                ),
                f(
                    "rotation_euler_delta",
                    "{axis:u8,degrees:f32}",
                    false,
                    "Euler delta (3D).",
                ),
                f(
                    "rotation_euler_degrees",
                    "[f32;3]",
                    false,
                    "Absolute euler degrees (3D).",
                ),
            ],
            example: || json!({"cmd":"set_transform","id":1,"position":[0.0,0.0,0.0]}),
        },
        CommandSpec {
            cmd: "set_entity_name",
            scope: "common",
            summary: "Rename an entity.",
            fields: &[
                f("id", "u32", true, "Entity id."),
                f("name", "string", true, "New name."),
                f("force", "bool", false, "Force rename."),
            ],
            example: || json!({"cmd":"set_entity_name","id":1,"name":"Player"}),
        },
        CommandSpec {
            cmd: "remove_entity",
            scope: "common",
            summary: "Remove an entity by id.",
            fields: &[f("id", "u32", true, "Entity id.")],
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
                f("id", "u32", true, "Entity id."),
                f("enabled", "bool", true, "Physics enabled."),
                f("body_type", "string", true, "Body type (engine-specific)."),
            ],
            example: || json!({"cmd":"set_physics","id":1,"enabled":true,"body_type":"dynamic"}),
        },
        CommandSpec {
            cmd: "eval_rhai_snippet",
            scope: "common",
            summary: "Evaluate Rhai source in the live engine (engine.* API).",
            fields: &[f("source", "string", true, "Rhai source code.")],
            example: || json!({"cmd":"eval_rhai_snippet","source":"1 + 1"}),
        },
        CommandSpec {
            cmd: "set_debug_mode",
            scope: "common",
            summary: "Toggle debug rendering mode.",
            fields: &[f("show", "bool", true, "Enable debug mode.")],
            example: || json!({"cmd":"set_debug_mode","show":true}),
        },
        CommandSpec {
            cmd: "set_preview_playing",
            scope: "common",
            summary: "Start/stop editor preview play mode.",
            fields: &[f("playing", "bool", true, "Playing state.")],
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
            cmd: "capture_viewport",
            scope: "3d",
            summary: "Capture viewport to a PNG path (engine responds with viewport_captured). Prefer the screenshot MCP tool; raw engine_command rejects this.",
            fields: &[f(
                "path",
                "string",
                true,
                "Absolute output PNG path chosen by editor.",
            )],
            example: || json!({"cmd":"capture_viewport","path":"C:/tmp/viewport.png"}),
        },
        CommandSpec {
            cmd: "spawn_editor_box",
            scope: "3d",
            summary: "Spawn a user primitive shape (cube/cylinder/sphere/ramp/stairs). Backward compatible with cube spawn.",
            fields: &[
                f("name", "string", true, "Entity name."),
                f("position", "[f32;3]", true, "Position."),
                f("scale", "[f32;3]", true, "Scale (width,height,depth)."),
                f(
                    "shape",
                    "string",
                    false,
                    "cube|cylinder|sphere|ramp|stairs|cone|pyramid|triangular_prism|hexagonal_prism|capsule|hemisphere|torus|tube|arch (default cube).",
                ),
                f("rotation", "[f32;4]", false, "Quaternion [x,y,z,w]."),
                f("color", "[f32;4]", false, "RGBA 0..1 skin color."),
                f(
                    "texture_path",
                    "string",
                    false,
                    "Image texture path for skin.",
                ),
                f(
                    "texture_repeat",
                    "[f32;2]",
                    false,
                    "UV tiling/repeat [u,v].",
                ),
                f("steps", "u32", false, "Stairs step count."),
                f(
                    "collision",
                    "bool",
                    false,
                    "Collision enabled (default true).",
                ),
            ],
            example: || json!({"cmd":"spawn_editor_box","name":"Box","position":[0.0,0.0,0.0],"scale":[2.0,1.0,2.0],"shape":"cube","collision":true}),
        },
        CommandSpec {
            cmd: "set_npc_ai",
            scope: "3d",
            summary: "Set how an NPC behaves in play mode: stand still, patrol or chase the player and hurt them on contact. Marks the entity as NPC.",
            fields: &[
                f("id", "u32", true, "Entity id."),
                f(
                    "config",
                    "object",
                    true,
                    "{behavior: idle|patrol|chase, speed m/s, vision_range m, patrol_radius m, damage per hit}. Missing fields take defaults.",
                ),
            ],
            example: || json!({"cmd":"set_npc_ai","id":1,"config":{"behavior":"chase","speed":2.5,"vision_range":10.0,"damage":10.0}}),
        },
        CommandSpec {
            cmd: "set_box_shape",
            scope: "3d",
            summary: "Update a placed shape entity (shape/size/color/texture/tiling/steps/collision). Rebuilds mesh and collider live.",
            fields: &[
                f("id", "u32", true, "Entity id."),
                f(
                    "shape",
                    "object",
                    true,
                    "BoxShapeSnapshot payload (shape,width,height,depth,color,texture_path,texture_repeat,steps,collision).",
                ),
            ],
            example: || json!({"cmd":"set_box_shape","id":1,"shape":{"shape":"cube","width":1.0,"height":1.0,"depth":1.0,"color":[0.8,0.8,0.8,1.0],"texture_path":null,"texture_repeat":[1.0,1.0],"steps":6,"collision":true}}),
        },
        CommandSpec {
            cmd: "fuse_entities",
            scope: "3d",
            summary: "Boolean union of two or more figures (or merged entities) into one entity.",
            fields: &[f(
                "ids",
                "u32[]",
                true,
                "Entity ids; the first one keeps name and scripts.",
            )],
            example: || json!({"cmd":"fuse_entities","ids":[1,2]}),
        },
        CommandSpec {
            cmd: "copy_entities",
            scope: "3d",
            summary: "Copy figures, merged entities or imported models to the engine clipboard.",
            fields: &[f("ids", "u32[]", true, "Entity ids.")],
            example: || json!({"cmd":"copy_entities","ids":[1]}),
        },
        CommandSpec {
            cmd: "paste_entities",
            scope: "3d",
            summary: "Paste the clipboard as new entities keeping their layout.",
            fields: &[f(
                "screen",
                "[f32;2]",
                false,
                "Viewport pixel; omitted = offset from the originals.",
            )],
            example: || json!({"cmd":"paste_entities"}),
        },
        CommandSpec {
            cmd: "delete_entities",
            scope: "3d",
            summary: "Delete several entities as one undo step (player and camera are refused; the sun is only hidden).",
            fields: &[f("ids", "u32[]", true, "Entity ids.")],
            example: || json!({"cmd":"delete_entities","ids":[1,2]}),
        },
        CommandSpec {
            cmd: "set_sun_hidden",
            scope: "3d",
            summary: "Hide or restore the sun (no light, shadows or gizmo while hidden).",
            fields: &[f("hidden", "bool", true, "true hides, false restores.")],
            example: || json!({"cmd":"set_sun_hidden","hidden":false}),
        },
        CommandSpec {
            cmd: "capture_blueprint_geometry",
            scope: "3d",
            summary: "Emit the geometry of a figure or merged entity for its blueprint.",
            fields: &[
                f("id", "u32", true, "Source entity id."),
                f("blueprint_id", "string", true, "Blueprint that stores it."),
            ],
            example: || json!({"cmd":"capture_blueprint_geometry","id":1,"blueprint_id":"bp_1"}),
        },
        CommandSpec {
            cmd: "set_world_bounds",
            scope: "3d",
            summary: "Set world bounds.",
            fields: &[
                f("north", "f32", true, "North bound."),
                f("south", "f32", true, "South bound."),
                f("east", "f32", true, "East bound."),
                f("west", "f32", true, "West bound."),
                f("height", "f32", false, "Optional world height."),
            ],
            example: || json!({"cmd":"set_world_bounds","north":10.0,"south":-10.0,"east":10.0,"west":-10.0}),
        },
        CommandSpec {
            cmd: "set_player_max_life",
            scope: "common",
            summary: "Set the global maximum life of the player (play starts full). Works without any HUD life bar; ignored during play.",
            fields: &[f(
                "max_health",
                "f32",
                true,
                "Maximum life, greater than 0.",
            )],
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
            fields: &[f("name", "string", true, "Scene name.")],
            example: || json!({"cmd":"create_editor_scene","name":"Scene-01"}),
        },
        CommandSpec {
            cmd: "switch_editor_scene",
            scope: "3d",
            summary: "Switch active editor scene (3D).",
            fields: &[f("scene_id", "u32", true, "Target scene id.")],
            example: || json!({"cmd":"switch_editor_scene","scene_id":1}),
        },
        CommandSpec {
            cmd: "delete_editor_scene",
            scope: "3d",
            summary: "Delete an editor scene (3D).",
            fields: &[f("scene_id", "u32", true, "Scene id.")],
            example: || json!({"cmd":"delete_editor_scene","scene_id":1}),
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

pub(crate) fn describe(cmd: &str, is_3d: bool) -> Result<Value, String> {
    let cmd = cmd.trim();
    if cmd.is_empty() {
        return Err("describe_command requires a non-empty 'cmd'".into());
    }
    if let Some(spec) = specs().iter().find(|s| s.cmd == cmd) {
        if !scope_matches(spec.scope, is_3d) {
            return Err(format!(
                "command '{cmd}' is not available for the active {} engine (scope: {})",
                if is_3d { "3D" } else { "2D" },
                spec.scope
            ));
        }
        let fields: Vec<Value> = spec
            .fields
            .iter()
            .map(|f| {
                json!({
                    "name": f.name,
                    "type": f.ty,
                    "required": f.required,
                    "note": f.note,
                })
            })
            .collect();
        return Ok(json!({
            "cmd": spec.cmd,
            "scope": spec.scope,
            "engine": if is_3d { "3d" } else { "2d" },
            "summary": spec.summary,
            "fields": fields,
            "example": (spec.example)(),
        }));
    }

    // Fallback: accept command names that are real for the active engine.
    // We validate the minimal {"cmd": name} form; if it fails with unknown-variant,
    // the command is not supported. If it fails due to missing fields, it is real
    // but needs fields (we report that honestly).
    let probe = json!({"cmd": cmd});
    match crate::editor::mcp::validate::validate_engine_command(is_3d, &probe) {
        Ok(()) => Ok(json!({
            "cmd": cmd,
            "scope": "unknown",
            "engine": if is_3d { "3d" } else { "2d" },
            "summary": "Command accepted by the active engine. Use engine_catalog/engine_command for details.",
            "fields": [],
            "example": probe,
            "note": "No curated field spec; minimal form is accepted by validator."
        })),
        Err(err) => {
            let lower = err.to_ascii_lowercase();
            if lower.contains("unknown variant") || lower.contains("unknown command") {
                Err(format!(
                    "unknown command '{cmd}' for active {} engine. Use engine_catalog tool to list commands.",
                    if is_3d { "3D" } else { "2D" }
                ))
            } else {
                Err(format!(
                    "command '{cmd}' exists for active {} engine but requires fields: {err}. Use describe_command with a known command or engine_catalog; see engine_command validation.",
                    if is_3d { "3D" } else { "2D" }
                ))
            }
        }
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
    fn scope_helpers_match() {
        assert!(is_3d_scope("3d"));
        assert!(is_2d_scope("2d"));
    }
}
