//! Boolean union of textured parts (pure CPU).
//!
//! Positions go through Manifold; every input triangle carries the id of its
//! *surface* (a planar patch with one affine UV/normal mapping and material),
//! which Manifold preserves on each output triangle. UVs and normals are then
//! re-evaluated from that surface.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use glam::{DQuat, DVec2, DVec3};
use manifold_rust::manifold::Manifold;
use manifold_rust::types::{BooleanEngine, Error as ManifoldError, MeshGL64, OpType};

use super::data::{MAX_PARTS, MAX_SUBMESHES, MAX_VERTICES, MergedMesh, MergedPart, MergedSubmesh};

/// Vertices closer than this within a part are one vertex.
const WELD: f64 = 1e-5;
/// Parallel faces closer than this are made flush: the placement solver leaves
/// a 0.2 mm gap when it pushes a ghost out of an obstacle.
const SNAP: f64 = 5e-4;
/// `|cos|` above this means parallel planes (about 0.08 degrees).
const PARALLEL: f64 = 1.0 - 1e-6;
/// Differences below this are rounding for the boolean.
const TOLERANCE: f64 = 1e-6;

/// Color and texture of a surface.
#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    pub color: [f32; 4],
    pub texture_path: Option<String>,
    pub texture_repeat: [f32; 2],
}

/// World-space triangle, counter-clockwise seen from outside.
#[derive(Debug, Clone, Copy)]
pub struct SourceTriangle {
    pub p: [DVec3; 3],
    pub n: [DVec3; 3],
    pub uv: [DVec2; 3],
    pub material: usize,
}

/// Obstacle box of a part, in world space.
#[derive(Debug, Clone, Copy)]
pub struct PartBox {
    pub center: DVec3,
    pub rotation: DQuat,
    pub half: DVec3,
}

/// One solid to merge: a closed surface plus the boxes that describe it.
#[derive(Debug, Clone, Default)]
pub struct SourceSolid {
    pub triangles: Vec<SourceTriangle>,
    pub boxes: Vec<PartBox>,
}

#[derive(Debug)]
pub struct Union {
    pub mesh: MergedMesh,
    /// World position of the merged entity (center of its bounds).
    pub pivot: DVec3,
}

/// Position welding over a hash grid.
struct Welder {
    cells: HashMap<[i64; 3], Vec<u32>>,
    points: Vec<DVec3>,
}

impl Welder {
    fn new() -> Self {
        Self {
            cells: HashMap::new(),
            points: Vec::new(),
        }
    }

    fn index(&mut self, p: DVec3) -> u32 {
        let cell = (p / (WELD * 2.0)).floor().as_i64vec3().to_array();
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let key = [cell[0] + dx, cell[1] + dy, cell[2] + dz];
                    if let Some(&found) = self.cells.get(&key).and_then(|list| {
                        list.iter()
                            .find(|&&i| self.points[i as usize].distance(p) <= WELD)
                    }) {
                        return found;
                    }
                }
            }
        }
        let index = self.points.len() as u32;
        self.points.push(p);
        self.cells.entry(cell).or_default().push(index);
        index
    }
}

fn plane_of(p: &[DVec3; 3]) -> Option<(DVec3, f64)> {
    let cross = (p[1] - p[0]).cross(p[2] - p[0]);
    let length = cross.length();
    (length > 1e-10).then(|| {
        let normal = cross / length;
        (normal, normal.dot(p[0]))
    })
}

/// Shared planes, indexed by distance to the origin.
#[derive(Default)]
struct Planes {
    list: Vec<(DVec3, f64)>,
    buckets: HashMap<i64, Vec<usize>>,
}

impl Planes {
    fn id(&mut self, normal: DVec3, offset: f64) -> usize {
        for sign in [1.0, -1.0] {
            let key = (offset * sign / SNAP).floor() as i64;
            for k in key - 1..=key + 1 {
                for &i in self.buckets.get(&k).into_iter().flatten() {
                    let (n, d) = self.list[i];
                    if n.dot(normal) * sign > PARALLEL && (d - offset * sign).abs() < SNAP {
                        return i;
                    }
                }
            }
        }
        let i = self.list.len();
        self.list.push((normal, offset));
        self.buckets
            .entry((offset / SNAP).floor() as i64)
            .or_default()
            .push(i);
        i
    }
}

