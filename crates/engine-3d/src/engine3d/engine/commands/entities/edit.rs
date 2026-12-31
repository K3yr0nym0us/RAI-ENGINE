use super::super::*;

impl State {
    pub(super) fn cmd_entities_edit(&mut self, cmd: EngineCommand) -> Option<EngineCommand> {
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::Entities(
                EntitiesCommand::SetPlayCharacterSpawn {
                    position,
                    yaw,
                    pitch,
                },
            )) => {
                self.apply_play_character_view(
                    position, yaw, pitch, None, None, None, None, None, None, None, None, None,
                );
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Build(BuildCommand::SetBoxShape {
                id,
                mut shape,
            })) => {
                // A figure shape would silently replace the sculpted mesh.
                if self
                    .save_registry
                    .meta
                    .get(&id)
                    .is_some_and(|meta| meta.merged_mesh.is_some())
                {
                    send_event(&EngineEvent::Error {
                        message: format!(
                            "Entity {id} is sculpted or merged: reset its shape before editing it as a figure"
                        ),
                    });
                    return None;
                }
                if crate::engine3d::mesh::BoxShapeKind::parse(&shape.shape)
                    != crate::engine3d::mesh::BoxShapeKind::Cube
                    && shape.has_edge_radii()
                {
                    send_event(&EngineEvent::Error {
                        message: "Edge rounding is only supported on cube figures".to_string(),
                    });
                    return None;
                }
                self.resolve_box_shape_texture(&mut shape);
                if let Some((before, before_scale)) = self.capture_box_shape_undo_snapshot(id) {
                    if !self.is_applying_undo {
                        self.redo_stack.clear();
                        self.undo_stack.push(
                            crate::engine3d::engine::UndoAction::RestoreBoxShape {
                                id,
                                before,
                                before_scale,
                            },
                        );
                        self.sync_editor_scenes_undo_dirty_to_renderer();
                    }
                    self.apply_box_shape_snapshot(id, shape, before_scale, true);
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Build(BuildCommand::SetEdgeRadius {
                id,
                edges,
                radius,
            })) => {
                self.apply_set_edge_radius(id, edges, radius);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Build(
                BuildCommand::SetEntityMaterial {
                    id,
                    texture_path,
                    color,
                    texture_repeat,
                    material_indices,
                    copy_material,
                },
            )) => {
                self.apply_set_entity_material(
                    id,
                    texture_path,
                    color,
                    texture_repeat,
                    material_indices,
                    copy_material,
                );
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Entities(
                EntitiesCommand::SetPlayCharacterView {
                    position,
                    position_axis,
                    yaw,
                    pitch,
                    fov_y,
                    frustum_distance,
                    camera_clip_radius,
                    camera_only,
                    camera_follow_mode,
                    camera_view,
                    body_rotation,
                    body_scale,
                    camera_eye_position,
                    fps_camera_yaw,
                    fps_camera_pitch,
                    camera_filters,
                },
            )) => {
                if camera_only.unwrap_or(false) {
                    self.apply_play_camera_view_patch(
                        position_axis,
                        yaw,
                        pitch,
                        fov_y,
                        frustum_distance,
                        camera_follow_mode,
                        camera_view,
                        camera_clip_radius,
                        camera_filters,
                    );
                } else {
                    let Some(pos) = position else {
                        log::warn!("set_play_character_view: falta position (carga/restauración)");
                        return None;
                    };
                    self.apply_play_character_view(
                        pos,
                        yaw.unwrap_or(
                            crate::engine3d::config_3d::character_anchor::PLAY_CHARACTER_EDITOR_ORBIT_YAW,
                        ),
                        pitch.unwrap_or(
                            crate::engine3d::config_3d::character_anchor::PLAY_CHARACTER_EDITOR_ORBIT_PITCH,
                        ),
                        fov_y,
                        frustum_distance,
                        camera_follow_mode,
                        camera_view,
                        body_rotation,
                        body_scale,
                        camera_eye_position,
                        fps_camera_yaw,
                        fps_camera_pitch,
                    );
                    if let Some(radius) = camera_clip_radius {
                        self.play_camera_clip_radius = radius.clamp(0.0, 1.0);
                    }
                    if let Some(filters) = camera_filters {
                        self.camera_filters = filters.sanitized();
                    }
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetTransform {
                id,
                position,
                position_axis,
                rotation,
                scale,
                scale_axis,
                track_undo,
                body_rotation_only,
                rotation_euler_delta,
                rotation_euler_degrees,
            }) => {
                use glam::{Quat, Vec3};
                let before = self.world.get::<Transform>(id).cloned();
                let is_play_character = self.play_character_entity == Some(id);
                let is_editor_camera = self.editor_camera_entity == Some(id);
                let in_play_mode = self.preview_playing || self.is_play_controller_active();

                let current_rot = before
                    .as_ref()
                    .map(|t| t.rotation)
                    .unwrap_or(Quat::IDENTITY);
                let current_pos = before.as_ref().map(|t| t.position).unwrap_or(Vec3::ZERO);
                let current_scale = before.as_ref().map(|t| t.scale).unwrap_or(Vec3::ONE);

                let rot_quat = crate::engine3d::config_3d::resolve_set_transform_rotation(
                    current_rot,
                    rotation,
                    rotation_euler_delta,
                    rotation_euler_degrees,
                );
                let position_vec = crate::engine3d::config_3d::resolve_axis_update(
                    current_pos,
                    position,
                    position_axis,
                );
                let scale_vec = crate::engine3d::config_3d::resolve_axis_update(
                    current_scale,
                    scale,
                    scale_axis,
                );
                let position_arr = position_vec.map(|v| v.to_array());
                let rotation_changed = rot_quat.is_some();

                if is_editor_camera && !in_play_mode {
                    self.apply_editor_camera_transform(id, position_arr);
                } else if is_play_character {
                    if body_rotation_only.unwrap_or(false) && !in_play_mode {
                        log::trace!(
                            "set_transform: jugador FP en editor (sin mover viewport orbital)"
                        );
                    }
                    let rot_apply = if in_play_mode && rot_quat.is_some() {
                        None
                    } else {
                        rot_quat
                    };
                    // Rotación en editor: solo cuerpo; posición del front desincronizada rompe el anclaje de pies.
                    let position_apply = if rot_apply.is_some() && !in_play_mode {
                        None
                    } else {
                        position_arr
                    };
                    self.apply_play_character_transform_editor(
                        id,
                        position_apply,
                        rot_apply,
                        scale_vec,
                    );
                    // No sync_player_rotation_from_look: panel Transform = solo cuerpo en editor.
                } else if !is_editor_camera
                    && let Some(transform) = self.world.get_mut::<Transform>(id)
                {
                    if let Some(r) = rot_quat {
                        transform.rotation = r;
                    }
                    if let Some(p) = position_vec {
                        transform.position = p;
                    }
                    if let Some(s) = scale_vec {
                        transform.scale = s;
                    }
                }
                // Figures mirror their persisted size/tiling onto the shape
                // snapshot; play-time transform changes are restored by Stop.
                self.sync_box_shape_with_transform(id);

                if self.sun_entity == Some(id) {
                    self.sync_directional_light_from_sun();
                }

                if let Some(saved) = self.anim_saved_transforms.get_mut(&id) {
                    if let Some(p) = position_vec {
                        saved.0 = if is_play_character {
                            self.world
                                .get::<Transform>(id)
                                .map(|t| t.position)
                                .unwrap_or(p)
                        } else {
                            p
                        };
                    }
                    if let Some(s) = scale_vec
                        && !is_play_character
                    {
                        saved.1 = s;
                    }
                }
                if !is_play_character
                    && !is_editor_camera
                    && (position_vec.is_some() || rotation_changed || scale_vec.is_some())
                {
                    let scale_changed = before.as_ref().is_some_and(|prev| {
                        self.world
                            .get::<Transform>(id)
                            .is_some_and(|t| t.scale != prev.scale)
                    });
                    if scale_changed {
                        self.sync_entity_physics_collider(id);
                    } else {
                        self.sync_entity_physics_pose(id);
                    }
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
                if is_play_character {
                    self.emit_play_character_view_changed(false);
                }
                self.handle_entity_attachment_after_transform(&[id]);
                self.notify_reflection_probe_transform_changed(&[id]);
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
                    let physics_enabled = self.physics.has_physics(id);
                    let physics_type = self.physics.get_body_type(id).to_string();
                    let save_meta = self.resolve_entity_save_meta(id);

                    send_event(&EngineEvent::EntitySelected {
                        id,
                        name: next_name.to_string(),
                        position,
                        rotation,
                        scale,
                        physics_enabled,
                        physics_type,
                        box_shape: save_meta.as_ref().and_then(|meta| meta.box_shape.clone()),
                        npc_ai: self.entity_npc_ai_for(id),
                        is_npc: self.entity_is_npc_for(id),
                        ground_blend: self
                            .world
                            .get::<crate::engine3d::ecs::GroundBlend>(id)
                            .map_or(0.0, |blend| blend.height),
                        blueprint_id: self.entity_blueprint_ids.get(&id).cloned(),
                        entity_category: save_meta
                            .as_ref()
                            .and_then(|meta| meta.entity_category.clone()),
                        entity_kind: save_meta.as_ref().map(|meta| meta.kind.clone()),
                        model_path: save_meta.as_ref().and_then(|meta| meta.model_path()),
                        tooltip_id: self
                            .world
                            .get::<crate::engine3d::ecs::Interactable>(id)
                            .and_then(|cfg| cfg.tooltip_id.clone()),
                        interactable_enabled: self
                            .world
                            .get::<crate::engine3d::ecs::Interactable>(id)
                            .is_some_and(|cfg| cfg.enabled),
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
                if self.sun_entity == Some(id) {
                    // Deleting the sun only hides it.
                    if let Some(step) = self.change_sun_hidden(true) {
                        self.push_group_undo(vec![step]);
                    }
                    return None;
                }
                if self.editor_camera_entity == Some(id) {
                    send_event(&EngineEvent::Error {
                        message: "The camera cannot be deleted".to_string(),
                    });
                    return None;
                }
                let removed_kind = if self.collider_entities.contains(&id) {
                    "collider"
                } else if self.execution_area_entities.contains(&id) {
                    "execution_area"
                } else if self.scenario_entities.contains(&id) {
                    "scenario"
                } else if self.character_entities.contains(&id) {
                    "character"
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
                self.physics.remove_entity_body(id);
                self.scenario_entities.retain(|&e| e != id);
                self.character_entities.retain(|&e| e != id);
                self.collider_entities.retain(|&e| e != id);
                self.execution_area_entities.retain(|&e| e != id);
                self.execution_overlaps
                    .retain(|(trigger_id, actor_id)| *trigger_id != id && *actor_id != id);
                self.entity_facing_right.remove(&id);
                self.default_animation_by_entity.remove(&id);
                self.retarget_source_by_entity.remove(&id);
                self.unbind_model_animations(id);
                self.animations.remove(&id);
                self.active_animations.remove(&id);
                self.anim_saved_transforms.remove(&id);
                self.control_bindings_by_entity.remove(&id);
                self.script_engine.detach_entity(id);
                let was_probe = self.is_reflection_probe_entity(id);
                self.save_registry.remove_entity(id);
                if was_probe {
                    self.release_probe_entity_slot(id);
                }
                self.entity_blueprint_ids.remove(&id);
                self.entity_colision.remove(&id);
                self.entity_hardness.remove(&id);
                self.entity_is_npc.remove(&id);
                self.entity_npc_ai.remove(&id);
                self.npc_runtime.remove(&id);
                self.entity_projectile_config.remove(&id);
                self.active_projectiles.retain(|p| p.entity_id != id);
                self.clear_entity_attachments_for_removed(id);
                self.world.despawn(id);
                send_event(&EngineEvent::EntityRemoved {
                    id,
                    kind: removed_kind.to_string(),
                });
                // Cambia el contador de elementos DEMO (botón «Limpiar escena»).
                self.emit_scene_demo_count();
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Scene(SceneCommand::ClearSceneContent)) => {
                self.clear_scene_content();
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Entities(
                EntitiesCommand::SetEntityColision { id, colision },
            )) => {
                self.entity_colision.insert(id, colision);
                if colision {
                    if self.physics.has_physics(id) {
                        let body_type = self.physics.get_body_type(id).to_string();
                        self.set_entity_physics_from_mesh_aabb(id, &body_type);
                    } else {
                        self.reconcile_entity_physics_with_mesh(id);
                    }
                } else if self.play_character_entity != Some(id) {
                    self.physics.remove_entity_body(id);
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Scene(SceneCommand::MergeEntities {
                ids,
            })) => {
                // Figures become one mesh; anything else keeps the attachment.
                if ids.iter().all(|&id| self.fuse_blocker(id).is_none()) {
                    self.fuse_entities(&ids);
                } else {
                    self.merge_entities(&ids);
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Scene(SceneCommand::FuseEntities {
                ids,
            })) => {
                self.fuse_entities(&ids);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Scene(SceneCommand::CopyEntities {
                ids,
            })) => {
                self.copy_entities(&ids);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Scene(SceneCommand::PasteEntities {
                screen,
            })) => {
                self.paste_entities(screen);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Scene(SceneCommand::SetSunHidden {
                hidden,
            })) => {
                if let Some(step) = self.change_sun_hidden(hidden) {
                    self.push_group_undo(vec![step]);
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Build(
                BuildCommand::CaptureBlueprintGeometry { id, blueprint_id },
            )) => {
                self.capture_blueprint_geometry(id, blueprint_id);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Build(
                BuildCommand::CaptureBlueprintGroup { blueprint_id, ids },
            )) => match self.capture_blueprint_group(&ids) {
                Ok(capture) => send_event(&EngineEvent::BlueprintGroupGeometry {
                    blueprint_id,
                    rotation: capture.rotation,
                    scale: capture.scale,
                    parts: capture.parts,
                }),
                Err(message) => send_event(&EngineEvent::Error { message }),
            },
            EngineCommand::Only3d(EngineCommand3dOnly::Scene(SceneCommand::DeleteEntities {
                ids,
            })) => {
                self.delete_entities(&ids);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Entities(
                EntitiesCommand::SetEntityHardness { id, hardness },
            )) => {
                self.set_entity_hardness(id, hardness);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Entities(
                EntitiesCommand::SetGroundBlend {
                    id,
                    blueprint_id,
                    height,
                },
            )) => {
                let mut blueprint_edited = false;
                if let Some(blueprint_id) = blueprint_id {
                    self.set_blueprint_ground_blend(&blueprint_id, height);
                    blueprint_edited = true;
                }
                if let Some(id) = id {
                    self.set_entity_ground_blend(id, height);
                }
                if blueprint_edited {
                    self.send_blueprints_list();
                }
                if let Some(selected) = self.selected_entity {
                    self.send_entity_selected_event(selected);
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Entities(
                EntitiesCommand::SetEntityNpc { id, is_npc },
            )) => {
                self.set_entity_npc(id, is_npc);
                if self.selected_entity == Some(id) {
                    self.send_entity_selected_event(id);
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Entities(EntitiesCommand::SetNpcAi {
                id,
                config,
            })) => {
                self.set_npc_ai(id, config);
                if self.selected_entity == Some(id) {
                    self.send_entity_selected_event(id);
                }
            }
            EngineCommand::Common(EngineCommandCommon::ApplyEntityRestore {
                id,
                name,
                transform,
                physics,
                control_bindings,
                omit_scale,
                skip_transform,
                ..
            }) => {
                self.apply_entity_restore_inner(
                    id,
                    name,
                    &transform,
                    physics.as_ref(),
                    control_bindings.as_ref(),
                    omit_scale,
                    skip_transform,
                );
                self.reconcile_entity_physics_with_mesh(id);
            }
            other => return Some(other),
        }
        None
    }
}

impl State {
    /// «Limpiar escena»: elimina los elementos DEMO de la plantilla (muros y
    /// cubos `[EditorBox]`, esfera de física `[Ball]`, sondas `[ReflectionProbe]`,
    /// pruebas `[MatVal]`, `[MatComparison]`, letreros `[ParticleDemoLabel]`, la
    /// fila de partículas y la fila de interacción `[InteractDemo]` con sus
    /// letreros). Conserva suelo, sol, jugador y cámaras. Cada entidad pasa por
    /// el borrado normal (eventos, meta, física) y deja undo.
    pub fn clear_scene_content(&mut self) {
        self.cancel_glb_export();
        self.cancel_merge_entities();
        self.cancel_cut_entities();
        let demo_ids: Vec<u32> = self
            .save_registry
            .meta
            .iter()
            .filter(|(_, meta)| crate::engine3d::entity_save_meta::is_demo_entity_path(&meta.path))
            .map(|(id, _)| *id)
            .collect();
        self.remove_demo_content(demo_ids);
    }

    /// What "replace current world" removes: the objects the template put in
    /// this scene. Copies of them are the user's and stay.
    pub fn clear_template_content(&mut self) {
        let scene = u64::from(self.editor_scenes.active_scene_id);
        let ids: Vec<u32> = self
            .save_registry
            .meta
            .keys()
            .copied()
            .filter(|&id| {
                self.template_content
                    .entities
                    .contains(&(scene, u64::from(id)))
            })
            .collect();
        self.remove_demo_content(ids);
    }

    fn remove_demo_content(&mut self, ids: Vec<u32>) {
        let mut removed = ids.len();
        for id in ids {
            self.push_remove_entity_undo(id);
            self.cmd_entities(EngineCommand::Common(EngineCommandCommon::RemoveEntity {
                id,
            }));
        }
        let particles_removed = self.particles.remove_demo_showcase();
        removed += particles_removed;
        // La textura de ladrillo solo la usa la demo: se descarta su referencia
        // (la capa GPU se conserva para reutilizarla si se vuelve a sembrar).
        self.parkour_wall_tex_idx = None;
        self.emit_scene_demo_count();
        log::info!(
            "[editor] elementos DEMO eliminados: {removed} (suelo, sol, jugador y cámaras conservados)"
        );
    }
}
