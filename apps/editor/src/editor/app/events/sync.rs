use super::super::*;
use super::types::control_summary;
use rai_engine_core::i18n::LocaleId;

impl EditorApp {
    /// Pide al motor un snapshot para sincronizar los ajustes de mundo.
    pub fn request_world_sync(&mut self) {
        if self.status != EditorStatus::Ready || self.world_sync_pending || self.saving {
            return;
        }
        self.world_sync_pending = true;
        self.send_engine(serde_json::json!({ "cmd": "export_save_snapshot" }));
    }

    /// Pide al motor las listas de recursos del proyecto.
    pub fn request_asset_sync(&mut self) {
        if self.status != EditorStatus::Ready {
            return;
        }
        for command in AssetLists::request_commands(self.cli.context.is_3d()) {
            self.send_engine(command);
        }
    }

    /// Aplica `scene.world` de un `save_snapshot_ready`.
    #[cfg(test)]
    pub fn apply_world_snapshot(&mut self, scene: &Value) {
        let mirror = SaveSnapshotMirror::from_scene(scene);
        self.apply_world_snapshot_parts(scene, mirror, false);
    }

    /// Applies a save snapshot whose project-state mirror was cloned on the
    /// engine event thread. While a save is in flight the mirror is deferred
    /// until the writer owns its copy of the shared project state.
    pub(crate) fn apply_world_snapshot_event(
        &mut self,
        scene: &Value,
        mirror: SaveSnapshotMirror,
        defer_project: bool,
    ) {
        self.apply_world_snapshot_parts(scene, mirror, defer_project);
    }

    fn apply_world_snapshot_parts(
        &mut self,
        scene: &Value,
        mirror: SaveSnapshotMirror,
        defer_project: bool,
    ) {
        // A snapshot taken during play describes the game, not the level.
        if self.preview_playing {
            return;
        }
        self.world.apply_snapshot(scene);
        // Partículas (F5): el dropdown del sidebar se sincroniza con el estado real
        // del motor (clima + emisores de escena).
        if let Some(particles) = scene.get("world").and_then(|world| world.get("particles")) {
            self.right_sidebar.particles.apply_snapshot(particles);
        }
        self.background_path = scene
            .get("background_path")
            .and_then(Value::as_str)
            .map(str::to_string);
        self.player_controls = scene
            .get("player")
            .filter(|player| player.is_object())
            .and_then(control_summary);
        self.world_sync_pending = false;
        if defer_project {
            self.deferred_world_mirror = Some(mirror);
        } else {
            self.deferred_world_mirror = None;
            self.apply_snapshot_mirror(mirror);
        }
        log::info!(
            "[editor] mundo sincronizado (gravedad {:.2}, radio {:.1}, rejilla {}, tier sombras {:?})",
            self.world.gravity,
            self.world.world_radius,
            self.world.grid_visible,
            self.world.shadow_tier
        );
    }

    /// Applies a project-state mirror deferred by an in-flight save snapshot.
    pub(crate) fn flush_deferred_world_mirror(&mut self) {
        if let Some(mirror) = self.deferred_world_mirror.take() {
            self.apply_snapshot_mirror(mirror);
        }
    }

    fn apply_snapshot_mirror(&mut self, mut mirror: SaveSnapshotMirror) {
        self.adopt_player_scripts(mirror.active.player.as_ref());
        // Espeja las entidades del snapshot en la escena activa del estado
        // del proyecto: es la fuente que bloquea borrar assets en uso.
        let active_scene_id = if self.scenes.active_scene_id != 0 {
            Some(self.scenes.active_scene_id)
        } else {
            self.project_state.active_scene_id
        };
        if let Some(active_id) = active_scene_id {
            let entities = mirror.active.entities.take();
            let player = mirror.active.player.take();
            if entities.is_some() || player.is_some() {
                let known = self
                    .project_state
                    .scenes
                    .iter()
                    .any(|tab| tab.get("id").and_then(Value::as_u64) == Some(active_id));
                if !known {
                    self.project_state
                        .scenes
                        .push(json!({ "id": active_id, "name": format!("Scene-{active_id:02}") }));
                }
                if let Some(tab) = self
                    .project_state
                    .scenes
                    .iter_mut()
                    .find(|tab| tab.get("id").and_then(Value::as_u64) == Some(active_id))
                {
                    if let (Some(entities), Some(obj)) = (entities, tab.as_object_mut()) {
                        obj.insert("entities".into(), Value::Array(entities));
                    }
                    if let (Some(player), Some(obj)) = (player, tab.as_object_mut()) {
                        obj.insert("player".into(), player);
                    }
                }
            }
        }
        // The other scenes too, so their entity metadata is not pruned below.
        for captured in mirror.other_scenes {
            let id = captured.id;
            let untouched = captured.untouched;
            let Some(tab) = self
                .project_state
                .scenes
                .iter_mut()
                .find(|tab| tab.get("id").and_then(Value::as_u64) == id)
                .filter(|tab| !untouched || tab.get("world").is_none())
                .and_then(Value::as_object_mut)
            else {
                continue;
            };
            if let Some(entities) = captured.entities {
                tab.insert("entities".into(), entities);
            }
            if let Some(player) = captured.player {
                tab.insert("player".into(), player);
            }
        }
        self.prune_orphan_entity_meta();
    }

