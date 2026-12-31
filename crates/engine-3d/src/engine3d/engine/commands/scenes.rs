use super::*;

impl State {
    pub fn cmd_scenes(&mut self, cmd: EngineCommand) -> Option<EngineCommand> {
        match cmd {
            EngineCommand::Common(EngineCommandCommon::SetScene { scene, save_path }) => {
                self.cancel_glb_export();
                self.cancel_merge_entities();
                self.cancel_cut_entities();
                match scene.as_str() {
                    "3D" | "first-person" | "second-person" | "third-person" => {
                        if let Some(path) = save_path.filter(|p| !p.trim().is_empty()) {
                            if std::path::Path::new(&path).is_dir() {
                                self.load_proyect_from_dir(&path);
                            } else {
                                log::warn!(
                                    "[SetScene] se esperaba directorio extraído, no archivo: {path}"
                                );
                                self.setup_default_3d_scene();
                            }
                        } else {
                            self.setup_default_3d_scene();
                        }
                    }
                    "2D" => {
                        let _ = save_path;
                        log::warn!("SetScene '2D' ignorado en rai_engine_3d");
                    }
                    _ => log::info!("SetScene: escena '{}' no reconocida", scene),
                }
            }
            EngineCommand::Common(EngineCommandCommon::GetDefaultSceneName { id }) => {
                let name = rai_engine_core::editor_defaults::default_scene_name(id);
                send_event(&EngineEvent::DefaultSceneNameReady { id, name });
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Scene(
                SceneCommand::CreateEditorScene { name },
            )) => {
                self.handle_create_editor_scene(&name);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Scene(
                SceneCommand::SwitchEditorScene {
                    scene_id,
                    discard_changes,
                },
            )) => {
                self.handle_switch_editor_scene(scene_id, discard_changes);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Scene(
                SceneCommand::DeleteEditorScene { scene_id },
            )) => {
                self.handle_delete_editor_scene(scene_id);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Scene(
                SceneCommand::NotifyProjectSaved { extract_dir },
            )) => {
                self.handle_notify_project_saved(&extract_dir);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Scene(SceneCommand::ResetPlayedScene)) => {
                self.reset_played_scene();
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Scene(
                SceneCommand::ClearEditorUndoRedo,
            )) => {
                self.clear_editor_undo_redo();
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Scene(SceneCommand::SelectEntity {
                id,
            })) => {
                if self.world.entities().contains(&id) {
                    self.select_only(&[id]);
                } else {
                    send_event(&EngineEvent::Error {
                        message: format!("select_entity: unknown entity {id}"),
                    });
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Scene(SceneCommand::ListEntities)) => {
                self.send_entity_list();
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Particles(
                ParticlesCommand::ListParticleEmitters,
            )) => {
                send_event(&EngineEvent::ParticleEmitterList {
                    emitters: self.particles.export().emitters,
                });
            }
            other => return Some(other),
        }
        None
    }

    fn send_entity_list(&self) {
        const MAX_ENTITIES: usize = 4096;
        let mut entities = Vec::new();
        for &id in self.world.entities().iter().take(MAX_ENTITIES) {
            if self.is_quick_build_ghost(id) {
                continue;
            }
            let name = self.world.name(id).unwrap_or("Entity").to_string();
            if name == "__box_shape_ghost__" {
                continue;
            }
            let transform = self
                .world
                .get::<crate::engine3d::ecs::Transform>(id)
                .cloned()
                .unwrap_or_default();
            let save_meta = self.resolve_entity_save_meta(id);
            let has_script = self
                .save_registry
                .script_sources
                .get(&id)
                .is_some_and(|sources| !sources.is_empty());
            let (materials, material_count) = save_meta
                .as_ref()
                .and_then(|meta| meta.merged_mesh.as_ref())
                .map(|mesh| crate::engine3d::config_3d::entity_materials::report_materials(mesh))
                .unwrap_or_default();
            entities.push(crate::engine3d::ipc::EntityListItem {
                id,
                name,
                category: save_meta
                    .as_ref()
                    .and_then(|meta| meta.entity_category.clone()),
                kind: save_meta.as_ref().map(|meta| meta.kind.clone()),
                position: transform.position.to_array(),
                rotation: [
                    transform.rotation.x,
                    transform.rotation.y,
                    transform.rotation.z,
                    transform.rotation.w,
                ],
                scale: transform.scale.to_array(),
                model_path: save_meta.as_ref().and_then(|meta| meta.model_path()),
                blueprint_id: self.entity_blueprint_ids.get(&id).cloned(),
                box_shape: save_meta
                    .as_ref()
                    .and_then(|meta| meta.box_shape.as_ref())
                    .map(|shape| crate::engine3d::ipc::EntityListBoxShape {
                        shape: shape.shape.clone(),
                        width: shape.width,
                        height: shape.height,
                        depth: shape.depth,
                        texture: crate::engine3d::config_3d::entity_materials::texture_reference(
                            shape.texture_path.as_deref(),
                        ),
                        color: shape.color,
                        texture_repeat: shape.texture_repeat,
                        collision: shape.collision,
                        edge_radii: shape.edge_radii,
                    }),
                merged: save_meta
                    .as_ref()
                    .is_some_and(|meta| meta.merged_mesh.is_some()),
                materials,
                material_count,
                has_script,
                physics_enabled: self.physics.has_physics(id),
                physics_type: Some(self.physics.get_body_type(id).to_string())
                    .filter(|kind| !kind.is_empty()),
                interactable: self
                    .world
                    .get::<crate::engine3d::ecs::Interactable>(id)
                    .is_some_and(|cfg| cfg.enabled),
            });
        }
        send_event(&EngineEvent::EntityList { entities });
    }
}
