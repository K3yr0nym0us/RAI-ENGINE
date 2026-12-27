use super::Camera2D;
use super::entity_markers::{ActiveTool, ColliderMarker, ExecutionAreaMarker};
use super::overlay::build_tool_overlay;
use crate::engine2d::ecs::Transform;
use crate::engine2d::engine::State;
use crate::engine2d::gizmo;
use crate::engine2d::ipc::{EngineEvent, send_event};

impl State {
    // ── Herramienta de dibujo: cuadro de colisiones ───────────────────────────

    /// Intenta procesar un click del cursor como evento de la herramienta activa.
    /// Devuelve `true` si la herramienta consumió el click (no debe disparar picking).
    pub fn handle_tool_click_2d(&mut self, pixel_x: f32, pixel_y: f32) -> bool {
        let _cam = match &self.camera_2d {
            Some(c) => Camera2D {
                x: c.x,
                y: c.y,
                half_h: c.half_h,
                near: c.near,
                far: c.far,
            },
            None => return false,
        };
        if !self.active_tool.is_active() {
            return false;
        }

        let Some((wx, wy)) = self.screen_to_world_2d(pixel_x, pixel_y) else {
            return false;
        };

        match &mut self.active_tool {
            ActiveTool::DrawCollider {
                points_world,
                cursor_world,
            } => {
                points_world.push([wx, wy]);
                *cursor_world = Some([wx, wy]);
                let count = points_world.len() as u32;

                if count >= 4 {
                    let pts: [[f32; 2]; 4] = [
                        points_world[0],
                        points_world[1],
                        points_world[2],
                        points_world[3],
                    ];
                    self.active_tool = ActiveTool::None;
                    self.tool_overlay_buffer = gizmo::build_from_vertices(&[]);
                    self.create_collision_box_from_points(&pts, true);
                } else {
                    let pts_clone: Vec<[f32; 2]> = points_world.clone();
                    self.tool_overlay_buffer = build_tool_overlay(&pts_clone, *cursor_world);
                    send_event(&EngineEvent::DrawingProgress { count });
                }
                true
            }
            ActiveTool::DrawExecutionArea {
                points_world,
                cursor_world,
            } => {
                points_world.push([wx, wy]);
                *cursor_world = Some([wx, wy]);
                let count = points_world.len() as u32;

                if count >= 4 {
                    let pts: [[f32; 2]; 4] = [
                        points_world[0],
                        points_world[1],
                        points_world[2],
                        points_world[3],
                    ];
                    self.active_tool = ActiveTool::None;
                    self.tool_overlay_buffer = gizmo::build_from_vertices(&[]);
                    self.create_execution_area_from_points(&pts, true);
                } else {
                    let pts_clone: Vec<[f32; 2]> = points_world.clone();
                    self.tool_overlay_buffer = build_tool_overlay(&pts_clone, *cursor_world);
                    send_event(&EngineEvent::DrawingProgress { count });
                }
                true
            }
            ActiveTool::QuickBuildPlace { cursor_world } => {
                let fit_to_grid = self.shift_held;
                let [cx, cy] = if fit_to_grid {
                    let (sx, sy) = self
                        .quick_build_snap_position_2d(wx, wy)
                        .unwrap_or((wx, wy));
                    [sx, sy]
                } else {
                    cursor_world.unwrap_or([wx, wy])
                };
                let scale = self
                    .quick_build_effective_scale_2d()
                    .or(self.quick_build_preview_scale)
                    .unwrap_or([1.0, 1.0, 1.0]);
                send_event(&EngineEvent::QuickBuildClick {
                    x: cx,
                    y: cy,
                    fit_to_grid,
                    scale,
                });
                true
            }
            ActiveTool::None => false,
        }
    }

    /// Crea una entidad ECS de colisionador a partir de 4 puntos en espacio de mundo.
    pub fn create_collision_box_from_points(&mut self, pts: &[[f32; 2]; 4], track_undo: bool) {
        self.create_collision_box_from_points_at(pts, None, None, track_undo);
    }

    /// Igual que `create_collision_box_from_points`, con id y nombre opcionales (import de escena).
    pub fn create_collision_box_from_points_at(
        &mut self,
        pts: &[[f32; 2]; 4],
        forced_id: Option<crate::engine2d::ecs::EntityId>,
        display_name: Option<&str>,
        track_undo: bool,
    ) -> Option<crate::engine2d::ecs::EntityId> {
        let collider_name = display_name
            .filter(|n| !n.trim().is_empty())
            .map(|n| n.to_owned())
            .unwrap_or_else(|| {
                self.next_numbered_entity_name(
                    rai_engine_core::editor_defaults::entity_label::COLLIDER,
                )
            });
        let (entity, pos, scale) =
            self.create_box_entity_at(pts, &collider_name, [60, 220, 200, 235], forced_id)?;

        // Marca la entidad como colisionador y añade física estática.
        self.world.insert(entity, ColliderMarker {});
        // Usamos cuboid estático (AABB) en lugar de hull convexo,
        // porque el backend físico puede rechazar hulls coplanares (z=0).
        // IMPORTANTE: forzar z=0 en la posición física. create_box_entity_at devuelve
        // z=-0.5 para el orden de render, pero la simulación física usa XYZ interno:
        // si colisionador y personaje tienen z distinto no detectan contacto.
        self.physics_2d.set_entity_physics(
            entity,
            true,
            "static",
            [pos[0], pos[1], 0.0],
            [scale[0] * 0.5, scale[1] * 0.5, 0.01],
            [0.0, 0.0, 0.0],
        );
        self.collider_entities.push(entity);
        self.save_registry.register_meta(
            entity,
            crate::engine2d::entity_save_meta::EntitySaveMeta {
                kind: "collider".to_string(),
                path: "[Colisionador]".to_string(),
                visual_model_path: None,
                points: Some(*pts),
            },
        );
        if track_undo {
            self.push_remove_entity_undo(entity);
        }

        send_event(&EngineEvent::ColliderCreated {
            id: entity,
            points: *pts,
        });
        if track_undo {
            log::info!("[tool] colisionador creado: entidad {entity} en {:?}", pts);
        }
        Some(entity)
    }

