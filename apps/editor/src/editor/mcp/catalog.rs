use serde_json::{Value, json};

pub(crate) fn tools() -> Vec<Value> {
    vec![
        json!({
            "name": "state",
            "description": "Editor/engine state; sections default editor, selection, world, scenes, assets, ui. project adds compact summaries (no mesh); events when needed.",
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
            "description": "Send IPC command(s), validated first; batch with commands. describe_command shows fields. wait_for/match/timeout_ms wait for an event.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "command": {"type": "object"},
                    "commands": {"type": "array", "items": {"type": "object"}},
                    "wait_for": {"type": "string"},
                    "match": {"type": "object"},
                    "timeout_ms": {"type": "integer", "minimum": 0, "maximum": 120000, "default": 5000},
                    "include_ui": {"type": "boolean", "default": true},
                    "request_key": {"type": "string"},
                    "agent_id": {"type": "string"},
                    "expected_versions": {"type": "object"},
                    "scene_id": {"type": "integer"}
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "engine_events",
            "description": "Engine/editor events oldest first after after_seq, optionally filtered by event name. Returns has_more and last_seq (next after_seq); pages are byte-capped.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": {"type": "integer", "minimum": 1, "maximum": 500, "default": 30},
                    "after_seq": {"type": "integer", "minimum": 0},
                    "event": {"type": "string"}
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "logs",
            "description": "Recent engine/editor log lines, including Rhai warnings.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": {"type": "integer", "minimum": 1, "maximum": 1000, "default": 40},
                    "min_level": {"type": "string", "enum": ["error", "warn", "info", "debug", "trace"]},
                    "after_seq": {"type": "integer", "minimum": 0}
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "list_textures",
            "description": "Built-in textures (library:<id>). 3D: texture_path of a figure. 2D: path of load_background, load_scenario or load_sprite.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "category": {"type": "string"},
                    "name": {"type": "string"}
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "describe_command",
            "description": "Fields, ranges and example of an engine command; required only when true.",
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
            "description": "Read-only active 3D scene entities. Filter by name substring, exact category/kind/blueprint_id, or min/max position box. fields: id, version, name, kind, category, box_shape (shape,width,height,depth,texture,collision), position, rotation, scale, physics (enabled,type), interactable (default id, version, name, kind, category, position). Returns counts and next_offset; follow until null.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "timeout_ms": {"type": "integer", "minimum": 0, "maximum": 120000, "default": 5000},
                    "name": {"type": "string"},
                    "category": {"type": "string"},
                    "kind": {"type": "string"},
                    "blueprint_id": {"type": "string"},
                    "min": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3},
                    "max": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3},
                    "fields": {"type": "array", "items": {"type": "string", "enum": ["id", "version", "name", "kind", "category", "box_shape", "position", "rotation", "scale", "physics", "interactable"]}},
                    "offset": {"type": "integer", "minimum": 0, "default": 0},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 4096, "default": 500},
                    "compact": {"type": "boolean", "default": true}
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "list_particle_emitters",
            "description": "Read-only live scene particle emitters (3D): id, material, enabled, position, size, light intensity/range/cast_shadows and preset parameters. Use before patching an emitter by id.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "timeout_ms": {"type": "integer", "minimum": 0, "maximum": 120000, "default": 5000}
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "get_entity",
            "description": "Full data of one active 3D entity by id (version, name, kind, category, model, blueprint, box shape, transform, flags); prefer over listing all.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": {"type": "integer", "minimum": 0},
                    "timeout_ms": {"type": "integer", "minimum": 0, "maximum": 120000, "default": 5000}
                },
                "required": ["id"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "screenshot",
            "description": "PNG of the 3D view. camera 'editor' (default) captures the visible viewport with the game HUD (include_ui false leaves it out). camera 'agent' renders offscreen from the independent agent camera (position/target/fov_degrees optional set it first) without moving the user's cameras and without HUD.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "timeout_ms": {"type": "integer", "minimum": 0, "maximum": 120000, "default": 5000},
                    "include_ui": {"type": "boolean", "default": true},
                    "camera": {"type": "string", "enum": ["editor", "agent"], "default": "editor"},
                    "position": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3},
                    "target": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3},
                    "fov_degrees": {"type": "number", "minimum": 10, "maximum": 120, "default": 55},
                    "width": {"type": "integer", "minimum": 160, "maximum": 1280, "default": 960},
                    "height": {"type": "integer", "minimum": 160, "maximum": 1280, "default": 540},
                    "agent_id": {"type": "string"}
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "agent_camera",
            "description": "Set/clear the agent's independent 3D camera (cyan frustum in edit mode); never moves editor/player camera. position/target: world [x,y,z].",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["set", "clear"], "default": "set"},
                    "position": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3},
                    "target": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3},
                    "fov_degrees": {"type": "number", "minimum": 10, "maximum": 120, "default": 55},
                    "agent_id": {"type": "string"}
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "list_asset_files",
            "description": "Model, image, sound and font files under a user directory.",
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
            "description": "Run a Rhai snippet once (never saved); persistent scripts use load_script or editor_action.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": {"type": "string"},
                    "timeout_ms": {"type": "integer", "minimum": 0, "maximum": 120000, "default": 5000},
                    "agent_id": {"type": "string"},
                    "scene_id": {"type": "integer"}
                },
                "required": ["source"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "editor_action",
            "description": "Editor actions and their args. open_panel {key: scenes|resources|entities|ui|herramientas|controles|camera|mundo}; save_project {path? (first save: new or empty absolute folder)}; list_screens; create_screen {scope: player|menu|belt|life, name}; update_screen {id, name?, active?, script?, open_key?, open_sound?, back_sound? (menu; sound: project id (get_sounds_list), @builtin, @none or empty for default)}; delete_screen|duplicate_screen|edit_screen {id}; set_screen_scope {id, global}; end_edit_screen; list_blueprints; create_blueprint {entity_id (selected first) | entity_ids (group), name?}; place_blueprint {id, position?, rotation?, scale?, name?, collision?, physics_enabled?, physics_type?, interactable?} (instantiates it; returns ids); update_blueprint {id, name?, category?, scale?, rotation?, physics_enabled?, physics_type?, scripts?: [{name, source}]}; delete_blueprint {id}; list_project_textures; import_texture {path, category} (returns id); remove_texture {id}; list_tooltips {owner_entity_id?|entity_id?, compact?}; create_tooltip {name, entity_id, key?, trigger?: press|hold, action?: script|animation, script?, script_name?, animation_id?, max_distance?, tooltip_distance?, once?, highlight?, highlight_color?: [r,g,b]}; update_tooltip {id, ...}; delete_tooltip {id}; simulate_input (3D, playing) {type: key_down|key_up|key_tap|look|click_menu|release_all, key? (A-Z, 0-9, SPACE, TAB, ESC, ENTER, UP, DOWN, LEFT, RIGHT, CTRL, SHIFT, ALT, MOUSE_LEFT, MOUSE_RIGHT, MOUSE_MIDDLE, or numeric menu element id for click_menu), yaw_degrees?, pitch_degrees?}; lease {agent_id, op?: acquire|renew|release, entities? | area? [x0,z0,x1,z1] | resource? play_mode|active_scene|hud_screen_editing|agent_camera, lease_id?}.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["open_panel", "save_project", "list_screens", "create_screen", "update_screen", "delete_screen", "duplicate_screen", "set_screen_scope", "edit_screen", "end_edit_screen", "list_blueprints", "create_blueprint", "place_blueprint", "update_blueprint", "delete_blueprint", "list_project_textures", "import_texture", "remove_texture", "list_tooltips", "create_tooltip", "update_tooltip", "delete_tooltip", "simulate_input", "lease"]},
                    "args": {"type": "object"},
                    "wait_for": {"type": "string"},
                    "match": {"type": "object"},
                    "timeout_ms": {"type": "integer", "minimum": 0, "maximum": 120000, "default": 5000},
                    "request_key": {"type": "string"},
                    "agent_id": {"type": "string"},
                    "expected_versions": {"type": "object"},
                    "scene_id": {"type": "integer"}
                },
                "required": ["action"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "engine_catalog",
            "description": "Engine command names by category; filter narrows by substring.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "category": {"type": "string", "enum": ["all", "common", "2d", "3d"], "default": "all"},
                    "filter": {"type": "string"}
                },
                "additionalProperties": false
            }
        }),
    ]
}

