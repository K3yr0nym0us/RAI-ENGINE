# Engine commands by task

Names only; fields, ranges and an example come from describe_command. (3D) / (2D) = that engine only.

## Scene and entities
`set_transform`, `set_entity_name`, `remove_entity`, `deselect_entity`, `set_physics`, `undo`, `redo`, `set_scene`, `create_editor_scene`, `switch_editor_scene`, `delete_editor_scene`
(3D) `select_entity`, `list_entities`, `delete_entities`, `copy_entities`, `paste_entities`, `fuse_entities`, `set_entity_colision`, `clear_scene_content`

## Figures, models and ground (3D)
`spawn_editor_box`, `set_box_shape`, `set_entity_material`, `set_edge_radius`, `spawn_plane_area`, `spawn_ground`, `spawn_sun`, `set_sun_hidden`, `spawn_cached_model`, `spawn_model_pack`, `load_model_asset`, `analyze_model_asset`, `remove_model_asset`, `get_models_list`, `render_model_thumbnail`, `globalize_model`, `export_glb`, `register_blueprint`, `update_blueprint`, `list_blueprints`, `spawn_quick_build_instance`, `place_quick_build_at_cursor`, `capture_blueprint_geometry`, `capture_blueprint_group`, `spawn_blueprint_instance`, `terraform_ground`, `sculpt_object`, `reset_sculpt`, `set_sculpt_tool`, `cut_entity`, `set_cut_tool`
Library models are named by model_id (see get_models_list), never by name or file.
Both engines: `load_model`, `replace_entity_model`, `load_character`, `reload_asset`
Creation commands (`spawn_editor_box`, `spawn_cached_model`, `spawn_plane_area`, `spawn_blueprint_instance`) accept optional final configuration: name, position, rotation, scale or size, shape, color (alpha below 0.98 = glass transparency), texture_path, collision, physics_enabled, physics_type and interactable (same fields as `set_interactable`). Create objects in one call; omitted fields keep defaults. See build.md.

## World, lighting and graphics
`set_world_size`, `set_gravity`, `set_grid_visible`, `set_grid_cell_size`, `set_target_fps`, `set_clear_color`, `resize`
(3D) `set_world_bounds`, `set_world_radius`, `set_directional_light`, `set_model_lod`, `set_graphics_texture_tier`, `set_shadow_tier`, `set_msaa_tier`, `set_ssaa_tier`, `set_taa`, `set_reflection_mode`, `set_reflection_tier`, `set_rt_tier`, `set_reflection_probes`, `spawn_reflection_probe`, `set_reflection_debug_view`, `set_ssr_debug_mode`
(2D) `set_vsync`

## World generator (3D, needs the plugin; see build.md)
`world_gen_set_config`, `world_gen_start`, `world_gen_stop`, `world_gen_reset`, `world_gen_unload`, `world_gen_scatter`, `world_gen_set_library_path`
(3D) `set_ground_blend` (entity id or blueprint id, plus height): the base of a model takes the terrain material under it; height in metres at scale 1 (0 = off, max 2); a blueprint id ending in a colon matches every blueprint with that prefix. Scatter rules take the same value as `{"groundBlend": m}`.
(3D) `set_blueprint_collision` (blueprint id, plus collision): enables/removes the static collider of a scatter blueprint's instances (same as the "With collision" property); scatter rules take `{"collision": true}`.

## Camera and player (3D)
`set_play_character_view`, `set_play_character_spawn`, `set_camera_fov`, `set_play_editor_frustum_distance`

## Play, scripts and controls
`set_preview_playing`, `reset_played_scene`, `set_item_catalog`, `load_script`, `unload_script`, `load_scene_visual_script`, `set_control_bindings`, `run_control_script`, `eval_rhai_snippet`
Entity scripts have a stable id (`load_script` takes the script id, display name and source); renaming keeps the id.
(3D) `set_footstep_setting`, `set_footstep_entity`, `set_biome_footsteps`, `set_mud_footstep`, `set_surface_textures`: footstep mix, per-entity footsteps, the sound of each biome and of the mud, and the own snow and mud ground photos at runtime; same keys as the Rhai footstep API, and Resources > Sounds > Footsteps saves the mix in the project.