    /// Opens the properties window of `id`, or waits for its selection event.
    pub(crate) fn open_entity_properties(&mut self, id: u64) {
        if self
            .selected_entity
            .as_ref()
            .is_some_and(|entity| entity.id == id)
        {
            self.pending_properties = None;
            self.entity_properties.open = true;
            send_animation_play_state_query(self, id);
        } else {
            self.pending_properties = Some(id);
        }
    }

    /// Drops editor metadata for an entity removed from the engine so a
    /// reused `EntityId` never inherits retarget/scripts/animations from the
    /// deleted entity.
    pub(crate) fn remove_entity_editor_state(&mut self, id: u64) {
        let key = id.to_string();
        if let Some(meta) = self.project_state.entity_meta.remove(&key) {
            self.removed_entity_meta.insert(id, meta);
        }
        self.pending_retarget_removals
            .retain(|pending| pending.target_id != id);
        if self
            .selected_entity
            .as_ref()
            .is_some_and(|entity| entity.id == id)
        {
            self.selected_entity = None;
            self.pending_properties = None;
        }
        if self
            .entity_properties
            .entity()
            .is_some_and(|entity| entity.id == id)
        {
            self.entity_properties.entity = None;
            self.entity_properties.confirm = None;
            self.entity_properties.animation_send = None;
            self.entity_properties.convert_blueprint = None;
            self.entity_properties.model_picker = None;
            self.entity_properties.open = false;
        }
        if self
            .entity_properties
            .convert_blueprint
            .as_ref()
            .is_some_and(|draft| draft.entity_ids.contains(&id))
        {
            self.entity_properties.convert_blueprint = None;
        }
        let send_references_entity = self.entity_properties.animation_send.as_ref().is_some_and(
            |draft| {
                draft.source_entity_id == id
                    || matches!(
                        &draft.phase,
                        crate::editor::entity_properties::AnimationSendPhase::Confirm {
                            target
                        }
                            | crate::editor::entity_properties::AnimationSendPhase::AwaitingResult {
                                target
                            } if target.entity_id == id
                    )
            },
        );
        if send_references_entity {
            self.entity_properties.animation_send = None;
            self.entity_properties.open = true;
        }
    }

    /// Clears transient retarget UI state when the engine resets the scene
    /// (project load / scene switch / stop).
    pub(crate) fn reset_retarget_transients(&mut self) {
        self.pending_retarget_removals.clear();
        self.removed_entity_meta.clear();
        self.entity_properties.animation_send = None;
        self.entity_properties.convert_blueprint = None;
        self.entity_properties.model_picker = None;
        self.entity_properties.reopen_after_model_picker = false;
        self.entity_properties.confirm = None;
    }

    /// Removes `entity_meta` entries whose entity is not present in any known
    /// scene tab after a world snapshot (stale ids from deleted entities or
    /// previous scenes).
    /// A player the engine just created brings its controls and scripts:
    /// list them so the author can edit them. What the editor already holds
    /// wins, so a deleted script stays deleted.
    fn adopt_player_scripts(&mut self, player: Option<&Value>) {
        let Some(player) = player else {
            return;
        };
        let Some(id) = player.get("id").and_then(Value::as_u64) else {
            return;
        };
        if player.get("controls").is_none_or(Value::is_null) {
            return;
        }
        let meta = self
            .project_state
            .entity_meta
            .entry(id.to_string())
            .or_insert_with(|| {
                json!({
                    "kind": "character",
                    "path": player.get("model").cloned().unwrap_or(Value::Null),
                    "name": player.get("name").cloned().unwrap_or(Value::Null),
                })
            });
        let Some(meta) = meta.as_object_mut() else {
            return;
        };
        // Another event (e.g. model_clips_ready) may have created this meta first
        // with a generic kind and a real model path. This entity is the scene
        // player, so keep it recognisable as a character without touching its
        // existing bindings/scripts (a deleted binding must stay deleted).
        meta.insert("kind".into(), json!("character"));
        if meta.contains_key("controlBindings") || meta.contains_key("controls") {
            return;
        }
        for (source, target) in [("controls", "controlBindings"), ("scripts", "scripts")] {
            if let Some(value) = player.get(source).filter(|value| !value.is_null()) {
                meta.entry(target).or_insert_with(|| value.clone());
            }
        }
    }

