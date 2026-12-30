# Driving the editor through MCP

Tools carry the `rai_engine_` prefix. Arguments are in each tool's schema; this page covers what the schemas do not.

## Spend little context
- `state`: ask only for the `sections` you need. Default already covers editor, selection, world, scenes, assets and ui. `project` is a compact summary (scene entity names/types, metadata, scripts; mesh geometry is stripped); `events` is the recent log. Never request full saved scenes.
- `list_entities`: compact active-scene list (id, name, kind, category, model, blueprint_id, shape, position, flags). Filter by `name` (substring) or exact `category`/`kind`/`blueprint_id`; raise `limit` if `truncated`; `compact:false` adds full transforms.
- `get_entity`: full data of one active 3D entity by `id`; use instead of listing all entities when known.
- Responses arrive only as tool results or `docs/ai`: never read files outside the docs or files saved by the harness. Narrow large results with filters.
- `engine_catalog`: pass `filter` (for example "water"), or read commands.md.
- `describe_command`: only for commands you have not described yet. `required` appears only when true.
- `logs` and `engine_events`: pass `after_seq` (the last `latestSeq`) and `min_level` / `event`.
- `export_save_snapshot` answers with the whole project: do not use it to inspect; agents are rejected. Other scenes appear as compact summaries in `state` `project`.
- `screenshot`: only for fine detail when the user's meaning is unclear or to verify a specific visual difference; never for every task. If you cannot read images, rely on list_entities and logs.

## Sending commands
- `engine_command {"commands":[{...},{...}]}` runs a batch in order. All are validated first; one invalid command rejects the batch.
- Without `wait_for`, engine errors raised during dispatch come back as `engineErrors`.
- With `wait_for` (plus optional `match`, `timeout_ms`): `entity_selected` (select_entity), `preview_playing_changed` (set_preview_playing), `object_sculpted`, `editor_scenes_updated` (scene create/switch/delete), `editor_save_finished` (save_project). A timeout sets `timedOut`: check logs before retrying.
- Spawn commands return no id: give the entity a unique name, then `list_entities {"name":...}`. Ids are saved with the project.

## Merge backups
- Every `merge_entities` or `fuse_entities` automatically creates a hidden underground copy of each source entity before merging, with collision off, at y - 1000. Names are `backup_merge_<source id>_<YYYYMMDD-HHMMSS UTC>_<original name>`. No manual copy is needed.
- Use `list_entities {"name":"backup_merge_"}` to find them. To reuse one, copy/paste it as a normal entity (the copy recovers the original name) and modify the copy; do not rebuild from scratch.
- Copying, pasting or moving a backup refreshes its date. Unused backups are deleted automatically after 7 days. Do not delete or rename them unless the user asks.

## What is saved
- Saved and listed in the editor: scripts from load_script, set_control_bindings, load_scene_visual_script, and from editor actions (screen, blueprint, tooltip).
- Never saved: eval_rhai, run_control_script, and anything a running game changes.
- Refused for agents: the sync_* authoring commands (screens, menus, overlays, tooltips), duplicate_player_ui_screen, and scripts inside set_animation or apply_entity_restore. Use editor actions or load_script.
- Do not edit while playing: Stop restores the scene as it was.

## Editor actions
`editor_action {"action":..., "args":{...}}`:
- `open_panel`: show a sidebar section to the user.
- `save_project`: path only for a first save (new or empty absolute folder). Wait for `editor_save_finished`.
- `list_screens`, `create_screen`, `update_screen`, `delete_screen`, `duplicate_screen`, `set_screen_scope`: HUD (player), menu, belt and life bar screens.
- `edit_screen`, `end_edit_screen`: open a screen before adding or moving HUD elements, close it after.
- `list_blueprints`, `create_blueprint`, `update_blueprint`, `delete_blueprint`, `place_blueprint`: `create_blueprint` takes a selected `entity_id` or an `entity_ids` group (one reusable blueprint made of parts); `place_blueprint {id, position, rotation?, scale?}` spawns an instance without changing the active tool and returns its entity ids. Group parts keep their own scripts, tooltips and interactions, and every instance gets independent state (opening one door does not open the others).
- `list_tooltips`, `create_tooltip`, `update_tooltip`, `delete_tooltip`: create needs entity_id; then set_interactable with tooltip_id.
- `list_project_textures`, `import_texture`, `remove_texture`: images loaded into a texture category; use their path as texture_path.
- `simulate_input`: game input while playing.

## Testing in play (3D)
The user tests builds in play. Use this only when the user explicitly asks you to reproduce or check an input.
1. `set_preview_playing` true, wait `preview_playing_changed`.
2. `simulate_input` types: key_down, key_up, key_tap, look (yaw_degrees, pitch_degrees), click_menu (key = numeric element id of the open menu), release_all. key_down holds until key_up or release_all. Interact with key_tap of the interaction key (E).
3. Check logs (and a screenshot), then release_all and `set_preview_playing` false.

## Subagents and background work
- The `subagent` tool runs child sessions in the background: use `builder` for engine/scene work and `researcher` for web/asset searches. Give each a complete prompt; it reports back as a `<background-result kind="subagent">` message.
- Keep working on other parts or answer the user while subagents run. A child's `playwright_*` approval requests appear in the same permission card.
- The user can send new messages while a run is active; they steer the agent at its next model step.

## Agent camera and screenshots
- `agent_camera` and `screenshot` require the user's explicit approval: the first call in a task waits for the permission card ("Yes, allow" or reject). Once allowed, that permission lasts for the rest of the task, so later camera or screenshot calls do not ask again. If rejected, stop and tell the user; never retry to bypass it. Use them only for fine detail or a specific visual check.
- `agent_camera` sets or clears an independent 3D camera (`position`/`target` in world `[x,y,z]`, optional `fov_degrees`). It never moves the editor or player camera; in edit mode its cyan frustum shows where you are looking.
- `screenshot` with `camera: "agent"` renders offscreen from that camera (pass `position`/`target`/`fov_degrees` to set it first; `width`/`height` up to 1280) without depending on the user's camera, viewport size or editor UI/HUD. Default `camera: "editor"` captures the visible viewport with the game HUD (`include_ui: false` leaves it out).

## Web browser (Playwright)
- The `playwright_*` tools search the web, open pages, inspect content and download assets for the user.
- Every call pauses until the user clicks "Yes, allow" or rejects it. If rejected, stop and tell the user; never retry to bypass it.
- Use them only when the user asks to search the web or get web assets (models, textures...). Prefer free-license sources and report the source and downloaded file path.

## Limits
- `list_entities`, `screenshot`, `simulate_input` and most 3D commands do not exist in 2D projects (see `state` editor.projectType).
- "engine is not ready yet": the editor is still loading; check `state` editor.engineReady.
