//! Shared ghost positioning for every placement tool: gathers the solid
//! entities and aims at their faces or the world surface.

use std::sync::OnceLock;

use glam::{Quat, Vec3};
use rapier3d::prelude::ColliderHandle;

use crate::engine3d::config_3d::placement_solid::{Obb, Placement};
use crate::engine3d::config_3d::quick_build::raycast_ground_point;
use crate::engine3d::ecs::{EntityId, MeshComponent, NonSelectable, Transform};
use crate::engine3d::engine::State;
use crate::engine3d::entity_save_meta::EntitySaveMeta;
use crate::engine3d::mesh::BoxShapeKind;

type Bounds = ([f32; 3], [f32; 3]);

const UNIT_BOUNDS: Bounds = ([-0.5; 3], [0.5; 3]);
const RAY_MAX: f32 = 10_000.0;

/// Real extents of a figure mesh (a torus is much flatter than its scale box).
pub(crate) fn shape_local_bounds(kind: BoxShapeKind) -> Bounds {
    static BOUNDS: [OnceLock<Bounds>; 14] = [const { OnceLock::new() }; 14];
    *BOUNDS[kind as usize].get_or_init(|| {
        let (vertices, _, _) = crate::engine3d::mesh::build_shape_cpu(kind, [1.0, 1.0], 4);
        let (mut min, mut max) = (Vec3::MAX, Vec3::MIN);
        for vertex in &vertices {
            let position = Vec3::from_array(vertex.position);
            min = min.min(position);
            max = max.max(position);
        }
        (min.to_array(), max.to_array())
    })
}

/// Local collision bounds of a `[Box]` figure or `[Merged]` mesh, used so
/// their collider matches the rendered geometry (torus, arch, tube, sculpt).
pub(crate) fn figure_or_merged_local_bounds(meta: &EntitySaveMeta) -> Option<Bounds> {
    if let Some(shape) = &meta.box_shape {
        return Some(shape_local_bounds(BoxShapeKind::parse(&shape.shape)));
    }
    let (min, max) = meta.merged_mesh.as_ref()?.bounds();
    Some((min.to_array(), max.to_array()))
}

impl State {
    /// Boxes of a placed entity: one per part of a merged one, so its openings
    /// stay free.
    pub(crate) fn placement_obstacles(&self, id: EntityId, out: &mut Vec<Obb>) {
        let merged = self
            .save_registry
            .meta
            .get(&id)
            .and_then(|meta| meta.merged_mesh.as_ref());
        match (merged, self.world.get::<Transform>(id)) {
            (Some(mesh), Some(t)) => out.extend(
                mesh.parts
                    .iter()
                    .map(|part| part.world_obb(t.position, t.rotation, t.scale)),
            ),
            _ => out.extend(self.placement_obstacle(id)),
        }
    }

    /// Box of a placed entity, or `None` when it does not block placement
    /// (ghosts, ground, terrain, water, triggers, camera, lights, probes).
    fn placement_obstacle(&self, id: EntityId) -> Option<Obb> {
        if self.world.get::<NonSelectable>(id).is_some()
            || self.world.get::<MeshComponent>(id).is_none()
            || self.sun_entity == Some(id)
            || self.editor_camera_entity == Some(id)
            || self.execution_area_entities.contains(&id)
            || self.is_reflection_probe_entity(id)
            || matches!(self.world.name(id), Some("TerrainChunk" | "WaterSurface"))
        {
            return None;
        }
        if self.play_character_entity == Some(id)
            && let Some((center, half)) = self.play_character_world_pick_aabb()
        {
            return Some(Obb {
                center,
                axes: [Vec3::X, Vec3::Y, Vec3::Z],
                half,
            });
        }
        let t = self.world.get::<Transform>(id)?;
        if self.is_plane_wall_entity(id) {
            // Only collision walls are solid; trigger planes are not.
            return self.collider_entities.contains(&id).then(|| {
                Obb::from_local_bounds(
                    t.position,
                    t.rotation,
                    self.plane_tool_solid_size(t.scale),
                    UNIT_BOUNDS,
                )
            });
        }
        let bounds = match self
            .save_registry
            .meta
            .get(&id)
            .and_then(|meta| meta.box_shape.as_ref())
        {
            Some(shape) => shape_local_bounds(BoxShapeKind::parse(&shape.shape)),
            None => self
                .resolve_entity_visual_local_bounds(id)
                .unwrap_or(UNIT_BOUNDS),
        };
        Some(Obb::from_local_bounds(
            t.position, t.rotation, t.scale, bounds,
        ))
    }

    /// Transform position for a ghost drawn with `bounds`, `rotation` and
    /// `scale` under the pixel: touching the aimed face or surface, never
    /// inside an entity.
    pub(crate) fn solve_ghost_spot(
        &mut self,
        pixel_x: f32,
        pixel_y: f32,
        bounds: Bounds,
        rotation: Quat,
        scale: Vec3,
        snap: bool,
    ) -> Option<[f32; 3]> {
        let (origin, direction) = self.viewport_ray(pixel_x, pixel_y)?;

        let ground_entity = self.ground_entity_id();
        let mut obstacles = Vec::new();
        let mut entity_colliders: Vec<ColliderHandle> = Vec::new();
        for &id in self.world.entities() {
            if ground_entity == Some(id) {
                continue;
            }
            let before = obstacles.len();
            self.placement_obstacles(id, &mut obstacles);
            if obstacles.len() > before {
                entity_colliders.extend(self.physics.collider_handle_for_entity(id));
            }
        }

        // World surface (ground, terrain, bounds), ignoring entity colliders:
        // entities are aimed through their oriented boxes below.
        let surface =
            self.physics
                .raycast_first_hit_distance(origin, direction, RAY_MAX, &entity_colliders);
        let face = obstacles
            .iter()
            .filter_map(|obstacle| obstacle.ray_entry(origin, direction))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let fallback = || raycast_ground_point(origin, direction, 0.0);
        let surface_point = surface.map_or_else(fallback, |t| origin + direction * t);
        let surface_distance = surface.unwrap_or_else(|| origin.distance(surface_point));
        let (contact, normal) = match face {
            Some((distance, normal)) if distance <= surface_distance + 1e-3 => {
                (origin + direction * distance, normal)
            }
            _ => (surface_point, Vec3::Y),
        };

        let ghost = Obb::from_local_bounds(Vec3::ZERO, rotation, scale, bounds);
        let position = Placement {
            ghost,
            contact,
            normal,
            obstacles: &obstacles,
            floor: ground_entity.map(|_| 0.0),
            grid_cell: snap.then(|| self.grid_config.cell_size.max(0.05)),
        }
        .solve();
        Some(position.to_array())
    }
}
