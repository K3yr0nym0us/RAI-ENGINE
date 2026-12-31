//! Blueprints that carry their own geometry (figures and merged entities):
//! capture from the source entity, placement ghost and instancing.

use glam::{Quat, Vec3};

use crate::engine3d::config_3d::placement_ghost::shape_local_bounds;
use crate::engine3d::config_3d::quick_build::{
    GHOST_OFFSCREEN, QuickBuildBlueprint, apply_blueprint_instance_metadata,
};
use crate::engine3d::ecs::{EntityId, MeshComponent, NonSelectable, StaticModelParts, Transform};
use crate::engine3d::engine::State;
use crate::engine3d::ipc::{BoxShapeSnapshot, EngineEvent, send_event};
use crate::engine3d::merge::SharedMergedMesh;
use crate::engine3d::merge::spawn::MergedSpawn;
use crate::engine3d::mesh::BoxShapeKind;
use rai_engine_core::editor_defaults::entity_label_for_category;

/// What a geometry blueprint is made of.
#[derive(Clone, Debug)]
pub enum BlueprintGeometry {
    Figure(BoxShapeSnapshot),
    Merged(SharedMergedMesh),
}

impl BlueprintGeometry {
    pub fn from_parts(
        figure: Option<&BoxShapeSnapshot>,
        merged: Option<&SharedMergedMesh>,
    ) -> Option<Self> {
        // The manifest is untrusted input: a broken mesh is dropped here.
        if let Some(mesh) = merged {
            return match mesh.validate() {
                Ok(()) => Some(Self::Merged(mesh.clone())),
                Err(error) => {
                    log::error!("[blueprint] {error}");
                    None
                }
            };
        }
        figure.cloned().map(Self::Figure)
    }

    /// Local bounds before the entity scale.
    pub fn local_bounds(&self) -> ([f32; 3], [f32; 3]) {
        match self {
            Self::Figure(shape) => shape_local_bounds(BoxShapeKind::parse(&shape.shape)),
            Self::Merged(mesh) => {
                let (min, max) = mesh.bounds();
                (min.to_array(), max.to_array())
            }
        }
    }
}

/// Figure shape with the size taken from the entity scale, keeping real-size
/// texture tiling when the size differs from the captured one.
pub(crate) fn sized(mut shape: BoxShapeSnapshot, scale: [f32; 3]) -> BoxShapeSnapshot {
    let previous = shape.clone();
    let [width, height, depth] =
        crate::engine3d::config_3d::box_shape_sync::figure_size_from_scale(scale);
    shape.width = width;
    shape.height = height;
    shape.depth = depth;
    crate::engine3d::config_3d::box_shape_sync::resize_box_shape_after_snapshot_edit(
        &mut shape, &previous,
    );
    crate::engine3d::mesh::sanitize_box_shape_geometry(&mut shape);
    shape
}

impl State {
    /// Sends the editor the geometry of `id` so its blueprint can store it.
    pub fn capture_blueprint_geometry(&mut self, id: EntityId, blueprint_id: String) {
        let Some(meta) = self.save_registry.meta.get(&id) else {
            return;
        };
        let scale = self
            .world
            .get::<Transform>(id)
            .map_or([1.0; 3], |t| t.scale.to_array());
        let box_shape = meta.box_shape.clone().map(|shape| sized(shape, scale));
        let merged_mesh = meta.merged_mesh.clone();
        if box_shape.is_none() && merged_mesh.is_none() {
            return;
        }
        let colision = self.entity_colision.get(&id).copied().unwrap_or(true);
        send_event(&EngineEvent::BlueprintGeometry {
            blueprint_id,
            box_shape,
            merged_mesh,
            colision,
        });
    }

    /// Ghost of the active geometry blueprint.
    pub(crate) fn spawn_geometry_ghost(
        &mut self,
        geometry: &BlueprintGeometry,
        scale: [f32; 3],
    ) -> EntityId {
        let parts = match geometry {
            BlueprintGeometry::Figure(shape) => {
                let (mesh_idx, tex_idx) = self.ensure_box_shape_gpu_assets(shape);
                (MeshComponent { mesh_idx, tex_idx }, None)
            }
            BlueprintGeometry::Merged(mesh) => {
                let parts = self.upload_merged_mesh(mesh);
                (
                    MeshComponent {
                        mesh_idx: parts[0].mesh_idx,
                        tex_idx: parts[0].tex_idx,
                    },
                    Some(StaticModelParts { parts }),
                )
            }
        };
        let ghost = self.world.spawn(Some("__qb_ghost__"));
        self.world.insert(ghost, parts.0);
        if let Some(static_parts) = parts.1 {
            self.world.insert(ghost, static_parts);
        }
        self.world.insert(
            ghost,
            Transform {
                position: Vec3::splat(GHOST_OFFSCREEN),
                scale: Vec3::from_array(scale),
                ..Default::default()
            },
        );
        self.world.insert(ghost, NonSelectable);
        ghost
    }

