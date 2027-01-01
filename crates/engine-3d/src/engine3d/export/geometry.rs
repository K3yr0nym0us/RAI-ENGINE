//! Collects figures (`BoxShapeSnapshot`) and merged/sculpted meshes
//! (`MergedMesh`) of a selection into exportable geometry.

use std::collections::HashSet;

use glam::{Quat, Vec3};

use crate::engine3d::ecs::{EntityId, StaticModelParts, SurfacePbr, Transform, World};
use crate::engine3d::entity_save_meta::{EntitySaveMeta, EntitySaveRegistry};
use crate::engine3d::mesh::build_box_shape_cpu;

pub(crate) struct MaterialSource {
    pub color: [f32; 4],
    pub texture_path: Option<String>,
    pub pbr: Option<SurfacePbr>,
}

pub(crate) struct PrimitiveGeometry {
    /// Vertices in mesh space with the entity scale already baked in.
    pub positions: Vec<[f32; 3]>,
    /// Unit normals transformed by the inverse transpose of the scale.
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub material: MaterialSource,
}

pub(crate) struct EntityGeometry {
    /// Source entity id (`0` for virtual/fused geometry).
    pub entity_id: EntityId,
    pub name: String,
    pub position: Vec3,
    pub rotation: Quat,
    pub primitives: Vec<PrimitiveGeometry>,
}

pub(crate) struct CollectedScene {
    pub entities: Vec<EntityGeometry>,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
    pub warnings: Vec<String>,
}

struct RawSubmesh<'a> {
    color: [f32; 4],
    texture_path: Option<String>,
    positions: &'a [[f32; 3]],
    normals: &'a [[f32; 3]],
    uvs: &'a [[f32; 2]],
    indices: &'a [u32],
}

/// World placement of one entity. The scale is baked into the mesh so the
/// exported node only carries translation and rotation.
struct Frame {
    position: Vec3,
    rotation: Quat,
    scale: Vec3,
    inv_scale: Vec3,
    mirrored: bool,
}

impl Frame {
    fn from_transform(transform: &Transform) -> Option<Self> {
        let position = transform.position;
        let scale = transform.scale;
        let rotation = transform.rotation;
        if !position.to_array().iter().all(|v| v.is_finite())
            || !scale.to_array().iter().all(|v| v.is_finite())
            || !rotation.to_array().iter().all(|v| v.is_finite())
            || rotation.length_squared() < 1e-12
            || scale.x.abs() < 1e-9
            || scale.y.abs() < 1e-9
            || scale.z.abs() < 1e-9
        {
            return None;
        }
        Some(Self {
            position,
            rotation: rotation.normalize(),
            scale,
            inv_scale: Vec3::new(1.0 / scale.x, 1.0 / scale.y, 1.0 / scale.z),
            mirrored: scale.x * scale.y * scale.z < 0.0,
        })
    }
}

struct Bounds {
    min: Vec3,
    max: Vec3,
}

impl Bounds {
    fn include(&mut self, point: Vec3) {
        self.min = self.min.min(point);
        self.max = self.max.max(point);
    }
}

/// One entity being collected: its primitives, whether a part failed and the
/// shared selection bounds.
struct EntitySink<'a> {
    primitives: Vec<PrimitiveGeometry>,
    bounds: &'a mut Bounds,
    part_error: bool,
}

