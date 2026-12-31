//! CPU acceleration for picking: ray/triangle helpers and a lazy BVH cached
//! per mesh. The cache lives inside [`Mesh`] so replacing or rewriting the
//! mesh geometry drops it with the old data.

use std::cell::OnceCell;

use glam::Vec3;

use super::Mesh;

/// Leaf size of the picking BVH.
const PICK_BVH_LEAF_TRIS: usize = 8;
/// Below this triangle count a linear scan is cheaper than a BVH build.
const PICK_BVH_MIN_TRIANGLES: usize = 64;

/// Two-sided ray/triangle hit distance (Möller–Trumbore), in the ray's own
/// parameter scale.
pub(crate) fn ray_triangle_distance(
    origin: Vec3,
    dir: Vec3,
    a: Vec3,
    b: Vec3,
    c: Vec3,
) -> Option<f32> {
    let (e1, e2) = (b - a, c - a);
    let h = dir.cross(e2);
    let det = e1.dot(h);
    if det.abs() < 1e-10 {
        return None;
    }
    let s = origin - a;
    let u = s.dot(h) / det;
    let q = s.cross(e1);
    let v = dir.dot(q) / det;
    if u < -1e-5 || v < -1e-5 || u + v > 1.0 + 1e-5 {
        return None;
    }
    let t = e2.dot(q) / det;
    (t > 1e-4).then_some(t)
}

/// Nearest ray/triangle hit over cached CPU triangle data, bounded by `max`.
/// Does not allocate or rebuild anything per call.
pub(crate) fn ray_mesh_distance_limited(
    positions: &[[f32; 3]],
    indices: &[u32],
    origin: Vec3,
    dir: Vec3,
    max: f32,
) -> Option<f32> {
    let mut best = max;
    let mut hit = None;
    for tri in indices.as_chunks::<3>().0 {
        let (Some(&pa), Some(&pb), Some(&pc)) = (
            positions.get(tri[0] as usize),
            positions.get(tri[1] as usize),
            positions.get(tri[2] as usize),
        ) else {
            continue;
        };
        if let Some(t) = ray_triangle_distance(
            origin,
            dir,
            Vec3::from_array(pa),
            Vec3::from_array(pb),
            Vec3::from_array(pc),
        ) && t < best
        {
            best = t;
            hit = Some(t);
        }
    }
    hit
}

/// Nearest ray/triangle hit over cached CPU triangle data.
#[cfg(test)]
pub(crate) fn ray_mesh_distance(
    positions: &[[f32; 3]],
    indices: &[u32],
    origin: Vec3,
    dir: Vec3,
) -> Option<f32> {
    ray_mesh_distance_limited(positions, indices, origin, dir, f32::INFINITY)
}

/// Entry distance of a ray into an AABB. Returns `0.0` when the origin is
/// inside the box, so sorting by it is a valid broad-phase lower bound.
pub(crate) fn ray_aabb_entry(origin: Vec3, dir: Vec3, min: [f32; 3], max: [f32; 3]) -> Option<f32> {
    let mut tmin = 0.0f32;
    let mut tmax = f32::INFINITY;
    for axis in 0..3 {
        let (lo, hi) = (min[axis], max[axis]);
        if !lo.is_finite() || !hi.is_finite() || lo > hi {
            return None;
        }
        let o = origin[axis];
        let d = dir[axis];
        if d.abs() < 1e-20 {
            if o < lo || o > hi {
                return None;
            }
            continue;
        }
        let inv = 1.0 / d;
        let mut t1 = (lo - o) * inv;
        let mut t2 = (hi - o) * inv;
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
        }
        tmin = tmin.max(t1);
        tmax = tmax.min(t2);
        if tmin > tmax {
            return None;
        }
    }
    Some(tmin)
}

#[derive(Clone, Copy, Default)]
struct BvhNode {
    min: [f32; 3],
    max: [f32; 3],
    /// Leaf: first triangle slot in `order`. Inner: left child index.
    start: u32,
    /// Leaf: triangle count. Inner: zero.
    count: u32,
    /// Inner: right child index.
    right: u32,
}

