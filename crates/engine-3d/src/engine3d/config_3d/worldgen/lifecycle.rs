use super::scatter_queue::ScatterRequest;
use std::collections::VecDeque;

use crate::engine3d::assets::model_radius::read_raiasset_radius;
use crate::engine3d::config_3d::worldgen::types::{
    PendingScatterJob, PendingScatterPose, RestoreSpawn, WorldgenPlacement, WorldgenStatus,
};
use crate::engine3d::engine::scene_stream::plan::{EntityFacts, is_essential};
use crate::engine3d::engine::scene_stream::{PendingPlacement, StreamItem, StreamSpawn};
use crate::engine3d::ipc::{BlueprintPlacementMeta, EngineEvent, send_event};

use super::commands::{MAX_SCATTER_PLACEMENTS, ScatterBufferGuard};

impl crate::engine3d::engine::State {
    /// `world_gen_stop`: vacía la cola de chunks. El handle de la DLL sigue
    /// vivo hasta `world_gen_reset` o `world_gen_unload`. Los chunks ya en
    /// escena se mantienen hasta el reset.
    pub fn worldgen_stop(&mut self) {
        self.worldgen_cancel_worker();
        self.worldgen.replace_ground = false;
        self.worldgen.scatter_jobs.clear();
        self.worldgen.scatter_requests.clear();
        self.worldgen.scatter_stats = Default::default();
        self.worldgen.pending.clear();
        self.worldgen.scan = None;
        self.worldgen.total_chunks = 0;
        self.worldgen.completed_chunks = 0;
        if self.worldgen.library.is_some() && self.worldgen.config_json.is_some() {
            self.worldgen_set_status(WorldgenStatus::Ready);
        } else if self.worldgen.library.is_some() {
            self.worldgen_set_status(WorldgenStatus::Idle);
        } else {
            self.worldgen_set_status(WorldgenStatus::MissingLibrary);
        }
        send_event(&EngineEvent::WorldGenStatus {
            state: self.worldgen.status.as_str().to_string(),
        });
    }

    /// `world_gen_reset`: elimina terreno y scatter de la escena y libera el
    /// handle de la DLL. La biblioteca sigue cargada.
    pub fn worldgen_reset(&mut self) {
        self.worldgen_stop();
        self.worldgen_despawn_scene();
        self.worldgen_release_world();
        self.worldgen.generation = None;
        self.worldgen.generated = false;
        self.worldgen.biome_columns.clear();
        self.worldgen.surface_columns.clear();
        self.clear_worldgen_blueprints();
    }

    /// `world_gen_unload`: suelta escena, handle y DLL para poder borrar el
    /// archivo (desactivar o desinstalar el plugin).
    pub fn worldgen_unload(&mut self) {
        self.worldgen_stop();
        self.worldgen_despawn_scene();
        self.worldgen_release_world();
        self.worldgen_invalidate_terrain_prep();
        self.worldgen.library = None;
        self.worldgen.library_path = None;
        self.worldgen.generation = None;
        self.worldgen.generated = false;
        self.worldgen.biome_columns.clear();
        self.worldgen.surface_columns.clear();
        self.clear_worldgen_blueprints();
        self.worldgen_set_status(WorldgenStatus::MissingLibrary);
        send_event(&EngineEvent::WorldGenStatus {
            state: self.worldgen.status.as_str().to_string(),
        });
    }

    /// `world_gen_scatter`: distribuye un blueprint según las reglas y coloca las
    /// instancias por la vía existente (`spawn_cached_model_part_at` con
    /// `blueprint_id`), compartiendo los recursos GPU del blueprint.
    pub fn worldgen_scatter(&mut self, rules_json: &str) {
        if self.worldgen.inflight.is_some() {
            send_event(&EngineEvent::WorldGenError {
                message: "world_gen_scatter: la generación sigue en curso".to_string(),
            });
            return;
        }
        // 1) Validaciones previas (sin llamar a la DLL todavía).
        let blueprint_id = serde_json::from_str::<serde_json::Value>(rules_json)
            .ok()
            .and_then(|v| {
                v.get("blueprintId")
                    .and_then(|b| b.as_str())
                    .map(String::from)
            });
        let Some(blueprint_id) = blueprint_id else {
            send_event(&EngineEvent::WorldGenError {
                message: "world_gen_scatter: falta blueprintId en las reglas".to_string(),
            });
            return;
        };
        let Some(meta) = self.blueprint_registry.get(&blueprint_id).cloned() else {
            send_event(&EngineEvent::WorldGenError {
                message: format!("world_gen_scatter: blueprint «{blueprint_id}» no registrado"),
            });
            return;
        };
        let Some(model_path) = meta.model.clone() else {
            send_event(&EngineEvent::WorldGenError {
                message: format!("world_gen_scatter: blueprint «{blueprint_id}» sin modelo"),
            });
            return;
        };
        self.worldgen.scatter_stats.request();
        self.worldgen.scatter_requests.push_back(ScatterRequest {
            blueprint_id,
            model_path,
            rules_json: rules_json.to_string(),
            loading: false,
        });
    }

