use crate::engine2d::config_2d::library_textures::resolve_library_path;
use glam::Vec3 as GlamVec3;

use crate::engine2d::config_2d::ActiveTool;
use crate::engine2d::ecs::Transform;
use crate::engine2d::gizmo;
use crate::engine2d::ipc::{
    EngineCommand, EngineCommand2dOnly, EngineCommandCommon, EngineEvent, send_event,
};

use super::super::State;

impl State {
    pub(super) fn handle_entities_command(&mut self, cmd: EngineCommand) -> Option<EngineCommand> {
        match cmd {
            EngineCommand::Only2d(EngineCommand2dOnly::LoadScenario { path, track_undo }) => {
                self.load_scenario(&resolve_library_path(path));
                if track_undo.unwrap_or(false)
                    && let Some(&id) = self.scenario_entities.last()
                {
                    self.push_remove_entity_undo(id);
                    log::info!("[quick_build] escenario {id} registrado en undo");
                }
            }
            EngineCommand::Only2d(EngineCommand2dOnly::SetScenarioScale { id, scale }) => {
                let marker = self
                    .world
                    .get::<crate::engine2d::config_2d::ScenarioMarker>(id)
                    .cloned();
                if let Some(m) = marker {
                    let aspect = m.img_width as f32 / m.img_height.max(1) as f32;
                    let new_h = m.base_world_h * scale.clamp(0.05, 20.0);
                    let new_w = new_h * aspect;
                    if let Some(t) = self.world.get_mut::<Transform>(id) {
                        // Mantener el comportamiento actual: cambia la escala visual
                        // sin recomponer automaticamente collider/shape en esta fase.
                        t.scale = GlamVec3::new(new_w, new_h, 1.0);
                    }
                }
            }
            EngineCommand::Only2d(EngineCommand2dOnly::LoadCharacter { path, track_undo }) => {
                self.load_character(&path);
                if track_undo.unwrap_or(false)
                    && let Some(&id) = self.character_entities.last()
                {
                    self.push_remove_entity_undo(id);
                    log::info!("[quick_build] personaje {id} registrado en undo");
                }
            }
            EngineCommand::Only2d(EngineCommand2dOnly::LoadProjectile { path, track_undo }) => {
                self.load_projectile(&path);
                if track_undo.unwrap_or(false)
                    && let Some(&id) = self.projectile_entities.last()
                {
                    self.push_remove_entity_undo(id);
                    log::info!("[quick_build] proyectil {id} registrado en undo");
                }
            }
            EngineCommand::Only2d(EngineCommand2dOnly::SetCharacterScale { id, scale }) => {
                self.set_character_scale(id, scale);
            }
            EngineCommand::Only2d(EngineCommand2dOnly::PlayAnimationFrame {
                id,
                path,
                pivot_x,
                pivot_y,
                logical_w,
                logical_h,
                src_x,
                src_y,
                src_w,
                src_h,
            }) => {
                if self.pivot_edit_mode.is_some() {
                    // Ignorar: el modo edición de pivot tiene prioridad para no interferir con la textura/escala
                    return None;
                }
                let (pivot_x, pivot_y) = match (pivot_x, pivot_y) {
                    (Some(x), Some(y)) => (x, y),
                    _ => (logical_w.max(1) as f32 * 0.5, logical_h.max(1) as f32),
                };
                self.play_animation_frame(
                    id,
                    &path,
                    pivot_x,
                    pivot_y,
                    logical_w,
                    logical_h,
                    src_x
                        .zip(src_y)
                        .zip(src_w.zip(src_h))
                        .map(|((x, y), (w, h))| (x, y, w, h)),
                    false,
                );
            }
            EngineCommand::Only2d(EngineCommand2dOnly::RestoreAnimationFrame { id }) => {
                self.restore_animation_frame(id);
            }
            EngineCommand::Only2d(EngineCommand2dOnly::SetPivotEditMode {
                id,
                frame_path,
                pivot_x,
                pivot_y,
            }) => {
                self.enter_pivot_edit_mode(id, &frame_path, pivot_x, pivot_y);
            }
            EngineCommand::Only2d(EngineCommand2dOnly::CancelPivotEditMode) => {
                self.cancel_pivot_edit_mode();
            }
            EngineCommand::Only2d(EngineCommand2dOnly::SetLogicalAreaMode { id, w, h }) => {
                self.enter_logical_area_mode(id, w, h);
            }
            EngineCommand::Only2d(EngineCommand2dOnly::CancelLogicalAreaMode) => {
                self.cancel_logical_area_mode();
            }
            EngineCommand::Common(EngineCommandCommon::SetPhysics {
                id,
                enabled,
                body_type,
            }) => {
                let (pos, half, collider_offset) = if let Some(t) = self.world.get::<Transform>(id)
                {
                    // Forzar z=0 en la posición física: el Z del Transform es visual
                    // (orden de capas), pero la física usa XYZ interno. Si dos cuerpos
                    // tienen Z distinto no colisionan aunque se solapen en XY.
                    let mut p = t.position.to_array();
                    p[2] = 0.0;
                    if self.character_entities.contains(&id) {
                        if let Some((shape_half, shape_offset)) =
                            crate::engine2d::config_2d::character_collision_shape(self, id)
                        {
                            (p, shape_half, shape_offset)
                        } else {
                            (p, (t.scale * 0.5).to_array(), [0.0, 0.0, 0.0])
                        }
                    } else {
                        (p, (t.scale * 0.5).to_array(), [0.0, 0.0, 0.0])
                    }
                } else {
                    ([0.0_f32; 3], [0.5_f32; 3], [0.0, 0.0, 0.0])
                };
                self.physics_2d.set_entity_physics(
                    id,
                    enabled,
                    &body_type,
                    pos,
                    half,
                    collider_offset,
                );

                send_event(&EngineEvent::PhysicsChanged {
                    entity_id: id,
                    enabled,
                    body_type,
                });
            }
            EngineCommand::Common(EngineCommandCommon::SetActiveTool {
                tool,
                preview_path,
                preview_kind,
                preview_scale,
                preview_src_rect,
                ..
            }) => {
                if tool.is_empty() {
                    // Solo cancelar si había una herramienta activa (evita eventos espurios al inicio)
                    let was_active = !matches!(self.active_tool, ActiveTool::None);
                    // Limpiar entidad fantasma de quick_build si existía
                    if let Some(ghost_id) = self.quick_build_ghost_id.take() {
                        self.world.despawn(ghost_id);
                    }
                    self.quick_build_preview_path = None;
                    self.quick_build_preview_kind = None;
                    self.quick_build_preview_scale = None;
                    self.active_tool = ActiveTool::None;
                    self.tool_overlay_buffer = gizmo::build_from_vertices(&[]);
                    if was_active {
                        send_event(&EngineEvent::ToolCancelled);
                        log::info!("Herramienta cancelada");
                    }
                } else {
                    // Limpiar entidad fantasma previa si la hay
                    if let Some(ghost_id) = self.quick_build_ghost_id.take() {
                        self.world.despawn(ghost_id);
                    }
                    self.quick_build_preview_path = None;
                    self.quick_build_preview_kind = None;
                    self.quick_build_preview_scale = None;
                    match tool.as_str() {
                        "draw_collider" => {
                            self.active_tool = ActiveTool::DrawCollider {
                                points_world: Vec::new(),
                                cursor_world: None,
                            };
                            log::info!("Herramienta activa: dibujar colisionador (4 puntos)");
                        }
                        "draw_execution_area" => {
                            self.active_tool = ActiveTool::DrawExecutionArea {
                                points_world: Vec::new(),
                                cursor_world: None,
                            };
                            log::info!("Herramienta activa: dibujar área de ejecución (4 puntos)");
                        }
                        "quick_build_place" => {
                            self.active_tool = ActiveTool::QuickBuildPlace { cursor_world: None };
                            self.tool_overlay_buffer =
                                crate::engine2d::gizmo::build_from_vertices(&[]);
                            // Cargar entidad fantasma si se proporcionaron datos del blueprint
                            if let (Some(path), Some(kind), Some(scale)) = (
                                preview_path.as_deref(),
                                preview_kind.as_deref(),
                                preview_scale,
                            ) {
                                self.quick_build_preview_path = Some(path.to_owned());
                                self.quick_build_preview_kind = Some(kind.to_owned());
                                self.quick_build_preview_scale = Some(scale);
                                self.quick_build_ghost_id = self.load_quick_build_ghost(
                                    path,
                                    kind,
                                    scale,
                                    preview_src_rect,
                                );
                            }
                        }
                        _ => log::warn!("Herramienta desconocida: {}", tool),
                    }
                }
            }
            EngineCommand::Only2d(EngineCommand2dOnly::CreateColliderFromPoints {
                points,
                track_undo,
            }) => {
                if self.camera_2d.is_some() {
                    self.create_collision_box_from_points(&points, track_undo.unwrap_or(true));
                } else {
                    log::warn!("CreateColliderFromPoints solo disponible en modo 2D");
                }
            }
            EngineCommand::Only2d(EngineCommand2dOnly::CreateExecutionAreaFromPoints {
                points,
                track_undo,
            }) => {
                if self.camera_2d.is_some() {
                    self.create_execution_area_from_points(&points, track_undo.unwrap_or(true));
                } else {
                    log::warn!("CreateExecutionAreaFromPoints solo disponible en modo 2D");
                }
            }
            EngineCommand::Only2d(EngineCommand2dOnly::SetProjectileConfig {
                id,
                speed,
                lifetime_s,
                affected_by_gravity,
                gravity_scale,
                align_to_velocity,
                max_bounces,
                bounce_speed_loss,
                hardness,
            }) => {
                let prev = self.projectile_config_for(id);
                self.set_projectile_config(
                    id,
                    crate::engine2d::config_2d::projectiles::ProjectileConfig {
                        speed,
                        lifetime_s,
                        affected_by_gravity: affected_by_gravity
                            .unwrap_or(prev.affected_by_gravity),
                        gravity_scale: gravity_scale.unwrap_or(prev.gravity_scale),
                        align_to_velocity: align_to_velocity.unwrap_or(prev.align_to_velocity),
                        max_bounces: max_bounces.unwrap_or(prev.max_bounces),
                        bounce_speed_loss: bounce_speed_loss.unwrap_or(prev.bounce_speed_loss),
                        hardness: hardness.unwrap_or(prev.hardness),
                    },
                );
            }
            EngineCommand::Only2d(EngineCommand2dOnly::SetEntityHardness { id, hardness }) => {
                self.set_entity_hardness(id, hardness);
            }
            EngineCommand::Only2d(EngineCommand2dOnly::FireProjectile {
                template_id,
                from_id,
                dir_x,
                dir_y,
            }) => {
                let _ = self.fire_projectile_from_template(
                    template_id,
                    from_id,
                    glam::Vec2::new(dir_x, dir_y),
                );
            }
            other => return Some(other),
        }
        None
    }
}