/// Bounding volume hierarchy over one mesh's triangle list.
pub(crate) struct PickBvh {
    nodes: Vec<BvhNode>,
    order: Vec<u32>,
}

impl PickBvh {
    /// `None` when the mesh has no usable triangles.
    pub(crate) fn build(positions: &[[f32; 3]], indices: &[u32]) -> Option<Self> {
        let tri_count = indices.len() / 3;
        if tri_count == 0 {
            return None;
        }
        let mut order = Vec::with_capacity(tri_count);
        let mut bounds: Vec<[f32; 6]> = Vec::with_capacity(tri_count);
        let mut centroids: Vec<[f32; 3]> = Vec::with_capacity(tri_count);
        for (tri_index, tri) in indices.as_chunks::<3>().0.iter().enumerate() {
            let (Some(&pa), Some(&pb), Some(&pc)) = (
                positions.get(tri[0] as usize),
                positions.get(tri[1] as usize),
                positions.get(tri[2] as usize),
            ) else {
                continue;
            };
            let a = Vec3::from_array(pa);
            let b = Vec3::from_array(pb);
            let c = Vec3::from_array(pc);
            let min = a.min(b).min(c);
            let max = a.max(b).max(c);
            if !min.is_finite() || !max.is_finite() {
                continue;
            }
            order.push(tri_index as u32);
            bounds.push([min.x, min.y, min.z, max.x, max.y, max.z]);
            let center = (a + b + c) / 3.0;
            centroids.push(center.to_array());
        }
        if order.is_empty() {
            return None;
        }
        let mut nodes = Vec::with_capacity(order.len() * 2 / PICK_BVH_LEAF_TRIS + 2);
        build_node(&mut nodes, &mut order, 0, &bounds, &centroids);
        Some(Self { nodes, order })
    }

    /// Nearest hit strictly below `max`.
    pub(crate) fn ray_distance_limited(
        &self,
        positions: &[[f32; 3]],
        indices: &[u32],
        origin: Vec3,
        dir: Vec3,
        max: f32,
    ) -> Option<f32> {
        if self.nodes.is_empty() {
            return None;
        }
        let mut best = max;
        let mut hit = None;
        let mut stack = [0u32; 64];
        let mut len = 1usize;
        stack[0] = 0;
        while len > 0 {
            len -= 1;
            let Some(node) = self.nodes.get(stack[len] as usize) else {
                continue;
            };
            let Some(entry) = ray_aabb_entry(origin, dir, node.min, node.max) else {
                continue;
            };
            if entry >= best {
                continue;
            }
            if node.count > 0 {
                let start = node.start as usize;
                let end = start
                    .saturating_add(node.count as usize)
                    .min(self.order.len());
                for &tri in self.order.get(start..end).unwrap_or(&[]) {
                    let base = tri as usize * 3;
                    let Some(tri_idx) = indices.get(base..base + 3) else {
                        continue;
                    };
                    let (Some(&pa), Some(&pb), Some(&pc)) = (
                        positions.get(tri_idx[0] as usize),
                        positions.get(tri_idx[1] as usize),
                        positions.get(tri_idx[2] as usize),
                    ) else {
                        continue;
                    };
                    if let Some(t) = ray_triangle_distance(
                        origin,
                        dir,
                        Vec3::from_array(pa),
                        Vec3::from_array(pb),
                        Vec3::from_array(pc),
                    ) && t < best
                    {
                        best = t;
                        hit = Some(t);
                    }
                }
            } else {
                let left = node.start as usize;
                let right = node.right as usize;
                let left_e = self
                    .nodes
                    .get(left)
                    .and_then(|n| ray_aabb_entry(origin, dir, n.min, n.max));
                let right_e = self
                    .nodes
                    .get(right)
                    .and_then(|n| ray_aabb_entry(origin, dir, n.min, n.max));
                let (near, near_e, far, far_e) = match (left_e, right_e) {
                    (Some(a), Some(b)) if a <= b => (left, Some(a), right, Some(b)),
                    (Some(a), Some(b)) => (right, Some(b), left, Some(a)),
                    (Some(a), None) => (left, Some(a), right, None),
                    (None, Some(b)) => (right, Some(b), left, None),
                    (None, None) => continue,
                };
                if let Some(e) = far_e
                    && e < best
                    && len < stack.len()
                {
                    stack[len] = far as u32;
                    len += 1;
                }
                if let Some(e) = near_e
                    && e < best
                    && len < stack.len()
                {
                    stack[len] = near as u32;
                    len += 1;
                }
            }
        }
        hit
    }
}

