use winit::dpi::PhysicalSize;

use crate::engine2d::ecs::{NameComponent, Transform};
use crate::engine2d::ipc::{EngineCommand, EngineCommandCommon, EngineEvent, send_event};

use super::super::State;

impl State {
    pub(super) fn handle_core_command(&mut self, cmd: EngineCommand) -> Option<EngineCommand> {
        match cmd {
            EngineCommand::Common(EngineCommandCommon::Ping) => {
                send_event(&EngineEvent::Pong);
            }
            EngineCommand::Common(EngineCommandCommon::SetClearColor { r, g, b }) => {
                self.clear_color = [r as f32, g as f32, b as f32, 1.0];
            }
            EngineCommand::Common(EngineCommandCommon::Resize { width, height }) => {
                self.resize(PhysicalSize::new(width, height));
            }
            EngineCommand::Common(EngineCommandCommon::LoadModel { path, .. }) => {
                send_event(&EngineEvent::Error {
                    message: format!("Este binario es 2D: carga de modelos no disponible ({path})"),
                });
            }
            EngineCommand::Common(EngineCommandCommon::ReplaceEntityModel { id, model_id }) => {
                send_event(&EngineEvent::Error {
                    message: format!(
                        "Este binario es 2D: reemplazo de modelo no disponible (entidad {id}, {model_id})"
                    ),
                });
            }
            EngineCommand::Common(EngineCommandCommon::SetTransform {
                id,
                position,
                rotation,
                scale,
                track_undo,
                ..
            }) => {
                use glam::{Quat, Vec3};
                let before = self.world.get::<Transform>(id).cloned();
                if let Some(transform) = self.world.get_mut::<Transform>(id) {
                    if let Some(p) = position {
                        transform.position = Vec3::from(p);
                    }
                    if let Some(r) = rotation {
                        transform.rotation = Quat::from_xyzw(r[0], r[1], r[2], r[3]);
                    }
                    if let Some(s) = scale {
                        transform.scale = Vec3::from(s);
                    }
                }
                // Si la entidad está mostrando frames animados, mantener sincronizada
                // la base (orig_pos/orig_scale) para que el siguiente frame respete
                // los cambios hechos desde el panel de Transformaciones.
                if let Some(saved) = self.anim_saved_transforms.get_mut(&id) {
                    if let Some(p) = position {
                        saved.0 = Vec3::from(p);
                    }
                    if let Some(s) = scale {
                        saved.1 = Vec3::from(s);
                    }
                }
                // Ruta de compatibilidad editor -> fisica.
                // El Transform ya fue mutado; aqui solo resincronizamos el body.
                // No usar esto como sustituto del movimiento normal de gameplay.
                if let Some(p) = position
                    && self.camera_2d.is_some()
                {
                    self.sync_physics_2d_body_from_xy(id, p[0], p[1]);
                }
                if let Some(prev) = before {
                    let prev_pos = prev.position.to_array();
                    let prev_rot = [
                        prev.rotation.x,
                        prev.rotation.y,
                        prev.rotation.z,
                        prev.rotation.w,
                    ];
                    let prev_scl = prev.scale.to_array();
                    let next_pos = self
                        .world
                        .get::<Transform>(id)
                        .map(|t| t.position.to_array());
                    let next_rot = self
                        .world
                        .get::<Transform>(id)
                        .map(|t| [t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w]);
                    let next_scl = self.world.get::<Transform>(id).map(|t| t.scale.to_array());
                    let should_track_undo = track_undo.unwrap_or(true);
                    if !self.is_applying_undo
                        && should_track_undo
                        && (next_pos != Some(prev_pos)
                            || next_rot != Some(prev_rot)
                            || next_scl != Some(prev_scl))
                    {
                        self.push_undo_transform(id, prev_pos, prev_rot, prev_scl);
                    }
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetEntityName { id, name, force }) => {
                let next_name = name.trim();
                if next_name.is_empty() {
                    send_event(&EngineEvent::Error {
                        message: "El nombre no puede estar vacio".to_string(),
                    });
                    return None;
                }

                if !force && self.is_entity_name_taken(next_name, Some(id)) {
                    send_event(&EngineEvent::Error {
                        message: format!("Ya existe una entidad con el nombre '{}'", next_name),
                    });
                    return None;
                }

                if let Some(existing) = self.world.get_mut::<NameComponent>(id) {
                    existing.name = next_name.to_string();
                } else {
                    self.world.insert(
                        id,
                        NameComponent {
                            name: next_name.to_string(),
                        },
                    );
                }

                if self.selected_entity == Some(id) {
                    let transform = self.world.get::<Transform>(id).cloned().unwrap_or_default();
                    let position = transform.position.to_array();
                    let rotation = [
                        transform.rotation.x,
                        transform.rotation.y,
                        transform.rotation.z,
                        transform.rotation.w,
                    ];
                    let scale = transform.scale.to_array();
                    let physics_enabled = self.physics_2d.has_physics(id);
                    let physics_type = self.physics_2d.get_body_type(id).to_string();

                    send_event(&EngineEvent::EntitySelected {
                        id,
                        name: next_name.to_string(),
                        position,
                        rotation,
                        scale,
                        physics_enabled,
                        physics_type,
                    });
                }
            }
            EngineCommand::Common(EngineCommandCommon::DeselectEntity) => {
                if self.selected_entity.is_some() || !self.selected_entities.is_empty() {
                    self.selected_entity = None;
                    self.selected_entities.clear();
                    send_event(&EngineEvent::EntityDeselected);
                }
            }
            EngineCommand::Common(EngineCommandCommon::RemoveEntity { id }) => {
                if self.is_runtime_projectile(id) {
                    self.despawn_runtime_projectile(id);
                    return None;
                }
                if !self.is_applying_undo
                    && let Some(snapshot) = self.capture_entity_undo_snapshot(id)
                {
                    self.undo_stack
                        .push(crate::engine2d::engine::UndoAction::RestoreEntity { snapshot });
                    self.redo_stack.clear();
                    self.sync_editor_scenes_undo_dirty_to_renderer();
                }
                let removed_kind = if self.scenario_entities.contains(&id) {
                    "scenario"
                } else if self.character_entities.contains(&id) {
                    "character"
                } else if self.projectile_entities.contains(&id) {
                    "projectile"
                } else if self.collider_entities.contains(&id) {
                    "collider"
                } else if self.execution_area_entities.contains(&id) {
                    "execution_area"
                } else {
                    "model"
                };

                self.selected_entities.retain(|&e| e != id);
                if Some(id) == self.selected_entity {
                    self.selected_entity = self.selected_entities.last().copied();
                }
                if self.selected_entities.is_empty() && self.selected_entity.is_none() {
                    send_event(&EngineEvent::EntityDeselected);
                }
                if Some(id) == self.hovered_entity {
                    self.hovered_entity = None;
                    send_event(&EngineEvent::EntityUnhovered);
                }
                self.physics_2d.remove_entity_body(id);
                self.scenario_entities.retain(|&e| e != id);
                self.character_entities.retain(|&e| e != id);
                self.projectile_entities.retain(|&e| e != id);
                self.entity_projectile_config.remove(&id);
                self.entity_hardness.remove(&id);
                self.active_projectiles.retain(|p| p.entity_id != id);
                self.collider_entities.retain(|&e| e != id);
                self.execution_area_entities.retain(|&e| e != id);
                self.execution_overlaps
                    .retain(|(trigger_id, actor_id)| *trigger_id != id && *actor_id != id);
                self.anim_flip_overrides.remove(&id);
                self.entity_facing_right.remove(&id);
                self.default_animation_by_entity.remove(&id);
                self.animations.remove(&id);
                self.active_animations.remove(&id);
                self.anim_saved_transforms.remove(&id);
                self.control_bindings_by_entity.remove(&id);
                self.blocked_on_keep_horizontal.remove(&id);
                self.pending_slides.remove(&id);
                let points = if removed_kind == "collider" || removed_kind == "execution_area" {
                    self.save_registry
                        .meta
                        .get(&id)
                        .and_then(|m| m.points)
                        .or_else(|| self.collider_points_from_transform(id))
                } else {
                    None
                };
                self.save_registry.remove_entity(id);
                self.script_engine.detach_entity(id);
                self.world.despawn(id);
                send_event(&EngineEvent::EntityRemoved {
                    id,
                    kind: removed_kind.to_string(),
                    points,
                });
            }
            EngineCommand::Common(EngineCommandCommon::Undo) => {
                if self.undo_last_tool_step_2d() {
                    return None;
                }
                self.apply_undo();
            }
            EngineCommand::Common(EngineCommandCommon::Redo) => {
                self.apply_redo();
            }
            EngineCommand::Common(EngineCommandCommon::GetDefaultSceneName { id }) => {
                let name = rai_engine_core::editor_defaults::default_scene_name(id);
                send_event(&EngineEvent::DefaultSceneNameReady { id, name });
            }
            EngineCommand::Common(EngineCommandCommon::ResendAllModelClips) => {}
            EngineCommand::Common(EngineCommandCommon::ApplyEntityRestore {
                id,
                name,
                transform,
                physics,
                animations,
                scripts,
                control_bindings,
                omit_scale,
                skip_transform,
                apply_initial_animation_frame,
            }) => {
                self.apply_entity_restore_inner(
                    id,
                    name,
                    &transform,
                    physics.as_ref(),
                    animations.as_deref(),
                    scripts.as_deref(),
                    control_bindings.as_ref(),
                    omit_scale,
                    skip_transform,
                    apply_initial_animation_frame.unwrap_or(true),
                );
            }
            EngineCommand::Common(EngineCommandCommon::Shutdown) => {}
            other => return Some(other),
        }
        None
    }
}