pub(crate) fn engine_catalog(category: Option<&str>, filter: Option<&str>) -> Value {
    let filter = filter.unwrap_or_default().to_lowercase();
    let category = category.unwrap_or("all");
    let groups = [
        ("common", "common", common_commands()),
        ("2d", "only2d", only2d_commands()),
        ("3d", "only3d", only3d_commands()),
    ];
    let mut out = serde_json::Map::new();
    for (name, key, commands) in groups {
        if category != name && matches!(category, "common" | "2d" | "3d") {
            continue;
        }
        let found: Vec<&str> = commands
            .iter()
            .copied()
            .filter(|command| command.contains(&filter))
            .collect();
        out.insert(key.into(), json!(found));
    }
    Value::Object(out)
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
        "preview_builtin_sound",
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
        "export_glb",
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
        "set_reflection_tier",
        "set_reflection_mode",
        "set_rt_tier",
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
        "capture_blueprint_group",
        "spawn_blueprint_instance",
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
        "set_footstep_setting",
        "set_footstep_entity",
        "set_biome_footsteps",
        "set_mud_footstep",
        "set_surface_textures",
        "set_blueprint_collision",
        "set_ground_blend",
        "set_npc_ai",
        "set_interactable",
        "sync_interaction_tooltips",
        "add_particle_emitter",
        "set_particle_emitter",
        "remove_particle_emitter",
        "clear_particle_emitters",
        "list_particle_emitters",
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
        assert!(names.contains("list_particle_emitters"));
        assert!(names.contains("get_entity"));
        assert!(names.contains("screenshot"));
        assert!(names.contains("agent_camera"));
        assert!(names.contains("list_asset_files"));
        assert!(names.contains("eval_rhai"));
        assert!(names.contains("editor_action"));
        assert!(names.contains("engine_catalog"));
    }

    #[test]
    fn catalog_has_categories() {
        let all = engine_catalog(Some("all"), None);
        assert!(all["common"].as_array().unwrap().len() > 50);
        assert!(all["only2d"].as_array().unwrap().len() > 10);
        assert!(all["only3d"].as_array().unwrap().len() > 10);
        let water = engine_catalog(Some("3d"), Some("WATER"));
        let names = water["only3d"].as_array().unwrap();
        assert!(names.contains(&"query_water".into()) && !names.contains(&"spawn_sun".into()));
        let only2d = engine_catalog(Some("2d"), None);
        assert!(only2d.get("common").is_none());
        assert!(only2d["only2d"].is_array());
    }
}