struct Indexed {
    points: Vec<DVec3>,
    /// Corner indices plus the source triangle they come from.
    triangles: Vec<([u32; 3], usize)>,
}

fn weld(solid: &SourceSolid) -> Indexed {
    let mut welder = Welder::new();
    let mut triangles = Vec::with_capacity(solid.triangles.len());
    for (source, triangle) in solid.triangles.iter().enumerate() {
        let ids = triangle.p.map(|p| welder.index(p));
        if ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2] {
            triangles.push((ids, source));
        }
    }
    Indexed {
        points: welder.points,
        triangles,
    }
}

/// Moves the vertices of near-coincident faces of different parts onto one
/// plane, so flush contacts are exact for the boolean.
fn snap_planes(solids: &mut [Indexed]) {
    let mut planes = Planes::default();
    let mut incident: Vec<HashMap<u32, Vec<usize>>> = Vec::with_capacity(solids.len());
    for solid in solids.iter() {
        let mut per_vertex: HashMap<u32, Vec<usize>> = HashMap::new();
        for (ids, _) in &solid.triangles {
            let corners = ids.map(|i| solid.points[i as usize]);
            let Some((normal, offset)) = plane_of(&corners) else {
                continue;
            };
            let id = planes.id(normal, offset);
            for &v in ids {
                let list = per_vertex.entry(v).or_default();
                if !list.contains(&id) {
                    list.push(id);
                }
            }
        }
        incident.push(per_vertex);
    }
    for (solid, per_vertex) in solids.iter_mut().zip(incident) {
        for (vertex, ids) in per_vertex {
            let mut p = solid.points[vertex as usize];
            for _ in 0..4 {
                for &id in &ids {
                    let (normal, offset) = planes.list[id];
                    let distance = normal.dot(p) - offset;
                    if distance.abs() < SNAP {
                        p -= normal * distance;
                    }
                }
            }
            solid.points[vertex as usize] = p;
        }
    }
}

/// Planar patch with one affine UV/normal mapping.
struct Surface {
    p: [DVec3; 3],
    n: [DVec3; 3],
    uv: [DVec2; 3],
    plane: DVec3,
    offset: f64,
    material: usize,
}

impl Surface {
    /// Barycentric coordinates of `q` projected on the base triangle; values
    /// outside it extrapolate the affine mapping.
    fn weights(&self, q: DVec3) -> [f64; 3] {
        let (e0, e1, e2) = (self.p[1] - self.p[0], self.p[2] - self.p[0], q - self.p[0]);
        let (d00, d01, d11) = (e0.dot(e0), e0.dot(e1), e1.dot(e1));
        let (d20, d21) = (e2.dot(e0), e2.dot(e1));
        let denominator = d00 * d11 - d01 * d01;
        let v = (d11 * d20 - d01 * d21) / denominator;
        let w = (d00 * d21 - d01 * d20) / denominator;
        [1.0 - v - w, v, w]
    }

    fn attributes(&self, q: DVec3) -> (DVec3, DVec2) {
        let [a, b, c] = self.weights(q);
        let normal = self.n[0] * a + self.n[1] * b + self.n[2] * c;
        let uv = self.uv[0] * a + self.uv[1] * b + self.uv[2] * c;
        (normal.normalize_or(self.plane), uv)
    }
}

fn surfaces_of(
    solid: &SourceSolid,
    indexed: &Indexed,
    surfaces: &mut Vec<Surface>,
) -> Vec<(usize, [u32; 3])> {
    let first = surfaces.len();
    let mut out = Vec::with_capacity(indexed.triangles.len());
    for &(ids, source) in &indexed.triangles {
        let p = ids.map(|i| indexed.points[i as usize]);
        let Some((plane, offset)) = plane_of(&p) else {
            // Zero-area triangle left by snapping: it still closes the surface.
            out.push((usize::MAX, ids));
            continue;
        };
        let triangle = &solid.triangles[source];
        let matches = |surface: &Surface| {
            surface.material == triangle.material
                && surface.plane.dot(plane) > 1.0 - 1e-9
                && (surface.offset - offset).abs() < 1e-6
                && (0..3).all(|k| {
                    let (n, uv) = surface.attributes(p[k]);
                    n.distance(triangle.n[k].normalize_or(plane)) < 2e-3
                        && uv.distance(triangle.uv[k]) < 2e-3
                })
        };
        let found = surfaces[first..].iter().rposition(matches);
        let id = found.map_or_else(
            || {
                surfaces.push(Surface {
                    p,
                    n: triangle.n,
                    uv: triangle.uv,
                    plane,
                    offset,
                    material: triangle.material,
                });
                surfaces.len() - 1
            },
            |i| first + i,
        );
        out.push((id, ids));
    }
    out
}

