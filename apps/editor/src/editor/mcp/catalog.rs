use serde_json::{Value, json};

pub(crate) fn tools() -> Vec<Value> {
    vec![
        json!({
            "name": "state",
            "description": "Inspect editor/engine state (selection, world, scenes, assets, UI, project, recent events).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "sections": {
                        "type": "array",
                        "items": {
                            "type": "string",
                            "enum": ["editor", "selection", "world", "scenes", "assets", "ui", "project", "events"]
                        }
                    }
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "engine_command",
            "description": "Send raw engine IPC command(s) to the running in-process 2D/3D engine. Commands are validated against the active engine before dispatch. Use describe_command for field/schema details. Use wait_for/match/timeout_ms to wait for a resulting engine event (for example save_snapshot_ready, entity_selected, rhai_snippet_result, editor_scenes_updated).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "command": {"type": "object"},
                    "commands": {"type": "array", "items": {"type": "object"}},
                    "wait_for": {"type": "string"},
                    "match": {"type": "object"},
                    "timeout_ms": {"type": "integer", "minimum": 0, "maximum": 120000, "default": 5000},
                    "include_ui": {"type": "boolean", "default": true}
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "engine_events",
            "description": "Read recent engine/editor events emitted by the running engine and editor MCP bridge.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": {"type": "integer", "minimum": 1, "maximum": 500, "default": 100},
                    "after_seq": {"type": "integer", "minimum": 0},
                    "event": {"type": "string"}
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "logs",
            "description": "Read recent engine/editor log lines (includes Rhai runtime warnings). Bounded ring buffer.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": {"type": "integer", "minimum": 1, "maximum": 1000, "default": 100},
                    "min_level": {"type": "string", "enum": ["error", "warn", "info", "debug", "trace"]},
                    "after_seq": {"type": "integer", "minimum": 0}
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "list_textures",
            "description": "List the built-in CC0 textures for figures (name, category, real-world tile size, downloaded or not). Apply one by passing its `texture_path` value (library:<id>) to spawn_editor_box, or to set_box_shape inside the figure's full shape payload. Omit texture_repeat (or send [1,1]) to tile it at its real size.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "category": {"type": "string"},
                    "name": {"type": "string", "description": "Case-insensitive match on id or name."}
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "describe_command",
            "description": "Describe an engine IPC command for the active engine: fields, types, required/optional and an example. Use before engine_command.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "cmd": {"type": "string"}
                },
                "required": ["cmd"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "list_entities",
            "description": "List scene entities from the running 3D engine. Sends list_entities and waits for entity_list. Returns a clear error on 2D.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "timeout_ms": {"type": "integer", "minimum": 0, "maximum": 120000, "default": 5000},
                    "include_ui": {"type": "boolean", "default": true}
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "screenshot",
            "description": "Capture the editor viewport as a PNG image (3D only), by default with the game HUD and menus as the player sees them. The editor chooses the temp path; returns MCP image content.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "timeout_ms": {"type": "integer", "minimum": 0, "maximum": 120000, "default": 5000},
                    "include_ui": {"type": "boolean", "default": true}
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "list_asset_files",
            "description": "Read-only listing of asset files under a directory. Allowed extensions: model/texture/image/sound/font. Bounded depth and count.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "dir": {"type": "string"}
                },
                "required": ["dir"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "eval_rhai",
            "description": "Run a Rhai snippet in the live engine via eval_rhai_snippet and wait for the rhai_snippet_result event.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": {"type": "string"},
                    "timeout_ms": {"type": "integer", "minimum": 0, "maximum": 120000, "default": 5000}
                },
                "required": ["source"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "editor_action",
            "description": "Run an editor action. open_panel (args.key: scenes/resources/entities/ui/herramientas/controles/camera/mundo). save_project (args.path: absolute project folder, new or empty; optional once the project is saved, required before; waits for editor_save_finished when requested). UI screens: list_screens, create_screen {scope: player|menu|belt|life, name}, update_screen {id, name?, active? (activates this HUD, inventory, belt or life bar in the current scene and deactivates the previous one), script?, open_key? (menu)}, delete_screen {id}, duplicate_screen {id} (independent copy local to the current scene, without open key; undo removes it), set_screen_scope {id, global} (share a screen with every scene, or keep it in the current one), edit_screen {id} (needed before adding or positioning HUD elements), end_edit_screen. Blueprints: list_blueprints, create_blueprint {entity_id} (send select_entity first), update_blueprint {id, name?, category?, scale?, rotation?, physics_enabled?, physics_type?, scripts?: [{name, source}]} (scripts also reach the source entity and instances that do not override them), delete_blueprint {id}. Interaction tooltips: list_tooltips, create_tooltip {name, entity_id, key?, trigger?: press|hold, action?: script|animation, script?, script_name?, animation_id?, max_distance?, tooltip_distance?, once?, highlight?, highlight_color?: [r,g,b]}, update_tooltip {id, ...same}, delete_tooltip {id}; assign one with set_interactable tooltip_id. Game input (3D, only while playing): simulate_input {type: key_down|key_up|key_tap|look|click_menu|release_all, key? (A-Z, 0-9, SPACE, TAB, ESC, ENTER, UP, DOWN, LEFT, RIGHT, CTRL, SHIFT, ALT, MOUSE_LEFT, MOUSE_RIGHT, MOUSE_MIDDLE; for click_menu the button key), yaw_degrees?, pitch_degrees?}. key_down holds until key_up or release_all; interact with key_tap of the interaction key.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["open_panel", "save_project", "list_screens", "create_screen", "update_screen", "delete_screen", "duplicate_screen", "set_screen_scope", "edit_screen", "end_edit_screen", "list_blueprints", "create_blueprint", "update_blueprint", "delete_blueprint", "list_tooltips", "create_tooltip", "update_tooltip", "delete_tooltip", "simulate_input"]},
                    "args": {"type": "object"},
                    "wait_for": {"type": "string"},
                    "match": {"type": "object"},
                    "timeout_ms": {"type": "integer", "minimum": 0, "maximum": 120000, "default": 5000}
                },
                "required": ["action"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "engine_catalog",
            "description": "List supported engine IPC command names by category and usage notes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "category": {"type": "string", "enum": ["all", "common", "2d", "3d"], "default": "all"}
                },
                "additionalProperties": false
            }
        }),
    ]
}

