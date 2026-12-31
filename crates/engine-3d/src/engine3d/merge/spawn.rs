//! GPU upload, instancing and collision of merged entities.

use glam::{Quat, Vec3};
use rapier3d::prelude::Vector;

use super::data::{MERGED_MARKER, SharedMergedMesh};
use crate::engine3d::ecs::{
    EntityId, MeshComponent, MeshLocalAabb, StaticModelPart, StaticModelParts, Transform,
};
use crate::engine3d::engine::State;
use crate::engine3d::entity_save_meta::EntitySaveMeta;
use crate::engine3d::ipc::BoxShapeSnapshot;
use crate::engine3d::mesh::{Vertex, generate_tangents, upload};

/// Everything needed to instance a merged entity.
pub struct MergedSpawn {
    pub id: Option<EntityId>,
    pub name: String,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub mesh: SharedMergedMesh,
    pub colision: bool,
    pub category: Option<String>,
}

/// Draw state of one material of a merged mesh. `color[3]` is the submesh
/// colour alpha, which the instance builder folds into the visual alpha, and
/// `color[..3]` is carried per instance when the submesh uses the shared white
/// layer (`flat`); textured submeshes keep a white factor so they stay untinted.
pub(crate) fn merged_part(
    mesh_idx: usize,
    tex_idx: usize,
    color: [f32; 4],
    flat: bool,
) -> StaticModelPart {
    let rgb = crate::engine3d::mesh::figure_part_base_color(color, flat);
    StaticModelPart {
        mesh_idx,
        tex_idx,
        mr_tex_idx: usize::MAX,
        ao_tex_idx: usize::MAX,
        emissive_tex_idx: usize::MAX,
        normal_tex_idx: usize::MAX,
        alpha_mode: 0,
        alpha_cutoff: 0.5,
        roughness: -1.0,
        metallic: 0.0,
        ior: 0.0,
        base_color_factor: [
            rgb[0],
            rgb[1],
            rgb[2],
            crate::engine3d::mesh::figure_glass_alpha(color[3]),
        ],
        emissive_factor: [0.0; 3],
        normal_scale: 1.0,
    }
}

impl State {
    /// Uploads one mesh per material and returns them as static model parts.
    pub(crate) fn upload_merged_mesh(&mut self, mesh: &SharedMergedMesh) -> Vec<StaticModelPart> {
        let mut parts = Vec::with_capacity(mesh.submeshes.len());
        for sub in &mesh.submeshes {
            let mut vertices: Vec<Vertex> = sub
                .positions
                .iter()
                .zip(&sub.normals)
                .zip(&sub.uvs)
                .map(|((&position, &normal), &uv)| Vertex {
                    position,
                    normal,
                    uv,
                    tangent: [0.0; 4],
                })
                .collect();
            generate_tangents(&mut vertices, &sub.indices);
            let gpu_mesh = upload(&self.vulkan, &vertices, &sub.indices, "merged", None);
            let mesh_idx = self.meshes.len();
            self.meshes.push(gpu_mesh);
            let tex_idx = self.ensure_box_shape_texture(&BoxShapeSnapshot {
                color: sub.color,
                texture_path: sub.texture_path.clone(),
                ..Default::default()
            });
            let flat = self.figure_tex_uses_flat_color(tex_idx);
            parts.push(merged_part(mesh_idx, tex_idx, sub.color, flat));
        }
        parts
    }

    /// Instances a validated merged mesh. The caller records the undo step.
    pub fn spawn_merged_entity(&mut self, spawn: MergedSpawn) -> Result<EntityId, String> {
        spawn.mesh.validate()?;
        let parts = self.upload_merged_mesh(&spawn.mesh);
        self.spawn_merged_entity_with_parts(spawn, parts)
    }

    /// Instances a merged mesh whose GPU parts are shared between instances.
    pub(crate) fn spawn_merged_entity_with_parts(
        &mut self,
        spawn: MergedSpawn,
        parts: Vec<StaticModelPart>,
    ) -> Result<EntityId, String> {
        spawn.mesh.validate()?;
        let Some(first) = parts.first().copied() else {
            return Err("merged mesh: no submeshes".to_string());
        };
        let id = match spawn.id.filter(|&id| id != 0) {
            Some(id) if self.world.spawn_with_id(id, Some(&spawn.name)) => id,
            _ => self.world.spawn(Some(&spawn.name)),
        };
        self.world.insert(
            id,
            MeshComponent {
                mesh_idx: first.mesh_idx,
                tex_idx: first.tex_idx,
            },
        );
        self.world.insert(id, StaticModelParts { parts });
        let (min, max) = spawn.mesh.bounds();
        self.world.insert(id, MeshLocalAabb { min, max });
        if let Some(t) = self.world.get_mut::<Transform>(id) {
            t.position = Vec3::from_array(spawn.position);
            t.rotation = Quat::from_array(spawn.rotation).normalize();
            t.scale = Vec3::from_array(spawn.scale);
        }
        self.scenario_entities.push(id);
        self.save_registry.register_meta(
            id,
            EntitySaveMeta {
                kind: "model".to_string(),
                path: MERGED_MARKER.to_string(),
                visual_model_path: None,
                entity_category: spawn.category,
                box_shape: None,
                merged_mesh: Some(spawn.mesh),
            },
        );
        self.entity_colision.insert(id, spawn.colision);
        if spawn.colision {
            self.sync_merged_collider(id, "static");
        }
        Ok(id)
    }

    /// Static collider with the real surface (openings stay passable).
    /// Returns `false` when `id` is not a merged entity or `body_type` needs a
    /// convex shape, so the caller keeps its box collider.
    pub(crate) fn sync_merged_collider(&mut self, id: EntityId, body_type: &str) -> bool {
        if body_type != "static" {
            return false;
        }
        let Some(mesh) = self
            .save_registry
            .meta
            .get(&id)
            .and_then(|meta| meta.merged_mesh.clone())
        else {
            return false;
        };
        let Some(t) = self.world.get::<Transform>(id).cloned() else {
            return false;
        };
        let (vertices, indices) = mesh.collision_triangles(t.scale);
        let vertices = vertices
            .into_iter()
            .map(|v| Vector::new(v.x, v.y, v.z))
            .collect();
        self.physics.set_entity_static_trimesh_oriented(
            id,
            t.position.to_array(),
            t.rotation,
            vertices,
            indices,
        );
        true
    }
}