fn to_manifold(points: &[DVec3], triangles: &[(usize, [u32; 3])]) -> Result<Manifold, String> {
    let fallback = triangles
        .iter()
        .map(|t| t.0)
        .find(|&id| id != usize::MAX)
        .ok_or("A part has no surface")?;
    let mesh = MeshGL64 {
        num_prop: 3,
        vert_properties: points.iter().flat_map(|p| p.to_array()).collect(),
        tri_verts: triangles.iter().flat_map(|t| t.1.map(u64::from)).collect(),
        face_id: triangles
            .iter()
            .map(|t| if t.0 == usize::MAX { fallback } else { t.0 } as u64)
            .collect(),
        tolerance: TOLERANCE,
        ..Default::default()
    };
    let solid = Manifold::from_mesh_gl64_robust(&mesh);
    if solid.status() != ManifoldError::NoError || solid.is_empty() {
        return Err(format!(
            "A part is not a closed solid ({:?})",
            solid.status()
        ));
    }
    Ok(solid)
}

/// Error returned when a background boolean operation is cancelled.
pub(crate) const MERGE_CANCELLED: &str = "Fusion cancelled";

/// Unites `solids` into one mesh per material. Fails instead of returning a
/// grouping that is not a real union.
pub fn union_solids(solids: &[SourceSolid], materials: &[Material]) -> Result<Union, String> {
    union_solids_with_progress(solids, materials, &AtomicBool::new(false), |_, _| {})
}