    /// Crea una entidad ECS de área de ejecución (trigger) a partir de 4 puntos.
    /// No añade física para evitar colisiones con personajes.
    pub fn create_execution_area_from_points(&mut self, pts: &[[f32; 2]; 4], track_undo: bool) {
        self.create_execution_area_from_points_at(pts, None, None, track_undo);
    }

    pub fn create_execution_area_from_points_at(
        &mut self,
        pts: &[[f32; 2]; 4],
        forced_id: Option<crate::engine2d::ecs::EntityId>,
        display_name: Option<&str>,
        track_undo: bool,
    ) -> Option<crate::engine2d::ecs::EntityId> {
        let trigger_name = display_name
            .filter(|n| !n.trim().is_empty())
            .map(|n| n.to_owned())
            .unwrap_or_else(|| {
                self.next_numbered_entity_name(
                    rai_engine_core::editor_defaults::entity_label::EXECUTION_AREA,
                )
            });
        let (entity, _pos, _scale) =
            self.create_box_entity_at(pts, &trigger_name, [220, 80, 80, 230], forced_id)?;

        self.world.insert(entity, ExecutionAreaMarker {});
        self.execution_area_entities.push(entity);
        self.save_registry.register_meta(
            entity,
            crate::engine2d::entity_save_meta::EntitySaveMeta {
                kind: "execution_area".to_string(),
                path: "[ExecutionArea]".to_string(),
                visual_model_path: None,
                points: Some(*pts),
            },
        );
        if track_undo {
            self.push_remove_entity_undo(entity);
        }

        send_event(&EngineEvent::ExecutionAreaCreated {
            id: entity,
            points: *pts,
        });
        if track_undo {
            log::info!(
                "[tool] área de ejecución creada: entidad {entity} en {:?}",
                pts
            );
        }
        Some(entity)
    }

    /// Detecta entradas a áreas de ejecución en modo preview y dispara hooks de scripting.
    ///
    /// Overlap AABB en plano XY: centro visual del actor (`visual_offsets`); trigger en `Transform`.
    /// El body Rapier sigue en `Transform.position` (no se mueve con el offset de dibujo).
    pub fn update_execution_areas_2d(&mut self) {
        if !self.preview_playing {
            self.execution_overlaps.clear();
            return;
        }

        let trigger_ids = self.execution_area_entities.clone();
        let actor_ids = self.character_entities.clone();
        let mut next_overlaps = std::collections::HashSet::new();

        for trigger_id in trigger_ids {
            let Some(trigger_t) = self.world.get::<Transform>(trigger_id).cloned() else {
                continue;
            };
            let trigger_hx = trigger_t.scale.x * 0.5;
            let trigger_hy = trigger_t.scale.y * 0.5;

            for actor_id in &actor_ids {
                let Some(actor_t) = self.world.get::<Transform>(*actor_id).cloned() else {
                    continue;
                };
                let Some(actor_center) = self.entity_visual_center(*actor_id) else {
                    continue;
                };
                let actor_hx = actor_t.scale.x * 0.5;
                let actor_hy = actor_t.scale.y * 0.5;

                let overlap_x =
                    (trigger_t.position.x - actor_center.x).abs() <= (trigger_hx + actor_hx);
                let overlap_y =
                    (trigger_t.position.y - actor_center.y).abs() <= (trigger_hy + actor_hy);
                if !overlap_x || !overlap_y {
                    continue;
                }

                next_overlaps.insert((trigger_id, *actor_id));
                if self.execution_overlaps.contains(&(trigger_id, *actor_id)) {
                    continue;
                }

                let has_attached_script = self.script_engine.entity_has_scripts(trigger_id);
                crate::engine2d::ipc::send_event(
                    &crate::engine2d::ipc::EngineEvent::TriggerEntered {
                        trigger_id,
                        actor_id: *actor_id,
                        has_attached_script: Some(has_attached_script),
                    },
                );

                let trigger_snapshot = self.build_script_snapshot(trigger_id);
                let actor_snapshot = self.build_script_snapshot(*actor_id);
                match self.script_engine.run_trigger_enter_hook(
                    trigger_id,
                    *actor_id,
                    trigger_snapshot.as_ref(),
                    actor_snapshot.as_ref(),
                ) {
                    Ok(commands) => self.apply_script_commands(commands),
                    Err(e) => {
                        log::warn!("[trigger] error ejecutando script en área {trigger_id}: {e}")
                    }
                }
            }
        }

        // Detectar salidas: pares que estaban pero ya no están
        let exited: Vec<_> = self
            .execution_overlaps
            .iter()
            .filter(|pair| !next_overlaps.contains(*pair))
            .cloned()
            .collect();
        for (trigger_id, actor_id) in exited {
            crate::engine2d::ipc::send_event(&crate::engine2d::ipc::EngineEvent::TriggerExited {
                trigger_id,
                actor_id,
            });
        }

        self.execution_overlaps = next_overlaps;
    }
}