pub(crate) fn engine_catalog(category: Option<&str>) -> Value {
    let common = common_commands();
    let only2d = only2d_commands();
    let only3d = only3d_commands();
    let category = category.unwrap_or("all");
    let mut out = json!({
        "notes": [
            "Commands are validated against the active engine (2D or 3D) before dispatch.",
            "Missing/invalid fields are returned as MCP tool errors with the serde validation message.",
            "Use engine_command.command for one command or engine_command.commands for a batch.",
            "Use wait_for/match/timeout_ms to wait for a resulting engine event after dispatch.",
            "Use describe_command for per-command fields/types/example.",
            "Examples: {\"cmd\":\"export_save_snapshot\"} or {\"cmd\":\"set_transform\",\"id\":1,\"position\":[0,0,0]}."
        ],
        "examples": [
            {"cmd":"export_save_snapshot"},
            {"cmd":"set_transform","id":1,"position":[0.0,0.0,0.0]}
        ]
    });
    let obj = out.as_object_mut().expect("catalog object");
    match category {
        "common" => {
            obj.insert("common".into(), json!(common));
        }
        "2d" => {
            obj.insert("only2d".into(), json!(only2d));
        }
        "3d" => {
            obj.insert("only3d".into(), json!(only3d));
        }
        _ => {
            obj.insert("common".into(), json!(common));
            obj.insert("only2d".into(), json!(only2d));
            obj.insert("only3d".into(), json!(only3d));
        }
    }
    out
}