/// Subtracts `cutter` from `object` in place, keeping the object's pivot (its
/// local origin) and its part boxes. Cutter triangles carry their material
/// index like the object's own triangles. Fails when the boolean would remove
/// the whole object or when the cutter does not touch it.
pub fn subtract_solid_with_progress(
    object: &SourceSolid,
    cutter: &SourceSolid,
    materials: &[Material],
    cancel: &AtomicBool,
    mut progress: impl FnMut(u32, u32),
) -> Result<MergedMesh, String> {
    let box_count = object.boxes.len();
    if box_count == 0 || box_count > MAX_PARTS {
        return Err("Invalid object parts".into());
    }
    if cutter.triangles.is_empty() {
        return Err("The cut shape has no geometry".into());
    }
    let corner_count = (object.triangles.len() + cutter.triangles.len()) * 3;
    if corner_count > MAX_VERTICES * 3 {
        return Err("The object is too detailed to cut".into());
    }
    let finite = object
        .triangles
        .iter()
        .chain(cutter.triangles.iter())
        .all(|t| t.p.iter().all(|p| p.is_finite()) && t.material < materials.len());
    if !finite {
        return Err("The object has invalid geometry".into());
    }
    let cancelled = || cancel.load(Ordering::Relaxed);
    if cancelled() {
        return Err(MERGE_CANCELLED.into());
    }
    let mut indexed = vec![weld(object), weld(cutter)];
    snap_planes(&mut indexed);
    if cancelled() {
        return Err(MERGE_CANCELLED.into());
    }
    let mut surfaces = Vec::new();
    let object_triangles = surfaces_of(object, &indexed[0], &mut surfaces);
    let cutter_surface_start = surfaces.len();
    let cutter_triangles = surfaces_of(cutter, &indexed[1], &mut surfaces);
    // Subtract flips the cutter triangles in the result, so its outward
    // normals become the inward normals of the hole walls.
    for surface in &mut surfaces[cutter_surface_start..] {
        surface.n = surface.n.map(|n| -n);
        surface.plane = -surface.plane;
    }
    if cancelled() {
        return Err(MERGE_CANCELLED.into());
    }
    progress(1, 2);
    let object_solid = to_manifold(&indexed[0].points, &object_triangles)?;
    let cutter_solid = to_manifold(&indexed[1].points, &cutter_triangles)?;
    let before = object_solid.volume();
    if before <= 0.0 {
        return Err("The object has no volume".into());
    }
    if cutter_solid.volume() <= 0.0 {
        return Err("The cut shape has no volume".into());
    }
    if cancelled() {
        return Err(MERGE_CANCELLED.into());
    }
    let result =
        object_solid.boolean_with_engine(&cutter_solid, OpType::Subtract, BooleanEngine::Auto);
    if cancelled() {
        return Err(MERGE_CANCELLED.into());
    }
    if result.status() != ManifoldError::NoError {
        return Err("The boolean cut of these shapes failed".into());
    }
    if result.is_empty() {
        return Err("The cut would delete the whole object".into());
    }
    let after = result.volume();
    if after <= (before * 1e-6).max(1e-9) {
        return Err("The cut would delete the whole object".into());
    }
    if before - after <= 1e-6 + before * 1e-5 {
        return Err("The cut missed the object".into());
    }
    let slack = 1e-6 + before * 1e-4;
    if after > before + slack {
        return Err("The boolean cut of these shapes failed".into());
    }
    let out = result.get_mesh_gl64(-1);
    let stride = out.num_prop as usize;
    let point = |i: u64| {
        let at = i as usize * stride;
        DVec3::new(
            out.vert_properties[at],
            out.vert_properties[at + 1],
            out.vert_properties[at + 2],
        )
    };
    if stride < 3 || out.face_id.len() * 3 != out.tri_verts.len() {
        return Err("The boolean cut returned an incomplete mesh".into());
    }
    let mut builders: Vec<SubmeshBuilder> = materials.iter().map(SubmeshBuilder::new).collect();
    for (tri, &face) in out.tri_verts.as_chunks::<3>().0.iter().zip(&out.face_id) {
        let surface = surfaces
            .get(face as usize)
            .ok_or("The boolean cut lost a surface")?;
        for &i in tri {
            let p = point(i);
            let (normal, uv) = surface.attributes(p);
            builders[surface.material].push(p, normal, uv);
        }
    }
    let submeshes: Vec<MergedSubmesh> = builders
        .into_iter()
        .filter(|b| !b.sub.indices.is_empty())
        .map(|b| b.sub)
        .collect();
    if submeshes.len() > MAX_SUBMESHES {
        return Err("Too many different materials to cut".into());
    }
    let parts = object
        .boxes
        .iter()
        .map(|b| MergedPart {
            center: b.center.as_vec3().to_array(),
            rotation: b.rotation.normalize().as_quat().to_array(),
            half: b.half.abs().as_vec3().to_array(),
        })
        .collect();
    let mesh = MergedMesh {
        submeshes,
        parts,
        origin: None,
    };
    mesh.validate()?;
    progress(2, 2);
    Ok(mesh)
}

