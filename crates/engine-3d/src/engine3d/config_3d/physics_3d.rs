// ── Física 3D — integración con Rapier3D ─────────────────────────────────────

use std::collections::{HashMap, HashSet};

use glam::Vec3;
use rapier3d::na::Unit;
use rapier3d::parry::query::ShapeCastOptions;
use rapier3d::prelude::*;

use rai_engine_core::DEFAULT_GRAVITY_MAGNITUDE;

use crate::engine3d::config_3d::WorldBounds3D;
use crate::engine3d::ecs::{EntityId, Transform, World};

mod buried;
#[cfg(test)]
mod seam_tests;
mod snapshot;
mod static_solids;
pub use snapshot::EntityBodySnapshot;
pub use static_solids::{SolidStamp, StaticSolids};

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct RigidBodyComponent {
    pub handle: RigidBodyHandle,
}

/// Gap between the real capsule and the one that is shape cast.
const CONTACT_SKIN: f32 = 0.01;

pub struct PhysicsWorld {
    gravity: Vector,
    integration_params: IntegrationParameters,
    physics_pipeline: PhysicsPipeline,
    island_manager: IslandManager,
    broad_phase: DefaultBroadPhase,
    narrow_phase: NarrowPhase,
    bodies: RigidBodySet,
    colliders: ColliderSet,
    impulse_joints: ImpulseJointSet,
    multibody_joints: MultibodyJointSet,
    ccd_solver: CCDSolver,
    entity_bodies: HashMap<EntityId, RigidBodyHandle>,
    entity_body_types: HashMap<EntityId, String>,
    entity_colliders: HashMap<EntityId, ColliderHandle>,
    world_bounds_colliders: Vec<ColliderHandle>,
    /// Semiespacio infinito del suelo checker. No va ligado a la entidad.
    ground_collider: Option<ColliderHandle>,
}

impl Default for PhysicsWorld {
    fn default() -> Self {
        Self {
            gravity: Vector::new(0.0, -DEFAULT_GRAVITY_MAGNITUDE, 0.0),
            integration_params: IntegrationParameters::default(),
            physics_pipeline: PhysicsPipeline::new(),
            island_manager: IslandManager::new(),
            broad_phase: DefaultBroadPhase::new(),
            narrow_phase: NarrowPhase::new(),
            bodies: RigidBodySet::new(),
            colliders: ColliderSet::new(),
            impulse_joints: ImpulseJointSet::new(),
            multibody_joints: MultibodyJointSet::new(),
            ccd_solver: CCDSolver::new(),
            entity_bodies: HashMap::new(),
            entity_body_types: HashMap::new(),
            entity_colliders: HashMap::new(),
            world_bounds_colliders: Vec::new(),
            ground_collider: None,
        }
    }
}

/// Centro del collider cuando `transform.position` está en los pies (mallas FBX con pivote en suelo).
pub fn physics_center_from_feet_position(feet: [f32; 3], half: [f32; 3]) -> [f32; 3] {
    [feet[0], feet[1] + half[1], feet[2]]
}

impl PhysicsWorld {
    pub fn new() -> Self {
        Self::default()
    }