pub(crate) fn collect_scene(
    world: &World,
    registry: &EntitySaveRegistry,
    entity_ids: &[EntityId],
) -> CollectedScene {
    let mut entities = Vec::new();
    let mut bounds = Bounds {
        min: Vec3::MAX,
        max: Vec3::MIN,
    };
    let mut warnings = Vec::new();
    let mut seen = HashSet::new();

    for &id in entity_ids {
        if !seen.insert(id) {
            continue;
        }
        let name = world.name(id).unwrap_or("entity").to_string();
        let owner = format!("\"{name}\" ({id})");
        let Some(transform) = world.get::<Transform>(id) else {
            warnings.push(format!("Entity {id} skipped: it has no transform"));
            continue;
        };
        let Some(meta) = registry.meta.get(&id) else {
            warnings.push(format!(
                "Entity {owner} skipped: not a figure or a merged mesh"
            ));
            continue;
        };
        if meta.merged_mesh.is_none() && meta.box_shape.is_none() {
            if looks_imported(meta, world, id) {
                warnings.push(format!(
                    "Entity {owner} skipped: imported or skinned models are not exported"
                ));
            } else {
                warnings.push(format!(
                    "Entity {owner} skipped: not a figure or a merged mesh"
                ));
            }
            continue;
        }
        let Some(frame) = Frame::from_transform(transform) else {
            warnings.push(format!(
                "Entity {owner} skipped: non-finite or degenerate transform"
            ));
            continue;
        };
        let pbr = world.get::<SurfacePbr>(id).copied();
        let mut sink = EntitySink {
            primitives: Vec::new(),
            bounds: &mut bounds,
            part_error: false,
        };

        if let Some(mesh) = &meta.merged_mesh {
            for sub in &mesh.submeshes {
                let raw = RawSubmesh {
                    color: sub.color,
                    texture_path: clean_texture_path(sub.texture_path.as_deref()),
                    positions: &sub.positions,
                    normals: &sub.normals,
                    uvs: &sub.uvs,
                    indices: &sub.indices,
                };
                collect_primitive(&raw, pbr, &frame, &mut sink, &mut warnings, &owner);
            }
        } else if let Some(shape) = &meta.box_shape {
            let (vertices, indices, _) = build_box_shape_cpu(shape);
            let positions: Vec<[f32; 3]> = vertices.iter().map(|v| v.position).collect();
            let normals: Vec<[f32; 3]> = vertices.iter().map(|v| v.normal).collect();
            let uvs: Vec<[f32; 2]> = vertices.iter().map(|v| v.uv).collect();
            let raw = RawSubmesh {
                color: shape.color,
                texture_path: clean_texture_path(shape.texture_path.as_deref()),
                positions: &positions,
                normals: &normals,
                uvs: &uvs,
                indices: &indices,
            };
            collect_primitive(&raw, pbr, &frame, &mut sink, &mut warnings, &owner);
        }

        if sink.primitives.is_empty() {
            if !sink.part_error {
                warnings.push(format!("Entity {owner} skipped: it has no geometry"));
            }
            continue;
        }
        entities.push(EntityGeometry {
            entity_id: id,
            name,
            position: frame.position,
            rotation: frame.rotation,
            primitives: sink.primitives,
        });
    }

    CollectedScene {
        entities,
        bounds_min: bounds.min,
        bounds_max: bounds.max,
        warnings,
    }
}

/// Collects one already-fused merged mesh exactly as [`collect_scene`] would
/// after a real fusion, without touching any world or registry. The fused
/// entity has identity rotation and unit scale, inherits `pbr` from the first
/// source like fusion does, and the mesh is already centered on `position`.
pub(crate) fn collect_virtual_merged_scene(
    name: String,
    mesh: &crate::engine3d::merge::data::MergedMesh,
    position: Vec3,
    pbr: Option<SurfacePbr>,
) -> CollectedScene {
    let mut entities = Vec::new();
    let mut bounds = Bounds {
        min: Vec3::MAX,
        max: Vec3::MIN,
    };
    let mut warnings = Vec::new();
    let frame = Frame {
        position,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
        inv_scale: Vec3::ONE,
        mirrored: false,
    };
    let owner = format!("\"{name}\"");
    let mut sink = EntitySink {
        primitives: Vec::new(),
        bounds: &mut bounds,
        part_error: false,
    };
    for sub in &mesh.submeshes {
        let raw = RawSubmesh {
            color: sub.color,
            texture_path: clean_texture_path(sub.texture_path.as_deref()),
            positions: &sub.positions,
            normals: &sub.normals,
            uvs: &sub.uvs,
            indices: &sub.indices,
        };
        collect_primitive(&raw, pbr, &frame, &mut sink, &mut warnings, &owner);
    }
    if !sink.primitives.is_empty() {
        entities.push(EntityGeometry {
            entity_id: 0,
            name,
            position: frame.position,
            rotation: frame.rotation,
            primitives: sink.primitives,
        });
    } else if !sink.part_error {
        warnings.push(format!("Entity {owner} skipped: it has no geometry"));
    }
    CollectedScene {
        entities,
        bounds_min: bounds.min,
        bounds_max: bounds.max,
        warnings,
    }
}