fn common_commands() -> &'static [&'static str] {
    &[
        "ping",
        "shutdown",
        "set_clear_color",
        "resize",
        "load_model",
        "replace_entity_model",
        "set_transform",
        "set_entity_name",
        "set_scene",
        "remove_entity",
        "deselect_entity",
        "set_world_size",
        "set_gravity",
        "set_grid_visible",
        "set_grid_cell_size",
        "set_target_fps",
        "set_ctrl_held",
        "set_physics",
        "set_active_tool",
        "play_audio",
        "stop_audio",
        "set_animation",
        "remove_animation",
        "set_default_animation",
        "play_animation",
        "stop_animation",
        "query_entity_animation_play_state",
        "load_script",
        "run_control_script",
        "set_control_bindings",
        "unload_script",
        "load_scene_visual_script",
        "eval_rhai_snippet",
        "load_sprite",
        "remove_sprite",
        "get_sprites_list",
        "load_sound",
        "remove_sound",
        "get_sounds_list",
        "load_font",
        "remove_font",
        "get_fonts_list",
        "load_hud_image",
        "remove_hud_image",
        "get_hud_images_list",
        "load_background_asset",
        "remove_background_asset",
        "get_backgrounds_list",
        "set_debug_mode",
        "set_preview_playing",
        "set_player_ui_edit_mode",
        "add_player_ui_text_box",
        "remove_player_ui_text_box",
        "add_player_ui_button",
        "add_player_ui_template",
        "remove_player_ui_button",
        "add_player_ui_text_input",
        "remove_player_ui_text_input",
        "add_player_ui_range",
        "remove_player_ui_range",
        "add_player_ui_select",
        "remove_player_ui_select",
        "add_player_ui_radio_group",
        "remove_player_ui_radio_group",
        "add_player_ui_life_bar",
        "remove_player_ui_life_bar",
        "set_player_max_life",
        "add_player_ui_image",
        "remove_player_ui_image",
        "set_player_ui_object_draw",
        "remove_player_ui_object",
        "set_player_ui_hud_element_props",
        "list_player_ui_elements",
        "set_player_ui_life_bar_script",
        "set_player_ui_button_script",
        "set_player_ui_object_style",
        "sync_player_ui_screens",
        "sync_ui_overlays",
        "sync_ui_selection",
        "sync_ui_menus",
        "undo",
        "redo",
        "reload_asset",
        "set_language",
        "set_formatting_locale",
        "set_autosave",
        "export_save_snapshot",
        "get_default_scene_name",
        "resend_all_model_clips",
        "apply_entity_restore",
    ]
}

fn only2d_commands() -> &'static [&'static str] {
    &[
        "load_scenario",
        "set_scenario_scale",
        "load_character",
        "set_character_scale",
        "clear_background",
        "play_animation_frame",
        "restore_animation_frame",
        "set_camera2d",
        "load_background",
        "set_pivot_edit_mode",
        "cancel_pivot_edit_mode",
        "set_logical_area_mode",
        "cancel_logical_area_mode",
        "create_collider_from_points",
        "create_execution_area_from_points",
        "set_vsync",
        "import_scene",
        "load_projectile",
        "set_projectile_config",
        "fire_projectile",
        "set_entity_hardness",
        "create_editor_scene",
        "switch_editor_scene",
        "delete_editor_scene",
        "notify_project_saved",
        "clear_editor_undo_redo",
    ]
}

