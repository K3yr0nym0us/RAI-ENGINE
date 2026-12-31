use super::super::*;

impl State {
    /// Model commands name a library model by its `model_id`, nothing else.
    fn is_library_model(&self, model_id: &str) -> bool {
        let known = self.imported_model_registry.get(model_id).is_some();
        if !known {
            send_event(&EngineEvent::Error {
                message: format!("Modelo no registrado en recursos: {model_id}"),
            });
        }
        known
    }

    pub(super) fn cmd_entities_spawn(&mut self, cmd: EngineCommand) -> Option<EngineCommand> {
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::Models(
                ModelsCommand::SpawnCachedModel {
                    model_id,
                    name,
                    position,
                    rotation,
                    scale,
                    entity_category,
                    blueprint_id,
                    physics_enabled,
                    physics_type,
                    collision,
                    interactable,
                },
            )) => {
                if !self.is_library_model(&model_id) {
                    return None;
                }
                match self.spawn_cached_model_from_save(
                    &model_id,
                    position,
                    rotation,
                    scale,
                    name.as_deref(),
                    entity_category,
                    blueprint_id,
                    false,
                    physics_type.as_deref().unwrap_or("static"),
                    None,
                    true,
                ) {
                    Ok(id) => {
                        if let Some(collision) = collision {
                            self.handle_command(EngineCommand::Only3d(
                                EngineCommand3dOnly::Entities(EntitiesCommand::SetEntityColision {
                                    id,
                                    colision: collision,
                                }),
                            ));
                        }
                        self.apply_spawn_overrides(
                            id,
                            physics_enabled,
                            physics_type.as_deref(),
                            interactable.as_deref(),
                        );
                    }
                    Err(message) => send_event(&EngineEvent::Error { message }),
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Build(
                BuildCommand::SpawnQuickBuildInstance {
                    position,
                    rotation,
                    scale,
                },
            )) => {
                let _ = self.spawn_quick_build_instance_at(position, rotation, scale);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Build(
                BuildCommand::SpawnBlueprintInstance {
                    blueprint,
                    position,
                    rotation,
                    scale,
                    name,
                    collision,
                    physics_enabled,
                    physics_type,
                    interactable,
                },
            )) => {
                let meta = *blueprint;
                let preview_path = meta.model.clone().unwrap_or_default();
                let bp = crate::engine3d::config_3d::quick_build::QuickBuildBlueprint::from_placement_meta(
                    &meta,
                    &preview_path,
                );
                match self.place_blueprint_instance(&bp, position, rotation, scale) {
                    Ok(ids) => {
                        if let Some(name) = name
                            .as_deref()
                            .map(str::trim)
                            .filter(|name| !name.is_empty())
                            && let Some(&root) = ids.first()
                        {
                            self.handle_command(EngineCommand::Common(
                                EngineCommandCommon::SetEntityName {
                                    id: root,
                                    name: name.to_string(),
                                    force: true,
                                },
                            ));
                        }
                        for &id in &ids {
                            if let Some(collision) = collision {
                                self.handle_command(EngineCommand::Only3d(
                                    EngineCommand3dOnly::Entities(
                                        EntitiesCommand::SetEntityColision {
                                            id,
                                            colision: collision,
                                        },
                                    ),
                                ));
                            }
                            self.apply_spawn_overrides(
                                id,
                                physics_enabled,
                                physics_type.as_deref(),
                                None,
                            );
                        }
                        if let Some(config) = interactable.as_ref()
                            && let Some(&root) = ids.first()
                        {
                            self.apply_interactable_patch(root, config);
                        }
                    }
                    Err(message) => send_event(&EngineEvent::Error { message }),
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Build(
                BuildCommand::PlaceQuickBuildAtCursor { pixel_x, pixel_y },
            )) => {
                let pixels = match (pixel_x, pixel_y) {
                    (Some(x), Some(y)) => Some((x, y)),
                    _ => None,
                };
                if !self.place_plane_tool_at_cursor(pixels) {
                    self.place_quick_build_at_cursor(pixels);
                }
            }
            EngineCommand::Common(EngineCommandCommon::ReplaceEntityModel { id, model_id }) => {
                if self.is_library_model(&model_id) {
                    self.replace_entity_model(id, &model_id);
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Build(BuildCommand::SpawnEditorBox {
                name,
                position,
                scale,
                shape,
                rotation,
                color,
                texture_path,
                texture_repeat,
                steps,
                collision,
                physics_enabled,
                physics_type,
                interactable,
                edge_radii,
            })) => {
                let repeat = texture_repeat.unwrap_or([1.0, 1.0]);
                let mut snap = crate::engine3d::ipc::BoxShapeSnapshot {
                    shape: shape.unwrap_or_else(|| "cube".to_string()),
                    width: scale[0].abs().max(0.05),
                    height: scale[1].abs().max(0.05),
                    depth: scale[2].abs().max(0.05),
                    color: color.unwrap_or([0.82, 0.82, 0.82, 1.0]),
                    texture_path,
                    texture_repeat: [repeat[0].abs().max(0.01), repeat[1].abs().max(0.01)],
                    steps: steps.unwrap_or(6).clamp(1, 64),
                    collision: collision.unwrap_or(true),
                    edge_radii,
                };
                let kind = crate::engine3d::mesh::BoxShapeKind::parse(&snap.shape);
                if kind != crate::engine3d::mesh::BoxShapeKind::Cube && snap.has_edge_radii() {
                    send_event(&EngineEvent::Error {
                        message: "Edge rounding is only supported on cube figures".to_string(),
                    });
                    return None;
                }
                crate::engine3d::mesh::sanitize_box_shape_geometry(&mut snap);
                let rot = rotation.unwrap_or([0.0, 0.0, 0.0, 1.0]);
                let id = self.spawn_user_box_with_shape(&name, position, rot, snap);
                self.apply_spawn_overrides(
                    id,
                    physics_enabled,
                    physics_type.as_deref(),
                    interactable.as_ref(),
                );
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Build(BuildCommand::SpawnPlaneArea {
                kind,
                position,
                size,
                yaw_degrees,
                rotation,
                name,
                physics_enabled,
                physics_type,
                interactable,
            })) => {
                match self.spawn_plane_area(
                    &kind,
                    position,
                    size,
                    yaw_degrees,
                    rotation,
                    name.as_deref(),
                ) {
                    Ok(id) => self.apply_spawn_overrides(
                        id,
                        physics_enabled,
                        physics_type.as_deref(),
                        interactable.as_ref(),
                    ),
                    Err(message) => send_event(&EngineEvent::Error { message }),
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Build(BuildCommand::SpawnSun {
                name,
                position,
                scale,
            })) => {
                self.spawn_sun(&name, position, scale);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Build(BuildCommand::SpawnGround {
                position,
                scale,
            })) => {
                self.spawn_ground_plane(position, scale);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Scene(
                SceneCommand::SetDirectionalLight {
                    ambient,
                    intensity,
                    shadow_darkness,
                    sun_cycle_enabled,
                    sun_rise_cardinal,
                    sun_cycle_day,
                    sun_cycle_night,
                    sun_cycle_phase,
                },
            )) => {
                self.apply_directional_light_settings(ambient, intensity, shadow_darkness);
                self.apply_sun_cycle_settings(
                    sun_cycle_enabled,
                    sun_rise_cardinal.as_deref(),
                    sun_cycle_day,
                    sun_cycle_night,
                    sun_cycle_phase,
                );
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Entities(
                EntitiesCommand::LoadCharacter { path, track_undo },
            )) => {
                self.load_character(&path);
                if track_undo.unwrap_or(false)
                    && let Some(&id) = self.character_entities.last()
                {
                    self.push_remove_entity_undo(id);
                    log::info!("[quick_build] personaje {id} registrado en undo");
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Build(
                BuildCommand::RegisterBlueprint { blueprint },
            )) => {
                if let Some(id) = blueprint
                    .blueprint_id
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                {
                    log::info!(
                        "[blueprint] registrada id={id} categoría={:?}",
                        blueprint.category
                    );
                    self.blueprint_registry.insert(id, *blueprint);
                    self.send_blueprints_list();
                } else {
                    log::warn!("[blueprint] register_blueprint sin blueprint_id");
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetActiveTool {
                tool,
                preview_path,
                preview_kind,
                preview_scale,
                preview_src_rect: _,
                preview_rotation,
                preview_name,
                preview_physics_enabled,
                preview_physics_type,
                preview_entity_category,
                preview_blueprint_id,
                preview_blueprint,
                preview_place_once,
                preview_spawn_kind,
                box_shape,
                box_width,
                box_height,
                box_depth,
                box_color,
                box_texture_path,
                box_texture_repeat,
                box_steps,
                box_collision,
                box_snap,
                box_yaw_deg,
                box_rotation_deg,
                box_rotation_axis,
            }) => {
                let preview_blueprint: Option<crate::engine3d::ipc::BlueprintPlacementMeta> =
                    preview_blueprint.and_then(|v| serde_json::from_value(v).ok());
                if tool.is_empty() {
                    let was_active = !matches!(self.active_tool, ActiveTool::None);
                    self.clear_quick_build_ghosts();
                    self.deactivate_plane_tool();
                    self.deactivate_terraform();
                    self.deactivate_sculpt();
                    self.deactivate_cut();
                    self.quick_build_preview_path = None;
                    self.quick_build_preview_kind = None;
                    self.quick_build_preview_scale = None;
                    self.quick_build_place_once = false;
                    self.quick_build_spawn_kind = None;
                    self.quick_build_blueprint = None;
                    self.pending_box_shape = None;
                    self.pending_box_shape_name.clear();
                    self.pending_box_shape_yaw_deg = 0.0;
                    self.pending_box_shape_rotation_deg = [0.0, 0.0, 0.0];
                    self.pending_box_shape_rotation_axis = 1;
                    self.pending_box_shape_snap = false;
                    self.active_tool = ActiveTool::None;
                    self.tool_overlay_buffer =
                        crate::engine3d::gizmo::build_from_vertices(&self.vulkan, &[]);
                    if was_active {
                        send_event(&EngineEvent::ToolCancelled);
                        log::info!("Herramienta cancelada");
                    }
                } else {
                    self.clear_quick_build_ghosts();
                    let plane_tool_cmd =
                        matches!(tool.as_str(), "draw_collider" | "draw_execution_area");
                    if !plane_tool_cmd {
                        self.deactivate_plane_tool();
                    }
                    self.deactivate_sculpt();
                    self.deactivate_cut();
                    if tool.as_str() != "terraform" {
                        self.deactivate_terraform();
                    }
                    self.quick_build_preview_path = None;
                    self.quick_build_preview_kind = None;
                    self.quick_build_preview_scale = None;
                    self.quick_build_place_once = preview_place_once.unwrap_or(false);
                    self.quick_build_spawn_kind = preview_spawn_kind;
                    self.quick_build_blueprint = None;
                    match tool.as_str() {
                        "draw_collider" => {
                            let scale = plane_tool_scale_from_preview(preview_scale);
                            self.sync_plane_tool_from_set_active(
                                PlaneToolKind::Collider,
                                [scale[0], scale[1]],
                            );
                        }
                        "draw_execution_area" => {
                            let scale = plane_tool_scale_from_preview(preview_scale);
                            self.sync_plane_tool_from_set_active(
                                PlaneToolKind::ExecutionArea,
                                [scale[0], scale[1]],
                            );
                        }
                        "terraform" => {
                            let shape = preview_kind
                                .as_deref()
                                .and_then(rai_engine_core::terraform::TerraformShape::from_key)
                                .unwrap_or(rai_engine_core::terraform::TerraformShape::Circle);
                            let size = preview_scale
                                .and_then(|s| if s[0] > 0.0 { Some(s[0]) } else { None })
                                .unwrap_or_else(
                                    crate::engine3d::engine::State::terraform_default_size,
                                );
                            self.activate_terraform(shape, size);
                        }
                        "place_box_shape" => {
                            let mut shape = crate::engine3d::ipc::BoxShapeSnapshot {
                                shape: box_shape.unwrap_or_else(|| "cube".to_string()),
                                width: box_width.unwrap_or(1.0).abs().max(0.05),
                                height: box_height.unwrap_or(1.0).abs().max(0.05),
                                depth: box_depth.unwrap_or(1.0).abs().max(0.05),
                                color: box_color.unwrap_or([0.82, 0.82, 0.82, 1.0]),
                                texture_path: box_texture_path,
                                texture_repeat: box_texture_repeat.unwrap_or([1.0, 1.0]),
                                steps: box_steps.unwrap_or(6).clamp(1, 64),
                                collision: box_collision.unwrap_or(true),
                                edge_radii: None,
                            };
                            self.resolve_box_shape_texture(&mut shape);

                            self.pending_box_shape_name = preview_name.unwrap_or_default();
                            let rot =
                                box_rotation_deg.unwrap_or([0.0, box_yaw_deg.unwrap_or(0.0), 0.0]);
                            self.pending_box_shape_rotation_deg = rot;
                            self.pending_box_shape_yaw_deg = rot[1];
                            self.pending_box_shape_rotation_axis =
                                box_rotation_axis.unwrap_or(1).min(2);
                            self.pending_box_shape_snap = box_snap.unwrap_or(false);
                            self.pending_box_shape = Some(shape.clone());
                            self.active_tool = ActiveTool::QuickBuildPlace { cursor_world: None };
                            self.tool_overlay_buffer =
                                crate::engine3d::gizmo::build_from_vertices(&self.vulkan, &[]);
                            self.clear_quick_build_ghosts();
                            let (mesh_idx, tex_idx) = self.ensure_box_shape_gpu_assets(&shape);
                            let ghost = self.world.spawn(Some("__box_shape_ghost__"));
                            self.world.insert(
                                ghost,
                                crate::engine3d::ecs::MeshComponent { mesh_idx, tex_idx },
                            );
                            self.world.insert(
                                ghost,
                                Transform {
                                    position: glam::Vec3::splat(
                                        crate::engine3d::config_3d::quick_build::GHOST_OFFSCREEN,
                                    ),
                                    scale: glam::Vec3::new(shape.width, shape.height, shape.depth),
                                    rotation: self.pending_box_shape_rotation_quat(),
                                },
                            );
                            self.world
                                .insert(ghost, crate::engine3d::ecs::NonSelectable);
                            self.quick_build_ghost_id = Some(ghost);
                            self.quick_build_preview_scale =
                                Some([shape.width, shape.height, shape.depth]);
                        }
                        "quick_build_place" => {
                            self.active_tool = ActiveTool::QuickBuildPlace { cursor_world: None };
                            self.tool_overlay_buffer =
                                crate::engine3d::gizmo::build_from_vertices(&self.vulkan, &[]);
                            let path = preview_path.clone().unwrap_or_default();
                            let kind = preview_kind.clone().unwrap_or_else(|| "model".to_string());
                            let mut placement_meta =
                                preview_blueprint.clone().unwrap_or_else(|| {
                                    crate::engine3d::ipc::BlueprintPlacementMeta {
                                        box_shape: None,
                                        merged_mesh: None,
                                        parts: Vec::new(),
                                        category: preview_entity_category.clone(),
                                        model: Some(path.clone()),
                                        colision: None,
                                        physics_type: preview_physics_type.clone(),
                                        physics_enabled: preview_physics_enabled,
                                        rotation: preview_rotation,
                                        scale: preview_scale,
                                        blueprint_id: preview_blueprint_id.clone(),
                                        template_name: preview_name.clone(),
                                        scripts: None,
                                        animations: None,
                                        default_animation: None,
                                        root_motion_animations: None,
                                        retarget_clips: Vec::new(),
                                        ground_blend: None,
                                    }
                                });
                            let scale = preview_scale
                                .or(placement_meta.scale)
                                .unwrap_or([1.0, 1.0, 1.0]);
                            placement_meta.scale = Some(scale);
                            if placement_meta.blueprint_id.is_none() {
                                placement_meta.blueprint_id = preview_blueprint_id.clone();
                            }
                            if placement_meta
                                .model
                                .as_deref()
                                .map(str::trim)
                                .unwrap_or("")
                                .is_empty()
                            {
                                placement_meta.model = Some(path.clone());
                            }
                            if placement_meta.category.is_none() {
                                placement_meta.category = preview_entity_category.clone();
                            }
                            crate::engine3d::ipc::enrich_blueprint_placement_meta(
                                &self.blueprint_registry,
                                &self.model_store,
                                &|p| self.model_path_key(p),
                                &mut placement_meta,
                                &path,
                            );
                            let bp =
                                crate::engine3d::config_3d::quick_build::QuickBuildBlueprint::from_placement_meta(
                                    &placement_meta,
                                    &path,
                                );
                            let group = !bp.parts.is_empty();
                            if group {
                                self.spawn_missing_group_ghosts(&bp);
                            }
                            self.quick_build_preview_path = Some(path.clone());
                            self.quick_build_preview_kind = Some(kind);
                            self.quick_build_preview_scale = Some(scale);
                            let geometry = bp.geometry.clone();
                            self.quick_build_blueprint = Some(bp);
                            if group {
                                if self.quick_build_group_ghosts.is_empty() {
                                    log::warn!(
                                        "[quick_build] no se pudo crear ghost de grupo para preview: {path}"
                                    );
                                }
                            } else {
                                self.quick_build_ghost_id = match geometry {
                                    Some(geometry) => {
                                        Some(self.spawn_geometry_ghost(&geometry, scale))
                                    }
                                    None => self.load_quick_build_ghost_3d(&path, scale),
                                };
                                if self.quick_build_ghost_id.is_none() {
                                    log::warn!(
                                        "[quick_build] no se pudo crear ghost para preview: {path}"
                                    );
                                }
                            }
                            {
                                let ghost_name = self
                                    .quick_build_blueprint
                                    .as_ref()
                                    .map(|b| b.template_name.clone());
                                send_event(&EngineEvent::QuickBuildGhostReady {
                                    path,
                                    name: ghost_name,
                                });
                            }
                        }
                        "place_particle_emitter" => {
                            self.active_tool =
                                ActiveTool::PlaceParticleEmitter { cursor_world: None };
                            self.tool_overlay_buffer =
                                crate::engine3d::gizmo::build_from_vertices(&self.vulkan, &[]);
                            // Cubo pequeño: se ve desde cualquier ángulo, a
                            // diferencia del quad plano de las herramientas.
                            let (mesh_idx, _white) = self.ensure_editor_box_gpu_assets();
                            let tex_idx =
                                self.ensure_plane_tool_colored_texture([70, 190, 255, 255]);
                            let ghost = self.world.spawn(Some("__particle_ghost__"));
                            self.world.insert(
                                ghost,
                                crate::engine3d::ecs::MeshComponent { mesh_idx, tex_idx },
                            );
                            self.world.insert(
                                ghost,
                                Transform {
                                    position: glam::Vec3::splat(
                                        crate::engine3d::config_3d::quick_build::GHOST_OFFSCREEN,
                                    ),
                                    scale: glam::Vec3::splat(0.35),
                                    ..Default::default()
                                },
                            );
                            self.world
                                .insert(ghost, crate::engine3d::ecs::NonSelectable);
                            self.quick_build_ghost_id = Some(ghost);
                            log::info!("[partículas] ghost de colocación activo");
                        }
                        _ => log::warn!("Herramienta desconocida: {}", tool),
                    }
                }
            }
            other => return Some(other),
        }
        None
    }
}
