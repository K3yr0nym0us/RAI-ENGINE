//! Carga y reemplazo de modelos, física derivada de la malla y AABB de picking.

use super::*;
use crate::engine3d::config_3d::static_model_cache::StaticModelCacheOutcome;

type LocalBounds = Option<([f32; 3], [f32; 3])>;

#[derive(Clone, Copy)]
struct CachedBounds {
    bounds: LocalBounds,
    fbx: bool,
}

/// Local bounds by model path for one pass over the entities. It borrows the `State`
/// it was filled from, so nothing can change while it is alive.
#[derive(Default)]
pub(crate) struct ModelBoundsMemo<'a> {
    by_path: crate::engine3d::ecs::FastHashMap<&'a str, CachedBounds>,
}

impl<'a> ModelBoundsMemo<'a> {
    fn resolve_cached(
        &mut self,
        path: &'a str,
        resolve: impl FnOnce() -> LocalBounds,
    ) -> CachedBounds {
        *self.by_path.entry(path).or_insert_with(|| CachedBounds {
            bounds: resolve(),
            fbx: crate::engine3d::config_3d::is_fbx_model_path(path),
        })
    }

    #[cfg(test)]
    fn resolve(&mut self, path: &'a str, resolve: impl FnOnce() -> LocalBounds) -> LocalBounds {
        self.resolve_cached(path, resolve).bounds
    }
}

/// Model path stored in an entity's save meta, same rules as `entity_asset_path_ref`.
fn meta_asset_path(meta: &crate::engine3d::entity_save_meta::EntitySaveMeta) -> Option<&str> {
    if let Some(visual) = meta.visual_model_path.as_ref().filter(|p| !p.is_empty()) {
        return Some(visual);
    }
    crate::engine3d::entity_save_meta::entity_path_marker(&meta.path)
        .is_none()
        .then_some(meta.path.as_str())
}

/// World bounds of one entity for a render pass.
///
/// `cull_*` is a conservative world AABB of everything drawn by the transform
/// (rotation and mirroring included), for frustum, shadow and world-bounds
/// culling. `lod_*` keeps the box the physics/picking path has always used:
/// LOD distance and `lod_policy` bucket decisions must not change with rotation.
#[derive(Clone, Copy, Debug)]
pub(crate) struct EntityWorldBounds {
    pub cull_center: GlamVec3,
    pub cull_half: GlamVec3,
    pub lod_center: GlamVec3,
    pub lod_half: GlamVec3,
}

impl EntityWorldBounds {
    fn same(center: GlamVec3, half: GlamVec3) -> Self {
        Self {
            cull_center: center,
            cull_half: half,
            lod_center: center,
            lod_half: half,
        }
    }
}

/// World center and conservative half extents of a local box drawn with
/// `transform.to_matrix()`. The local center follows the signed scale and the
/// rotation; extents expand by `|R| * scaled_half` (mirroring included).
fn rotated_world_aabb(
    transform: &Transform,
    bounds: LocalBounds,
    scaled_half: GlamVec3,
) -> (GlamVec3, GlamVec3) {
    let center = match bounds {
        Some(b) => {
            let local_center = GlamVec3::from_array(physics_aabb_center_local(b));
            transform.position + transform.rotation * (transform.scale * local_center)
        }
        None => transform.position,
    };
    let r = glam::Mat3::from_quat(transform.rotation);
    let abs_r = glam::Mat3::from_cols(r.x_axis.abs(), r.y_axis.abs(), r.z_axis.abs());
    (center, abs_r * scaled_half)
}

impl State {
    /// AABB de **todas** las mallas cacheadas del modelo (no solo la primera).
    ///
    /// Un GLB skinned/multiparte se dibuja completo; usar la malla 0 infravalora
    /// el volumen visible y el culling/picking descartan la entidad o su caja.
    pub fn cached_model_bounds(&self, path: &str) -> Option<([f32; 3], [f32; 3])> {
        let parts = self.cached_static_model_parts(path)?;
        let mut min = [f32::MAX; 3];
        let mut max = [f32::MIN; 3];
        let mut any = false;
        for part in parts {
            for i in 0..3 {
                min[i] = min[i].min(part.local_bounds.0[i]);
                max[i] = max[i].max(part.local_bounds.1[i]);
            }
            any = true;
        }
        any.then_some((min, max))
    }

    /// AABB local de **colisión**: huella del suelo del modelo (tronco/patas)
    /// con la altura completa. Un árbol no debe bloquear con la copa.
    pub fn model_collision_bounds(&self, path: &str) -> Option<([f32; 3], [f32; 3])> {
        let key = self.model_cache_key(path);
        self.model_collision_bounds
            .get(&key)
            .copied()
            .or_else(|| self.cached_model_bounds(path))
    }

    pub fn entity_collision_local_bounds(&self, id: EntityId) -> Option<([f32; 3], [f32; 3])> {
        let asset_path = self.entity_asset_path_for_bounds(id)?;
        if let Some(bounds) = self.model_collision_bounds(&asset_path) {
            return Some(bounds);
        }
        if let Some(model_id) = self.imported_model_registry.model_id_for_path(&asset_path)
            && let Some(bounds) = self.model_collision_bounds(&model_id)
        {
            return Some(bounds);
        }
        self.entity_model_local_bounds(id)
    }

    pub fn entity_model_local_bounds(&self, id: EntityId) -> Option<([f32; 3], [f32; 3])> {
        let asset_path = self.entity_asset_path_for_bounds(id)?;

        // `static_model_cache` está indexada por `model_id` para assets importados.
        // En el editor el `EntitySaveMeta` puede apuntar a la ruta “fuente” (GLB/GLTF/FBX),
        // así que intentamos primero con `asset_path` y si no hay caché, resolvemos
        // `model_id` para encontrar los bounds correctos.
        if let Some(bounds) = self.cached_model_bounds(&asset_path) {
            return Some(bounds);
        }

        if let Some(model_id) = self.imported_model_registry.model_id_for_path(&asset_path)
            && let Some(bounds) = self.cached_model_bounds(&model_id)
        {
            return Some(bounds);
        }

        // Modelos reemplazados fuera de la caché (p. ej. carga directa de un GLB):
        // el AABB de todas sus piezas vive en `MeshLocalAabb`.
        if let Some(aabb) = self.world.get::<MeshLocalAabb>(id) {
            return Some((aabb.min.to_array(), aabb.max.to_array()));
        }

        self.play_character_visual_local_bounds(&asset_path)
    }

