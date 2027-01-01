use super::super::*;
use super::animation_send_draft_matches;
use super::sync::send_animation_play_state_query;
use super::types::{
    DebugMetrics, PlayView, SelectedEntity, hud_element_kind, placement_hint_text,
    play_state_assignment,
};

use rai_engine_3d::water::WaterLimit;

const WATER_LIMITS: [WaterLimit; 4] = [
    WaterLimit::Sources,
    WaterLimit::Volume,
    WaterLimit::Area,
    WaterLimit::BasinOpen,
];

impl EditorApp {
    /// Reaplica el script Rhai de la escena activa al motor. Se usa al cargar
    /// proyecto y al cambiar de escena para que el motor no quede sin el script
    /// guardado en el manifest (solo se enviaba al guardar desde la modal).
    fn sync_active_scene_script_from_event(&self, event: &Value) {
        let scene_id = event
            .get("active_scene_id")
            .and_then(Value::as_u64)
            .or_else(|| event.get("activeSceneId").and_then(Value::as_u64))
            .or(self.project_state.active_scene_id)
            .or((self.scenes.active_scene_id != 0).then_some(self.scenes.active_scene_id));
        if let Some(scene_id) = scene_id {
            let source = self
                .scene_scripts
                .get(&scene_id)
                .cloned()
                .unwrap_or_default();
            self.send_engine(json!({
                "cmd": "load_scene_visual_script",
                "scene_id": scene_id,
                "source": source,
            }));
        }
    }

    /// A removed library asset also leaves the project document, so the next
    /// save cannot bring it back from what was loaded.
    fn forget_removed_asset(&mut self, name: &str, event: &Value) {
        let project = &mut self.project_state;
        let list = match name {
            "sound_removed" => &mut project.sounds,
            "font_removed" => &mut project.fonts,
            "hud_image_removed" => &mut project.hud_images,
            "background_asset_removed" => &mut project.backgrounds,
            _ => return,
        };
        let id = event.get("id");
        list.retain(|asset| asset.get("id") != id);
    }