/// Same as [`union_solids`] with cancellation checks between parts and a
/// progress callback `(done, total)` where `done` is the parts united so far.
pub fn union_solids_with_progress(
    solids: &[SourceSolid],
    materials: &[Material],
    cancel: &AtomicBool,
    mut progress: impl FnMut(u32, u32),
) -> Result<Union, String> {
    if solids.is_empty() {
        return Err("Nothing to fuse".into());
    }
    let box_count: usize = solids.iter().map(|s| s.boxes.len()).sum();
    if box_count == 0 || box_count > MAX_PARTS {
        return Err("Too many parts to fuse".into());
    }
    let corner_count: usize = solids.iter().map(|s| s.triangles.len() * 3).sum();
    if corner_count > MAX_VERTICES * 3 {
        return Err("The selection is too detailed to fuse".into());
    }
    let finite = solids
        .iter()
        .flat_map(|s| &s.triangles)
        .all(|t| t.p.iter().all(|p| p.is_finite()) && t.material < materials.len());
    if !finite {
        return Err("A part has invalid geometry".into());
    }
    let cancelled = || cancel.load(Ordering::Relaxed);
    if cancelled() {
        return Err(MERGE_CANCELLED.into());
    }

    let mut indexed: Vec<Indexed> = solids.iter().map(weld).collect();
    snap_planes(&mut indexed);
    if cancelled() {
        return Err(MERGE_CANCELLED.into());
    }

    let total = solids.len() as u32;
    let mut surfaces = Vec::new();
    let mut united: Option<Manifold> = None;
    let (mut total_volume, mut largest_volume) = (0.0f64, 0.0f64);
    for (index, (solid, mesh)) in solids.iter().zip(&indexed).enumerate() {
        if cancelled() {
            return Err(MERGE_CANCELLED.into());
        }
        let triangles = surfaces_of(solid, mesh, &mut surfaces);
        let next = to_manifold(&mesh.points, &triangles)?;
        let volume = next.volume();
        if volume <= 0.0 {
            return Err("A part is inside out or has no volume".into());
        }
        total_volume += volume;
        largest_volume = largest_volume.max(volume);
        united = Some(match united {
            None => next,
            Some(current) => current.boolean_with_engine(&next, OpType::Add, BooleanEngine::Auto),
        });
        progress(index as u32 + 1, total);
    }
    if cancelled() {
        return Err(MERGE_CANCELLED.into());
    }
    let united = united.ok_or("Nothing to fuse")?;
    let slack = 1e-6 + total_volume * 1e-4;
    let volume = united.volume();
    if united.status() != ManifoldError::NoError
        || united.is_empty()
        || volume > total_volume + slack
        || volume < largest_volume - slack
    {
        return Err("The boolean union of these shapes failed".into());
    }

    let out = united.get_mesh_gl64(-1);
    let stride = out.num_prop as usize;
    let point = |i: u64| {
        let at = i as usize * stride;
        DVec3::new(
            out.vert_properties[at],
            out.vert_properties[at + 1],
            out.vert_properties[at + 2],
        )
    };
    if stride < 3 || out.face_id.len() * 3 != out.tri_verts.len() {
        return Err("The boolean union returned an incomplete mesh".into());
    }
    let (mut min, mut max) = (DVec3::MAX, DVec3::MIN);
    for &i in &out.tri_verts {
        min = min.min(point(i));
        max = max.max(point(i));
    }
    let pivot = (min + max) * 0.5;

    let mut builders: Vec<SubmeshBuilder> = materials.iter().map(SubmeshBuilder::new).collect();
    for (tri, &face) in out.tri_verts.as_chunks::<3>().0.iter().zip(&out.face_id) {
        let surface = surfaces
            .get(face as usize)
            .ok_or("The boolean union lost a surface")?;
        for &i in tri {
            let p = point(i);
            let (normal, uv) = surface.attributes(p);
            builders[surface.material].push(p - pivot, normal, uv);
        }
    }
    let submeshes: Vec<MergedSubmesh> = builders
        .into_iter()
        .filter(|b| !b.sub.indices.is_empty())
        .map(|b| b.sub)
        .collect();
    if submeshes.len() > MAX_SUBMESHES {
        return Err("Too many different materials to merge".into());
    }

    let parts = solids
        .iter()
        .flat_map(|s| &s.boxes)
        .map(|b| MergedPart {
            center: (b.center - pivot).as_vec3().to_array(),
            rotation: b.rotation.normalize().as_quat().to_array(),
            half: b.half.abs().as_vec3().to_array(),
        })
        .collect();
    let mesh = MergedMesh {
        submeshes,
        parts,
        origin: None,
    };
    mesh.validate()?;
    Ok(Union { mesh, pivot })
}

struct SubmeshBuilder {
    sub: MergedSubmesh,
    seen: HashMap<[i64; 8], u32>,
}

impl SubmeshBuilder {
    fn new(material: &Material) -> Self {
        Self {
            sub: MergedSubmesh {
                color: material.color,
                texture_path: material.texture_path.clone(),
                texture_repeat: material.texture_repeat,
                positions: Vec::new(),
                normals: Vec::new(),
                uvs: Vec::new(),
                indices: Vec::new(),
            },
            seen: HashMap::new(),
        }
    }

    fn push(&mut self, p: DVec3, n: DVec3, uv: DVec2) {
        let q = |v: f64| (v * 1e5).round() as i64;
        let key = [
            q(p.x),
            q(p.y),
            q(p.z),
            q(n.x),
            q(n.y),
            q(n.z),
            q(uv.x),
            q(uv.y),
        ];
        let index = *self.seen.entry(key).or_insert_with(|| {
            self.sub.positions.push(p.as_vec3().to_array());
            self.sub.normals.push(n.as_vec3().to_array());
            self.sub.uvs.push(uv.as_vec2().to_array());
            (self.sub.positions.len() - 1) as u32
        });
        self.sub.indices.push(index);
    }
}