    /// Bounds locales de la malla visible (estática, skinned o caché del jugador).
    ///
    /// Se llama desde rutas por frame (picking, culling, gizmo), así que para el
    /// jugador usa `play_character_mesh_extents`, que cachea los bounds de la
    /// variante `::play_character` al instalar el mesh. Resolverlos con
    /// `play_character_visual_local_bounds` recalcula el AABB skinned (O(vértices))
    /// en cada llamada y hunde los FPS.
    pub fn resolve_entity_visual_local_bounds(&self, id: EntityId) -> Option<([f32; 3], [f32; 3])> {
        if self.play_character_entity == Some(id)
            && let Some(ext) = self.play_character_mesh_extents
        {
            return Some((ext.local_min, ext.local_max));
        }
        if let Some(bounds) = self.entity_model_local_bounds(id) {
            return Some(bounds);
        }
        None
    }

    pub fn set_entity_physics_from_mesh_aabb(&mut self, id: EntityId, body_type: &str) {
        if self.is_plane_wall_entity(id) && self.collider_entities.contains(&id) {
            self.sync_plane_wall_physics(id);
            return;
        }
        if self.entity_uses_sphere_physics(id) {
            let Some(t) = self.world.get::<Transform>(id).cloned() else {
                return;
            };
            let radius = t.scale.x.abs().max(0.01) * 0.5;
            self.physics.set_entity_sphere_physics(
                id,
                true,
                body_type,
                t.position.to_array(),
                radius,
            );
            return;
        }
        if self.sync_merged_collider(id, body_type) {
            return;
        }
        if self.try_set_rounded_cube_physics(id, body_type) {
            return;
        }
        let Some(t) = self.world.get::<Transform>(id).cloned() else {
            return;
        };
        let model_path = self.entity_asset_path_for_bounds(id).unwrap_or_default();
        // Estáticos: huella del suelo (tronco). Dinámicos: AABB visual completo,
        // porque la huella de un arma/prop no describe su volumen.
        let bounds = (if body_type == "static" {
            self.entity_collision_local_bounds(id)
        } else {
            self.entity_model_local_bounds(id)
        })
        .or_else(|| self.placeholder_local_bounds(id));
        let half = physics_half_extents_for_model(t.scale.abs().to_array(), bounds);
        let body_pos = physics_body_world_center(&t, bounds, model_path.as_str(), half);
        self.physics
            .set_entity_physics(id, true, body_type, body_pos, t.rotation, half);
    }

    /// Bounds locales de figuras `[Box]` y mallas `[Merged]`, para que su
    /// collider coincida con la geometría renderizada.
    fn placeholder_local_bounds(&self, id: EntityId) -> Option<([f32; 3], [f32; 3])> {
        let meta = self.save_registry.meta.get(&id)?;
        super::placement_ghost::figure_or_merged_local_bounds(meta)
    }

    /// Colisión de placeholders (`[Box]`, `[Merged]`, `[EditorBox]`): caja alineada
    /// con el transform completo y con los bounds reales de su geometría.
    pub fn set_entity_physics_from_transform_box(&mut self, id: EntityId, body_type: &str) {
        if self.try_set_rounded_cube_physics(id, body_type) {
            return;
        }
        let Some(t) = self.world.get::<Transform>(id).cloned() else {
            return;
        };
        let bounds = self.placeholder_local_bounds(id);
        let half = physics_half_extents_for_model(t.scale.abs().to_array(), bounds);
        let pos = physics_body_world_center(&t, bounds, "", half);
        self.physics
            .set_entity_physics(id, true, body_type, pos, t.rotation, half);
    }