    /// Who draws with a texture; once it has been cleared, the project is
    /// saved, which also removes its files from the folder on disk.
    fn apply_texture_users(&mut self, event: &Value) {
        let folder = event
            .get("folder")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let users = event
            .get("users")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|user| user.as_str().map(str::to_string))
            .collect();
        self.texture_library
            .set_engine_users(folder.to_string(), users);
        if event.get("applied").and_then(Value::as_bool) == Some(true)
            && (self.project_dir.is_some() || self.saving)
        {
            self.request_save();
        }
    }

    fn sync_project_state_scenes_from_event(&mut self, event: &Value) {
        let active = event
            .get("active_scene_id")
            .and_then(Value::as_u64)
            .or_else(|| event.get("activeSceneId").and_then(Value::as_u64));
        if let Some(id) = active {
            self.project_state.active_scene_id = Some(id);
        }

        let Some(list) = event.get("scenes").and_then(Value::as_array) else {
            return;
        };

        let mut next = Vec::with_capacity(list.len());
        for item in list {
            let Some(id) = item.get("id").and_then(Value::as_u64) else {
                continue;
            };
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if let Some(existing) = self
                .project_state
                .scenes
                .iter()
                .find(|scene| scene.get("id").and_then(Value::as_u64) == Some(id))
                .cloned()
            {
                let mut merged = existing;
                if let Some(map) = merged.as_object_mut() {
                    map.insert("id".into(), json!(id));
                    map.insert("name".into(), json!(name));
                }
                next.push(merged);
            } else {
                next.push(json!({ "id": id, "name": name }));
            }
        }
        if !next.is_empty() {
            self.project_state.scenes = next;
        }
    }

    /// Actualiza el estado de la barra superior a partir de un evento del motor.
    pub fn handle_engine_event(&mut self, event: &Value) {
        let Some(name) = event.get("event").and_then(Value::as_str) else {
            return;
        };

        self.world.apply_event(event);
        self.scenes.apply_event(event);
        match event.get("event").and_then(Value::as_str) {
            Some("piece_animations_changed") => {
                crate::editor::piece_animation::apply_clips_event(self, event);
            }
            Some("editor_scene_switched") => {
                // Each scene shows its own elements: stale lists must not linger.
                self.hud_elements = Default::default();
                let shown = self.shown_ui_screens();
                if !shown
                    .player
                    .iter()
                    .chain(&shown.menu)
                    .any(|screen| screen.id == self.hud_editor.screen_id)
                {
                    self.hud_editor.open = false;
                    self.hud_editor.mini_element = None;
                }
                self.prune_ui_screens();
            }
            Some("editor_scenes_updated") => self.prune_ui_screens(),
            Some("user_texture_users") => self.apply_texture_users(event),
            Some("player_ui_screen_copy_changed") => {
                crate::editor::ui_scope::apply_screen_copy_changed(self, event);
            }
            _ => {}
        }
        if matches!(
            name,
            "editor_scenes_updated"
                | "editor_scene_created"
                | "editor_scene_switched"
                | "project_loaded_2d"
                | "project_loaded_3d"
        ) {
            self.sync_project_state_scenes_from_event(event);
        }
        self.assets.apply_event(event);
        self.forget_removed_asset(name, event);
        self.socket_config.apply_event(event);
        if name.starts_with("world_gen_") {
            self.worldgen.apply_event(name, event);
        }
        if name == "engine_blueprints" {
            self.worldgen.apply_engine_blueprints(event);
        }
        if name.starts_with("world_gen_")
            || name.starts_with("model_asset_")
            || name == "models_list"
        {
            self.worldgen.sync_pending_models(&self.assets.models);
            crate::editor::worldgen::flush_commands(self);
        }
        if name == "player_ui_text_boxes_list" {
            let elements = crate::editor::hud_editor::HudElements::from_event(event);
            self.hud_elements = elements;
        }

        match name {
            "ready" => {
                self.status = EditorStatus::Ready;
                self.preview_playing = false;
                self.snap_hint_visible = false;
                self.sync_ui_catalogs();
                if self.cli.context.is_3d() {
                    self.send_engine(json!({ "cmd": "list_blueprints" }));
                }
            }
            // Once ready, engine errors are rejected requests (already logged);
            // demoting the editor would block saving until it is restarted.
            "error" if self.status != EditorStatus::Ready => {
                self.status = EditorStatus::Error;
            }
            "model_split_analysis" => {
                self.handle_model_split_analysis(event);
            }
            "stopped" => {
                self.status = EditorStatus::Starting;
                self.preview_playing = false;
                self.play_reset_available = false;
                self.play_reset_confirm = false;
                // Reset global: el motor sale de la edición HUD (el espejo cae).
                self.hud_editor.engine_edit_active = false;
                self.snap_hint_visible = false;
                crate::editor::ui::cut_modal::clear_cut_state(self);
                self.left_sidebar.active_tool = None;
                self.placement_hint = None;
                self.selected_entity = None;
                self.play_view = None;
                self.pending_properties = None;
                self.entity_properties.open = false;
                self.entity_properties.confirm = None;
                self.entity_properties.convert_blueprint = None;
                self.entity_properties.model_picker = None;
                self.entity_properties.reopen_after_model_picker = false;
                self.reset_retarget_transients();
            }
            "entity_selected" => {
                self.selected_entity = SelectedEntity::from_event(event);
                if self.selected_entity.is_some() {
                    self.entity_properties.particle_draft = None;
                }
                if let Some(entity) = self.selected_entity.as_ref()
                    && self.pending_properties == Some(entity.id)
                {
                    self.pending_properties = None;
                    self.entity_properties.open = true;
                    send_animation_play_state_query(self, entity.id);
                }
                crate::editor::blueprint_inheritance::on_entity_selected(self);
            }
            "entity_created" => {
                let Some(id) = event.get("id").and_then(Value::as_u64) else {
                    return;
                };
                let scene_id = self.active_scene_id();
                self.coordination.bump_entity(scene_id, id);
                if let Some(blueprint_id) = event.get("blueprint_id").and_then(Value::as_str) {
                    if let Some(part) = event.get("blueprint_part").and_then(Value::as_u64) {
                        crate::editor::blueprint_inheritance::ensure_instance_meta_part(
                            self,
                            id,
                            blueprint_id,
                            part as usize,
                        );
                    } else {
                        crate::editor::blueprint_inheritance::ensure_instance_meta(
                            self,
                            id,
                            blueprint_id,
                        );
                    }
                }
                // Refresca el espejo de entidades del snapshot ya existente:
                // la entidad nueva puede bloquear el borrado de su asset.
                self.request_world_sync();
            }
            "entity_removed" => {
                if let Some(id) = event.get("id").and_then(Value::as_u64) {
                    let scene_id = self.active_scene_id();
                    self.coordination.remove_entity(scene_id, id);
                    self.remove_entity_editor_state(id);
                }
                // Al borrar la entidad, su asset vuelve a ser borrable en
                // cuanto el snapshot refresca el espejo.
                self.request_world_sync();
            }
            "entity_restored" => {
                let Some(target_id) = event.get("target_id").and_then(Value::as_u64) else {
                    return;
                };
                let scene_id = self.active_scene_id();
                self.coordination.bump_entity(scene_id, target_id);
                let mut meta = self
                    .removed_entity_meta
                    .remove(&target_id)
                    .or_else(|| self.project_state.entity_meta_for(target_id).cloned())
                    .unwrap_or_else(|| json!({}));
                let clips = crate::editor::retarget::entries_from_event(event);
                let had_archived_meta = !meta.as_object().is_some_and(|obj| obj.is_empty());
                let has_retarget = crate::editor::retarget::restore_saved_state(&mut meta, &clips);
                if had_archived_meta || has_retarget {
                    self.project_state
                        .entity_meta
                        .insert(target_id.to_string(), meta);
                }
                self.request_world_sync();
            }
            "viewport_context_menu" => {
                crate::editor::ui::viewport_menu::on_context_menu(self, event);
            }
            "glb_exported" => {
                crate::editor::glb_export::on_event(self, event);
            }
            "background_task" => {
                self.background_tasks
                    .apply_event(event, std::time::Instant::now());
            }
            "blueprint_geometry" => {
                crate::editor::blueprint_inheritance::apply_geometry(self, event);
            }
            "blueprint_group_geometry" => {
                if let Some(blueprint_id) = event.get("blueprint_id").and_then(Value::as_str) {
                    crate::editor::blueprint_inheritance::apply_group_capture(
                        self,
                        blueprint_id,
                        event,
                    );
                }
            }
            "entities_copied" => {
                crate::editor::ui::viewport_menu::on_entities_copied(self, event);
            }
            "entities_pasted" => {
                crate::editor::ui::viewport_menu::on_entities_pasted(self, event);
            }
            "entity_properties_open" => {
                if let Some(id) = event.get("id").and_then(Value::as_u64) {
                    self.open_entity_properties(id);
                }
            }
            "entity_deselected" => {
                self.selected_entity = None;
                self.pending_properties = None;
                // Sin entidad enfocada el inspector no tiene nada que mostrar:
                // se cierra igual que con la X. El editor de partículas no
                // depende de la selección, así que se conserva.
                if self.entity_properties.particle_draft.is_none() {
                    self.entity_properties.open = false;
                    self.entity_properties.confirm = None;
                    self.entity_properties.convert_blueprint = None;
                    self.entity_properties.animation_send = None;
                    self.entity_properties.model_picker = None;
                    self.entity_properties.reopen_after_model_picker = false;
                }
            }
            // Tras un reemplazo el meta sigue con la ruta anterior: actualizarla
            // aquí para que el selector sepa cuál es el modelo actual.
            "entity_model_replaced" => {
                let Some(id) = event.get("id").and_then(Value::as_u64) else {
                    return;
                };
                let Some(path) = event.get("path").and_then(Value::as_str) else {
                    return;
                };
                let key = id.to_string();
                if let Some(meta) = self.project_state.entity_meta.get_mut(&key) {
                    meta["visualModelPath"] = json!(path);
                    let is_marker = meta
                        .get("path")
                        .and_then(Value::as_str)
                        .is_some_and(|p| p.starts_with('['));
                    if !is_marker {
                        meta["path"] = json!(path);
                    }
                } else {
                    self.project_state.entity_meta.insert(
                        key,
                        json!({
                            "kind": "model",
                            "path": path,
                            "visualModelPath": path,
                        }),
                    );
                }
            }
            // El motor enlazó un modelo skinned:refleja sus clips en el meta de
            // la entidad para que la modal de propiedades detecte las
            // animaciones incrustadas (p. ej. tras reemplazar el del jugador).
            "model_clips_ready" => {
                let Some(id) = event.get("id").and_then(Value::as_u64) else {
                    return;
                };
                let Some(path) = event
                    .get("path")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                else {
                    return;
                };
                let clips = event
                    .get("clips")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();

                let key = id.to_string();
                let prev = self.project_state.entity_meta.get(&key).cloned();
                let saved_retarget = prev
                    .as_ref()
                    .map(crate::editor::retarget::entries)
                    .unwrap_or_default();
                if clips.is_empty() && saved_retarget.is_empty() {
                    return;
                }
                let path_changed = prev
                    .as_ref()
                    .and_then(|meta| meta.get("visualModelPath").and_then(Value::as_str))
                    .is_none_or(|old| old != path);
                let had_embedded = prev
                    .as_ref()
                    .and_then(|meta| meta.get("animations").and_then(Value::as_array))
                    .is_some_and(|list| {
                        list.iter().any(|a| {
                            a.get("embedded_in_model")
                                .and_then(Value::as_bool)
                                .unwrap_or(false)
                        })
                    });
                let prev_default = if path_changed || !had_embedded {
                    None
                } else {
                    prev.as_ref()
                        .and_then(|meta| meta.get("animations").and_then(Value::as_array))
                        .and_then(|list| {
                            list.iter().find(|a| {
                                a.get("is_default")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(false)
                            })
                        })
                        .and_then(|a| a.get("id").and_then(Value::as_str).map(str::to_string))
                };
                // Igual que el default: el flag de root motion es configuración
                // del editor y sobrevive al re-bind del modelo por nombre de clip.
                let prev_root_motion: Vec<(String, bool)> = if path_changed || !had_embedded {
                    Vec::new()
                } else {
                    prev.as_ref()
                        .and_then(|meta| meta.get("animations").and_then(Value::as_array))
                        .map(|list| {
                            list.iter()
                                // Synthetic pending retarget rows did not carry a
                                // user root-motion choice: let the engine flag win
                                // once the clip resolves.
                                .filter(|a| {
                                    a.get("retarget_pending").and_then(Value::as_bool)
                                        != Some(true)
                                })
                                .filter_map(|a| {
                                    let id = a.get("id")?.as_str()?.to_string();
                                    let enabled = a
                                        .get("root_motion")
                                        .and_then(Value::as_bool)
                                        .unwrap_or(false);
                                    Some((id, enabled))
                                })
                                .collect()
                        })
                        .unwrap_or_default()
                };

                let mut animations: Vec<Value> = clips
                    .iter()
                    .map(|clip| {
                        let id = clip
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        let name = clip
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        let fps = clip
                            .get("fps")
                            .and_then(Value::as_f64)
                            .unwrap_or(30.0)
                            .max(1.0)
                            .round() as u32;
                        json!({
                            "id": id,
                            "name": name,
                            "fps": fps,
                            "loop": true,
                            "embedded_in_model": true,
                            "logical_w": 1,
                            "logical_h": 1,
                            "frames": [],
                            "is_default": prev_default.as_deref() == Some(id.as_str()),
                            "root_motion": prev_root_motion
                                .iter()
                                .find(|(prev_id, _)| prev_id == &id)
                                .map(|(_, enabled)| *enabled)
                                // Clip nuevo en esta entidad (p. ej. solo-en-origen
                                // importado por retarget): manda el flag que el
                                // motor trae en el evento de clips.
                                .unwrap_or_else(|| {
                                    clip.get("root_motion")
                                        .and_then(Value::as_bool)
                                        .unwrap_or(false)
                                }),
                        })
                    })
                    .collect();
                // Si el motor aún no resolvió la fuente retargeteada, su
                // lista puede no incluir los clips enviados; conservar las
                // filas guardadas en meta en estado degradado hasta que el
                // motor caliente la fuente y reemita `model_clips_ready`.
                for entry in &saved_retarget {
                    if animations.iter().any(|a| {
                        a.get("id").and_then(Value::as_str) == Some(entry.clip_id.as_str())
                    }) {
                        continue;
                    }
                    let root_motion = prev_root_motion
                        .iter()
                        .find(|(prev_id, _)| prev_id == &entry.clip_id)
                        .map(|(_, enabled)| *enabled)
                        .unwrap_or(false);
                    animations.push(json!({
                        "id": entry.clip_id,
                        "name": entry.name,
                        "fps": 30,
                        "loop": true,
                        "embedded_in_model": true,
                        "logical_w": 1,
                        "logical_h": 1,
                        "frames": [],
                        "is_default": false,
                        "root_motion": root_motion,
                        "retarget_pending": true,
                    }));
                }
                // El default automático solo se elige entre clips resueltos.
                if !clips.is_empty()
                    && !animations.iter().any(|a| {
                        a.get("is_default")
                            .and_then(Value::as_bool)
                            .unwrap_or(false)
                    })
                    && let Some(first) = animations
                        .iter_mut()
                        .find(|a| a.get("retarget_pending").and_then(Value::as_bool) != Some(true))
                {
                    first["is_default"] = json!(true);
                }
                let default_clip = animations
                    .iter()
                    .find(|a| {
                        a.get("is_default")
                            .and_then(Value::as_bool)
                            .unwrap_or(false)
                            && a.get("retarget_pending").and_then(Value::as_bool) != Some(true)
                    })
                    .and_then(|a| a.get("id").and_then(Value::as_str).map(str::to_string));

                let mut meta = prev.unwrap_or_else(|| {
                    json!({
                        "kind": "model",
                        "path": path,
                        "name": format!("Entity {id}"),
                        "physicsEnabled": true,
                        "physicsType": "static",
                    })
                });
                meta["animations"] = json!(animations);
                meta["visualModelPath"] = json!(path);
                meta["skinnedModelBound"] = json!(true);
                self.project_state.entity_meta.insert(key, meta);

                if let Some(name) = default_clip {
                    self.send_engine(json!({
                        "cmd": "set_default_animation", "id": id, "animation_id": name,
                    }));
                }
                // El motor limpia el mapa al reenlazar el modelo: reenviamos los
                // flags que sobrevivieron por nombre.
                for (name, enabled) in prev_root_motion.into_iter().filter(|(_, enabled)| *enabled)
                {
                    self.send_engine(json!({
                        "cmd": "set_animation_root_motion",
                        "id": id,
                        "animation_id": name,
                        "enabled": enabled,
                    }));
                }
            }
            "animation_retarget_result" => {
                let target_id = event.get("target_id").and_then(Value::as_u64);
                let source_model_id = event
                    .get("source_model_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let clip_id = event
                    .get("clip_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let success = event
                    .get("success")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let reason = event
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let pending_removal = self
                    .pending_retarget_removals
                    .iter()
                    .position(|pending| pending.matches_event(target_id, clip_id))
                    .map(|position| self.pending_retarget_removals.remove(position));
                if let Some(pending) = pending_removal {
                    if success {
                        if let Some(target_id) = target_id {
                            let key = target_id.to_string();
                            let target_label = self
                                .project_state
                                .entity_meta_for(target_id)
                                .and_then(|meta| meta.get("name").and_then(Value::as_str))
                                .map(str::to_string)
                                .unwrap_or_else(|| format!("Entity {target_id}"));
                            if let Some(meta) = self.project_state.entity_meta.get_mut(&key) {
                                crate::editor::retarget::remove_send(
                                    meta,
                                    pending.clip_id.as_deref(),
                                );
                            }
                            let removed =
                                pending.clip_id.clone().unwrap_or_else(|| "*".to_string());
                            self.push_log(
                                format!("[Animación] «{removed}» retirada de «{target_label}»"),
                                false,
                            );
                        }
                        self.request_world_sync();
                    } else {
                        self.push_log(
                            format!(
                                "[Animación] No se pudo retirar la animación transferida ({reason})"
                            ),
                            true,
                        );
                    }
                } else {
                    let draft_matches =
                        self.entity_properties
                            .animation_send
                            .as_ref()
                            .is_some_and(|draft| {
                                animation_send_draft_matches(
                                    draft,
                                    target_id,
                                    source_model_id,
                                    clip_id,
                                    &self.assets.models,
                                )
                            });
                    let draft_target_label = self
                        .entity_properties
                        .animation_send
                        .as_ref()
                        .and_then(|draft| {
                            match &draft.phase {
                            crate::editor::entity_properties::AnimationSendPhase::Confirm {
                                target,
                            }
                            | crate::editor::entity_properties::AnimationSendPhase::AwaitingResult {
                                target,
                            } => Some(target.entity_name.clone()),
                            _ => None,
                        }
                        });
                    if success {
                        // Persistencia editor-side: la clave durable queda en
                        // el meta del destino y viaja al manifest al guardar.
                        if let Some(target_id) = target_id {
                            let target_label = draft_target_label
                                .clone()
                                .or_else(|| {
                                    self.project_state
                                        .entity_meta_for(target_id)
                                        .and_then(|meta| meta.get("name").and_then(Value::as_str))
                                        .map(str::to_string)
                                })
                                .unwrap_or_else(|| format!("Entity {target_id}"));
                            let meta = self
                                .project_state
                                .entity_meta
                                .entry(target_id.to_string())
                                .or_insert_with(|| json!({}));
                            // The result carries no name: take it from the
                            // draft it answers, else from the clip list.
                            let draft = self
                                .entity_properties
                                .animation_send
                                .as_ref()
                                .filter(|_| clip_id.is_empty() || draft_matches);
                            let sent_clip_id = match draft {
                                Some(draft) if clip_id.is_empty() => draft.clip_id.clone(),
                                _ => clip_id.to_string(),
                            };
                            let clip_label = draft
                                .map(|draft| draft.clip_name.clone())
                                .or_else(|| {
                                    self.entity_properties
                                        .entity()?
                                        .animations
                                        .iter()
                                        .find(|clip| clip.id == sent_clip_id)
                                        .map(|clip| clip.name.clone())
                                })
                                .filter(|label| !label.is_empty())
                                .unwrap_or_else(|| sent_clip_id.clone());
                            crate::editor::retarget::record_send(
                                meta,
                                source_model_id,
                                &sent_clip_id,
                                &clip_label,
                            );
                            self.push_log(
                                format!(
                                    "[Animación] «{clip_label}» enviada a «{target_label}» (retarget humanoid)"
                                ),
                                false,
                            );
                        }
                        if draft_matches {
                            self.entity_properties.animation_send = None;
                            self.entity_properties.open = true;
                        }
                    } else if draft_matches {
                        if let Some(draft) = self.entity_properties.animation_send.as_mut() {
                            draft.phase =
                                crate::editor::entity_properties::AnimationSendPhase::Error {
                                    reason_code: reason,
                                };
                        }
                    } else {
                        self.push_log(
                            format!("[Animación] No se pudo enviar la animación ({reason})"),
                            true,
                        );
                    }
                }
            }
            "animation_finished" => {
                // Solo limpia si la animación que terminó es la de esta
                // entidad (sin id en el evento se limpia igualmente).
                let props_id = self
                    .entity_properties
                    .entity()
                    .map(|e| e.id)
                    .or_else(|| self.selected_entity.as_ref().map(|e| e.id));
                let event_id = event.get("entity_id").and_then(Value::as_u64);
                if event_id.is_none() || event_id == props_id {
                    self.entity_properties.playing_animation_id = None;
                }
            }
            "entity_animation_play_state" => {
                let Some(event_entity) = event.get("entity_id").and_then(Value::as_u64) else {
                    return;
                };
                let playing = event
                    .get("playing")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let animation_id = event.get("animation_id").and_then(Value::as_str);
                let props_entity = self
                    .entity_properties
                    .entity()
                    .map(|e| e.id)
                    .or_else(|| self.selected_entity.as_ref().map(|e| e.id));
                if let Some(assigned) =
                    play_state_assignment(event_entity, props_entity, playing, animation_id)
                {
                    self.entity_properties.playing_animation_id = assigned;
                }
            }
            "play_character_view_changed" => {
                self.play_view = PlayView::from_event(event);
            }
            "background_loaded" => {
                self.background_path = event
                    .get("path")
                    .and_then(Value::as_str)
                    .map(str::to_string);
            }
            "project_loaded_3d" => {
                self.left_sidebar.life_max_unlocked = false;
                if let Some(world) = event.get("world") {
                    self.world.apply_loaded_world(world);
                }
                self.sync_ui_catalogs();
                // Carga de proyecto: el motor resetea la escena y sale de
                // la edición HUD; el espejo cae con el resto del estado.
                self.hud_editor.engine_edit_active = false;
                self.selected_entity = None;
                self.play_view = None;
                self.pending_properties = None;
                self.reset_retarget_transients();
                self.sync_active_scene_script_from_event(event);
                if self.cli.context.is_3d() {
                    self.send_engine(json!({ "cmd": "list_blueprints" }));
                }
            }
            "editor_scene_switched" | "project_loaded_2d" => {
                self.left_sidebar.life_max_unlocked = false;
                // Cambio de escena/carga: fuera de la edición HUD del motor.
                self.hud_editor.engine_edit_active = false;
                self.selected_entity = None;
                self.play_view = None;
                self.pending_properties = None;
                self.entity_properties.animation_send = None;
                self.reset_retarget_transients();
                self.sync_active_scene_script_from_event(event);
                if self.cli.context.is_3d() {
                    self.send_engine(json!({ "cmd": "list_blueprints" }));
                }
            }
            "project_load_2d_complete" | "project_load_3d_complete" => {
                // Cambio de escena/carga: fuera de la edición HUD del motor.
                self.hud_editor.engine_edit_active = false;
                self.selected_entity = None;
                self.play_view = None;
                self.pending_properties = None;
                self.entity_properties.animation_send = None;
                self.reset_retarget_transients();
                // Script ya reaplicado en `project_loaded_*` (lleva id de escena).
            }
            "preview_playing_changed" => {
                let playing = event
                    .get("playing")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if self.preview_playing && !playing {
                    self.log_validation_summary();
                }
                if playing {
                    // Al entrar en play el motor sale de la edición HUD
                    // (`SetPreviewPlaying` apaga `player_ui_edit_active`):
                    // el espejo cae para que al volver mande la navegación.
                    self.hud_editor.engine_edit_active = false;
                    crate::editor::ui::cut_modal::clear_cut_state(self);
                }
                let stopped = self.preview_playing && !playing;
                self.preview_playing = playing;
                if stopped && !self.run_queued_agent_save() {
                    self.request_world_sync();
                }
            }
            "play_reset_available" => {
                self.play_reset_available =
                    event.get("available").and_then(Value::as_bool) == Some(true);
                self.play_reset_confirm &= self.play_reset_available;
            }
            "player_max_life_changed" => {
                if let Some(value) = event.get("max_health").and_then(Value::as_f64) {
                    self.player_max_life = value as f32;
                }
            }
            "snap_hint_changed" => {
                self.snap_hint_visible = event
                    .get("visible")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            }
            "scene_stream_progress" => {
                let number = |key: &str| event.get(key).and_then(Value::as_u64).unwrap_or(0);
                let (loaded, total) = (number("loaded"), number("total"));
                self.scene_stream = (loaded < total).then_some((loaded, total));
            }
            "debug_metrics" => {
                self.metrics = Some(DebugMetrics::from_event(event));
            }
            "object_sculpted" => {
                // A sculpted figure is no longer a figure: without this, the
                // stale project meta would still offer its shape view.
                let sculpted = event.get("sculpted").and_then(Value::as_bool) == Some(true);
                if sculpted
                    && let Some(id) = event.get("id").and_then(Value::as_u64)
                    && let Some(meta) = self
                        .project_state
                        .entity_meta
                        .get_mut(&id.to_string())
                        .and_then(Value::as_object_mut)
                {
                    meta.remove("box_shape");
                    meta.insert("path".to_string(), Value::from("[Merged]"));
                }
                self.request_world_sync();
            }
            "cut_tool_changed" => {
                let active = event
                    .get("active")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if active {
                    crate::editor::ui::cut_modal::activate_cut_state(self, Some(event));
                } else {
                    crate::editor::ui::cut_modal::clear_cut_state(self);
                }
            }
            "entity_cut" => {
                crate::editor::ui::viewport_menu::on_entity_cut(self, event);
            }
            "tool_cancelled" | "collider_created" | "execution_area_created" => {
                if self.left_sidebar.figure_placing {
                    crate::editor::ui::shape_tool_modal::finish_placement(self);
                }
                crate::editor::ui::cut_modal::clear_cut_state(self);
                self.left_sidebar.active_tool = None;
                self.placement_hint = None;
            }
            "player_ui_element_right_clicked" => {
                // Clic derecho sobre un elemento HUD en edición: abre su
                // mini-modal (la misma del flujo de alta). Sin cambiar la
                // selección del motor; si ya había otra mini, cambia a esta.
                let kind = hud_element_kind(event.get("element_kind").and_then(Value::as_str));
                if let (Some(kind), Some(id)) = (
                    kind,
                    event.get("id").and_then(Value::as_u64).map(|v| v as u32),
                ) {
                    // La mini convive con la grande abierta: no se cierra
                    // ninguna de las dos; la mini cambia a este elemento.
                    self.hud_editor.mini_element = Some((kind, id));
                    self.hud_editor.open_cards.insert((kind, id));
                }
            }
            "player_ui_element_selected" => {
                // Clic izquierdo: la selección única del motor cambió a otro
                // elemento. La mini se ABRE solo con clic derecho (o alta),
                // pero si ya está abierta su contenido sigue al elemento con
                // foco: cambia el objetivo sin cerrar/reabrir la ventana y
                // sin tocar la grande (un cambio de foco nunca la cierra).
                // Sin mini abierta este evento no abre nada. Deseleccionar
                // (clic en vacío) no emite evento: la mini conserva el
                // último elemento, igual que un clic derecho en vacío.
                if self.hud_editor.mini_element.is_some() {
                    let kind = hud_element_kind(event.get("element_kind").and_then(Value::as_str));
                    if let (Some(kind), Some(id)) = (
                        kind,
                        event.get("id").and_then(Value::as_u64).map(|v| v as u32),
                    ) {
                        self.hud_editor.mini_element = Some((kind, id));
                        self.hud_editor.open_cards.insert((kind, id));
                    }
                }
            }
            "player_ui_object_added" | "player_ui_object_draw_ended" => {
                // Dibujo de objeto HUD terminado (cerrado o cancelado con
                // Esc/toggle): el hint contextual vuelve a navegación.
                self.hud_editor.object_draw_active = false;
                self.placement_hint = None;
            }
            // The figures tool already shows its own controls pill.
            "quick_build_ghost_ready" if !self.left_sidebar.figure_placing => {
                self.placement_hint = Some(placement_hint_text(self.cli.locale).to_string());
            }
            "water_limit" => {
                if let Some(message) = event.get("message").and_then(Value::as_str) {
                    // The engine sends the English source text of the catalog entry.
                    let known = WATER_LIMITS.iter().find(|limit| limit.message() == message);
                    let text = match known {
                        Some(limit) => {
                            crate::editor::i18n::tr(self.cli.locale, limit.message()).to_string()
                        }
                        None => message.to_string(),
                    };
                    self.push_log(format!("[Agua] {text}"), true);
                    self.water_notice = Some((text, None));
                }
            }
            "particle_emitter_placed" => {
                let number =
                    |key: &str| event.get(key).and_then(Value::as_f64).unwrap_or(0.0) as f32;
                let position = [number("x"), number("y"), number("z")];
                let ground_y = number("ground_y");
                let Some(mut draft) = self.right_sidebar.particles.pending_placement.take() else {
                    return;
                };
                draft.set_position(position);
                draft.set_ground_y(ground_y);
                // El click del ghost CREA el elemento (comando al motor + fila
                // del sidebar) y DESPUÉS abre su modal de propiedades, donde
                // «Aplicar» hace upsert sin cerrar la ventana.
                let command = self.right_sidebar.particles.emitter_command(&draft);
                self.send_engine(command);
                let emitters = &mut self.right_sidebar.particles.emitters;
                match emitters.iter_mut().find(|existing| existing.id == draft.id) {
                    Some(existing) => *existing = draft.clone(),
                    None => emitters.push(draft.clone()),
                }
                self.right_sidebar.particles.awaiting_config = false;
                draft.pin_inapplicable_fields();
                self.right_sidebar.particles.modal = Some(draft);
                self.right_sidebar.particles.modal_is_new = false;
                self.right_sidebar.particles.modal_configure = true;
                self.push_log(
                    format!(
                        "[Partículas] Elemento colocado en ({:.2}, {:.2}, {:.2}). Ajusta sus propiedades y pulsa Aplicar",
                        position[0], position[1], position[2]
                    ),
                    false,
                );
            }
            "mass_water_restored" => {
                if let Some(id) = event.get("id").and_then(Value::as_u64) {
                    let element = event.get("element").filter(|v| !v.is_null());
                    self.right_sidebar.particles.apply_restored(id, element);
                }
            }
            "emitter_picked" => {
                // Click sobre un emisor en el viewport: abrir el inspector de
                // propiedades de siempre con su pestaña exclusiva de partículas.
                let Some(id) = event.get("id").and_then(Value::as_u64) else {
                    return;
                };
                let Some(row) = self
                    .right_sidebar
                    .particles
                    .emitters
                    .iter()
                    .find(|existing| existing.id == id)
                    .cloned()
                else {
                    return;
                };
                let props = &mut self.entity_properties;
                props.name_draft = format!("Particle {id}");
                props.entity = None;
                props.multi_ids.clear();
                props.is_from_blueprint = false;
                props.is_collider = false;
                props.is_execution_area = false;
                props.is_player = false;
                props.is_projectile = false;
                props.particle_draft = Some(row);
                props.active_tab = crate::editor::entity_properties::PropTab::Particles;
                props.open = true;
                self.push_log(
                    "[Partículas] Propiedades del emisor abiertas".to_string(),
                    false,
                );
            }
            _ => {}
        }
    }
}
