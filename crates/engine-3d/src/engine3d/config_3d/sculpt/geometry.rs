//! Pure sculpt geometry: adaptive subdivision and brush dabs over a
//! [`MergedMesh`]. Vertices split by hard edges, UV seams or materials are
//! welded by position, so both splits and displacements stay watertight.

use std::collections::{HashMap, HashSet};

use glam::{Quat, Vec3};
use rai_engine_core::sculpt::{SCULPT_MAX_TRIANGLES, SCULPT_MAX_VERTICES, SculptMode};

use crate::engine3d::merge::data::{MergedMesh, MergedPart, MergedSubmesh};

/// Distance under which two vertices are the same surface point.
const WELD_DISTANCE: f32 = 1e-4;
const WELD_CELL: f32 = 1e-3;
const MAX_SPLIT_PASSES: usize = 10;
const MAX_COORD: f32 = 10_000.0;
/// Faces within this angle of each other share smooth normals.
const CREASE_COS: f32 = 0.5;
/// Surface facing further away from the brush than this is left alone.
const BACKFACE_COS: f32 = -0.3;

/// One dab in the entity's scaled local space (rigid with respect to world).
#[derive(Debug, Clone, Copy)]
pub struct Dab {
    pub mode: SculptMode,
    pub center: Vec3,
    pub radius: f32,
    /// Fraction of the radius over which the brush fades out.
    pub falloff: f32,
    /// Fraction of the radius moved (displacing modes) or blend factor.
    pub amount: f32,
    /// Unit direction of push, pull and flatten; `None` = surface normal.
    pub direction: Option<Vec3>,
    pub invert: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DabResult {
    pub changed: bool,
    /// Subdivision stopped at the vertex or triangle cap.
    pub capped: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub vertices: usize,
    pub triangles: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            vertices: SCULPT_MAX_VERTICES,
            triangles: SCULPT_MAX_TRIANGLES,
        }
    }
}

pub fn vertex_count(mesh: &MergedMesh) -> usize {
    mesh.submeshes.iter().map(|s| s.positions.len()).sum()
}

pub fn triangle_count(mesh: &MergedMesh) -> usize {
    mesh.submeshes.iter().map(|s| s.indices.len() / 3).sum()
}

/// 1 at the centre, 0 at the rim and beyond.
pub fn brush_weight(distance: f32, radius: f32, falloff: f32) -> f32 {
    let t = distance / radius;
    if t >= 1.0 {
        return 0.0;
    }
    let edge = falloff.clamp(0.01, 1.0);
    let x = ((1.0 - t) / edge).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Group id of every vertex (all submeshes in order) and the point of each.
struct Weld {
    of: Vec<u32>,
    base: Vec<usize>,
    points: Vec<Vec3>,
}

impl Weld {
    /// Welds coincident vertices and snaps them to one exact position.
    fn new(mesh: &mut MergedMesh) -> Self {
        let total = vertex_count(mesh);
        let mut cells: HashMap<[i32; 3], Vec<u32>> = HashMap::with_capacity(total);
        let mut weld = Self {
            of: Vec::with_capacity(total),
            base: Vec::with_capacity(mesh.submeshes.len()),
            points: Vec::new(),
        };
        let cell = |v: f32| (v / WELD_CELL).floor() as i32;
        for sub in &mut mesh.submeshes {
            weld.base.push(weld.of.len());
            for position in &mut sub.positions {
                let p = Vec3::from_array(*position);
                let lo = (p - WELD_DISTANCE).to_array().map(cell);
                let hi = (p + WELD_DISTANCE).to_array().map(cell);
                let mut found = None;
                'search: for x in lo[0]..=hi[0] {
                    for y in lo[1]..=hi[1] {
                        for z in lo[2]..=hi[2] {
                            let Some(ids) = cells.get(&[x, y, z]) else {
                                continue;
                            };
                            found = ids.iter().copied().find(|&id| {
                                weld.points[id as usize].distance_squared(p)
                                    <= WELD_DISTANCE * WELD_DISTANCE
                            });
                            if found.is_some() {
                                break 'search;
                            }
                        }
                    }
                }
                let id = found.unwrap_or_else(|| {
                    let id = weld.points.len() as u32;
                    weld.points.push(p);
                    cells.entry(p.to_array().map(cell)).or_default().push(id);
                    id
                });
                *position = weld.points[id as usize].to_array();
                weld.of.push(id);
            }
        }
        weld
    }

    fn group(&self, sub: usize, vertex: u32) -> u32 {
        self.of[self.base[sub] + vertex as usize]
    }

    fn triangles<'a>(&'a self, mesh: &'a MergedMesh) -> impl Iterator<Item = [u32; 3]> + 'a {
        mesh.submeshes.iter().enumerate().flat_map(move |(sub, s)| {
            s.indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(move |t| t.map(|v| self.group(sub, v)))
        })
    }
}