    fn try_set_rounded_cube_physics(&mut self, id: EntityId, body_type: &str) -> bool {
        let Some(shape) = self
            .save_registry
            .meta
            .get(&id)
            .and_then(|meta| meta.box_shape.clone())
        else {
            return false;
        };
        if crate::engine3d::mesh::BoxShapeKind::parse(&shape.shape)
            != crate::engine3d::mesh::BoxShapeKind::Cube
            || !shape.has_edge_radii()
        {
            return false;
        }
        let Some(t) = self.world.get::<Transform>(id).cloned() else {
            return false;
        };
        let mut shape = shape;
        shape.width = t.scale.x.abs().max(0.05);
        shape.height = t.scale.y.abs().max(0.05);
        shape.depth = t.scale.z.abs().max(0.05);
        crate::engine3d::mesh::sanitize_box_shape_geometry(&mut shape);
        if !shape.has_edge_radii() {
            return false;
        }
        let (vertices, indices, _) = crate::engine3d::mesh::build_box_shape_cpu(&shape);
        let points: Vec<rapier3d::prelude::Vector> = vertices
            .iter()
            .map(|vertex| {
                rapier3d::prelude::Vector::new(
                    vertex.position[0] * t.scale.x,
                    vertex.position[1] * t.scale.y,
                    vertex.position[2] * t.scale.z,
                )
            })
            .collect();
        let mirrored = t.scale.x * t.scale.y * t.scale.z < 0.0;
        let triangles: Vec<[u32; 3]> = indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|tri| {
                if mirrored {
                    [tri[0], tri[2], tri[1]]
                } else {
                    *tri
                }
            })
            .collect();
        self.physics.set_entity_mesh_collider(
            id,
            body_type,
            t.position.to_array(),
            t.rotation,
            points.clone(),
            triangles,
            points,
        )
    }

    /// Colisión esférica para marcador `[Ball]`.
    pub fn entity_uses_sphere_physics(&self, id: EntityId) -> bool {
        let Some(meta) = self.save_registry.meta.get(&id) else {
            return false;
        };
        crate::engine3d::entity_save_meta::entity_path_marker(&meta.path) == Some("[Ball]")
    }

    /// `colision` con AABB de archivo `.glb`/`.gltf`; marcadores de plantilla usan caja del transform.
    pub fn uses_mesh_file_collision(&self, id: EntityId) -> bool {
        let Some(meta) = self.save_registry.meta.get(&id) else {
            return false;
        };
        let path = meta
            .visual_model_path
            .as_deref()
            .filter(|p| !p.trim().is_empty())
            .unwrap_or(meta.path.as_str());
        if crate::engine3d::entity_save_meta::entity_path_marker(path).is_some() {
            return false;
        }
        let lower = path.to_ascii_lowercase();
        lower.ends_with(".glb")
            || lower.ends_with(".gltf")
            || lower.ends_with(".fbx")
            || crate::engine3d::assets::registry::is_model_variant_key(path)
    }

    /// Recrea el collider Rapier alineado al AABB de la malla (posición + escala actuales).
    pub fn sync_entity_physics_collider(&mut self, id: EntityId) {
        if self.play_character_entity == Some(id) {
            return;
        }
        if !self.physics.has_physics(id) {
            return;
        }
        if self.is_plane_wall_entity(id) && self.collider_entities.contains(&id) {
            self.sync_plane_wall_physics(id);
            return;
        }
        let body_type = self.physics.get_body_type(id).to_string();
        self.set_entity_physics_from_mesh_aabb(id, &body_type);
    }

    /// Updates only the pose of an existing collider (translation/rotation
    /// changes): keeps the body, collider shape, handles and dynamic velocity.
    pub fn sync_entity_physics_pose(&mut self, id: EntityId) {
        if self.play_character_entity == Some(id) {
            return;
        }
        if !self.physics.has_physics(id) {
            return;
        }
        let Some(t) = self.world.get::<Transform>(id).cloned() else {
            return;
        };
        let body_type = self.physics.get_body_type(id).to_string();
        let merged_static = body_type == "static"
            && self
                .save_registry
                .meta
                .get(&id)
                .is_some_and(|meta| meta.merged_mesh.is_some());
        let rounded_static = self
            .save_registry
            .meta
            .get(&id)
            .and_then(|meta| meta.box_shape.as_ref())
            .is_some_and(|shape| {
                crate::engine3d::mesh::BoxShapeKind::parse(&shape.shape)
                    == crate::engine3d::mesh::BoxShapeKind::Cube
                    && shape.has_edge_radii()
            });
        let direct_pose = merged_static
            || rounded_static
            || self.is_plane_wall_entity(id)
            || self.entity_uses_sphere_physics(id);
        let (position, rotation) = if direct_pose {
            (t.position.to_array(), t.rotation)
        } else {
            let model_path = self.entity_asset_path_for_bounds(id).unwrap_or_default();
            let bounds = (if body_type == "static" {
                self.entity_collision_local_bounds(id)
            } else {
                self.entity_model_local_bounds(id)
            })
            .or_else(|| self.placeholder_local_bounds(id));
            let half = physics_half_extents_for_model(t.scale.abs().to_array(), bounds);
            (
                physics_body_world_center(&t, bounds, model_path.as_str(), half),
                t.rotation,
            )
        };
        self.physics.set_entity_body_pose(id, position, rotation);
    }

    /// Aplica `colision` tras spawn/carga o cambio de modelo según categoría y tipo de mesh.
    pub fn reconcile_entity_physics_with_mesh(&mut self, id: EntityId) {
        if self
            .world
            .get::<crate::engine3d::ecs::NameComponent>(id)
            .is_some_and(|name| name.name == "TerrainChunk")
        {
            return;
        }
        if self.is_plane_wall_entity(id) {
            if self.collider_entities.contains(&id)
                && self.entity_colision.get(&id).copied().unwrap_or(true)
            {
                self.sync_plane_wall_physics(id);
            }
            return;
        }
        if !self.entity_colision.get(&id).copied().unwrap_or(true) {
            if self.play_character_entity != Some(id) {
                self.physics.remove_entity_body(id);
            }
            return;
        }

        if self.sync_merged_collider(id, "static") {
            return;
        }

        if self.play_character_entity == Some(id) {
            self.ensure_play_character_kinematic_only();
            return;
        }

        if self.ground_entity_id() == Some(id) {
            self.physics.remove_entity_body(id);
            return;
        }

        if self.sun_entity == Some(id) {
            self.physics.remove_entity_body(id);
            return;
        }

        if self.editor_camera_entity == Some(id) {
            self.physics.remove_entity_body(id);
            return;
        }

        let category = self
            .save_registry
            .meta
            .get(&id)
            .and_then(|m| m.entity_category.as_deref());

        if crate::engine3d::entity_save_meta::entity_category_uses_character_capsule(category) {
            self.physics.remove_entity_body(id);
            return;
        }

        if !self.uses_mesh_file_collision(id) {
            let body_type = if self.physics.has_physics(id) {
                self.physics.get_body_type(id).to_string()
            } else {
                "static".to_string()
            };
            if self.entity_uses_sphere_physics(id) {
                let Some(t) = self.world.get::<Transform>(id).cloned() else {
                    return;
                };
                let radius = t.scale.x.abs().max(0.01) * 0.5;
                let pos = t.position.to_array();
                self.physics
                    .set_entity_sphere_physics(id, true, &body_type, pos, radius);
            } else {
                self.set_entity_physics_from_transform_box(id, &body_type);
            }
            return;
        }

        let body_type = if self.physics.has_physics(id) {
            self.physics.get_body_type(id).to_string()
        } else {
            "static".to_string()
        };

        if crate::engine3d::entity_save_meta::entity_category_uses_mesh_collision(category) {
            self.set_entity_physics_from_mesh_aabb(id, &body_type);
            return;
        }

        if self.physics.has_physics(id) {
            self.set_entity_physics_from_mesh_aabb(id, &body_type);
        }
    }

    /// Tras `replace_entity_model` en entidades que no son el jugador principal.
    pub fn reconcile_entity_physics_after_model_replace(&mut self, id: EntityId) {
        self.reconcile_entity_physics_with_mesh(id);
    }

    fn resolve_entity_world_bounds<'a>(
        &'a self,
        id: EntityId,
        transform: &Transform,
        memo: &mut ModelBoundsMemo<'a>,
        local_aabb: Option<
            &crate::engine3d::ecs::ComponentStorage<crate::engine3d::ecs::MeshLocalAabb>,
        >,
    ) -> EntityWorldBounds {
        // One save-meta lookup serves the probe check and the model path.
        let meta = self.save_registry.meta.get(&id);
        if meta.is_some_and(crate::engine3d::probe_registry::is_probe_meta) {
            // The editor gizmo is a sphere of constant radius, independent of
            // the entity scale (the influence volume).
            let (center, half) = self.reflection_probe_pick_aabb(transform);
            return EntityWorldBounds::same(center, half);
        }
        if self.play_character_entity == Some(id)
            && let Some((center, half)) = self.play_character_world_pick_aabb()
        {
            let cull = self
                .resolve_entity_visual_local_bounds(id)
                .or_else(|| {
                    self.play_character_mesh_extents
                        .map(|ext| (ext.local_min, ext.local_max))
                })
                .map(|bounds| {
                    let scaled_half = GlamVec3::from_array(physics_half_extents_for_model(
                        transform.scale.abs().to_array(),
                        Some(bounds),
                    ));
                    rotated_world_aabb(transform, Some(bounds), scaled_half)
                })
                .unwrap_or_else(|| {
                    let r = glam::Mat3::from_quat(transform.rotation);
                    let abs_r =
                        glam::Mat3::from_cols(r.x_axis.abs(), r.y_axis.abs(), r.z_axis.abs());
                    (
                        transform.position,
                        half.max(abs_r * half) + (center - transform.position).abs(),
                    )
                });
            return EntityWorldBounds {
                cull_center: cull.0,
                cull_half: cull.1,
                lod_center: center,
                lod_half: half,
            };
        }
        if let Some(aabb) = local_aabb.and_then(|storage| storage.get(id)) {
            let bounds = Some((aabb.min.to_array(), aabb.max.to_array()));
            let lod_half = GlamVec3::from_array(physics_half_extents_for_model(
                transform.scale.abs().to_array(),
                bounds,
            ));
            let (cull_center, cull_half) = rotated_world_aabb(transform, bounds, lod_half);
            return EntityWorldBounds {
                cull_center,
                cull_half,
                lod_center: cull_center,
                lod_half,
            };
        }
        let model_path = meta.and_then(meta_asset_path);
        // Without a `MeshLocalAabb` the bounds depend on the model alone, except for
        // the player, who has its own mesh extents.
        let (bounds, fbx) = match model_path {
            Some(path) if self.play_character_entity != Some(id) => {
                let cached =
                    memo.resolve_cached(path, || self.resolve_entity_visual_local_bounds(id));
                (cached.bounds, cached.fbx)
            }
            other => (
                self.resolve_entity_visual_local_bounds(id),
                is_fbx_model_path(other.unwrap_or_default()),
            ),
        };
        let lod_half = physics_half_extents_for_model(transform.scale.abs().to_array(), bounds);
        let (cull_center, cull_half) =
            rotated_world_aabb(transform, bounds, GlamVec3::from_array(lod_half));
        // The picking/LOD center keeps the feet convention for FBX.
        let lod_center = GlamVec3::from_array(physics_body_world_center_with_kind(
            transform, bounds, fbx, lod_half,
        ));
        EntityWorldBounds {
            cull_center,
            cull_half,
            lod_center,
            lod_half: GlamVec3::from_array(lod_half),
        }
    }

    /// AABB en mundo para hover/click: misma caja que Rapier (`local_bounds` + transform).
    pub fn entity_world_pick_aabb(
        &self,
        id: EntityId,
        transform: &Transform,
    ) -> (GlamVec3, GlamVec3) {
        self.entity_world_pick_aabb_with(id, transform, &mut ModelBoundsMemo::default())
    }

    /// [`Self::entity_world_pick_aabb`] for a pass over many entities: the bounds of
    /// each model are resolved once and reused through `memo`.
    pub(crate) fn entity_world_pick_aabb_with<'a>(
        &'a self,
        id: EntityId,
        transform: &Transform,
        memo: &mut ModelBoundsMemo<'a>,
    ) -> (GlamVec3, GlamVec3) {
        let aabb = self.world.storage::<crate::engine3d::ecs::MeshLocalAabb>();
        self.entity_world_pick_aabb_with_storage(id, transform, memo, aabb)
    }

    /// [`Self::entity_world_pick_aabb_with`] with the `MeshLocalAabb` storage resolved
    /// once for a pass over many entities.
    pub(crate) fn entity_world_pick_aabb_with_storage<'a>(
        &'a self,
        id: EntityId,
        transform: &Transform,
        memo: &mut ModelBoundsMemo<'a>,
        local_aabb: Option<
            &crate::engine3d::ecs::ComponentStorage<crate::engine3d::ecs::MeshLocalAabb>,
        >,
    ) -> (GlamVec3, GlamVec3) {
        let bounds = self.resolve_entity_world_bounds(id, transform, memo, local_aabb);
        (bounds.lod_center, bounds.lod_half)
    }

    /// Conservative world AABB for culling plus the unchanged LOD bounds.
    pub(crate) fn entity_world_render_bounds(
        &self,
        id: EntityId,
        transform: &Transform,
    ) -> EntityWorldBounds {
        self.entity_world_render_bounds_with(id, transform, &mut ModelBoundsMemo::default())
    }

    /// [`Self::entity_world_render_bounds`] for a pass over many entities: the bounds
    /// of each model are resolved once and reused through `memo`.
    pub(crate) fn entity_world_render_bounds_with<'a>(
        &'a self,
        id: EntityId,
        transform: &Transform,
        memo: &mut ModelBoundsMemo<'a>,
    ) -> EntityWorldBounds {
        let aabb = self.world.storage::<crate::engine3d::ecs::MeshLocalAabb>();
        self.entity_world_render_bounds_with_storage(id, transform, memo, aabb)
    }

    /// [`Self::entity_world_render_bounds_with`] with the `MeshLocalAabb` storage
    /// resolved once for a pass over many entities.
    pub(crate) fn entity_world_render_bounds_with_storage<'a>(
        &'a self,
        id: EntityId,
        transform: &Transform,
        memo: &mut ModelBoundsMemo<'a>,
        local_aabb: Option<
            &crate::engine3d::ecs::ComponentStorage<crate::engine3d::ecs::MeshLocalAabb>,
        >,
    ) -> EntityWorldBounds {
        self.resolve_entity_world_bounds(id, transform, memo, local_aabb)
    }

    /// Instancia un modelo 3D en la escena (reutiliza caché estática si existe).
    /// Una sola entidad con todas las mallas del modelo (`StaticModelParts`).
    pub fn load_model(&mut self, path: &str, entity_category: Option<&str>, kind: &str) {
        if self.queue_load_model_if_preloading(path, entity_category, false, kind) {
            return;
        }
        // Sin espera: si la precarga sigue, se encola y se reintenta al terminar.
        match self.try_ensure_static_model_cached(path) {
            Ok(StaticModelCacheOutcome::Ready) => {}
            Ok(StaticModelCacheOutcome::Pending) => {
                self.queue_load_model(path, entity_category, false, kind);
                return;
            }
            Err(e) => {
                log::error!("Error cargando modelo: {e}");
                send_event(&EngineEvent::Error { message: e });
                return;
            }
        }
        let key = self.model_path_key(path);
        self.spawn_cached_model_centered(&key, entity_category, kind);
    }

    /// Sustituye el mesh visual de una entidad existente (mismo id, sin recrear entidad).
    ///
    /// Jugador en caliente: se encola un swap que se completa cuando el mesh nuevo
    /// está en GPU (la malla anterior sigue dibujándose y la física no se toca).
    /// Resto: cola si precarga en curso → caché GPU (clave `::play_character` para
    /// el jugador) → carga desde disco. No llamar `sync_player_rotation_from_look`
    /// en editor al asignar mesh: la rotación guardada llega con
    /// `set_play_character_view` tras `entity_model_replaced`.
    pub fn replace_entity_model(&mut self, id: EntityId, path: &str) {
        if self.world.get::<Transform>(id).is_none() {
            send_event(&EngineEvent::Error {
                message: format!("Entidad {id} no encontrada para reemplazar modelo"),
            });
            return;
        }
        if self
            .save_registry
            .meta
            .get(&id)
            .is_some_and(|meta| meta.merged_mesh.is_some())
        {
            send_event(&EngineEvent::Error {
                message: "The model of a merged entity cannot be replaced".to_string(),
            });
            return;
        }

        let is_play_character = self.play_character_entity == Some(id);
        // Restaurar un proyecto necesita la malla ya (camino bloqueante); el resto
        // de cambios del jugador se aplazan para no congelar el hilo del motor.
        if is_play_character
            && !self.restoring_save_manifest
            && self.queue_play_character_model_swap(id, path)
        {
            return;
        }
        if self.queue_entity_model_replace_if_preloading(id, path, is_play_character) {
            return;
        }
        if self.replace_entity_model_from_static_cache(id, path, is_play_character) {
            return;
        }

        let normalize = if is_play_character {
            Some(PLAY_CHARACTER_BODY_HEIGHT)
        } else {
            None
        };
        let path_buf = Path::new(path);
        let is_gltf = path_buf
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("glb") || e.eq_ignore_ascii_case("gltf"));
        let gltf_file = if is_gltf {
            match model_asset::import_gltf(path_buf) {
                Ok(f) => Some(f),
                Err(e) => {
                    send_event(&EngineEvent::Error { message: e });
                    return;
                }
            }
        } else {
            None
        };
        self.replace_entity_model_inner(id, path, gltf_file, is_play_character, normalize);
    }

    /// Reutiliza malla/capa de textura ya en GPU (precarga o carga previa).
    pub fn replace_entity_model_from_static_cache(
        &mut self,
        id: EntityId,
        path: &str,
        is_play_character: bool,
    ) -> bool {
        let cache_key = self.model_cache_key(path);
        let library_path = self.model_library_path_for(path);
        let mesh_cache_key = if is_play_character {
            if self.ensure_play_character_model_cached(path).is_err() {
                return false;
            }
            crate::engine3d::config_3d::static_model_cache::play_character_cache_key(&cache_key)
        } else {
            match self.try_ensure_static_model_cached(path) {
                Ok(StaticModelCacheOutcome::Ready) => cache_key.clone(),
                Ok(StaticModelCacheOutcome::Pending) => {
                    // La precarga sigue en curso: se reintenta con el flush en
                    // vez de bloquear el hilo del motor (return `true` = atendido).
                    self.pending_entity_model_replaces.push(
                        crate::engine3d::config_3d::static_model_cache::PendingEntityModelReplace {
                            id,
                            path: path.to_string(),
                        },
                    );
                    return true;
                }
                Err(_) => return false,
            }
        };
        // El raptor demo no loguea aparte: ya lo resume la carga de elementos demo.
        let is_demo_raptor =
            mesh_cache_key == crate::engine3d::assets::raptor_bake::DEMO_RAPTOR_MODEL_ID;
        let Some(parts) = self.static_model_cache.get(&mesh_cache_key).cloned() else {
            return false;
        };
        let Some(part) = parts.first().copied() else {
            return false;
        };

        if let Some(mc) = self.world.get_mut::<MeshComponent>(id) {
            mc.mesh_idx = part.mesh_idx;
            mc.tex_idx = part.tex_idx;
        } else {
            self.world.insert(
                id,
                MeshComponent {
                    mesh_idx: part.mesh_idx,
                    tex_idx: part.tex_idx,
                },
            );
        }
        if !is_play_character {
            // El AABB cacheado ya cubre todas las piezas: un `MeshLocalAabb` de
            // una carga directa anterior tendría prioridad en el picking.
            self.world.remove_component::<MeshLocalAabb>(id);
            self.set_static_model_parts(id, &parts);
        }

        if is_play_character {
            if self
                .install_play_character_visual_from_path(id, path)
                .is_err()
            {
                return false;
            }
            if self.restoring_save_manifest {
                return true;
            }
            if self.should_apply_play_character_mesh_collision(id, path) {
                self.apply_play_character_model_placement_after_load(id, path, part.local_bounds);
                self.sync_play_character_body_rotation_after_mesh_assign();
            }
            if self.should_apply_play_character_mesh_collision(id, path) {
                self.finish_play_character_model_replace(id, path);
            }
            self.emit_entity_model_replaced_for_play_character(id, &library_path);
            if !is_demo_raptor {
                log::info!("Modelo reemplazado desde caché en entidad {id}: {mesh_cache_key}");
            }
            return true;
        }

        self.register_or_update_visual_model_meta(id, &library_path, false);
        self.try_bind_model_animations_with_gltf(id, &cache_key, None);
        self.reconcile_entity_physics_after_model_replace(id);
        let (position, rotation, scale) = match self.world.get::<Transform>(id) {
            Some(t) => (
                Some(t.position.to_array()),
                Some([t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w]),
                Some(t.scale.to_array()),
            ),
            None => (None, None, None),
        };
        send_event(&EngineEvent::EntityModelReplaced {
            id,
            path: library_path.clone(),
            position,
            rotation,
            scale,
        });
        if !is_demo_raptor {
            log::info!("Modelo reemplazado desde caché en entidad {id}: {mesh_cache_key}");
        }
        true
    }

    pub fn replace_entity_model_inner(
        &mut self,
        id: EntityId,
        path: &str,
        gltf_file: Option<std::sync::Arc<model_asset::GltfFile>>,
        is_play_character: bool,
        normalize: Option<f32>,
    ) {
        let path_buf = Path::new(path);
        let loaded = match (gltf_file.as_deref(), normalize) {
            (Some(file), Some(extent)) => {
                match mesh_3d::load_gltf_preview_from_file(&self.vulkan, file, extent) {
                    Ok(parts) => parts,
                    Err(e) => {
                        send_event(&EngineEvent::Error { message: e });
                        return;
                    }
                }
            }
            _ => match mesh_3d::load_model_file(&self.vulkan, path_buf, normalize) {
                Ok(parts) => parts,
                Err(e) => {
                    send_event(&EngineEvent::Error { message: e });
                    return;
                }
            },
        };

        if loaded.is_empty() {
            send_event(&EngineEvent::Error {
                message: "El archivo no contiene mallas".to_string(),
            });
            return;
        }

        let mut first_forward = glam::Vec2::NEG_Y;
        let mut first_bounds = ([0.0f32; 3], [0.0f32; 3]);
        let mut union_bounds: Option<([f32; 3], [f32; 3])> = None;
        let mut uploaded_parts: Vec<StaticModelPart> = Vec::with_capacity(loaded.len());
        for (index, part) in loaded.into_iter().enumerate() {
            if index == 0 {
                first_forward = part.forward_xz;
                first_bounds = part.local_bounds;
            }
            let (min, max) = part.local_bounds;
            union_bounds = Some(match union_bounds {
                Some((umin, umax)) => (
                    [
                        umin[0].min(min[0]),
                        umin[1].min(min[1]),
                        umin[2].min(min[2]),
                    ],
                    [
                        umax[0].max(max[0]),
                        umax[1].max(max[1]),
                        umax[2].max(max[2]),
                    ],
                ),
                None => (min, max),
            });
            let mesh_idx = self.meshes.len();
            let tex_idx = self.tex_layers.len();
            self.meshes.push(part.mesh);
            // Misma puerta que el resto de texturas: tier global y array 4K.
            self.pack_texture_layer(None, &part.rgba, part.width, part.height);
            uploaded_parts.push(StaticModelPart {
                mesh_idx,
                tex_idx,
                mr_tex_idx: usize::MAX,
                ao_tex_idx: usize::MAX,
                emissive_tex_idx: usize::MAX,
                normal_tex_idx: usize::MAX,
                roughness: -1.0,
                metallic: 0.0,
                ior: 0.0,
                base_color_factor: [1.0, 1.0, 1.0, 1.0],
                emissive_factor: [0.0, 0.0, 0.0],
                normal_scale: 1.0,
                alpha_mode: 0,
                alpha_cutoff: 0.5,
            });
        }
        let Some(first_part) = uploaded_parts.first().copied() else {
            return;
        };

        if let Some(mc) = self.world.get_mut::<MeshComponent>(id) {
            mc.mesh_idx = first_part.mesh_idx;
            mc.tex_idx = first_part.tex_idx;
        } else {
            self.world.insert(
                id,
                MeshComponent {
                    mesh_idx: first_part.mesh_idx,
                    tex_idx: first_part.tex_idx,
                },
            );
        }
        if !is_play_character {
            if uploaded_parts.len() > 1 {
                self.world.insert(
                    id,
                    StaticModelParts {
                        parts: uploaded_parts,
                    },
                );
            } else {
                self.world.remove_component::<StaticModelParts>(id);
            }
            if let Some((min, max)) = union_bounds {
                self.world.insert(
                    id,
                    MeshLocalAabb {
                        min: glam::Vec3::from_array(min),
                        max: glam::Vec3::from_array(max),
                    },
                );
            }
        }
        let first_forward_xz = first_forward;
        let first_local_bounds = first_bounds;

        if is_play_character {
            self.register_or_update_visual_model_meta(id, path, true);
            self.play_character_mesh_forward_xz = first_forward_xz;
            if is_fbx_model_path(path)
                && let Some(skin_fwd) =
                    crate::engine3d::config_3d::model_asset_fbx::fbx_skinned_play_forward_xz(
                        Path::new(path),
                        PLAY_CHARACTER_BODY_HEIGHT,
                    )
            {
                self.play_character_mesh_forward_xz = skin_fwd;
            }
            self.physics.remove_entity_body(id);
        } else {
            self.register_or_update_visual_model_meta(id, path, false);
        }

        if is_play_character && self.restoring_save_manifest {
            self.play_character_mesh_extents = Some(
                crate::engine3d::config_3d::character_anchor::PlayCharacterMeshExtents::from_local_bounds(
                    first_local_bounds.0,
                    first_local_bounds.1,
                ),
            );
            self.model_assets.remove(
                &crate::engine3d::config_3d::static_model_cache::model_asset_cache_key(
                    &self.model_cache_key(path),
                    Some(PLAY_CHARACTER_BODY_HEIGHT),
                ),
            );
            self.model_assets.remove(&self.model_cache_key(path));
            self.try_bind_model_animations_with_gltf(id, path, gltf_file.as_deref());
            if let Some(asset) = self.get_model_asset_for_entity(path, id) {
                if is_fbx_model_path(path) {
                    self.play_character_mesh_forward_xz =
                        model_asset::resolve_fbx_play_character_forward_xz(&asset);
                } else if is_gltf_model_path(path) {
                    self.play_character_mesh_forward_xz =
                        model_asset::resolve_gltf_play_character_forward_xz(&asset);
                }
            }
            let asset_key = self.model_path_key(path);
            let play_key = crate::engine3d::config_3d::static_model_cache::play_character_cache_key(
                &asset_key,
            );
            if let std::collections::hash_map::Entry::Vacant(e) =
                self.static_model_cache.entry(play_key)
            {
                e.insert(vec![
                    crate::engine3d::config_3d::static_model_cache::CachedStaticModelPart {
                        mesh_idx: first_part.mesh_idx,
                        tex_idx: first_part.tex_idx,
                        mr_tex_idx: usize::MAX,
                        ao_tex_idx: usize::MAX,
                        emissive_tex_idx: usize::MAX,
                        normal_tex_idx: usize::MAX,
                        local_bounds: first_local_bounds,
                        forward_xz: first_forward_xz,
                        roughness: -1.0,
                        metallic: 0.0,
                        ior: 0.0,
                        base_color_factor: [1.0, 1.0, 1.0, 1.0],
                        emissive_factor: [0.0, 0.0, 0.0],
                        normal_scale: first_part.normal_scale,
                        alpha_mode: first_part.alpha_mode,
                        alpha_cutoff: first_part.alpha_cutoff,
                    },
                ]);
            }
            let (position, rotation, scale) = match self.world.get::<Transform>(id) {
                Some(t) => (
                    Some(self.play_character_feet_position().to_array()),
                    Some([t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w]),
                    Some(t.scale.to_array()),
                ),
                None => (None, None, None),
            };
            send_event(&EngineEvent::EntityModelReplaced {
                id,
                path: path.to_string(),
                position,
                rotation,
                scale,
            });
            return;
        }

        if self.should_apply_play_character_mesh_collision(id, path) {
            self.apply_play_character_model_placement_after_load(id, path, first_local_bounds);
            self.sync_play_character_body_rotation_after_mesh_assign();
        } else if !is_play_character {
            self.reconcile_entity_physics_after_model_replace(id);
        }

        let (position, rotation, scale) = match self.world.get::<Transform>(id) {
            Some(t) => (
                Some(if is_play_character {
                    self.play_character_feet_position().to_array()
                } else {
                    t.position.to_array()
                }),
                Some([t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w]),
                Some(t.scale.to_array()),
            ),
            None => (None, None, None),
        };

        // Forzar recarga del asset (orientación/normalize pueden cambiar entre versiones del motor).
        if is_play_character {
            self.model_assets.remove(
                &crate::engine3d::config_3d::static_model_cache::model_asset_cache_key(
                    &self.model_cache_key(path),
                    Some(PLAY_CHARACTER_BODY_HEIGHT),
                ),
            );
        }
        self.model_assets.remove(&self.model_cache_key(path));
        self.try_bind_model_animations_with_gltf(id, path, gltf_file.as_deref());

        if is_play_character {
            if let Some(asset) = self.get_model_asset_for_entity(path, id) {
                if is_fbx_model_path(path) {
                    self.play_character_mesh_forward_xz =
                        model_asset::resolve_fbx_play_character_forward_xz(&asset);
                } else if is_gltf_model_path(path) {
                    self.play_character_mesh_forward_xz =
                        model_asset::resolve_gltf_play_character_forward_xz(&asset);
                }
            }
            self.sync_play_character_body_rotation_after_mesh_assign();
        }
        if self.should_apply_play_character_mesh_collision(id, path) {
            self.finish_play_character_model_replace(id, path);
        } else if !is_play_character {
            self.reconcile_entity_physics_after_model_replace(id);
        }

        if is_play_character {
            let asset_key = self.model_path_key(path);
            let play_key = crate::engine3d::config_3d::static_model_cache::play_character_cache_key(
                &asset_key,
            );
            if let std::collections::hash_map::Entry::Vacant(e) =
                self.static_model_cache.entry(play_key)
            {
                e.insert(vec![
                    crate::engine3d::config_3d::static_model_cache::CachedStaticModelPart {
                        mesh_idx: first_part.mesh_idx,
                        tex_idx: first_part.tex_idx,
                        mr_tex_idx: usize::MAX,
                        ao_tex_idx: usize::MAX,
                        emissive_tex_idx: usize::MAX,
                        normal_tex_idx: usize::MAX,
                        local_bounds: first_local_bounds,
                        forward_xz: first_forward_xz,
                        roughness: -1.0,
                        metallic: 0.0,
                        ior: 0.0,
                        base_color_factor: [1.0, 1.0, 1.0, 1.0],
                        emissive_factor: [0.0, 0.0, 0.0],
                        normal_scale: first_part.normal_scale,
                        alpha_mode: first_part.alpha_mode,
                        alpha_cutoff: first_part.alpha_cutoff,
                    },
                ]);
            }
        }

        send_event(&EngineEvent::EntityModelReplaced {
            id,
            path: path.to_string(),
            position,
            rotation,
            scale,
        });
    }

    pub fn ray_intersects_aabb(
        origin: GlamVec3,
        dir: GlamVec3,
        center: GlamVec3,
        half: GlamVec3,
    ) -> Option<f32> {
        glam_aabb_ray_hit(origin, dir, center, half)
    }
}