## Gameplay
`set_projectile_config`, `fire_projectile`, `set_entity_hardness`, `set_player_max_life`
(3D) `set_interactable`, `set_entity_npc`, `set_npc_ai`
(2D) `load_projectile`

## Animation
`set_animation`, `remove_animation`, `set_default_animation`, `play_animation`, `stop_animation`, `query_entity_animation_play_state`, `resend_all_model_clips`
(3D) `set_animation_root_motion`, `set_retarget_source`, `remove_retarget_source`, `list_entity_bones`, `list_entity_sockets`, `upsert_entity_socket`, `remove_entity_socket`, `attach_to_socket`, `detach_from_socket`, `set_socket_bone_pick_mode`, `set_bone_physics_editor_entity`, `set_bone_physics_pick_mode`, `set_bone_physics`, `remove_bone_physics`, `list_entity_bone_physics`
(3D) `set_piece_animation`, `remove_piece_animation`, `play_piece_animation`, `stop_piece_animation`, `scrub_piece_animation`

## Particles and water (3D)
`add_particle_emitter`, `set_particle_emitter`, `remove_particle_emitter`, `clear_particle_emitters`, `list_particle_emitters`, `set_particle_environment`, `add_water_source`, `remove_water_source`, `add_mass_water`, `remove_mass_water`, `clear_water`, `query_water`

## HUD and menus (open the screen with edit_screen first)
`set_player_ui_edit_mode`, `add_player_ui_button`, `remove_player_ui_button`, `add_player_ui_text_box`, `remove_player_ui_text_box`, `add_player_ui_text_input`, `remove_player_ui_text_input`, `add_player_ui_range`, `remove_player_ui_range`, `add_player_ui_select`, `remove_player_ui_select`, `add_player_ui_radio_group`, `remove_player_ui_radio_group`, `add_player_ui_life_bar`, `remove_player_ui_life_bar`, `add_player_ui_image`, `remove_player_ui_image`, `add_player_ui_template`, `set_player_ui_object_draw`, `remove_player_ui_object`, `set_player_ui_object_style`, `set_player_ui_hud_element_props`, `set_player_ui_button_script`, `set_player_ui_life_bar_script`, `list_player_ui_elements`, `sync_ui_selection`

## Audio, images and fonts (user files only)
Resources are told apart by id (in the list replies): loading takes a path and a name, removing takes the id.
`load_sound`, `remove_sound`, `get_sounds_list`, `play_audio`, `stop_audio`, `preview_builtin_sound`, `load_font`, `remove_font`, `get_fonts_list`, `load_hud_image`, `remove_hud_image`, `get_hud_images_list`, `load_background_asset`, `remove_background_asset`, `get_backgrounds_list`, `purge_user_texture`, `load_sprite`, `remove_sprite`, `get_sprites_list`

## 2D scene (2D)
`load_scenario`, `set_scenario_scale`, `set_character_scale`, `load_background`, `clear_background`, `set_camera2d`, `play_animation_frame`, `restore_animation_frame`, `set_pivot_edit_mode`, `cancel_pivot_edit_mode`, `set_logical_area_mode`, `cancel_logical_area_mode`, `create_collider_from_points`, `create_execution_area_from_points`, `import_scene`

## Editor internals: do not send
The editor or other tools send these: `ping`, `shutdown`, `set_ctrl_held`, `set_active_tool`, `set_debug_mode`, `set_language`, `set_formatting_locale`, `set_autosave`, `export_save_snapshot`, `get_default_scene_name`, `apply_entity_restore`, `notify_project_saved`, `clear_editor_undo_redo`, `capture_viewport`
Refused for agents (use editor actions): `sync_player_ui_screens`, `sync_ui_menus`, `sync_ui_overlays`, `sync_interaction_tooltips`, `duplicate_player_ui_screen`
