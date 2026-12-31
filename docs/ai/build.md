# Building through MCP

Field details: describe_command. Command names: commands.md. Plan small steps and verify each one.

## Figures and ground (3D)
- Create each object once with its final configuration (never create then modify): `spawn_editor_box` takes optional name, position, rotation, scale (metres), shape, color RGBA (alpha below 0.98 = glass), texture_path, texture_repeat, steps, collision, physics_enabled, physics_type, interactable. Omitted fields keep defaults.
- Shapes: cube, cylinder, sphere, ramp, stairs, cone, pyramid, triangular_prism, hexagonal_prism, capsule, hemisphere, torus, tube, arch. Name each one.
- Textures: `list_textures`, then its texture_path (library:<id>) as texture_path in spawn_editor_box, or inside the complete shape payload of set_box_shape. Omit texture_repeat to tile at real size.
- To match another object: read `material` in get_entity/list_entities (texture, color, texture_repeat; merged `materials` with stable index) and call `set_entity_material` on the target (all materials or `material_indices`, optional `copy_material {id, material_index?}`). Never guess textures from screenshots.
- Cube figure edge rounding: `edge_radii` in spawn_editor_box or set_box_shape (12 values in world metres: front_left, front_right, back_right, back_left, top_front, top_right, top_back, top_left, bottom_front, bottom_right, bottom_back, bottom_left; 0 = sharp), or `set_edge_radius` with edges (names or all|vertical|top|bottom) and radius. Cube only; radii clamp per edge and per corner.
- Invisible wall or trigger area: `spawn_plane_area` kind wall or trigger, with optional name, position, size, yaw_degrees or rotation, physics and interactable.
- Physics: physics_enabled and physics_type static|dynamic|kinematic apply like set_physics; collision applies like set_entity_colision. interactable takes {enabled, key, once, max_distance, tooltip_id, tooltip_distance, trigger, action, action_name, highlight, highlight_color} like set_interactable.
- Terrain: `terraform_ground`. Deform a figure: `sculpt_object` (not imported models or characters).

## Models and other assets
`list_asset_files` on a folder the user gave, then load_model_asset, then spawn_cached_model (optional name, position, rotation, scale, physics_enabled, physics_type, collision, interactable). Characters: load_character. `place_blueprint` also takes optional name, collision, physics_enabled, physics_type and interactable.

## Scripts (read rhai.md first)
- Entity: `load_script` {id (entity), script_id, name (display), source}. Same `script_id` replaces it; rename keeps the id.
- Controls: `set_control_bindings` on the player. Scene: `load_scene_visual_script`.
- Trigger logic: script on a trigger area with on_trigger_enter.
- Particle/light emitters: create once with the full cfg map (or full `add_particle_emitter` payload). Keys: enabled, color [r,g,b], intensity, range, size, cast_shadows, position, rate, life, gravity, drag, turbulence, cohesion, wind, billboard. Turn off/on or edit with `set_particle_emitter` (only given keys change); never remove and recreate. Toggle: `let p = engine.get_particle_emitter(id); engine.set_particle_emitter(id, #{enabled: !p.enabled});`
- Interaction: editor action create_tooltip (entity_id, action script or animation), then `set_interactable` {id, enabled, tooltip_id}.
- Menu screen script and open key: update_screen. Button and life bar scripts: set_player_ui_button_script, set_player_ui_life_bar_script.
- Test a snippet with eval_rhai (not saved).

## Moving or resizing scripted entities (mandatory)
After changing the position, rotation or size of an entity (set_transform, set_box_shape, sculpt, blueprint placement), check for movement scripts before reporting done:
1. Look at the entity's own scripts (get_entity) and at the script or animation of its tooltips (list_tooltips), in every part of a group.
2. Look for trigger areas and other entities' scripts that move it.
3. Fix what still refers to the old transform: absolute positions, offsets, travel distances, pivots, angles and trigger size or place. Then update with load_script or update_tooltip.
4. Say which scripts you changed, or that none needed it.

## HUD and menus
create_screen, edit_screen, add_player_ui_*, set_player_ui_hud_element_props (center and size in NDC: screen -1..1, +y up), end_edit_screen. `list_player_ui_elements` returns ids and geometry. New projects already have an Inventory menu (TAB) and one belt.

## Gameplay
- Projectiles: the template is an entity created by the user (or load_projectile in 2D); set_projectile_config, set_entity_hardness, fire_projectile. No damage, ammo or rate of fire: script those.
- NPC: `set_npc_ai` behaviour idle, patrol or chase.
- Life is one global value: set_player_max_life; scripts change it.
- Levels: several editor scenes plus engine.load_scene.

## Camera (3D)
`set_play_character_view` camera_view: first_person, over_shoulder, third_person, top_down, isometric, side_scroller, front, high_angle, fixed_tracking. The same command takes camera_filters (pixelated, VHS, blur, color borders, black and white). `set_camera_fov` in radians.

## World size and graphics (3D)
- `set_world_size`: width and depth 30..2000 m, height 48..640 m. set_world_bounds moves each face (15..1000 m from the centre).
- LOD: `set_model_lod` {enabled, lod1_distance_m, lod2_distance_m}; levels cross-fade and far trees and plants become billboards.
- Texture quality is one global tier: set_graphics_texture_tier.
- Water: add_mass_water for seas and large lakes (never simulated), add_water_source for simulated basins.

## Generated worlds (3D)
The user's World Generator window (Plugins window, World Generator card) is the supported way: it picks sizes, biomes and environment models. Agents can only drive `world_gen_set_config` + `world_gen_start` once that plugin is loaded (that window was opened, or the project already has a generated world); otherwise the error says the plugin is not loaded. Never send world_gen_set_library_path. Feature counts and models are capped by map size. Generation runs in the background: watch world_gen events.

## 2D
Scenario, character and background come from user images (load_scenario, load_character, load_background_asset); colliders and trigger areas with create_collider_from_points and create_execution_area_from_points.