fn build_node(
    nodes: &mut Vec<BvhNode>,
    order: &mut [u32],
    base: usize,
    bounds: &[[f32; 6]],
    centroids: &[[f32; 3]],
) -> u32 {
    let index = nodes.len();
    nodes.push(BvhNode::default());
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    let mut cmin = [f32::INFINITY; 3];
    let mut cmax = [f32::NEG_INFINITY; 3];
    for &tri in order.iter() {
        let b = bounds[tri as usize];
        for axis in 0..3 {
            min[axis] = min[axis].min(b[axis]);
            max[axis] = max[axis].max(b[axis + 3]);
            let c = centroids[tri as usize][axis];
            cmin[axis] = cmin[axis].min(c);
            cmax[axis] = cmax[axis].max(c);
        }
    }
    if order.len() <= PICK_BVH_LEAF_TRIS {
        nodes[index] = BvhNode {
            min,
            max,
            start: base as u32,
            count: order.len() as u32,
            right: 0,
        };
        return index as u32;
    }
    let mut axis = 0usize;
    let mut extent = cmax[0] - cmin[0];
    for candidate in 1..3 {
        let e = cmax[candidate] - cmin[candidate];
        if e > extent {
            extent = e;
            axis = candidate;
        }
    }
    let mid = order.len() / 2;
    order.select_nth_unstable_by(mid, |&a, &b| {
        centroids[a as usize][axis].total_cmp(&centroids[b as usize][axis])
    });
    let (left_slice, right_slice) = order.split_at_mut(mid);
    let left = build_node(nodes, left_slice, base, bounds, centroids);
    let right = build_node(nodes, right_slice, base + mid, bounds, centroids);
    nodes[index] = BvhNode {
        min,
        max,
        start: left,
        count: 0,
        right,
    };
    index as u32
}

/// Lazy per-mesh cache of [`PickBvh`]. Invalidate when geometry is rewritten
/// in place; replacing the [`Mesh`] naturally drops the old cache.
#[derive(Default)]
pub(crate) struct PickBvhCache {
    cell: OnceCell<Option<PickBvh>>,
}

impl PickBvhCache {
    pub(crate) fn invalidate(&mut self) {
        self.cell = OnceCell::new();
    }

    fn get_or_init(&self, positions: &[[f32; 3]], indices: &[u32]) -> Option<&PickBvh> {
        self.cell
            .get_or_init(|| PickBvh::build(positions, indices))
            .as_ref()
    }
}