fn edge_key(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

fn segment_distance(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

fn distance_to_triangle(p: Vec3, [a, b, c]: [Vec3; 3]) -> f32 {
    let n = (b - a).cross(c - a);
    let area = n.length_squared();
    if area > 1e-20 {
        let inside = [(a, b), (b, c), (c, a)]
            .iter()
            .all(|&(u, v)| (v - u).cross(p - u).dot(n) >= 0.0);
        if inside {
            return (p - a).dot(n).abs() / area.sqrt();
        }
    }
    segment_distance(p, a, b)
        .min(segment_distance(p, b, c))
        .min(segment_distance(p, c, a))
}

/// Splits the long edges of the brushed triangles until they reach
/// `target` (scaled metres). Neighbours of a split edge are split too.
/// Returns whether a cap stopped it and the weld of the resulting mesh.
fn subdivide(
    mesh: &mut MergedMesh,
    scale: Vec3,
    dab: &Dab,
    target: f32,
    limits: Limits,
) -> (bool, Weld) {
    for _ in 0..MAX_SPLIT_PASSES {
        let weld = Weld::new(mesh);
        let mut long: HashMap<(u32, u32), f32> = HashMap::new();
        for tri in weld.triangles(mesh) {
            let p = tri.map(|g| weld.points[g as usize] * scale);
            let short = (0..3).all(|k| p[k].distance_squared(p[(k + 1) % 3]) <= target * target);
            if short || distance_to_triangle(dab.center, p) > dab.radius {
                continue;
            }
            for k in 0..3 {
                let length = p[k].distance(p[(k + 1) % 3]);
                if length > target {
                    long.insert(edge_key(tri[k], tri[(k + 1) % 3]), length);
                }
            }
        }
        if long.is_empty() {
            return (false, weld);
        }
        // Each split edge adds at most one triangle and one vertex per user.
        let mut users: HashMap<(u32, u32), usize> = HashMap::new();
        for tri in weld.triangles(mesh) {
            for k in 0..3 {
                let key = edge_key(tri[k], tri[(k + 1) % 3]);
                if long.contains_key(&key) {
                    *users.entry(key).or_default() += 1;
                }
            }
        }
        let mut order: Vec<((u32, u32), f32)> = long.into_iter().collect();
        order.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        let (mut vertices, mut triangles) = (vertex_count(mesh), triangle_count(mesh));
        let mut marked: HashSet<(u32, u32)> = HashSet::new();
        let mut capped = false;
        for (key, _) in order {
            let added = users.get(&key).copied().unwrap_or(0);
            if vertices + added > limits.vertices || triangles + added > limits.triangles {
                capped = true;
                break;
            }
            vertices += added;
            triangles += added;
            marked.insert(key);
        }
        if marked.is_empty() {
            return (capped, weld);
        }
        for (index, sub) in mesh.submeshes.iter_mut().enumerate() {
            split_submesh(sub, &weld, index, &marked);
        }
        if capped {
            return (true, Weld::new(mesh));
        }
    }
    (false, Weld::new(mesh))
}

fn split_submesh(sub: &mut MergedSubmesh, weld: &Weld, index: usize, marked: &HashSet<(u32, u32)>) {
    let mut midpoints: HashMap<(u32, u32), u32> = HashMap::new();
    let mut indices = Vec::with_capacity(sub.indices.len());
    let old = std::mem::take(&mut sub.indices);
    for tri in old.as_chunks::<3>().0 {
        let groups = tri.map(|v| weld.group(index, v));
        let mut mid = [None; 3];
        for k in 0..3 {
            if !marked.contains(&edge_key(groups[k], groups[(k + 1) % 3])) {
                continue;
            }
            let (a, b) = (tri[k], tri[(k + 1) % 3]);
            mid[k] = Some(*midpoints.entry(edge_key(a, b)).or_insert_with(|| {
                let (a, b) = (a as usize, b as usize);
                let id = sub.positions.len() as u32;
                let position =
                    (Vec3::from_array(sub.positions[a]) + Vec3::from_array(sub.positions[b])) * 0.5;
                let normal = (Vec3::from_array(sub.normals[a]) + Vec3::from_array(sub.normals[b]))
                    .normalize_or_zero();
                let uv = [
                    (sub.uvs[a][0] + sub.uvs[b][0]) * 0.5,
                    (sub.uvs[a][1] + sub.uvs[b][1]) * 0.5,
                ];
                sub.positions.push(position.to_array());
                sub.normals.push(normal.to_array());
                sub.uvs.push(uv);
                id
            }));
        }
        let count = mid.iter().flatten().count();
        // Rotate so that the split edges are the first ones.
        let first = match count {
            1 => mid.iter().position(Option::is_some).unwrap_or(0),
            2 => (mid.iter().position(Option::is_none).unwrap_or(0) + 1) % 3,
            _ => 0,
        };
        let v = [0, 1, 2].map(|k| tri[(first + k) % 3]);
        let m = [0, 1, 2].map(|k| mid[(first + k) % 3]);
        match m {
            [Some(a), None, None] => indices.extend([v[0], a, v[2], a, v[1], v[2]]),
            [Some(a), Some(b), None] => {
                indices.extend([a, v[1], b]);
                let at = |i: u32| Vec3::from_array(sub.positions[i as usize]);
                if at(v[0]).distance_squared(at(b)) <= at(a).distance_squared(at(v[2])) {
                    indices.extend([v[0], a, b, v[0], b, v[2]]);
                } else {
                    indices.extend([v[0], a, v[2], a, b, v[2]]);
                }
            }
            [Some(a), Some(b), Some(c)] => {
                indices.extend([v[0], a, c, a, v[1], b, c, b, v[2], a, b, c]);
            }
            _ => indices.extend_from_slice(tri),
        }
    }
    sub.indices = indices;
}

/// Applies one dab. Positions are stored unscaled; `scale` is the entity's.
pub fn apply_dab(
    mesh: &mut MergedMesh,
    scale: Vec3,
    dab: &Dab,
    target_edge: f32,
    limits: Limits,
) -> DabResult {
    let mut result = DabResult::default();
    let usable = scale.is_finite()
        && scale.abs().min_element() > 1e-4
        && dab.center.is_finite()
        && dab.radius > 0.0
        && dab.amount > 0.0;
    let touched = usable
        && mesh.submeshes.iter().any(|sub| {
            sub.indices.as_chunks::<3>().0.iter().any(|t| {
                let p = t.map(|i| Vec3::from_array(sub.positions[i as usize]) * scale);
                distance_to_triangle(dab.center, p) < dab.radius
            })
        });
    if !touched {
        return result;
    }
    let before = vertex_count(mesh);
    let old_counts: Vec<usize> = mesh.submeshes.iter().map(|s| s.positions.len()).collect();
    let (capped, weld) = subdivide(mesh, scale, dab, target_edge, limits);
    result.capped = capped;
    let count = weld.points.len();
    let scaled: Vec<Vec3> = weld.points.iter().map(|p| *p * scale).collect();
    let sign = if scale.x * scale.y * scale.z < 0.0 {
        -1.0
    } else {
        1.0
    };
    let mut normals = vec![Vec3::ZERO; count];
    let mut neighbours: Vec<Vec<u32>> = if dab.mode == SculptMode::Smooth {
        vec![Vec::new(); count]
    } else {
        Vec::new()
    };
    for tri in weld.triangles(mesh) {
        let [a, b, c] = tri.map(|g| scaled[g as usize]);
        let face = (b - a).cross(c - a) * sign;
        for k in 0..3 {
            let g = tri[k] as usize;
            normals[g] += face;
            if !neighbours.is_empty() {
                for other in [tri[(k + 1) % 3], tri[(k + 2) % 3]] {
                    if !neighbours[g].contains(&other) {
                        neighbours[g].push(other);
                    }
                }
            }
        }
    }
    for n in &mut normals {
        *n = n.normalize_or_zero();
    }

    let weights: Vec<(usize, f32)> = (0..count)
        .filter_map(|g| {
            let w = brush_weight(scaled[g].distance(dab.center), dab.radius, dab.falloff);
            (w > 0.0).then_some((g, w))
        })
        .collect();
    let Some(nearest) = weights.iter().map(|&(g, _)| g).min_by(|&a, &b| {
        scaled[a]
            .distance_squared(dab.center)
            .total_cmp(&scaled[b].distance_squared(dab.center))
    }) else {
        result.changed = vertex_count(mesh) != before;
        if result.changed {
            refresh_normals(mesh, &weld, &HashSet::new(), &old_counts);
        }
        return result;
    };
    let facing = normals[nearest];
    let front: Vec<(usize, f32)> = weights
        .into_iter()
        .filter(|&(g, _)| normals[g].dot(facing) > BACKFACE_COS)
        .collect();
    let brush_normal = dab
        .direction
        .unwrap_or_else(|| {
            front
                .iter()
                .fold(Vec3::ZERO, |sum, &(g, w)| sum + normals[g] * w)
        })
        .try_normalize()
        .unwrap_or(facing);
    let total_weight: f32 = front.iter().map(|&(_, w)| w).sum();
    let centroid = front
        .iter()
        .fold(Vec3::ZERO, |sum, &(g, w)| sum + scaled[g] * w)
        / total_weight.max(1e-6);

    let step = dab.amount * dab.radius;
    let blend = dab.amount.min(1.0);
    let flip = if dab.invert { -1.0 } else { 1.0 };
    let mut moved: HashMap<u32, Vec3> = HashMap::new();
    for &(g, w) in &front {
        let p = scaled[g];
        let next = match dab.mode {
            SculptMode::Pull => p + brush_normal * (step * w * flip),
            SculptMode::Push => p - brush_normal * (step * w * flip),
            SculptMode::Inflate => p + normals[g] * (step * w * flip),
            SculptMode::Smooth => {
                let around = &neighbours[g];
                if around.is_empty() {
                    continue;
                }
                let average = around
                    .iter()
                    .fold(Vec3::ZERO, |sum, &n| sum + scaled[n as usize])
                    / around.len() as f32;
                p.lerp(average, blend * w)
            }
            SculptMode::Flatten => {
                p - brush_normal * ((p - centroid).dot(brush_normal) * blend * w)
            }
            SculptMode::Pinch => {
                let mut pull = dab.center - p;
                pull -= brush_normal * pull.dot(brush_normal);
                p + pull * (blend * w * 0.5 * flip)
            }
        };
        if next.is_finite() && next.abs().max_element() <= MAX_COORD && next.distance(p) > 1e-6 {
            moved.insert(g as u32, next / scale);
        }
    }

    let mut base = 0;
    for sub in &mut mesh.submeshes {
        for (v, position) in sub.positions.iter_mut().enumerate() {
            if let Some(p) = moved.get(&weld.of[base + v]) {
                *position = p.to_array();
            }
        }
        base += sub.positions.len();
    }
    result.changed = !moved.is_empty() || vertex_count(mesh) != before;
    if result.changed {
        let groups: HashSet<u32> = moved.keys().copied().collect();
        refresh_normals(mesh, &weld, &groups, &old_counts);
        grow_parts(mesh);
    }
    result
}

/// Recomputes the normals of the vertices next to a moved point or added by
/// subdivision; the rest keep their original ones.
fn refresh_normals(mesh: &mut MergedMesh, weld: &Weld, moved: &HashSet<u32>, old_counts: &[usize]) {
    let count = weld.points.len();
    let positions: Vec<Vec3> = mesh
        .submeshes
        .iter()
        .flat_map(|s| s.positions.iter().map(|p| Vec3::from_array(*p)))
        .collect();
    let mut faces: Vec<Vec<Vec3>> = vec![Vec::new(); count];
    let mut own = vec![Vec3::ZERO; positions.len()];
    let mut dirty = vec![false; count];
    for (s, sub) in mesh.submeshes.iter().enumerate() {
        let base = weld.base[s];
        for tri in sub.indices.as_chunks::<3>().0 {
            let ids = tri.map(|v| base + v as usize);
            let [a, b, c] = ids.map(|i| positions[i]);
            let face = (b - a).cross(c - a);
            let groups = ids.map(|i| weld.of[i]);
            let stale = groups.iter().any(|g| moved.contains(g))
                || tri.iter().any(|&v| v as usize >= old_counts[s]);
            for k in 0..3 {
                faces[groups[k] as usize].push(face);
                own[ids[k]] += face;
                dirty[groups[k] as usize] |= stale;
            }
        }
    }
    for (s, sub) in mesh.submeshes.iter_mut().enumerate() {
        let base = weld.base[s];
        for (v, normal) in sub.normals.iter_mut().enumerate() {
            let group = weld.of[base + v] as usize;
            if !dirty[group] {
                continue;
            }
            let mine = own[base + v].normalize_or_zero();
            let smooth = faces[group]
                .iter()
                .filter(|f| f.normalize_or_zero().dot(mine) > CREASE_COS)
                .fold(Vec3::ZERO, |sum, &f| sum + f);
            if let Some(n) = smooth.try_normalize().or_else(|| mine.try_normalize()) {
                *normal = n.to_array();
            }
        }
    }
}

fn part_frame(part: &MergedPart) -> (Vec3, Quat, Vec3) {
    (
        Vec3::from_array(part.center),
        part.rotation(),
        Vec3::from_array(part.half),
    )
}

/// Keeps the placement boxes around the sculpted surface. A single box is
/// refitted; several only grow, so their openings stay free.
pub fn grow_parts(mesh: &mut MergedMesh) {
    if let [part] = mesh.parts.as_mut_slice() {
        let (center, rotation, _) = part_frame(part);
        let (mut min, mut max) = (Vec3::MAX, Vec3::MIN);
        for p in mesh.submeshes.iter().flat_map(|s| &s.positions) {
            let q = rotation.inverse() * (Vec3::from_array(*p) - center);
            min = min.min(q);
            max = max.max(q);
        }
        if min.cmple(max).all() {
            part.center = (center + rotation * ((min + max) * 0.5)).to_array();
            part.half = ((max - min) * 0.5).to_array();
        }
        return;
    }
    let frames: Vec<(Vec3, Quat, Vec3)> = mesh.parts.iter().map(part_frame).collect();
    let mut bounds: Vec<(Vec3, Vec3)> = frames.iter().map(|f| (-f.2, f.2)).collect();
    for p in mesh.submeshes.iter().flat_map(|s| &s.positions) {
        let p = Vec3::from_array(*p);
        let local = |i: usize| frames[i].1.inverse() * (p - frames[i].0);
        let outside = |i: usize| (local(i).abs() - frames[i].2).max(Vec3::ZERO).length();
        let Some(best) = (0..frames.len()).min_by(|&a, &b| outside(a).total_cmp(&outside(b)))
        else {
            continue;
        };
        if outside(best) > 1e-4 {
            let q = local(best);
            bounds[best] = (bounds[best].0.min(q), bounds[best].1.max(q));
        }
    }
    for ((part, (center, rotation, _)), (min, max)) in mesh.parts.iter_mut().zip(frames).zip(bounds)
    {
        part.center = (center + rotation * ((min + max) * 0.5)).to_array();
        part.half = ((max - min) * 0.5).to_array();
    }
}

/// Nearest hit (distance and normal) of a ray in scaled local space.
pub fn raycast(
    mesh: &MergedMesh,
    scale: Vec3,
    origin: Vec3,
    direction: Vec3,
) -> Option<(f32, Vec3)> {
    let mut best: Option<(f32, Vec3)> = None;
    for sub in &mesh.submeshes {
        for tri in sub.indices.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|i| Vec3::from_array(sub.positions[i as usize]) * scale);
            let (e1, e2) = (b - a, c - a);
            let h = direction.cross(e2);
            let det = e1.dot(h);
            if det.abs() < 1e-10 {
                continue;
            }
            let s = origin - a;
            let u = s.dot(h) / det;
            let q = s.cross(e1);
            let v = direction.dot(q) / det;
            if u < -1e-5 || v < -1e-5 || u + v > 1.0 + 1e-5 {
                continue;
            }
            let t = e2.dot(q) / det;
            if t > 1e-4 && best.is_none_or(|(b, _)| t < b) {
                let normal = e1.cross(e2).normalize_or_zero();
                // Two-sided: the normal always faces the viewer.
                let toward = if normal.dot(direction) > 0.0 {
                    -1.0
                } else {
                    1.0
                };
                best = Some((t, normal * toward));
            }
        }
    }
    best
}

/// Every dab the per-axis symmetry asks for, the original first.
pub fn mirrored(dab: Dab, symmetry: [bool; 3]) -> Vec<Dab> {
    let mut dabs = vec![dab];
    for (axis, &on) in symmetry.iter().enumerate() {
        if !on {
            continue;
        }
        for i in 0..dabs.len() {
            let mut copy = dabs[i];
            copy.center[axis] = -copy.center[axis];
            if let Some(direction) = &mut copy.direction {
                direction[axis] = -direction[axis];
            }
            // A dab on the mirror plane is applied once.
            if copy.center.distance(dabs[i].center) > copy.radius * 0.05 {
                dabs.push(copy);
            }
        }
    }
    dabs
}