fn only3d_commands() -> &'static [&'static str] {
    &[
        "spawn_cached_model",
        "spawn_quick_build_instance",
        "place_quick_build_at_cursor",
        "register_blueprint",
        "load_model_asset",
        "analyze_model_asset",
        "remove_model_asset",
        "get_models_list",
        "render_model_thumbnail",
        "globalize_model",
        "clear_scene_content",
        "set_world_bounds",
        "spawn_editor_box",
        "spawn_plane_area",
        "spawn_sun",
        "spawn_ground",
        "world_gen_set_library_path",
        "world_gen_set_config",
        "world_gen_start",
        "world_gen_stop",
        "world_gen_reset",
        "world_gen_unload",
        "world_gen_scatter",
        "set_directional_light",
        "set_play_character_spawn",
        "set_play_character_view",
        "set_graphics_texture_tier",
        "set_texture_detail_distance",
        "set_reflection_tier",
        "set_reflection_mode",
        "set_rt_tier",
        "set_reflection_raytracing",
        "set_reflection_probes",
        "spawn_reflection_probe",
        "set_reflection_debug_view",
        "set_ssr_debug_mode",
        "set_shadow_tier",
        "set_msaa_tier",
        "set_ssaa_tier",
        "set_world_radius",
        "set_taa",
        "set_model_lod",
        "set_camera_fov",
        "set_play_editor_frustum_distance",
        "set_entity_colision",
        "load_character",
        "create_editor_scene",
        "switch_editor_scene",
        "delete_editor_scene",
        "notify_project_saved",
        "clear_editor_undo_redo",
        "merge_entities",
        "fuse_entities",
        "copy_entities",
        "paste_entities",
        "delete_entities",
        "select_entity",
        "set_sun_hidden",
        "capture_blueprint_geometry",
        "set_animation_root_motion",
        "set_retarget_source",
        "remove_retarget_source",
        "list_entity_bones",
        "list_entity_sockets",
        "upsert_entity_socket",
        "remove_entity_socket",
        "attach_to_socket",
        "detach_from_socket",
        "set_socket_bone_pick_mode",
        "set_bone_physics_editor_entity",
        "set_bone_physics_pick_mode",
        "set_bone_physics",
        "remove_bone_physics",
        "list_entity_bone_physics",
        "set_projectile_config",
        "fire_projectile",
        "set_entity_hardness",
        "set_entity_npc",
        "set_npc_ai",
        "set_interactable",
        "sync_interaction_tooltips",
        "add_particle_emitter",
        "remove_particle_emitter",
        "clear_particle_emitters",
        "add_water_source",
        "remove_water_source",
        "clear_water",
        "add_mass_water",
        "remove_mass_water",
        "query_water",
        "set_particle_environment",
        "terraform_ground",
        "set_sculpt_tool",
        "sculpt_object",
        "reset_sculpt",
    ]
}

#[cfg(test)]
mod tests {
    use super::{engine_catalog, tools};

    #[test]
    fn tool_names_unique_and_have_schema() {
        let tools = tools();
        let mut names = std::collections::BTreeSet::new();
        for tool in &tools {
            let name = tool["name"].as_str().expect("name");
            assert!(names.insert(name.to_string()), "duplicate {name}");
            assert!(tool["inputSchema"].is_object(), "schema for {name}");
            assert!(tool["description"].is_string(), "description for {name}");
        }
        assert!(names.contains("state"));
        assert!(names.contains("engine_command"));
        assert!(names.contains("engine_events"));
        assert!(names.contains("logs"));
        assert!(names.contains("describe_command"));
        assert!(names.contains("list_entities"));
        assert!(names.contains("screenshot"));
        assert!(names.contains("list_asset_files"));
        assert!(names.contains("eval_rhai"));
        assert!(names.contains("editor_action"));
        assert!(names.contains("engine_catalog"));
    }

    #[test]
    fn catalog_has_categories() {
        let all = engine_catalog(Some("all"));
        assert!(all["common"].as_array().unwrap().len() > 50);
        assert!(all["only2d"].as_array().unwrap().len() > 10);
        assert!(all["only3d"].as_array().unwrap().len() > 10);
        let only2d = engine_catalog(Some("2d"));
        assert!(only2d.get("common").is_none());
        assert!(only2d["only2d"].is_array());
    }
}