    /// Instances a geometry blueprint where the ghost is shown.
    pub(crate) fn place_geometry_blueprint(
        &mut self,
        bp: &QuickBuildBlueprint,
        position: [f32; 3],
        scale: [f32; 3],
    ) -> Option<EntityId> {
        let geometry = bp.geometry.as_ref()?;
        let category = bp.entity_category.clone();
        let name = self.next_numbered_entity_name(entity_label_for_category(category.as_deref()));
        let rotation = Quat::from_array(bp.rotation).normalize().to_array();
        let id = match geometry {
            BlueprintGeometry::Figure(shape) => {
                let mut shape = sized(shape.clone(), scale);
                shape.collision = bp.colision;
                self.spawn_user_box_with_shape(&name, position, rotation, shape)
            }
            BlueprintGeometry::Merged(mesh) => {
                let id = self
                    .spawn_merged_entity(MergedSpawn {
                        id: None,
                        name,
                        position,
                        rotation,
                        scale,
                        mesh: mesh.clone(),
                        colision: bp.colision,
                        category,
                    })
                    .map_err(|message| send_event(&EngineEvent::Error { message }))
                    .ok()?;
                self.push_remove_entity_undo(id);
                id
            }
        };
        if let Some(blueprint_id) = bp.blueprint_id.clone() {
            self.register_entity_blueprint_id(id, blueprint_id);
        }
        apply_blueprint_instance_metadata(self, id, bp);
        if bp.physics_enabled && bp.physics_type != "static" {
            self.set_entity_physics_from_mesh_aabb(id, &bp.physics_type);
        }
        // The undo step was recorded before the blueprint data: record it again
        // so redo restores the linked instance.
        self.undo_stack.pop();
        self.push_remove_entity_undo(id);
        send_event(&EngineEvent::EntityCreated {
            id,
            blueprint_id: bp.blueprint_id.clone(),
            blueprint_part: None,
        });
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captured_figure_takes_its_size_from_the_entity_scale() {
        let shape = sized(BoxShapeSnapshot::default(), [2.0, -3.0, 0.0]);
        assert_eq!([shape.width, shape.height, shape.depth], [2.0, 3.0, 0.05]);
    }

    #[test]
    fn sizing_a_blueprint_figure_keeps_real_tiling() {
        let material = rai_engine_core::texture_library::materials()
            .first()
            .expect("texture library has materials");
        let mut shape = BoxShapeSnapshot {
            width: 1.0,
            height: 1.0,
            depth: 1.0,
            texture_path: Some(format!(
                "{}{}",
                rai_engine_core::texture_library::REFERENCE_PREFIX,
                material.id
            )),
            ..Default::default()
        };
        shape.texture_repeat = rai_engine_core::texture_library::default_repeat(
            "cube",
            [1.0, 1.0, 1.0],
            material.tile_meters,
        );
        let resized = sized(shape, [3.0, 2.0, 4.0]);
        assert_eq!(
            [resized.width, resized.height, resized.depth],
            [3.0, 2.0, 4.0]
        );
        assert_eq!(
            resized.texture_repeat,
            rai_engine_core::texture_library::default_repeat(
                "cube",
                [3.0, 2.0, 4.0],
                material.tile_meters
            )
        );
    }

    #[test]
    fn figure_blueprint_keeps_glass_alpha() {
        let shape = BoxShapeSnapshot {
            color: [0.2, 0.5, 0.9, 0.35],
            ..Default::default()
        };
        let resized = sized(shape.clone(), [2.0, 2.0, 2.0]);
        assert_eq!(resized.color[3], 0.35);
        let geometry = BlueprintGeometry::from_parts(Some(&shape), None).expect("figure");
        assert!(matches!(
            geometry,
            BlueprintGeometry::Figure(ref kept) if kept.color[3] == 0.35
        ));
        let json = serde_json::to_string(&shape).expect("serialize");
        let back: BoxShapeSnapshot = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.color[3], 0.35);
    }

    #[test]
    fn a_broken_merged_mesh_is_not_used() {
        let mesh = SharedMergedMesh::new(crate::engine3d::merge::data::MergedMesh {
            submeshes: Vec::new(),
            parts: Vec::new(),
            origin: None,
        });
        assert!(BlueprintGeometry::from_parts(None, Some(&mesh)).is_none());
    }
}