    fn query_pipeline<'a>(&'a self, filter: QueryFilter<'a>) -> QueryPipeline<'a> {
        self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            filter,
        )
    }

    pub fn body_count(&self) -> u32 {
        self.bodies.len() as u32
    }

    /// Gravedad positiva hacia abajo (m/s²), p. ej. 9.81 en la Tierra.
    pub fn gravity_magnitude(&self) -> f32 {
        self.gravity.y.abs()
    }

    pub fn set_gravity(&mut self, gravity_y: f32) {
        self.gravity = Vector::new(0.0, gravity_y, 0.0);
    }

    pub fn add_dynamic_sphere(
        &mut self,
        position: [f32; 3],
        radius: f32,
    ) -> (RigidBodyHandle, ColliderHandle) {
        // CCD: a alta velocidad el cuerpo no debe atravesar muros finos.
        let body = RigidBodyBuilder::dynamic()
            .translation(Vector::new(position[0], position[1], position[2]))
            .ccd_enabled(true)
            .linear_damping(0.12)
            .angular_damping(0.18)
            .build();
        let handle = self.bodies.insert(body);
        let collider = ColliderBuilder::ball(radius.max(0.01))
            .restitution(0.5)
            .build();
        let collider_handle = self
            .colliders
            .insert_with_parent(collider, handle, &mut self.bodies);
        (handle, collider_handle)
    }

    pub fn add_static_sphere(
        &mut self,
        position: [f32; 3],
        radius: f32,
    ) -> (RigidBodyHandle, ColliderHandle) {
        let body = RigidBodyBuilder::fixed()
            .translation(Vector::new(position[0], position[1], position[2]))
            .build();
        let handle = self.bodies.insert(body);
        let collider = ColliderBuilder::ball(radius.max(0.01)).build();
        let collider_handle = self
            .colliders
            .insert_with_parent(collider, handle, &mut self.bodies);
        (handle, collider_handle)
    }

    pub fn add_kinematic_sphere(
        &mut self,
        position: [f32; 3],
        radius: f32,
    ) -> (RigidBodyHandle, ColliderHandle) {
        let body = RigidBodyBuilder::kinematic_position_based()
            .translation(Vector::new(position[0], position[1], position[2]))
            .build();
        let handle = self.bodies.insert(body);
        let collider = ColliderBuilder::ball(radius.max(0.01)).build();
        let collider_handle = self
            .colliders
            .insert_with_parent(collider, handle, &mut self.bodies);
        (handle, collider_handle)
    }

    fn entity_dynamic_velocity(&self, entity: EntityId) -> Option<(Vector, Vector)> {
        let handle = *self.entity_bodies.get(&entity)?;
        let body = self.bodies.get(handle)?;
        body.is_dynamic().then(|| (body.linvel(), body.angvel()))
    }

    fn restore_dynamic_velocity(
        &mut self,
        handle: RigidBodyHandle,
        velocity: Option<(Vector, Vector)>,
    ) {
        let Some((linvel, angvel)) = velocity else {
            return;
        };
        let Some(body) = self.bodies.get_mut(handle) else {
            return;
        };
        if body.is_dynamic() {
            body.set_linvel(linvel, false);
            body.set_angvel(angvel, false);
        }
    }

    pub fn set_entity_sphere_physics(
        &mut self,
        entity: EntityId,
        enabled: bool,
        body_type: &str,
        position: [f32; 3],
        radius: f32,
    ) {
        let velocity = self.entity_dynamic_velocity(entity);
        if let Some(handle) = self.entity_bodies.remove(&entity) {
            self.entity_body_types.remove(&entity);
            self.entity_colliders.remove(&entity);
            self.remove_body(handle);
        }
        if !enabled {
            return;
        }

        let radius = radius.max(0.01);
        let (handle, collider_handle) = match body_type {
            "static" => self.add_static_sphere(position, radius),
            "kinematic" => self.add_kinematic_sphere(position, radius),
            _ => self.add_dynamic_sphere(position, radius),
        };
        self.restore_dynamic_velocity(handle, velocity);
        self.entity_bodies.insert(entity, handle);
        self.entity_colliders.insert(entity, collider_handle);
        self.entity_body_types.insert(entity, body_type.to_string());
    }

    #[allow(dead_code)]
    pub fn add_dynamic_sphere_legacy(
        &mut self,
        position: [f32; 3],
        radius: f32,
    ) -> RigidBodyHandle {
        self.add_dynamic_sphere(position, radius).0
    }

    pub fn add_static_ground(&mut self) -> ColliderHandle {
        self.remove_static_ground();
        let normal = Unit::new_unchecked(Vector::Y);
        let collider = ColliderBuilder::halfspace(normal).build();
        let handle = self.colliders.insert(collider);
        self.ground_collider = Some(handle);
        handle
    }

    /// Quita el semiespacio del suelo checker. Los muros del límite del mundo se quedan.
    pub fn remove_static_ground(&mut self) {
        let Some(handle) = self.ground_collider.take() else {
            return;
        };
        self.colliders
            .remove(handle, &mut self.island_manager, &mut self.bodies, true);
    }

    pub fn add_static_oriented_box(
        &mut self,
        position: [f32; 3],
        rotation: Rotation,
        half_extents: [f32; 3],
    ) -> (RigidBodyHandle, ColliderHandle) {
        let pose = pose_from_parts(position, rotation);
        let body = RigidBodyBuilder::fixed().pose(pose).build();
        let handle = self.bodies.insert(body);
        let collider =
            ColliderBuilder::cuboid(half_extents[0], half_extents[1], half_extents[2]).build();
        let collider_handle = self
            .colliders
            .insert_with_parent(collider, handle, &mut self.bodies);
        (handle, collider_handle)
    }

    /// Malla estática de un chunk de terreno. Los vértices van en el espacio local
    /// del chunk; `position` es el origen en el mundo (el mismo del `Transform`).
    pub fn set_entity_static_trimesh(
        &mut self,
        entity: EntityId,
        position: [f32; 3],
        vertices: Vec<Vector>,
        indices: Vec<[u32; 3]>,
    ) {
        self.set_entity_static_trimesh_oriented(
            entity,
            position,
            glam::Quat::IDENTITY,
            vertices,
            indices,
        );
    }

    /// Static trimesh with the full transform pose of the entity.
    pub fn set_entity_static_trimesh_oriented(
        &mut self,
        entity: EntityId,
        position: [f32; 3],
        rotation: glam::Quat,
        vertices: Vec<Vector>,
        indices: Vec<[u32; 3]>,
    ) {
        self.remove_entity_body(entity);
        if vertices.len() < 3 || indices.is_empty() {
            return;
        }
        let collider = match ColliderBuilder::trimesh_with_flags(
            vertices,
            indices,
            TriMeshFlags::FIX_INTERNAL_EDGES,
        ) {
            Ok(collider) => collider,
            Err(error) => {
                log::warn!("[worldgen] la malla del chunk no sirvió de colisión: {error}");
                return;
            }
        };
        let body = RigidBodyBuilder::fixed()
            .pose(pose_from_parts(position, glam_quat_to_rotation(rotation)))
            .build();
        let handle = self.bodies.insert(body);
        let collider_handle = self
            .colliders
            .insert_with_parent(collider, handle, &mut self.bodies);
        self.entity_bodies.insert(entity, handle);
        self.entity_colliders.insert(entity, collider_handle);
        self.entity_body_types.insert(entity, "static".to_string());
    }

    /// Collider built from rounded figure mesh: static bodies use the exact
    /// triangle mesh, dynamic/kinematic bodies use its convex hull.
    pub fn set_entity_mesh_collider(
        &mut self,
        entity: EntityId,
        body_type: &str,
        position: [f32; 3],
        rotation: glam::Quat,
        vertices: Vec<Vector>,
        indices: Vec<[u32; 3]>,
        convex_points: Vec<Vector>,
    ) -> bool {
        if vertices.len() < 3 || indices.is_empty() {
            return false;
        }
        let velocity = self.entity_dynamic_velocity(entity);
        let rot = glam_quat_to_rotation(rotation);
        let pose = pose_from_parts(position, rot);
        let (handle, collider_handle) = match body_type {
            "static" => {
                let Ok(collider) = ColliderBuilder::trimesh_with_flags(
                    vertices,
                    indices,
                    TriMeshFlags::FIX_INTERNAL_EDGES,
                ) else {
                    return false;
                };
                let body = RigidBodyBuilder::fixed().pose(pose).build();
                let handle = self.bodies.insert(body);
                let collider_handle =
                    self.colliders
                        .insert_with_parent(collider, handle, &mut self.bodies);
                (handle, collider_handle)
            }
            "kinematic" => {
                let Some(collider) = ColliderBuilder::convex_hull(&convex_points) else {
                    return false;
                };
                let body = RigidBodyBuilder::kinematic_position_based()
                    .pose(pose)
                    .build();
                let handle = self.bodies.insert(body);
                let collider_handle =
                    self.colliders
                        .insert_with_parent(collider, handle, &mut self.bodies);
                (handle, collider_handle)
            }
            _ => {
                let Some(collider) = ColliderBuilder::convex_hull(&convex_points)
                    .map(|collider| collider.restitution(0.3))
                else {
                    return false;
                };
                let body = RigidBodyBuilder::dynamic()
                    .pose(pose)
                    .ccd_enabled(true)
                    .build();
                let handle = self.bodies.insert(body);
                let collider_handle =
                    self.colliders
                        .insert_with_parent(collider, handle, &mut self.bodies);
                (handle, collider_handle)
            }
        };
        if let Some(handle) = self.entity_bodies.remove(&entity) {
            self.entity_body_types.remove(&entity);
            self.entity_colliders.remove(&entity);
            self.remove_body(handle);
        }
        self.restore_dynamic_velocity(handle, velocity);
        self.entity_bodies.insert(entity, handle);
        self.entity_colliders.insert(entity, collider_handle);
        self.entity_body_types.insert(entity, body_type.to_string());
        true
    }

    /// Caja con la pose completa del transform (posición, rotación, escala).
    pub fn set_entity_physics(
        &mut self,
        entity: EntityId,
        enabled: bool,
        body_type: &str,
        position: [f32; 3],
        rotation: glam::Quat,
        half_ext: [f32; 3],
    ) {
        self.set_entity_physics_oriented(entity, enabled, body_type, position, rotation, half_ext);
    }

    /// Caja con rotación (cualquier collider de entidad y muros invisibles).
    pub fn set_entity_physics_oriented(
        &mut self,
        entity: EntityId,
        enabled: bool,
        body_type: &str,
        position: [f32; 3],
        rotation: glam::Quat,
        half_ext: [f32; 3],
    ) {
        let velocity = self.entity_dynamic_velocity(entity);
        if let Some(handle) = self.entity_bodies.remove(&entity) {
            self.entity_body_types.remove(&entity);
            self.entity_colliders.remove(&entity);
            self.remove_body(handle);
        }
        if !enabled {
            return;
        }

        let half = [
            half_ext[0].max(0.01),
            half_ext[1].max(0.01),
            half_ext[2].max(0.01),
        ];
        let rot = glam_quat_to_rotation(rotation);
        let pose = |pos: [f32; 3]| pose_from_parts(pos, rot);
        let (handle, collider_handle) = match body_type {
            "static" => self.add_static_oriented_box(position, rot, half),
            "kinematic" => {
                let body = RigidBodyBuilder::kinematic_position_based()
                    .pose(pose(position))
                    .build();
                let handle = self.bodies.insert(body);
                let collider = ColliderBuilder::cuboid(half[0], half[1], half[2]).build();
                let collider_handle =
                    self.colliders
                        .insert_with_parent(collider, handle, &mut self.bodies);
                (handle, collider_handle)
            }
            _ => {
                // CCD: a alta velocidad el cuerpo no debe atravesar muros finos.
                let body = RigidBodyBuilder::dynamic()
                    .pose(pose(position))
                    .ccd_enabled(true)
                    .build();
                let handle = self.bodies.insert(body);
                let collider = ColliderBuilder::cuboid(half[0], half[1], half[2])
                    .restitution(0.3)
                    .build();
                let collider_handle =
                    self.colliders
                        .insert_with_parent(collider, handle, &mut self.bodies);
                (handle, collider_handle)
            }
        };
        self.restore_dynamic_velocity(handle, velocity);
        self.entity_bodies.insert(entity, handle);
        self.entity_colliders.insert(entity, collider_handle);
        self.entity_body_types.insert(entity, body_type.to_string());
    }

    pub fn remove_entity_body(&mut self, entity: EntityId) {
        if let Some(handle) = self.entity_bodies.remove(&entity) {
            self.entity_body_types.remove(&entity);
            self.entity_colliders.remove(&entity);
            self.remove_body(handle);
        }
    }

    /// Moves the body of an entity, keeping its shape; queries see it at once.
    pub fn translate_entity_body(&mut self, entity: EntityId, delta: Vec3) {
        let Some(body) = self
            .entity_bodies
            .get(&entity)
            .and_then(|&handle| self.bodies.get_mut(handle))
        else {
            return;
        };
        let position = body.translation() + Vector::new(delta.x, delta.y, delta.z);
        body.set_translation(position, true);
        self.bodies
            .propagate_modified_body_positions_to_colliders(&mut self.colliders);
    }

    /// Moves/rotates the existing body without rebuilding its collider. Keeps
    /// the collider shape, handles and dynamic velocities.
    pub fn set_entity_body_pose(
        &mut self,
        entity: EntityId,
        position: [f32; 3],
        rotation: glam::Quat,
    ) -> bool {
        let Some(&handle) = self.entity_bodies.get(&entity) else {
            return false;
        };
        let Some(body) = self.bodies.get_mut(handle) else {
            return false;
        };
        body.set_position(
            pose_from_parts(position, glam_quat_to_rotation(rotation)),
            true,
        );
        self.bodies
            .propagate_modified_body_positions_to_colliders(&mut self.colliders);
        true
    }

    pub fn has_physics(&self, entity: EntityId) -> bool {
        self.entity_bodies.contains_key(&entity)
    }

    pub fn get_body_type(&self, entity: EntityId) -> &str {
        self.entity_body_types
            .get(&entity)
            .map(|s| s.as_str())
            .unwrap_or("")
    }

    #[allow(dead_code)]
    pub fn body_mut(&mut self, handle: RigidBodyHandle) -> Option<&mut RigidBody> {
        self.bodies.get_mut(handle)
    }

    /// Recrea el cuerpo/collider según el transform actual (editor: mover, girar y escalar).
    pub fn sync_entity_physics_from_transform(
        &mut self,
        entity: EntityId,
        position: [f32; 3],
        rotation: glam::Quat,
        half_extents: [f32; 3],
    ) {
        if !self.entity_bodies.contains_key(&entity) {
            return;
        }
        let body_type = self
            .entity_body_types
            .get(&entity)
            .cloned()
            .unwrap_or_else(|| "static".to_string());
        self.set_entity_physics(entity, true, &body_type, position, rotation, half_extents);
    }

    pub fn remove_body(&mut self, handle: RigidBodyHandle) {
        self.bodies.remove(
            handle,
            &mut self.island_manager,
            &mut self.colliders,
            &mut self.impulse_joints,
            &mut self.multibody_joints,
            true,
        );
    }

    fn clear_collider_handles(&mut self, handles: Vec<ColliderHandle>) {
        for handle in handles {
            self.colliders
                .remove(handle, &mut self.island_manager, &mut self.bodies, true);
        }
    }

    pub fn collider_handle_for_entity(&self, entity: EntityId) -> Option<ColliderHandle> {
        self.entity_colliders.get(&entity).copied()
    }

    pub fn entity_collider_entries(&self) -> impl Iterator<Item = (EntityId, ColliderHandle)> + '_ {
        self.entity_colliders.iter().map(|(&id, &h)| (id, h))
    }

    /// AABB mundial del collider Rapier (wireframe de debug en editor).
    pub fn collider_world_aabb(&self, handle: ColliderHandle) -> Option<(glam::Vec3, glam::Vec3)> {
        let collider = self.colliders.get(handle)?;
        let aabb = collider.compute_aabb();
        let c = aabb.center();
        let h = aabb.half_extents();
        Some((
            glam::Vec3::new(c.x, c.y, c.z),
            glam::Vec3::new(h.x.max(0.01), h.y.max(0.01), h.z.max(0.01)),
        ))
    }

    /// El jugador FP usa shape-cast (no cuerpo Rapier): empuja dinámicos al contactar.
    fn apply_character_push_to_dynamic_hit(&mut self, hit_handle: ColliderHandle, movement: Vec3) {
        let body_handle = self
            .colliders
            .get(hit_handle)
            .and_then(|collider| collider.parent());
        let Some(body_handle) = body_handle else {
            return;
        };
        let Some(body) = self.bodies.get_mut(body_handle) else {
            return;
        };
        if !body.is_dynamic() {
            return;
        }
        let horizontal = Vec3::new(movement.x, 0.0, movement.z);
        let speed = horizontal.length();
        if speed <= 1e-4 {
            return;
        }
        let dir = horizontal / speed;
        let mass = body.mass().max(0.05);
        let impulse_strength = (speed * mass * 10.0).clamp(0.5, 140.0);
        body.apply_impulse(
            Vector::new(dir.x * impulse_strength, 0.0, dir.z * impulse_strength),
            true,
        );
        body.wake_up(true);
    }

    /// Distancia al primer obstáculo a lo largo de un rayo (ignora colliders en `exclude_colliders`).
    pub fn raycast_first_hit_distance(
        &self,
        from: Vec3,
        direction: Vec3,
        max_dist: f32,
        exclude_colliders: &[ColliderHandle],
    ) -> Option<f32> {
        self.raycast_first_hit(from, direction, max_dist, exclude_colliders)
            .map(|(toi, _, _)| toi)
    }

    /// Primer hit de rayo: (toi, collider, normal mundo).
    pub fn raycast_first_hit(
        &self,
        from: Vec3,
        direction: Vec3,
        max_dist: f32,
        exclude_colliders: &[ColliderHandle],
    ) -> Option<(f32, ColliderHandle, Vec3)> {
        if max_dist <= 1e-6 {
            return None;
        }
        let dir = direction.normalize_or_zero();
        if dir.length_squared() < 1e-8 {
            return None;
        }
        let excluded: HashSet<ColliderHandle> = exclude_colliders.iter().copied().collect();
        let filter = if excluded.is_empty() {
            QueryFilter::default()
        } else if excluded.len() == 1 {
            QueryFilter::default().exclude_collider(*excluded.iter().next().unwrap())
        } else {
            QueryFilter {
                predicate: Some(&|handle, _| !excluded.contains(&handle)),
                ..QueryFilter::default()
            }
        };
        let ray = Ray::new(
            Vector::new(from.x, from.y, from.z),
            Vector::new(dir.x, dir.y, dir.z),
        );
        self.query_pipeline(filter)
            .cast_ray_and_get_normal(&ray, max_dist, true)
            .map(|(handle, hit)| {
                (
                    hit.time_of_impact,
                    handle,
                    Vec3::new(hit.normal.x, hit.normal.y, hit.normal.z),
                )
            })
    }

    pub fn entity_for_collider(&self, handle: ColliderHandle) -> Option<EntityId> {
        self.entity_colliders
            .iter()
            .find(|(_, h)| **h == handle)
            .map(|(&id, _)| id)
    }

    /// Altura del segmento cilíndrico de la cápsula (total ≈ scale_y con hemisferios).
    pub fn capsule_half_height_from_scale(scale_y: f32, radius: f32) -> f32 {
        (scale_y * 0.5 - radius).max(0.01)
    }

    pub fn rebuild_world_bounds_colliders(&mut self, bounds: &WorldBounds3D) {
        const FLOOR_THICKNESS: f32 = 0.5;
        /// Semigrosor de los muros laterales: 1 m en total, como el suelo.
        const WALL_HALF_THICKNESS: f32 = 0.5;

        let handles = std::mem::take(&mut self.world_bounds_colliders);
        self.clear_collider_handles(handles);

        let center = bounds.center();

        let floor = ColliderBuilder::cuboid(
            (bounds.width() * 0.5).max(0.5),
            FLOOR_THICKNESS,
            (bounds.depth() * 0.5).max(0.5),
        )
        .translation(Vector::new(
            center.x,
            bounds.min_y() - FLOOR_THICKNESS,
            center.z,
        ))
        .build();
        self.world_bounds_colliders
            .push(self.colliders.insert(floor));

        // Muros perimetrales en los cuatro bordes: sin ellos, cualquier cuerpo
        // dinámico (no solo el jugador, que además se clampa en XZ) sale del
        // mundo al cruzar una cara. Este/oeste se alargan un semigrosor para
        // tapar las esquinas con norte/sur. La cara interna de cada muro cae
        // exactamente sobre la cara del volumen.
        let half_width = (bounds.width() * 0.5).max(0.5);
        let half_depth = (bounds.depth() * 0.5).max(0.5);
        let mid_y = (bounds.min_y() + bounds.height) * 0.5;
        let half_height = ((bounds.height - bounds.min_y()) * 0.5).max(WALL_HALF_THICKNESS);
        let walls = [
            ColliderBuilder::cuboid(
                WALL_HALF_THICKNESS,
                half_height,
                half_depth + WALL_HALF_THICKNESS,
            )
            .translation(Vector::new(
                bounds.max_x() + WALL_HALF_THICKNESS,
                mid_y,
                center.z,
            ))
            .build(),
            ColliderBuilder::cuboid(
                WALL_HALF_THICKNESS,
                half_height,
                half_depth + WALL_HALF_THICKNESS,
            )
            .translation(Vector::new(
                bounds.min_x() - WALL_HALF_THICKNESS,
                mid_y,
                center.z,
            ))
            .build(),
            ColliderBuilder::cuboid(half_width, half_height, WALL_HALF_THICKNESS)
                .translation(Vector::new(
                    center.x,
                    mid_y,
                    bounds.min_z() - WALL_HALF_THICKNESS,
                ))
                .build(),
            ColliderBuilder::cuboid(half_width, half_height, WALL_HALF_THICKNESS)
                .translation(Vector::new(
                    center.x,
                    mid_y,
                    bounds.max_z() + WALL_HALF_THICKNESS,
                ))
                .build(),
        ];
        for wall in walls {
            self.world_bounds_colliders
                .push(self.colliders.insert(wall));
        }
    }

    /// Raycast vertical para colocar pies al spawn (solo contacto, sin Y fijo).
    pub fn find_ground_y_at(&mut self, x: f32, z: f32, from_y: f32, max_down: f32) -> Option<f32> {
        let filter = QueryFilter::default();
        let ray = Ray::new(Vector::new(x, from_y, z), Vector::new(0.0, -1.0, 0.0));
        let hit =
            self.query_pipeline(filter)
                .cast_ray_and_get_normal(&ray, max_down.max(0.1), true);
        if let Some((_, hit)) = hit
            && hit.normal.y > 0.45
        {
            return Some(from_y - hit.time_of_impact + 0.02);
        }
        None
    }

    /// Looks for walkable ground (up to about 45°) just under or slightly
    /// above the feet, and returns the feet height at which the capsule rests
    /// on it. A ray at the feet would sink the rounded bottom into slopes.
    fn ground_snap(
        &mut self,
        feet: Vec3,
        radius: f32,
        half_height: f32,
        exclude_colliders: &[ColliderHandle],
    ) -> Option<f32> {
        const LIFT: f32 = 0.15;
        const REACH: f32 = 0.10;
        let excluded: HashSet<ColliderHandle> = exclude_colliders.iter().copied().collect();
        let predicate = |handle: ColliderHandle, _: &Collider| !excluded.contains(&handle);
        let filter = QueryFilter {
            predicate: Some(&predicate),
            ..QueryFilter::default()
        };
        let capsule = Capsule::new_y(half_height, radius - CONTACT_SKIN);
        let queries = self.query_pipeline(filter);
        let cast = |from: Vec3, motion: f32| {
            queries.cast_shape(
                &capsule_pose_at_feet(from, Vec3::Y, radius, half_height),
                Vector::new(0.0, motion, 0.0),
                &capsule,
                ShapeCastOptions {
                    max_time_of_impact: 1.0,
                    target_distance: 0.0,
                    stop_at_penetration: motion < 0.0,
                    compute_impact_geometry_on_penetration: true,
                },
            )
        };

        // Do not lift the capsule through a low ceiling.
        let lift = cast(feet, LIFT).map_or(LIFT, |(_, hit)| LIFT * hit.time_of_impact);
        let drop = lift + REACH;
        let (_, hit) = cast(feet + Vec3::Y * lift, -drop)?;
        let up = hit.normal1.y;
        (up > 0.707).then(|| feet.y + lift - drop * hit.time_of_impact + CONTACT_SKIN / up)
    }
    /// `move_and_slide` con cápsula anclada en los pies (estilo cuerpo cinemático).
    pub fn move_character_capsule_at_feet(
        &mut self,
        feet: Vec3,
        up: Vec3,
        velocity: Vec3,
        dt: f32,
        radius: f32,
        half_height: f32,
        _ground_probe: f32,
        exclude_colliders: &[ColliderHandle],
    ) -> (Vec3, bool) {
        let up = up.normalize_or_zero();
        let radius = radius.max(0.05);
        let half_height = half_height.max(0.01);
        let mut feet_pos = feet;

        let horizontal = Vec3::new(velocity.x, 0.0, velocity.z) * dt;
        if horizontal.length_squared() > 1e-6 {
            feet_pos = self.move_capsule_at_feet(
                feet_pos,
                up,
                horizontal,
                radius,
                half_height,
                exclude_colliders,
            );
        }

        let vertical_delta = velocity.y * dt;
        if vertical_delta.abs() > 1e-6 {
            let vertical_motion = Vec3::Y * vertical_delta;
            feet_pos = self.move_capsule_at_feet(
                feet_pos,
                up,
                vertical_motion,
                radius,
                half_height,
                exclude_colliders,
            );
        }

        let on_floor = if velocity.y > 0.0 {
            false
        } else {
            match self.ground_snap(feet_pos, radius, half_height, exclude_colliders) {
                Some(ground_y) => {
                    feet_pos.y = ground_y;
                    true
                }
                None => false,
            }
        };

        (feet_pos, on_floor)
    }

    /// Whether a crouched capsule at `feet` has `rise` metres free above it.
    pub fn capsule_can_rise(
        &mut self,
        feet: Vec3,
        radius: f32,
        half_height: f32,
        rise: f32,
        exclude_colliders: &[ColliderHandle],
    ) -> bool {
        // Start just above the floor so it does not count as a hit.
        let start = feet + Vec3::Y * 0.03;
        let moved = self.move_capsule_at_feet(
            start,
            Vec3::Y,
            Vec3::Y * rise,
            radius.max(0.05),
            half_height.max(0.01),
            exclude_colliders,
        );
        moved.y - start.y >= rise - 0.01
    }

    fn move_capsule_at_feet(
        &mut self,
        feet: Vec3,
        up: Vec3,
        movement: Vec3,
        radius: f32,
        half_height: f32,
        exclude_colliders: &[ColliderHandle],
    ) -> Vec3 {
        if movement.length_squared() <= 1e-6 {
            return feet;
        }

        let excluded: HashSet<ColliderHandle> = exclude_colliders.iter().copied().collect();
        let filter = if excluded.is_empty() {
            QueryFilter::default()
        } else if excluded.len() == 1 {
            QueryFilter::default().exclude_collider(*excluded.iter().next().unwrap())
        } else {
            QueryFilter {
                predicate: Some(&|handle, _| !excluded.contains(&handle)),
                ..QueryFilter::default()
            }
        };

        // Cast a slightly thinner capsule: the real one rests in exact contact
        // with the ground, where a cast reports hits at time zero and stops it.
        let capsule = Capsule::new_y(half_height, radius - CONTACT_SKIN);
        let up = up.normalize_or_zero();
        let mut current_feet = feet;
        let mut remaining = movement;

        for _ in 0..3 {
            if remaining.length_squared() <= 1e-6 {
                break;
            }

            let pose = capsule_pose_at_feet(current_feet, up, radius, half_height);
            let falling = remaining.y < -1e-6;
            let queries = self.query_pipeline(filter);
            let hit = queries.cast_shape(
                &pose,
                Vector::new(remaining.x, remaining.y, remaining.z),
                &capsule,
                ShapeCastOptions {
                    max_time_of_impact: 1.0,
                    target_distance: CONTACT_SKIN * 0.5,
                    stop_at_penetration: falling,
                    compute_impact_geometry_on_penetration: falling,
                },
            );

            let Some((hit_handle, hit_data)) = hit else {
                current_feet += remaining;
                break;
            };

            self.apply_character_push_to_dynamic_hit(hit_handle, remaining);

            let toi = hit_data.time_of_impact.clamp(0.0, 1.0);
            let center = capsule_center_from_feet(current_feet, up, radius, half_height);
            // Back off to the full radius so the next cast starts clear.
            let outward = Vec3::new(hit_data.normal1.x, hit_data.normal1.y, hit_data.normal1.z)
                .normalize_or_zero();
            let new_center = center + remaining * toi + outward * (CONTACT_SKIN * 0.5);
            current_feet = feet_from_capsule_center(new_center, up, radius, half_height);

            if falling && outward.y > 0.45 {
                break;
            }

            let slide_normal = outward;
            let slide = remaining - slide_normal * remaining.dot(slide_normal);
            let remainder_factor = (1.0 - toi).max(0.0);
            if slide.length_squared() <= 1e-6 || remainder_factor <= 1e-3 {
                break;
            }

            remaining = slide * remainder_factor;
        }

        current_feet
    }

    pub fn step(&mut self, dt: f32, ecs: &mut World, skip_ecs_sync: &[EntityId]) {
        // Sin early-return por falta de cuerpos de entidad: el pipeline también
        // sincroniza la broad-phase de los colliders sin padre (suelo y muros),
        // que el shape-cast del jugador necesita ver en escenas solo-jugador.
        self.integration_params.dt = dt.clamp(0.0001, 0.05);

        self.physics_pipeline.step(
            self.gravity,
            &self.integration_params,
            &mut self.island_manager,
            &mut self.broad_phase,
            &mut self.narrow_phase,
            &mut self.bodies,
            &mut self.colliders,
            &mut self.impulse_joints,
            &mut self.multibody_joints,
            &mut self.ccd_solver,
            &(),
            &(),
        );

        let pairs: Vec<(EntityId, RigidBodyHandle)> =
            self.entity_bodies.iter().map(|(&e, &h)| (e, h)).collect();
        for (entity, handle) in pairs {
            if skip_ecs_sync.contains(&entity) {
                continue;
            }
            if let Some(body) = self.bodies.get(handle)
                && body.is_dynamic()
            {
                let t = body.translation();
                let r = body.rotation();
                let position = glam::Vec3::new(t.x, t.y, t.z);
                let rotation = glam::Quat::from_xyzw(r.x, r.y, r.z, r.w);
                // A resting body must not count as a change of its entity.
                let moved = ecs.get::<Transform>(entity).is_some_and(|transform| {
                    transform.position != position || transform.rotation != rotation
                });
                if moved && let Some(transform) = ecs.get_mut::<Transform>(entity) {
                    transform.position = position;
                    transform.rotation = rotation;
                }
            }
        }
    }
}