    /// Runs the plugin scatter of a request whose model is in the GPU cache and
    /// queues its instances.
    pub(super) fn worldgen_run_scatter(&mut self, request: ScatterRequest) {
        let ScatterRequest {
            blueprint_id,
            model_path,
            rules_json,
            ..
        } = request;
        let rules_json = rules_json.as_str();
        let Some(meta) = self.blueprint_registry.get(&blueprint_id).cloned() else {
            send_event(&EngineEvent::WorldGenError {
                message: format!("world_gen_scatter: blueprint «{blueprint_id}» no registrado"),
            });
            return;
        };
        if self
            .cached_static_model_parts(&model_path)
            .is_none_or(|parts| parts.is_empty())
        {
            send_event(&EngineEvent::WorldGenError {
                message: format!("world_gen_scatter: modelo vacío: {model_path}"),
            });
            return;
        };

        // 2) Llamada a la DLL con préstamo de solo lectura (termina aquí).
        let Some(library) = self.worldgen.library.as_ref() else {
            send_event(&EngineEvent::WorldGenError {
                message: "world_gen_scatter sin plugin cargado".to_string(),
            });
            return;
        };
        let Some(world_ptr) = self.worldgen.world.as_ref().map(|handle| handle.0) else {
            send_event(&EngineEvent::WorldGenError {
                message: "world_gen_scatter sin config aplicada".to_string(),
            });
            return;
        };
        let mut guard = ScatterBufferGuard {
            free_scatter: library.free_scatter,
            out: crate::engine3d::config_3d::worldgen::abi::WgScatterPlacements::empty(),
        };
        // # Seguridad: handle válido y buffers del contrato ABI.
        let status = unsafe {
            (library.scatter)(
                world_ptr,
                rules_json.as_ptr(),
                rules_json.len(),
                &mut guard.out,
            )
        };
        if status != crate::engine3d::config_3d::worldgen::abi::Status::Ok as i32 {
            let message = format!(
                "wg_scatter({blueprint_id}) = {status:?}: {}",
                library.last_error_text(world_ptr)
            );
            // `guard` frees any non-null data allocated before the error.
            self.worldgen.last_error = Some(message.clone());
            send_event(&EngineEvent::WorldGenError { message });
            return;
        }
        let len = guard.out.len;
        let bytes_ok = len
            .checked_mul(std::mem::size_of::<
                crate::engine3d::config_3d::worldgen::abi::WgPlacement,
            >())
            .is_some();
        if len > MAX_SCATTER_PLACEMENTS || (len > 0 && guard.out.data.is_null()) || !bytes_ok {
            let message = format!(
                "wg_scatter({blueprint_id}): buffer inválido (len={len}, data nulo={})",
                guard.out.data.is_null()
            );
            self.worldgen.last_error = Some(message.clone());
            send_event(&EngineEvent::WorldGenError { message });
            return;
        }
        // # Seguridad: puntero no nulo, alineado y len acotado/comprobado; se copia antes de liberar.
        let placements: Vec<crate::engine3d::config_3d::worldgen::abi::WgPlacement> = if len == 0 {
            Vec::new()
        } else if !(guard.out.data as usize).is_multiple_of(std::mem::align_of::<
            crate::engine3d::config_3d::worldgen::abi::WgPlacement,
        >()) {
            let message =
                format!("wg_scatter({blueprint_id}): buffer con alineación inválida (len={len})");
            self.worldgen.last_error = Some(message.clone());
            send_event(&EngineEvent::WorldGenError { message });
            return;
        } else {
            unsafe { std::slice::from_raw_parts(guard.out.data, len) }.to_vec()
        };
        // Free exactly once before mutating engine state.
        drop(guard);
        // El préstamo de `library` termina aquí; a partir de este punto se
        // puede mutar `self` para colocar las entidades.

        // 3) Encola las colocaciones; el tick las spawnea con presupuesto.
        let display = meta
            .template_name
            .clone()
            .unwrap_or_else(|| blueprint_id.clone());
        // Registrar las reglas para la persistencia (F8): misma regla por id se
        // sustituye.
        if let Some(slot) = self
            .worldgen
            .scatter_rules
            .iter_mut()
            .find(|(id, _)| *id == blueprint_id)
        {
            slot.1 = rules_json.to_string();
        } else {
            self.worldgen
                .scatter_rules
                .push((blueprint_id.clone(), rules_json.to_string()));
        }
        self.send_blueprints_list();
        let origin = self.worldgen.scene_offset;
        let mut poses: Vec<PendingScatterPose> = placements
            .iter()
            .enumerate()
            .filter_map(|(index, placement)| {
                let position = [
                    placement.position[0] + origin.x,
                    placement.position[1] + origin.y,
                    placement.position[2] + origin.z,
                ];
                if !self.world_bounds_3d.contains_xz(position[0], position[2]) {
                    return None;
                }
                Some(PendingScatterPose {
                    position,
                    rotation: glam::Quat::from_rotation_y(placement.yaw).to_array(),
                    scale: placement.scale,
                    index,
                })
            })
            .collect();
        sort_nearest_first(&mut poses, self.camera_world_position());
        let remaining = VecDeque::from(poses);
        if remaining.is_empty() {
            send_event(&EngineEvent::WorldGenScatterDone {
                blueprint_id,
                count: 0,
            });
            return;
        }
        let (physics_enabled, physics_type) = scatter_physics(rules_json, &meta);
        self.worldgen.scatter_jobs.push_back(PendingScatterJob {
            blueprint_id,
            model_path,
            display,
            category: meta.category.clone(),
            physics_enabled,
            physics_type,
            ground_blend: super::ground_blend::rules_blend_height(rules_json),
            remaining,
            placed: 0,
        });
    }