/// Ray/AABB de picking con parry3d (re-exportado por rapier3d).
/// `solid = false` conserva la semántica anterior: si el origen está dentro
/// de la caja se devuelve el tiempo de salida en vez del de entrada.
fn glam_aabb_ray_hit(
    origin: GlamVec3,
    dir: GlamVec3,
    center: GlamVec3,
    half: GlamVec3,
) -> Option<f32> {
    use rapier3d::parry::bounding_volume::Aabb;
    use rapier3d::parry::query::{Ray, RayCast};

    let aabb = Aabb::new(center - half, center + half);
    let ray = Ray::new(origin, dir);
    aabb.cast_local_ray(&ray, f32::MAX, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ray_intersects_aabb_devuelve_el_mismo_toi_que_antes() {
        let toi = State::ray_intersects_aabb(
            glam::Vec3::new(-5.0, 0.0, 0.0),
            glam::Vec3::X,
            glam::Vec3::ZERO,
            glam::Vec3::ONE,
        );
        assert_eq!(toi, Some(4.0));
    }

    #[test]
    fn origen_dentro_de_la_caja_devuelve_la_salida() {
        let toi = State::ray_intersects_aabb(
            glam::Vec3::ZERO,
            glam::Vec3::X,
            glam::Vec3::ZERO,
            glam::Vec3::ONE,
        );
        assert_eq!(toi, Some(1.0));
    }

    #[test]
    fn rayo_paralelo_fuera_de_la_caja_no_hay_hit() {
        let toi = State::ray_intersects_aabb(
            glam::Vec3::new(0.0, 5.0, 0.0),
            glam::Vec3::X,
            glam::Vec3::ZERO,
            glam::Vec3::ONE,
        );
        assert_eq!(toi, None);
    }

    #[test]
    fn bounds_are_resolved_once_per_model() {
        let mut memo = ModelBoundsMemo::default();
        let tree = Some(([0.0; 3], [1.0; 3]));
        assert_eq!(memo.resolve("tree.glb", || tree), tree);
        assert_eq!(memo.resolve("tree.glb", || panic!("resolved twice")), tree);
        assert_eq!(memo.resolve("rock.glb", || None), None);
        assert_eq!(memo.resolve("rock.glb", || panic!("resolved twice")), None);
    }

    fn cull_bounds(transform: &Transform, bounds: LocalBounds) -> (GlamVec3, GlamVec3) {
        let scaled_half = GlamVec3::from_array(physics_half_extents_for_model(
            transform.scale.abs().to_array(),
            bounds,
        ));
        rotated_world_aabb(transform, bounds, scaled_half)
    }

    fn assert_box_contains_all_corners(
        transform: &Transform,
        bounds: ([f32; 3], [f32; 3]),
        center: GlamVec3,
        half: GlamVec3,
    ) {
        let (min, max) = bounds;
        for x in [min[0], max[0]] {
            for y in [min[1], max[1]] {
                for z in [min[2], max[2]] {
                    let p = transform.position
                        + transform.rotation * (transform.scale * glam::Vec3::new(x, y, z));
                    let d = (p - center).abs();
                    assert!(
                        d.x <= half.x + 1e-4 && d.y <= half.y + 1e-4 && d.z <= half.z + 1e-4,
                        "corner {p:?} outside {center:?} ± {half:?} (d={d:?})"
                    );
                }
            }
        }
    }

    #[test]
    fn long_box_cull_half_follows_rotation() {
        let bounds = ([-5.0, -0.5, -0.5], [5.0, 0.5, 0.5]);
        let transform = Transform {
            position: GlamVec3::new(1.0, 2.0, 3.0),
            rotation: glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            scale: GlamVec3::ONE,
        };
        let (center, half) = cull_bounds(&transform, Some(bounds));
        assert!((center - transform.position).length() < 1e-4, "{center:?}");
        assert!((half.x - 0.5).abs() < 1e-4, "{half:?}");
        assert!((half.y - 0.5).abs() < 1e-4, "{half:?}");
        assert!((half.z - 5.0).abs() < 1e-4, "{half:?}");
        assert_box_contains_all_corners(&transform, bounds, center, half);

        let transform = Transform {
            position: GlamVec3::new(1.0, 2.0, 3.0),
            rotation: glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_4),
            scale: GlamVec3::ONE,
        };
        let (center, half) = cull_bounds(&transform, Some(bounds));
        let expected = (5.0 + 0.5) * std::f32::consts::FRAC_1_SQRT_2;
        assert!((half.x - expected).abs() < 1e-4, "{half:?}");
        assert!((half.y - 0.5).abs() < 1e-4, "{half:?}");
        assert!((half.z - expected).abs() < 1e-4, "{half:?}");
        assert_box_contains_all_corners(&transform, bounds, center, half);
    }

    #[test]
    fn cull_bounds_rotate_local_center_and_mirror_extents() {
        let bounds = ([1.0, 0.0, 0.0], [3.0, 2.0, 2.0]);
        let transform = Transform {
            position: GlamVec3::new(10.0, -1.0, 4.0),
            rotation: glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            scale: GlamVec3::new(-2.0, 1.0, 1.0),
        };
        let scaled_half = GlamVec3::from_array(physics_half_extents_for_model(
            transform.scale.abs().to_array(),
            Some(bounds),
        ));
        // LOD half stays the unrotated scaled half.
        assert!((scaled_half - GlamVec3::new(2.0, 1.0, 1.0)).length() < 1e-5);
        let (center, half) = rotated_world_aabb(&transform, Some(bounds), scaled_half);
        // Signed scale keeps the mirrored local center: R_y(90°) * (-4, 1, 1) = (1, 1, 4).
        let expected_center = transform.position + GlamVec3::new(1.0, 1.0, 4.0);
        assert!((center - expected_center).length() < 1e-4, "{center:?}");
        assert!(
            (half - GlamVec3::new(1.0, 1.0, 2.0)).length() < 1e-4,
            "{half:?}"
        );
        assert_box_contains_all_corners(&transform, bounds, center, half);
    }
}
