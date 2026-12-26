//! Pure geometry of the placement ghost: a ghost never ends up inside a placed
//! entity. Everything is an oriented box, so hollow and sloped figures (torus,
//! arch, ramp, stairs…) behave as their bounding box.

use glam::{Quat, Vec3};

use super::quick_build::snap_axis_edges_to_grid;

/// Penetration below this is flush contact, not overlap.
const CONTACT_EPS: f32 = 1e-4;
/// Extra push that leaves a resolved ghost just outside the obstacle.
const PUSH_GAP: f32 = 2e-4;
/// Overlapped obstacles whose axes are tried as push directions.
const MAX_PUSH_SOURCES: usize = 4;

/// Oriented box. Axes are orthonormal and `half` is measured along them.
#[derive(Clone, Copy, Debug)]
pub struct Obb {
    pub center: Vec3,
    pub axes: [Vec3; 3],
    pub half: Vec3,
}

impl Obb {
    /// Box of a mesh with `bounds` drawn with that transform. The pivot does
    /// not need to be the center of the bounds.
    pub fn from_local_bounds(
        position: Vec3,
        rotation: Quat,
        scale: Vec3,
        bounds: ([f32; 3], [f32; 3]),
    ) -> Self {
        let (min, max) = (Vec3::from_array(bounds.0), Vec3::from_array(bounds.1));
        Self {
            center: position + rotation * (scale * (min + max) * 0.5),
            axes: [rotation * Vec3::X, rotation * Vec3::Y, rotation * Vec3::Z],
            half: ((max - min) * 0.5 * scale).abs(),
        }
    }

    /// Half length of the box projected on `direction` (unit).
    pub fn support(&self, direction: Vec3) -> f32 {
        (0..3)
            .map(|i| direction.dot(self.axes[i]).abs() * self.half[i])
            .sum()
    }

    /// First entry of the ray: distance and outward face normal. A ray that
    /// starts inside has no entry.
    pub fn ray_entry(&self, origin: Vec3, direction: Vec3) -> Option<(f32, Vec3)> {
        let relative = origin - self.center;
        let (mut enter, mut exit, mut normal) = (f32::NEG_INFINITY, f32::INFINITY, Vec3::ZERO);
        for i in 0..3 {
            let start = relative.dot(self.axes[i]);
            let speed = direction.dot(self.axes[i]);
            if speed.abs() < 1e-8 {
                if start.abs() > self.half[i] {
                    return None;
                }
                continue;
            }
            let near = (-self.half[i] * speed.signum() - start) / speed;
            let far = (self.half[i] * speed.signum() - start) / speed;
            if near > enter {
                enter = near;
                normal = -self.axes[i] * speed.signum();
            }
            exit = exit.min(far);
        }
        (enter >= 0.0 && enter <= exit).then_some((enter, normal))
    }
}

/// Separating axes of two oriented boxes.
fn separating_axes(a: &Obb, b: &Obb) -> impl Iterator<Item = Vec3> {
    let crosses = a.axes.into_iter().flat_map(move |x| {
        b.axes
            .into_iter()
            .filter_map(move |y| x.cross(y).try_normalize())
    });
    a.axes.into_iter().chain(b.axes).chain(crosses)
}

/// `None` when the boxes do not overlap; otherwise how far `moving` has to
/// travel along `direction` to leave `fixed` (infinite if it never does).
pub fn exit_distance(moving: &Obb, direction: Vec3, fixed: &Obb) -> Option<f32> {
    let offset = moving.center - fixed.center;
    let reach = moving.half.length() + fixed.half.length();
    if offset.length_squared() > reach * reach {
        return None;
    }
    let mut exit = f32::INFINITY;
    for axis in separating_axes(moving, fixed) {
        let size = moving.support(axis) + fixed.support(axis);
        let distance = offset.dot(axis);
        if size - distance.abs() <= CONTACT_EPS {
            return None;
        }
        let speed = direction.dot(axis);
        if speed > 1e-6 {
            exit = exit.min((size - distance) / speed);
        } else if speed < -1e-6 {
            exit = exit.min((size + distance) / -speed);
        }
    }
    Some(exit)
}