    /// Applies the "With collision" switch to every instance of a scatter
    /// blueprint (placed, queued, restored and future scatters).
    pub(crate) fn set_blueprint_collision(&mut self, blueprint_id: &str, collision: bool) {
        let matches = |id: &str| super::ground_blend::matches_blueprint(id, blueprint_id);
        let entities: Vec<u32> = self
            .entity_blueprint_ids
            .iter()
            .filter(|(_, blueprint)| matches(blueprint))
            .map(|(&id, _)| id)
            .collect();
        for id in entities {
            if collision {
                self.set_entity_physics_from_mesh_aabb(id, "static");
            } else {
                self.physics.remove_entity_body(id);
            }
            send_event(&EngineEvent::PhysicsChanged {
                entity_id: id,
                enabled: collision,
                body_type: "static".to_string(),
            });
        }
        for job in &mut self.worldgen.scatter_jobs {
            if matches(&job.blueprint_id) {
                job.physics_enabled = collision;
                if collision {
                    job.physics_type = "static".to_string();
                }
            }
        }
        for (id, rules) in self.worldgen.rules_mut() {
            if matches(id)
                && let Ok(mut value) = serde_json::from_str::<serde_json::Value>(rules)
                && let Some(object) = value.as_object_mut()
            {
                object.insert("collision".to_string(), collision.into());
                *rules = value.to_string();
            }
        }
        for (id, meta) in &mut self.blueprint_registry {
            if matches(id) {
                meta.colision = Some(collision);
                meta.physics_enabled = Some(collision);
                if collision {
                    meta.physics_type = Some("static".to_string());
                }
            }
        }
    }

    pub(crate) fn worldgen_is_generating(&self) -> bool {
        self.worldgen.status == WorldgenStatus::Generating
    }

    /// Records a saved blueprint placement whose model is already cached. The
    /// tick links it to its saved entity, or spawns it, once the scene is whole.
    pub(crate) fn spawn_worldgen_placement(
        &mut self,
        model_path: &str,
        placement: PendingPlacement,
    ) {
        self.worldgen.restore_pending = true;
        self.worldgen.placements.push(WorldgenPlacement {
            blueprint_id: placement.blueprint_id,
            position: placement.position,
            rotation: placement.rotation,
            scale: placement.scale,
            entity_id: 0,
            snap: false,
            restore: Some(Box::new(RestoreSpawn {
                model_path: model_path.to_string(),
                name: placement.name,
                category: placement.category,
                physics_enabled: placement.physics_enabled,
                physics_type: placement.physics_type,
            })),
        });
    }