fn pose_from_parts(position: [f32; 3], rotation: Rotation) -> Pose {
    Pose::from_parts(Vector::new(position[0], position[1], position[2]), rotation)
}

fn glam_quat_to_rotation(q: glam::Quat) -> Rotation {
    if q.is_finite() && q.length_squared() > 1e-12 {
        q.normalize()
    } else {
        glam::Quat::IDENTITY
    }
}

fn capsule_center_from_feet(feet: Vec3, up: Vec3, radius: f32, half_height: f32) -> Vec3 {
    feet + up.normalize_or_zero() * (half_height + radius)
}

fn feet_from_capsule_center(center: Vec3, up: Vec3, radius: f32, half_height: f32) -> Vec3 {
    center - up.normalize_or_zero() * (half_height + radius)
}

fn capsule_pose_at_feet(feet: Vec3, up: Vec3, radius: f32, half_height: f32) -> Pose {
    let up = up.normalize_or_zero();
    let center = capsule_center_from_feet(feet, up, radius, half_height);
    let rot = Rotation::from_rotation_arc(Vector::Y, up);
    Pose::from_parts(center, rot)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_dynamic_ball_does_not_cross_the_east_wall() {
        let bounds = WorldBounds3D::new_square(30.0);
        let mut physics = PhysicsWorld::new();
        physics.set_gravity(0.0);
        physics.rebuild_world_bounds_colliders(&bounds);
        // Suelo + cuatro muros laterales.
        assert_eq!(physics.world_bounds_colliders.len(), 5);

        let mut ecs = World::new();
        let entity = ecs.spawn(Some("Ball"));
        physics.set_entity_sphere_physics(entity, true, "dynamic", [13.0, 1.0, 0.0], 0.3);
        let handle = physics.entity_bodies[&entity];
        // 300 m/s a dt=1/60 avanza 5 m/paso: sin CCD ni muro tunelaría.
        physics
            .bodies
            .get_mut(handle)
            .expect("cuerpo")
            .set_linvel(Vector::new(300.0, 0.0, 0.0), true);

        for _ in 0..30 {
            physics.step(1.0 / 60.0, &mut ecs, &[]);
        }

        let body = physics.bodies.get(handle).expect("cuerpo");
        assert!(
            body.translation().x <= bounds.max_x(),
            "la bola cruzó el muro este: x={}",
            body.translation().x
        );
    }

    #[test]
    fn a_crouched_capsule_only_stands_up_with_headroom() {
        let mut physics = PhysicsWorld::new();
        physics.add_static_ground();
        // Slab whose underside is 1.4 m above the floor.
        physics.add_static_oriented_box([0.0, 1.5, 0.0], Rotation::IDENTITY, [1.0, 0.1, 1.0]);
        physics.step(1.0 / 60.0, &mut World::new(), &[]);

        let (radius, half_height, rise) = (0.35, 0.235, 0.63);
        let mut can_rise =
            |x| physics.capsule_can_rise(Vec3::new(x, 0.0, 0.0), radius, half_height, rise, &[]);
        assert!(!can_rise(0.0));
        assert!(can_rise(5.0));
    }

    fn normalized_quat([x, y, z, w]: [f32; 4]) -> glam::Quat {
        glam::Quat::from_xyzw(x, y, z, w).normalize()
    }

    fn mesh_world_aabb(
        kind: crate::engine3d::mesh::BoxShapeKind,
        rotation: glam::Quat,
        scale: [f32; 3],
        position: [f32; 3],
    ) -> (Vec3, Vec3) {
        let steps = if kind == crate::engine3d::mesh::BoxShapeKind::Stairs {
            6
        } else {
            1
        };
        let (vertices, _, _) = crate::engine3d::mesh::build_shape_cpu(kind, [1.0, 1.0], steps);
        let position = Vec3::from_array(position);
        let scale = Vec3::from_array(scale);
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for vertex in &vertices {
            let world = position + rotation * (Vec3::from_array(vertex.position) * scale);
            min = min.min(world);
            max = max.max(world);
        }
        ((min + max) * 0.5, (max - min) * 0.5)
    }

    #[test]
    fn rotated_primitive_colliders_match_mesh_world_extents_for_every_shape() {
        let rotation = normalized_quat([
            0.0,
            0.0,
            std::f32::consts::FRAC_1_SQRT_2,
            std::f32::consts::FRAC_1_SQRT_2,
        ]);
        let scale = [0.35, 3.0, 0.35];
        let position = [1.5, -0.75, 2.25];
        let mut physics = PhysicsWorld::new();
        let mut ecs = World::new();
        let mut entities = Vec::new();
        for kind in crate::engine3d::mesh::BoxShapeKind::all().iter().copied() {
            let (min, max) = crate::engine3d::config_3d::placement_ghost::shape_local_bounds(kind);
            let local_center = (Vec3::from_array(min) + Vec3::from_array(max)) * 0.5;
            let scale_vec = Vec3::from_array(scale);
            let center = Vec3::from_array(position) + rotation * (scale_vec * local_center);
            let local_half = (Vec3::from_array(max) - Vec3::from_array(min)) * 0.5;
            let half = (local_half * scale_vec.abs()).to_array();
            let entity = ecs.spawn(Some(kind.as_str()));
            physics.set_entity_physics(entity, true, "static", center.to_array(), rotation, half);
            entities.push((entity, kind));
        }
        physics.step(1.0 / 60.0, &mut ecs, &[]);
        for (entity, kind) in entities {
            let handle = physics
                .collider_handle_for_entity(entity)
                .expect("collider");
            let (center, collider_half) =
                physics.collider_world_aabb(handle).expect("collider aabb");
            let (mesh_center, mesh_half) = mesh_world_aabb(kind, rotation, scale, position);
            assert!(
                (center - mesh_center).length() < 1e-3,
                "{kind:?} center {center:?} != {mesh_center:?}"
            );
            assert!(
                (collider_half - mesh_half).length() < 1e-3,
                "{kind:?} half {collider_half:?} != {mesh_half:?}"
            );
        }
    }

    #[test]
    fn rotated_primitive_blocks_the_player_along_its_rotated_extent() {
        let mut physics = PhysicsWorld::new();
        let mut ecs = World::new();
        let entity = ecs.spawn(Some("HorizontalLog"));
        let rotation = normalized_quat([
            0.0,
            0.0,
            std::f32::consts::FRAC_1_SQRT_2,
            std::f32::consts::FRAC_1_SQRT_2,
        ]);
        // scale [0.35, 3, 0.35]: vertical pillar rotated to a bar along X.
        let half = [0.175, 1.5, 0.175];
        physics.set_entity_physics(entity, true, "static", [0.0, 0.0, 0.0], rotation, half);
        physics.step(1.0 / 60.0, &mut ecs, &[]);

        let hit = physics
            .raycast_first_hit_distance(Vec3::new(-3.0, 0.0, 0.0), Vec3::X, 10.0, &[])
            .expect("ray hits the bar");
        assert!((hit - 1.5).abs() < 0.02, "hit distance {hit}");

        let (radius, half_height) = (0.35_f32, 0.55_f32);
        let feet = Vec3::new(-3.0, -(half_height + radius), 0.0);
        let (moved, _) = physics.move_character_capsule_at_feet(
            feet,
            Vec3::Y,
            Vec3::new(4.0, 0.0, 0.0),
            1.0,
            radius,
            half_height,
            0.0,
            &[],
        );
        assert!(moved.x < -1.6, "player crossed the rotated bar: {moved:?}");
        assert!(moved.x > -2.2, "player stopped too soon: {moved:?}");
    }

    #[test]
    fn collider_follows_runtime_rotation_and_saved_transform_round_trip() {
        let scale: [f32; 3] = [0.35, 3.0, 0.35];
        let half = scale.map(|value| value.abs() * 0.5_f32);
        let mut physics = PhysicsWorld::new();
        let mut ecs = World::new();
        let entity = ecs.spawn(Some("Door"));
        physics.set_entity_physics(
            entity,
            true,
            "static",
            [0.0, 0.0, 0.0],
            glam::Quat::IDENTITY,
            half,
        );
        physics.step(1.0 / 60.0, &mut ecs, &[]);
        let handle = physics
            .collider_handle_for_entity(entity)
            .expect("collider");
        let (_, upright) = physics.collider_world_aabb(handle).expect("aabb");
        assert!((upright.y - 1.5).abs() < 1e-3, "{upright:?}");

        // Runtime rotation: script_set_rotation recreates the oriented collider.
        let rotated = normalized_quat([
            0.0,
            0.0,
            std::f32::consts::FRAC_1_SQRT_2,
            std::f32::consts::FRAC_1_SQRT_2,
        ]);
        physics.set_entity_physics(entity, true, "static", [0.0, 0.0, 0.0], rotated, half);
        physics.step(1.0 / 60.0, &mut ecs, &[]);
        let handle = physics
            .collider_handle_for_entity(entity)
            .expect("collider");
        let (_, runtime) = physics.collider_world_aabb(handle).expect("aabb");
        assert!((runtime.x - 1.5).abs() < 1e-3, "{runtime:?}");
        assert!((runtime.y - 0.175).abs() < 1e-3, "{runtime:?}");

        // Reload: the saved entity rotation drives the rebuilt collider.
        let saved: crate::engine3d::engine::load_proyect::SavedEntity3D =
            serde_json::from_value(serde_json::json!({
                "id": 3,
                "name": "Door",
                "category": "object",
                "model": "[Box]",
                "position": [2.0, 1.0, -4.0],
                "rotation": [0.0, 0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2],
                "scale": scale,
            }))
            .expect("saved entity");
        let saved_rotation = normalized_quat(saved.rotation.expect("rotation"));
        physics.remove_entity_body(entity);
        physics.set_entity_physics(
            entity,
            true,
            "static",
            saved.position,
            saved_rotation,
            saved.scale.map(|value| value.abs() * 0.5),
        );
        physics.step(1.0 / 60.0, &mut ecs, &[]);
        let handle = physics
            .collider_handle_for_entity(entity)
            .expect("collider");
        let (center, reloaded) = physics.collider_world_aabb(handle).expect("aabb");
        assert!(
            (center - Vec3::from_array(saved.position)).length() < 1e-3,
            "{center:?}"
        );
        assert!((reloaded.x - 1.5).abs() < 1e-3, "{reloaded:?}");
        assert!((reloaded.y - 0.175).abs() < 1e-3, "{reloaded:?}");
    }

    #[test]
    fn pose_updates_keep_colliders_handles_and_dynamic_velocity() {
        let mut physics = PhysicsWorld::new();
        let mut ecs = World::new();
        let wall = ecs.spawn(Some("Wall"));
        let vertices = vec![
            Vector::new(-1.0, -1.0, 0.0),
            Vector::new(1.0, -1.0, 0.0),
            Vector::new(1.0, 1.0, 0.0),
            Vector::new(-1.0, 1.0, 0.0),
        ];
        let indices = vec![[0, 2, 1], [0, 3, 2]];
        physics.set_entity_static_trimesh_oriented(
            wall,
            [0.0; 3],
            glam::Quat::IDENTITY,
            vertices,
            indices,
        );
        let wall_body = physics.entity_bodies[&wall];
        let wall_collider = physics
            .collider_handle_for_entity(wall)
            .expect("wall collider");

        let ball = ecs.spawn(Some("Ball"));
        let half = [0.25_f32; 3];
        physics.set_entity_physics(ball, true, "dynamic", [0.0; 3], glam::Quat::IDENTITY, half);
        let ball_body = physics.entity_bodies[&ball];
        let ball_collider = physics
            .collider_handle_for_entity(ball)
            .expect("ball collider");
        {
            let body = physics.bodies.get_mut(ball_body).expect("ball body");
            body.set_linvel(Vector::new(2.0, 3.0, 4.0), true);
            body.set_angvel(Vector::new(0.0, 1.5, 0.0), true);
        }
        let ball_body_ref = physics.bodies.get(ball_body).expect("ball body");
        let linvel = ball_body_ref.linvel();
        let angvel = ball_body_ref.angvel();

        let rotation = normalized_quat([
            0.0,
            0.0,
            std::f32::consts::FRAC_1_SQRT_2,
            std::f32::consts::FRAC_1_SQRT_2,
        ]);
        assert!(physics.set_entity_body_pose(wall, [5.0, 0.0, 2.0], rotation));
        assert_eq!(physics.entity_bodies[&wall], wall_body);
        assert_eq!(
            physics.collider_handle_for_entity(wall),
            Some(wall_collider)
        );
        let (center, _) = physics
            .collider_world_aabb(wall_collider)
            .expect("wall aabb");
        assert!(
            (center - Vec3::new(5.0, 0.0, 2.0)).length() < 1e-3,
            "{center:?}"
        );

        assert!(physics.set_entity_body_pose(ball, [7.0, 8.0, 9.0], rotation));
        assert_eq!(physics.entity_bodies[&ball], ball_body);
        assert_eq!(
            physics.collider_handle_for_entity(ball),
            Some(ball_collider)
        );
        let body = physics.bodies.get(ball_body).expect("ball body");
        assert_eq!(body.linvel(), linvel);
        assert_eq!(body.angvel(), angvel);
        let (center, _) = physics
            .collider_world_aabb(ball_collider)
            .expect("ball aabb");
        assert!(
            (center - Vec3::new(7.0, 8.0, 9.0)).length() < 1e-3,
            "{center:?}"
        );

        let kinematic = ecs.spawn(Some("Kinematic"));
        physics.set_entity_physics(
            kinematic,
            true,
            "kinematic",
            [0.0; 3],
            glam::Quat::IDENTITY,
            half,
        );
        let kinematic_body = physics.entity_bodies[&kinematic];
        let kinematic_collider = physics
            .collider_handle_for_entity(kinematic)
            .expect("kinematic collider");
        assert!(physics.set_entity_body_pose(kinematic, [1.0, 2.0, 3.0], rotation));
        assert_eq!(physics.entity_bodies[&kinematic], kinematic_body);
        assert_eq!(
            physics.collider_handle_for_entity(kinematic),
            Some(kinematic_collider)
        );
        let (center, _) = physics
            .collider_world_aabb(kinematic_collider)
            .expect("kinematic aabb");
        assert!(
            (center - Vec3::new(1.0, 2.0, 3.0)).length() < 1e-3,
            "{center:?}"
        );
    }

    #[test]
    fn rebuilding_a_dynamic_body_keeps_its_velocity() {
        let mut physics = PhysicsWorld::new();
        let mut ecs = World::new();
        let entity = ecs.spawn(Some("Box"));
        let half = [0.5_f32; 3];
        physics.set_entity_physics(
            entity,
            true,
            "dynamic",
            [0.0; 3],
            glam::Quat::IDENTITY,
            half,
        );
        let body = physics.entity_bodies[&entity];
        physics
            .bodies
            .get_mut(body)
            .expect("body")
            .set_linvel(Vector::new(3.0, -2.0, 1.0), true);
        let linvel = physics.bodies.get(body).expect("body").linvel();
        physics.set_entity_physics(
            entity,
            true,
            "dynamic",
            [1.0; 3],
            glam::Quat::IDENTITY,
            half,
        );
        let new_body = physics.entity_bodies[&entity];
        let linvel_after = physics.bodies.get(new_body).expect("body").linvel();
        assert_eq!(linvel_after, linvel);
    }
}