/// Where the ghost wants to go.
pub struct Placement<'a> {
    /// Ghost box relative to its transform position.
    pub ghost: Obb,
    /// Point under the mouse on the aimed surface or face.
    pub contact: Vec3,
    /// Outward unit normal of that surface.
    pub normal: Vec3,
    pub obstacles: &'a [Obb],
    /// Height of the default ground, when there is one.
    pub floor: Option<f32>,
    /// Grid cell when snapping is on; it only slides along the surface.
    pub grid_cell: Option<f32>,
}

impl Placement<'_> {
    /// Transform position that touches the aimed surface without overlapping
    /// any obstacle.
    pub fn solve(&self) -> Vec3 {
        let normal = self.normal;
        let mut center = self.contact + normal * self.ghost.support(normal);
        if let Some(cell) = self.grid_cell {
            let snapped = Vec3::new(
                snap_axis_edges_to_grid(center.x, self.ghost.support(Vec3::X), cell),
                center.y,
                snap_axis_edges_to_grid(center.z, self.ghost.support(Vec3::Z), cell),
            );
            center = snapped - normal * normal.dot(snapped - center);
        }
        // Never below the ground; under a low face this overlaps and resolves.
        if let Some(floor) = self.floor {
            center.y = center.y.max(floor + self.ghost.support(Vec3::Y));
        }
        self.resolve(center) - self.ghost.center
    }

    fn above_floor(&self, center: Vec3) -> bool {
        self.floor
            .is_none_or(|floor| center.y - self.ghost.support(Vec3::Y) >= floor - 1e-3)
    }

    fn ghost_at(&self, center: Vec3) -> Obb {
        Obb {
            center,
            ..self.ghost
        }
    }

    /// Moves along `direction` until free of every obstacle. Boxes are convex,
    /// so each one is left at most once.
    fn march(&self, mut center: Vec3, direction: Vec3) -> Option<Vec3> {
        for _ in 0..=self.obstacles.len() {
            let ghost = self.ghost_at(center);
            let Some(distance) = self
                .obstacles
                .iter()
                .find_map(|obstacle| exit_distance(&ghost, direction, obstacle))
            else {
                return Some(center);
            };
            if !distance.is_finite() {
                return None;
            }
            center += direction * (distance + PUSH_GAP);
        }
        None
    }

    /// Nearest free center sliding along the surface; if there is none, moving
    /// away from it and, as a last resort, upwards (always free eventually).
    fn resolve(&self, center: Vec3) -> Vec3 {
        let ghost = self.ghost_at(center);
        let overlapped: Vec<&Obb> = self
            .obstacles
            .iter()
            .filter(|obstacle| exit_distance(&ghost, self.normal, obstacle).is_some())
            .take(MAX_PUSH_SOURCES)
            .collect();
        if overlapped.is_empty() {
            return center;
        }

        let mut best: Option<Vec3> = None;
        for obstacle in overlapped {
            for axis in separating_axes(&ghost, obstacle) {
                let Some(tangent) = (axis - self.normal * axis.dot(self.normal)).try_normalize()
                else {
                    continue;
                };
                for direction in [tangent, -tangent] {
                    if let Some(free) = self.march(center, direction)
                        && self.above_floor(free)
                        && best.is_none_or(|best| {
                            free.distance_squared(center) < best.distance_squared(center) - 1e-8
                        })
                    {
                        best = Some(free);
                    }
                }
            }
        }
        best.or_else(|| {
            self.march(center, self.normal)
                .filter(|free| self.above_floor(*free))
        })
        .or_else(|| self.march(center, Vec3::Y))
        .unwrap_or(center)
    }
}

#[cfg(test)]
#[path = "placement_solid_tests.rs"]
mod tests;