    /// Restaura la sección `worldGen3d` del manifiesto (F8): config + colocaciones.
    ///
    /// La geometría NO se persiste: se regenera desde seed+config si el plugin
    /// está cargado (arranque automático de la cola con presupuesto por frame).
    /// Las colocaciones de blueprints se recolocan por el registro existente,
    /// sin depender de la DLL.
    pub fn restore_worldgen_3d(
        &mut self,
        project: &crate::engine3d::engine::load_proyect::ProjectSaveData,
        anchors: Option<&[glam::Vec3]>,
    ) -> Vec<StreamItem> {
        let mut deferred = Vec::new();
        // Left over from the replaced scene: their entity ids are gone, and the
        // restored entities reuse them.
        self.worldgen.placements.clear();
        let Some(section) = &project.worldGen3d else {
            return deferred;
        };

        // 1) Config (se aplica si la DLL está cargada; si no, queda pendiente).
        if let Some(config) = section.get("config") {
            self.worldgen_set_config(config.to_string());
        }

        // 2) Reglas de scatter guardadas (para re-scatters futuros).
        if let Some(rules) = section.get("scatterRules").and_then(|r| r.as_array()) {
            for rule in rules {
                let Some(id) = rule.get("blueprintId").and_then(|v| v.as_str()) else {
                    continue;
                };
                self.worldgen
                    .scatter_rules
                    .push((id.to_string(), rule.to_string()));
            }
        }

        // 3) Generación del terreno: automática si el plugin está cargado.
        // Restaurar no quita el suelo: ese check solo viaja con Generar mundo.
        if self.worldgen.library.is_some() && self.worldgen.config_json.is_some() {
            // A saved player stays where it was, in the water too.
            self.worldgen.leave_water = false;
            self.worldgen_start(false, false);
        }

        // 4) Colocaciones guardadas: recolocación por el registro de blueprints.
        let placements = section
            .get("placements")
            .and_then(|p| p.as_array())
            .cloned()
            .unwrap_or_default();
        for placement in &placements {
            let (Some(blueprint_id), Some(position)) = (
                placement.get("blueprintId").and_then(|v| v.as_str()),
                placement
                    .get("position")
                    .and_then(|v| serde_json::from_value::<[f32; 3]>(v.clone()).ok()),
            ) else {
                continue;
            };
            let rotation = placement
                .get("rotation")
                .and_then(|v| serde_json::from_value::<[f32; 4]>(v.clone()).ok())
                .unwrap_or([0.0, 0.0, 0.0, 1.0]);
            let scale = placement
                .get("scale")
                .and_then(|v| serde_json::from_value::<[f32; 3]>(v.clone()).ok())
                .unwrap_or([1.0, 1.0, 1.0]);

            let Some(meta) = self.blueprint_registry.get(blueprint_id).cloned() else {
                log::warn!(
                    "[worldgen] colocación omitida: blueprint «{blueprint_id}» no registrado"
                );
                continue;
            };
            let Some(model_path) = meta.model.clone() else {
                continue;
            };
            let display = meta
                .template_name
                .clone()
                .unwrap_or_else(|| blueprint_id.to_string());
            let saved_rules = section
                .get("scatterRules")
                .and_then(|rules| rules.as_array())
                .and_then(|rules| {
                    rules.iter().find(|rule| {
                        rule.get("blueprintId").and_then(serde_json::Value::as_str)
                            == Some(blueprint_id)
                    })
                })
                .map(serde_json::Value::to_string)
                .unwrap_or_default();
            let (physics_enabled, physics_type) = scatter_physics(&saved_rules, &meta);
            let placement = PendingPlacement {
                blueprint_id: blueprint_id.to_string(),
                position,
                rotation,
                scale,
                name: format!("{display} (restaurado)"),
                category: meta.category.clone(),
                physics_enabled,
                physics_type,
            };
            let far = anchors.and_then(|anchors| {
                let moves = placement.physics_enabled && placement.physics_type != "static";
                let key = self.model_cache_key(&model_path);
                let entry = self.imported_model_registry.get(&key)?;
                let [x, y, z] = scale;
                let radius =
                    read_raiasset_radius(&entry.raiasset_path)? * x.abs().max(y.abs()).max(z.abs());
                let facts = EntityFacts {
                    moves,
                    ..EntityFacts::default()
                };
                let position = glam::Vec3::from_array(position);
                (!is_essential(facts, position, Some(radius), anchors))
                    .then_some((position, radius))
            });
            if let Some((position, radius)) = far {
                deferred.push(StreamItem {
                    model: model_path,
                    position,
                    radius,
                    spawn: StreamSpawn::Placement(Box::new(placement)),
                });
                continue;
            }
            if let Err(error) = self.ensure_static_model_cached(&model_path) {
                log::warn!("[worldgen] colocación sin modelo («{blueprint_id}»): {error}");
                continue;
            }
            self.spawn_worldgen_placement(&model_path, placement);
        }

        // 5) Terraforming edits: se parsean tras `worldgen_start` (que limpia
        // el estado al regenerar) para reaplicarlos al subir cada chunk, o
        // de inmediato sobre el suelo checker si no hay chunks.
        if let Some(edits) = section.get("terraformEdits").and_then(|e| e.as_array()) {
            let mut strokes: Vec<Vec<rai_engine_core::terraform::TerraformSegment>> = Vec::new();
            for stroke in edits {
                let segments: Vec<rai_engine_core::terraform::TerraformSegment> = stroke
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| {
                                serde_json::from_value::<
                                    rai_engine_core::terraform::TerraformSegment,
                                >(item.clone())
                                .ok()
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if !segments.is_empty() {
                    strokes.push(segments);
                }
            }
            if !strokes.is_empty() {
                self.worldgen.terrain_edits = strokes;
                self.reapply_terrain_edits_to_ground();
            }
        }
        send_event(&EngineEvent::WorldGenStatus {
            state: self.worldgen.status.as_str().to_string(),
        });
        deferred
    }
}

/// Lo que ve la cámara aparece primero.
pub(super) fn sort_nearest_first(poses: &mut [PendingScatterPose], camera: glam::Vec3) {
    poses.sort_by_cached_key(|pose| {
        // La distancia al cuadrado no es negativa: sus bits ordenan igual.
        camera
            .distance_squared(glam::Vec3::from_array(pose.position))
            .to_bits()
    });
}

/// `collision` override of a scatter rules JSON, when present.
fn rules_collision(rules_json: &str) -> Option<bool> {
    let value: serde_json::Value = serde_json::from_str(rules_json).ok()?;
    value.get("collision").and_then(serde_json::Value::as_bool)
}

/// Physics a scatter job or placement spawns with. An explicit `collision`
/// rule turns on the same static collider as the "With collision" property;
/// without it the blueprint's existing physics is kept.
pub(super) fn scatter_physics(rules_json: &str, meta: &BlueprintPlacementMeta) -> (bool, String) {
    let collision = rules_collision(rules_json);
    let enabled = collision.unwrap_or_else(|| {
        meta.physics_enabled
            .unwrap_or(meta.colision.unwrap_or(false))
    });
    let body_type = if collision == Some(true) {
        "static".to_string()
    } else {
        meta.physics_type
            .clone()
            .unwrap_or_else(|| "dynamic".to_string())
    };
    (enabled, body_type)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(json: serde_json::Value) -> BlueprintPlacementMeta {
        serde_json::from_value(json).expect("meta")
    }

    #[test]
    fn collision_rule_enables_the_static_property_collider() {
        let blueprint = meta(serde_json::json!({
            "model": "tree.glb",
            "colision": false,
            "physics_type": "static",
        }));
        assert_eq!(
            scatter_physics(r#"{"collision":true}"#, &blueprint),
            (true, "static".to_string())
        );
        let dynamic = meta(serde_json::json!({
            "model": "tree.glb",
            "physics_enabled": false,
            "physics_type": "dynamic",
        }));
        assert_eq!(
            scatter_physics(r#"{"collision":true}"#, &dynamic),
            (true, "static".to_string())
        );
    }

    #[test]
    fn missing_or_off_collision_keeps_existing_behaviour() {
        let disabled = meta(serde_json::json!({
            "model": "tree.glb",
            "colision": false,
            "physics_type": "static",
        }));
        assert_eq!(
            scatter_physics(r#"{"blueprintId":"tree"}"#, &disabled),
            (false, "static".to_string())
        );
        assert_eq!(
            scatter_physics(r#"{"collision":false}"#, &disabled),
            (false, "static".to_string())
        );
        let enabled = meta(serde_json::json!({
            "model": "prop.glb",
            "physics_enabled": true,
            "physics_type": "dynamic",
        }));
        assert_eq!(
            scatter_physics(r#"{"blueprintId":"prop"}"#, &enabled),
            (true, "dynamic".to_string())
        );
        assert_eq!(
            scatter_physics("not json", &enabled),
            (true, "dynamic".to_string())
        );
    }
}
