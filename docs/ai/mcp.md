# Driving the editor through MCP

Tools use `rai_engine_`; see schemas for arguments; this page covers the rest.

## Spend little context
- `state`: no sections = tiny summary; ask only needed sections. `project`: counts + compact scene summaries; `events`: recent log.
- `list_entities`: read-only scene list. Filters: `name`, `category`/`kind`/`blueprint_id`, `min`/`max` box; `fields` picks data, byte-capped, follow `next_offset`. `material` gives texture/color/texture_repeat or merged materials.
- `get_entity`: full data of one 3D entity by `id` (with `version`, `material`); prefer over listing all.
- `list_particle_emitters`: read-only live 3D emitters (id, material, enabled, position, light intensity/range/cast_shadows, parameters); use before patching by id.
- Only tool results and `docs/ai` are knowledge; narrow results with filters.
- `engine_catalog`: `filter` narrows (e.g. "water"), or read commands.md. `describe_command`: unknown commands only; `required` appears only when true.
- `engine_events`: `event` filter; pages with `has_more`/`last_seq` (next `after_seq`). `logs`: `after_seq`/`min_level`. Read tools cap output and report `truncated`/`hint`.
- `export_save_snapshot` is rejected for agents; other scenes appear as counts in `state` `project`.
- `screenshot`: only for fine detail or a specific visual difference; if you cannot read images, use list_entities and logs.

## Sending commands
- `engine_command {"commands":[{...},{...}]}` runs a batch in order; all validated first, one invalid rejects the batch.
- Immediate engine errors return as `engineErrors`.
- `wait_for` (with optional `match`, `timeout_ms`): `entity_selected` (select_entity), `preview_playing_changed` (set_preview_playing), `entities_merged` (fuse_entities), `entity_cut` (cut_entity), `glb_exported` (export_glb), `object_sculpted`, `editor_scenes_updated` (scene create/switch/delete), `editor_save_finished` (save_project). Timeout sets `timedOut`: check logs before retrying. A `stillRunning` result is accepted, not an error: do not resend; check events/logs with `since_seq`.
- `fuse_entities`, `cut_entity` and `export_glb` run in the background: watch `background_task` for progress/end. Fusion creates its entity only on completion; `createdIds` is empty at dispatch, so `wait_for: "entities_merged"` and use `parent_id`.
- Creating commands return `createdIds` (aggregate; per command when non-empty); async ones (background tasks, worldgen, deferred streaming) report via events/`list_entities`. Ids persist.
- `request_key` on `engine_command`/`editor_action`: a repeated key returns the first result, even after a timeout.
- Optional `agent_id`, `scene_id` (must be active) and `expected_versions` (`{"<id>": n}` from read tools or write `versions`).

## What is saved
- Saved/listed: scripts from load_script, set_control_bindings, load_scene_visual_script, and editor actions (screen, blueprint, tooltip).
- Never saved: eval_rhai, run_control_script, and anything a running game changes.
- Refused for agents: sync_* authoring commands (screens, menus, overlays, tooltips), duplicate_player_ui_screen, scripts inside set_animation or apply_entity_restore. Use editor actions/load_script.
- Do not edit while playing: Stop restores the scene as it was.

## Editor actions
`editor_action {"action":..., "args":{...}}`:
- `open_panel`: show a sidebar section to the user.
- `save_project`: path only on first save; play/saving queues one (`queued:true`, after Stop); then `editor_save_finished`.
- `list_screens`, `create_screen`, `update_screen`, `delete_screen`, `duplicate_screen`, `set_screen_scope`: HUD, menu, belt and life screens.
- `edit_screen`, `end_edit_screen`: open a screen before adding/moving HUD elements; close after.
- `list_blueprints`, `create_blueprint`, `update_blueprint`, `delete_blueprint`, `place_blueprint`: `create_blueprint` takes selected `entity_id` or `entity_ids` group; `place_blueprint {id, position?, rotation?, scale?, name?, collision?, physics_enabled?, physics_type?, interactable?}` spawns a configured instance without switching tool, returns ids. Group parts keep own scripts, tooltips and interactions.
- `list_tooltips`, `create_tooltip`, `update_tooltip`, `delete_tooltip`: list_tooltips takes optional owner_entity_id/entity_id and returns its tooltips; create needs entity_id; then set_interactable with tooltip_id.
- `list_project_textures`, `import_texture`, `remove_texture`: images loaded into a texture category; use their path as texture_path.
- `simulate_input`: game input while playing.
- `lease`: entity/area/resource leases; see Coordination.

## Testing in play (3D)
The user tests builds; use only when asked to reproduce or check input.
1. `set_preview_playing` true, wait `preview_playing_changed`.
2. `simulate_input` types: key_down, key_up, key_tap, look (yaw_degrees, pitch_degrees), click_menu (key = numeric element id of the open menu), release_all. key_down holds until key_up or release_all. Interact with key_tap of the interaction key (E).
3. Check logs (and a screenshot), then release_all and `set_preview_playing` false.

## Subagents and background work
- `subagent` runs child sessions in the background: `builder` for engine/scene work, `researcher` for web/asset searches. Complete prompts; it reports as `<background-result kind="subagent">`.
- Keep working while subagents run; their `playwright_*` approvals share the same card. Give each subagent a unique `agent_id`: leases and its camera are keyed by it.
- User messages during a run steer the next step.

## Agent camera and screenshots
- `agent_camera` and `screenshot` need the user's explicit approval on first call per task; once allowed it lasts the task. If rejected, stop and tell the user; never retry to bypass it.
- A yellow tint marks selected entities (one or more), not an error: use it to spot missing or extra ones.
- `agent_camera` sets/clears your own 3D camera (`position`/`target` world `[x,y,z]`, optional `fov_degrees`); `agent_id` picks the camera (anonymous shares `anonymous`), each shows a colored frustum, never moves editor/player camera; cleared on release-all, project switch or 10 min TTL.
- `screenshot`: `camera: "agent"` renders offscreen from your camera; pass `position`+`target` to set+capture in one call (`width`/`height` up to 1280), no HUD; default `camera: "editor"` captures viewport + HUD (`include_ui: false` omits HUD).

## Coordination
- Optional top-level `agent_id` on writes (also accepted in `args`); anonymous calls respect leases.
- Lease before editing: acquire `{"action":"lease","agent_id":"walls","args":{"area":[0,0,10,10]}}` (or `entities`/`resource`); release yours when done `{"action":"lease","agent_id":"walls","args":{"op":"release"}}` (or `area`/`entities`/`resource`). Renewal is automatic on holder writes; conflicts name the holder.
- `expected_versions` fails on stale writes; writes return `versions`. Human edits bump versions and are never blocked.

## Web browser (Playwright)
- `playwright_*` searches the web and downloads assets. The first call pauses for approval ("Yes, allow" or reject) for the task; if rejected, stop. Use only when asked; prefer free-license sources and report source and path.

## Limits
- `list_entities`, `list_particle_emitters`, `screenshot`, `simulate_input` and most 3D commands need a 3D project (see `state` editor.projectType).
- "engine is not ready yet": the editor is still loading; check `state` editor.engineReady.