    fn prune_orphan_entity_meta(&mut self) {
        if self.project_state.scenes.is_empty() {
            return;
        }
        let mut known: std::collections::HashSet<u64> = std::collections::HashSet::new();
        for scene in &self.project_state.scenes {
            if let Some(entities) = scene.get("entities").and_then(Value::as_array) {
                for entity in entities {
                    if let Some(id) = entity.get("id").and_then(Value::as_u64) {
                        known.insert(id);
                    }
                }
            }
            if let Some(player) = scene.get("player") {
                match player {
                    Value::Array(list) => {
                        for entity in list {
                            if let Some(id) = entity.get("id").and_then(Value::as_u64) {
                                known.insert(id);
                            }
                        }
                    }
                    Value::Object(_) => {
                        if let Some(id) = player.get("id").and_then(Value::as_u64) {
                            known.insert(id);
                        }
                    }
                    _ => {}
                }
            }
        }
        if known.is_empty() {
            return;
        }
        self.project_state
            .entity_meta
            .retain(|key, _| key.parse::<u64>().is_ok_and(|id| known.contains(&id)));
    }

    /// Aplica un comando de la UI para no desincronizar la barra derecha.
    pub fn apply_engine_command(&mut self, command: &Value) {
        self.world.apply_command(command);
        self.mirror_script_command(command);
        // `set_language` is the game language; the editor's own one is a preference.
        if command.get("cmd").and_then(Value::as_str) == Some("set_language")
            && let Some(language) = command
                .get("language")
                .and_then(Value::as_str)
                .and_then(|language| LocaleId::parse(language).ok())
        {
            self.project_state.i18n.default_language = language;
        }
        // The footstep mix is saved from the editor's copy, whoever changes it.
        if command.get("cmd").and_then(Value::as_str) == Some("set_footstep_setting")
            && let Some(key) = command.get("key").and_then(Value::as_str)
            && let Some(value) = command.get("value").and_then(Value::as_f64)
            && self.footstep_settings.set(key, value as f32)
        {
            self.project_state.footsteps = self.footstep_settings.clone();
        }
    }
}

/// Pide al motor el estado real de reproducción de una entidad (su respuesta
/// llega como evento `entity_animation_play_state`).
pub(super) fn send_animation_play_state_query(app: &EditorApp, entity_id: u64) {
    app.send_engine(json!({
        "cmd": "query_entity_animation_play_state",
        "entity_id": entity_id,
    }));
}

/// `true` when an `animation_retarget_result` belongs to the currently open
/// send draft. Matching target, clip AND source prevents a late result from a
/// previous send from closing or failing a newer draft.
pub(crate) fn animation_send_draft_matches(
    draft: &crate::editor::entity_properties::AnimationSendDraft,
    target_id: Option<u64>,
    source_model_id: &str,
    clip_name: &str,
    models: &[crate::editor::assets::AssetEntry],
) -> bool {
    use crate::editor::entity_properties::AnimationSendPhase;
    let Some(target_id) = target_id else {
        return false;
    };
    let draft_target = match &draft.phase {
        AnimationSendPhase::Confirm { target } | AnimationSendPhase::AwaitingResult { target } => {
            Some(target.entity_id)
        }
        _ => None,
    };
    if draft_target != Some(target_id) {
        return false;
    }
    let draft_clip = draft.clip_id.trim();
    let event_clip = clip_name.trim();
    if !draft_clip.is_empty() && event_clip != draft_clip {
        return false;
    }
    let draft_source = draft.source_model_id.trim();
    draft_source.is_empty()
        || source_model_id.trim().is_empty()
        || crate::editor::retarget::same_model_reference(models, draft_source, source_model_id)
}