impl Mesh {
    /// Nearest real-geometry hit distance, strictly below `max`. Large meshes
    /// use their cached BVH; small ones take the linear scan.
    pub(crate) fn pick_ray_distance_below(&self, origin: Vec3, dir: Vec3, max: f32) -> Option<f32> {
        let positions = &self.rt_positions;
        let indices = &self.rt_indices;
        if positions.is_empty() || indices.len() < 3 {
            return None;
        }
        if indices.len() / 3 >= PICK_BVH_MIN_TRIANGLES
            && let Some(bvh) = self.pick_bvh.get_or_init(positions, indices)
        {
            return bvh.ray_distance_limited(positions, indices, origin, dir, max);
        }
        ray_mesh_distance_limited(positions, indices, origin, dir, max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid_with_hole(cells: usize, skip: bool) -> (Vec<[f32; 3]>, Vec<u32>) {
        let n = cells + 1;
        let mut positions = Vec::new();
        for z in 0..n {
            for x in 0..n {
                positions.push([
                    x as f32 - cells as f32 * 0.5,
                    0.0,
                    z as f32 - cells as f32 * 0.5,
                ]);
            }
        }
        let mut indices = Vec::new();
        let mid = cells / 2;
        for z in 0..cells {
            for x in 0..cells {
                if skip && (x == mid || z == mid) {
                    continue;
                }
                let i = (z * n + x) as u32;
                let right = i + 1;
                let down = i + n as u32;
                let diag = down + 1;
                indices.extend_from_slice(&[i, down, right, right, down, diag]);
            }
        }
        (positions, indices)
    }

    #[test]
    fn bvh_matches_linear_scan_and_respects_holes() {
        let (positions, indices) = grid_with_hole(20, true);
        let bvh = PickBvh::build(&positions, &indices).expect("bvh");
        let rays = [
            (Vec3::new(0.0, 5.0, 0.0), Vec3::NEG_Y),
            (Vec3::new(3.3, 5.0, -2.1), Vec3::NEG_Y),
            (
                Vec3::new(0.2, 3.0, 4.0),
                Vec3::new(0.0, -0.5, -1.0).normalize(),
            ),
            (
                Vec3::new(0.0, 5.0, 0.0),
                Vec3::new(0.2, -1.0, 0.3).normalize(),
            ),
        ];
        for (origin, dir) in rays {
            let linear = ray_mesh_distance(&positions, &indices, origin, dir);
            let accelerated =
                bvh.ray_distance_limited(&positions, &indices, origin, dir, f32::INFINITY);
            assert_eq!(linear.is_some(), accelerated.is_some());
            if let (Some(a), Some(b)) = (linear, accelerated) {
                assert!((a - b).abs() < 1e-4, "{a} vs {b}");
            }
        }
        // Straight down through the missing row/column: nothing.
        let hole = bvh.ray_distance_limited(
            &positions,
            &indices,
            Vec3::new(0.25, 5.0, 0.25),
            Vec3::NEG_Y,
            f32::INFINITY,
        );
        assert_eq!(
            hole,
            ray_mesh_distance(
                &positions,
                &indices,
                Vec3::new(0.25, 5.0, 0.25),
                Vec3::NEG_Y
            )
        );
    }

    #[test]
    fn bvh_returns_nearest_of_stacked_panes() {
        let mut positions: Vec<[f32; 3]> = Vec::new();
        let mut indices = Vec::new();
        for z in [0.0f32, -3.0] {
            let base = positions.len() as u32;
            positions.extend_from_slice(&[
                [-1.0, -1.0, z],
                [1.0, -1.0, z],
                [1.0, 1.0, z],
                [-1.0, 1.0, z],
            ]);
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        // Add filler triangles far away so the BVH path is exercised.
        for i in 0..100 {
            let base = positions.len() as u32;
            let x = 20.0 + i as f32;
            positions.extend_from_slice(&[[x, -5.0, 0.0], [x + 0.5, -5.0, 0.0], [x, -4.5, 0.0]]);
            indices.extend_from_slice(&[base, base + 1, base + 2]);
        }
        let bvh = PickBvh::build(&positions, &indices).expect("bvh");
        let hit = bvh
            .ray_distance_limited(
                &positions,
                &indices,
                Vec3::new(0.0, 0.0, 5.0),
                Vec3::NEG_Z,
                f32::INFINITY,
            )
            .expect("front pane");
        assert!((hit - 5.0).abs() < 1e-4, "hit {hit}");
    }

    #[test]
    fn limited_scan_stops_improving_past_limit() {
        let (positions, indices) = grid_with_hole(4, false);
        let origin = Vec3::new(0.0, 5.0, 0.0);
        let dir = Vec3::NEG_Y;
        let full = ray_mesh_distance(&positions, &indices, origin, dir).unwrap();
        assert!(ray_mesh_distance_limited(&positions, &indices, origin, dir, full * 0.5).is_none());
        assert_eq!(
            ray_mesh_distance_limited(&positions, &indices, origin, dir, full + 0.1),
            Some(full)
        );
    }
}