fn collect_primitive(
    raw: &RawSubmesh<'_>,
    pbr: Option<SurfacePbr>,
    frame: &Frame,
    sink: &mut EntitySink<'_>,
    warnings: &mut Vec<String>,
    owner: &str,
) {
    match build_primitive(raw, pbr, frame, &mut *sink.bounds) {
        Ok(Some(primitive)) => sink.primitives.push(primitive),
        Ok(None) => {}
        Err(reason) => {
            sink.part_error = true;
            warnings.push(format!("Entity {owner} part skipped: {reason}"));
        }
    }
}

fn build_primitive(
    raw: &RawSubmesh<'_>,
    pbr: Option<SurfacePbr>,
    frame: &Frame,
    bounds: &mut Bounds,
) -> Result<Option<PrimitiveGeometry>, String> {
    if raw.positions.is_empty() || raw.indices.len() < 3 {
        return Ok(None);
    }
    let count = raw.positions.len();
    let mut positions = Vec::with_capacity(count);
    let mut normals = Vec::with_capacity(count);
    let mut uvs = Vec::with_capacity(count);
    for (i, p) in raw.positions.iter().enumerate() {
        if !p.iter().all(|v| v.is_finite()) {
            return Err("non-finite vertex position".to_string());
        }
        let scaled = Vec3::new(
            p[0] * frame.scale.x,
            p[1] * frame.scale.y,
            p[2] * frame.scale.z,
        );
        positions.push(scaled.to_array());
        bounds.include(frame.position + frame.rotation * scaled);

        let n = raw
            .normals
            .get(i)
            .copied()
            .unwrap_or([0.0, 1.0, 0.0])
            .map(|v| if v.is_finite() { v } else { 0.0 });
        // Inverse transpose of a diagonal scale; mirrored axes flip sign.
        let transformed = Vec3::new(
            n[0] * frame.inv_scale.x,
            n[1] * frame.inv_scale.y,
            n[2] * frame.inv_scale.z,
        )
        .try_normalize()
        .unwrap_or(Vec3::Y);
        normals.push(transformed.to_array());

        let uv = raw.uvs.get(i).copied().unwrap_or([0.0, 0.0]);
        uvs.push([
            if uv[0].is_finite() { uv[0] } else { 0.0 },
            if uv[1].is_finite() { uv[1] } else { 0.0 },
        ]);
    }

    let mut indices = Vec::with_capacity(raw.indices.len());
    for tri in raw.indices.as_chunks::<3>().0 {
        let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        if a >= count || b >= count || c >= count {
            continue;
        }
        let (a, b, c) = (a as u32, b as u32, c as u32);
        // A mirrored scale reverses handedness: swap two corners so the front
        // face keeps pointing outwards.
        if frame.mirrored {
            indices.extend_from_slice(&[a, c, b]);
        } else {
            indices.extend_from_slice(&[a, b, c]);
        }
    }
    if indices.is_empty() {
        return Ok(None);
    }

    Ok(Some(PrimitiveGeometry {
        positions,
        normals,
        uvs,
        indices,
        material: MaterialSource {
            color: raw.color,
            texture_path: raw.texture_path.clone(),
            pbr,
        },
    }))
}

fn clean_texture_path(path: Option<&str>) -> Option<String> {
    path.map(str::trim)
        .filter(|path| !path.is_empty())
        .map(str::to_string)
}

fn looks_imported(meta: &EntitySaveMeta, world: &World, id: EntityId) -> bool {
    meta.model_path().is_some()
        || meta.kind == "character"
        || world.get::<StaticModelParts>(id).is_some()
}
