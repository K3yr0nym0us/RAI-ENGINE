# Driving the editor through MCP

Tools use the `rai_engine_` prefix. Arguments are in each tool's schema; this page covers what schemas do not.

## Spend little context
- `state`: ask only needed `sections` (default editor, selection, world, scenes, assets, ui). `project` is a compact summary of all scenes (mesh geometry stripped); `events` is the recent log. Never request full scenes.
- `list_entities`: read-only active-scene list, no selection change. Filters: `name` substring, exact `category`/`kind`/`blueprint_id`, `min`/`max` box. `fields`: `id`, `version`, `name`, `kind`, `category`, `box_shape`, `position`, `rotation`, `scale`, `physics`, `interactable`; byte-capped, follow `next_offset` until null.
- `get_entity`: full data of one 3D entity by `id` (with `version`); prefer over listing all.
- Only tool results and `docs/ai` are knowledge: never read other files. Narrow large results with filters.
- `engine_catalog`: `filter` narrows (e.g. "water"), or read commands.md. `describe_command`: unknown commands only; `required` appears only when true.
- `engine_events`: `event` filter; oldest first, byte-capped pages with `has_more`/`last_seq` (next `after_seq`). `logs`: `after_seq`/`min_level`.
- `export_save_snapshot` returns the whole project and is rejected for agents; other scenes appear compactly in `state` `project`.
- `screenshot`: only for fine detail or a specific visual difference; if you cannot read images, use list_entities and logs.

## Sending commands
- `engine_command {"commands":[{...},{...}]}` runs a batch in order; all validated first, one invalid rejects the batch.
- Without `wait_for`, immediate engine errors return as `engineErrors`.
- `wait_for` (with optional `match`, `timeout_ms`): `entity_selected` (select_entity), `preview_playing_changed` (set_preview_playing), `object_sculpted`, `editor_scenes_updated` (scene create/switch/delete), `editor_save_finished` (save_project). Timeout sets `timedOut`: check logs before retrying.
- Creating commands return `createdIds` (aggregate; per command when non-empty); async ones (worldgen, deferred streaming) report via events/`list_entities`. Ids persist.
- `request_key` on `engine_command`/`editor_action`: a repeated key returns the first result without re-running, even after a timeout.
- Optional `agent_id`, `scene_id` (must be active) and `expected_versions` (`{"<id>": n}` from read tools or write `versions`).

## Merge backups
- `merge_entities`/`fuse_entities` first make a hidden underground copy of each source (collision off, y - 1000) named `backup_merge_<source id>_<YYYYMMDD-HHMMSS UTC>_<original name>`.
- Find them with `list_entities {"name":"backup_merge_"}`; copy/paste one as a normal entity (recovers its name) and modify it; do not rebuild.
- Copying, pasting or moving a backup refreshes its date; unused backups are deleted after 7 days. Do not delete or rename them unless asked.

## What is saved
- Saved/listed: scripts from load_script, set_control_bindings, load_scene_visual_script, and editor actions (screen, blueprint, tooltip).
- Never saved: eval_rhai, run_control_script, and anything a running game changes.
- Refused for agents: sync_* authoring commands (screens, menus, overlays, tooltips), duplicate_player_ui_screen, scripts inside set_animation or apply_entity_restore. Use editor actions or load_script.
- Do not edit while playing: Stop restores the scene as it was.

## Editor actions
`editor_action {"action":..., "args":{...}}`:
- `open_panel`: show a sidebar section to the user.
- `save_project`: path only on first save; play/saving queues one (`queued:true`, after Stop); then `editor_save_finished`.
- `list_screens`, `create_screen`, `update_screen`, `delete_screen`, `duplicate_screen`, `set_screen_scope`: HUD, menu, belt and life screens.
- `edit_screen`, `end_edit_screen`: open a screen before adding/moving HUD elements; close after.
- `list_blueprints`, `create_blueprint`, `update_blueprint`, `delete_blueprint`, `place_blueprint`: `create_blueprint` takes a selected `entity_id` or `entity_ids` group (one reusable blueprint of parts); `place_blueprint {id, position?, rotation?, scale?, name?, collision?, physics_enabled?, physics_type?, interactable?}` spawns a configured instance without switching tool, returns ids. Group parts keep own scripts, tooltips and interactions; instances are independent.
- `list_tooltips`, `create_tooltip`, `update_tooltip`, `delete_tooltip`: list_tooltips takes optional owner_entity_id/entity_id (compact ignored) and returns that entity's tooltips (id, owner, name, action/script/animation, distance, active); create needs entity_id; then set_interactable with tooltip_id.
- `list_project_textures`, `import_texture`, `remove_texture`: images loaded into a texture category; use their path as texture_path.
- `simulate_input`: game input while playing.
- `lease`: entity/area/resource leases; see Coordination.

## Testing in play (3D)
The user tests builds in play. Use only when explicitly asked to reproduce or check an input.
1. `set_preview_playing` true, wait `preview_playing_changed`.
2. `simulate_input` types: key_down, key_up, key_tap, look (yaw_degrees, pitch_degrees), click_menu (key = numeric element id of the open menu), release_all. key_down holds until key_up or release_all. Interact with key_tap of the interaction key (E).
3. Check logs (and a screenshot), then release_all and `set_preview_playing` false.

## Subagents and background work
- `subagent` runs child sessions in the background: `builder` for engine/scene work, `researcher` for web/asset searches. Give each a complete prompt; it reports as `<background-result kind="subagent">`.
- Keep working while subagents run; their `playwright_*` approvals share the same card.
- User messages during a run steer the agent at its next model step.

## Agent camera and screenshots
- `agent_camera` and `screenshot` require the user's explicit approval: the first call in a task waits for the permission card ("Yes, allow" or reject); once allowed it lasts the rest of the task. If rejected, stop and tell the user; never retry to bypass it. Use only for fine detail or a specific visual check.
- `agent_camera` sets/clears an independent 3D camera (`position`/`target` world `[x,y,z]`, optional `fov_degrees`). It never moves editor or player camera; in edit mode its cyan frustum shows the view.
- `screenshot` with `camera: "agent"` renders offscreen from that camera (pass `position`/`target`/`fov_degrees` to set it first; `width`/`height` up to 1280) without the user's camera, viewport size or UI/HUD. Default `camera: "editor"` captures the visible viewport with the game HUD (`include_ui: false` omits it).

## Coordination
- Optional `agent_id` on writes; anonymous calls respect leases.
- `editor_action` `lease`: `{agent_id, op?: acquire|renew|release, entities? [id] | area? [x0,z0,x1,z1] | resource? play_mode|active_scene|hud_screen_editing|agent_camera, lease_id?}`; 10 min TTL; holder writes renew its leases; conflicts name the holder (send agent_id if you are it).
- `expected_versions` fails on stale writes; writes return `versions`. Human edits bump versions and are never blocked.

## Web browser (Playwright)
- `playwright_*` searches the web and downloads assets for the user. The first call pauses for approval ("Yes, allow" or reject) for the whole task; if rejected, stop. Use only when asked; prefer free-license sources and report source and path.

## Limits
- `list_entities`, `screenshot`, `simulate_input` and most 3D commands do not exist in 2D projects (see `state` editor.projectType).
- "engine is not ready yet": the editor is still loading; check `state` editor.engineReady.
