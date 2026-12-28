//! Volume of the walkable caves (terrain version 2), as a signed distance:
//! negative in the air of a cave, positive in rock. The floor is exact and
//! only walls and ceilings are rough.

use std::collections::HashMap;

use glam::{Vec2, Vec3};

use crate::noise::Noise;
use crate::planner::{CAVE_HEIGHT_RATIO, CaveSystem, CaveWalk, POOL_DEPTH, SPIKE_BASE, SPIKE_TIP};

const CELL: f32 = 16.0;
/// Wall roughness of passages and chambers (m).
const WALL_ROUGH: f32 = 0.45;
const DOME_ROUGH: f32 = 0.8;
/// How far a spike goes into the rock it grows from (m).
const SPIKE_ROOT: f32 = 4.0;

#[derive(Debug)]
pub(crate) struct CaveVolumes {
    walks: Vec<CaveWalk>,
    buckets: HashMap<(i32, i32), Vec<u32>>,
    noise: Noise,
}

impl CaveVolumes {
    pub(crate) fn new(caves: &[CaveSystem], noise: Noise) -> Self {
        let walks: Vec<CaveWalk> = caves.iter().filter_map(|c| c.walk.clone()).collect();
        let mut buckets: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (index, walk) in walks.iter().enumerate() {
            for (min, max) in boxes_of(walk) {
                let cell = |v: f32| (v / CELL).floor() as i32;
                for z in cell(min.z)..=cell(max.z) {
                    for x in cell(min.x)..=cell(max.x) {
                        let list = buckets.entry((x, z)).or_default();
                        if list.last() != Some(&(index as u32)) {
                            list.push(index as u32);
                        }
                    }
                }
            }
        }
        Self {
            walks,
            buckets,
            noise,
        }
    }

    /// Boxes around everything the caves dig or leave standing.
    pub(crate) fn boxes(&self) -> impl Iterator<Item = (Vec3, Vec3)> {
        self.walks.iter().flat_map(boxes_of)
    }

    /// Signed distance at a point; `f32::MAX` away from every cave.
    pub(crate) fn at(&self, x: f32, y: f32, z: f32) -> f32 {
        let key = ((x / CELL).floor() as i32, (z / CELL).floor() as i32);
        let Some(indices) = self.buckets.get(&key) else {
            return f32::MAX;
        };
        let p = Vec3::new(x, y, z);
        indices.iter().fold(f32::MAX, |least, &i| {
            least.min(self.walk(&self.walks[i as usize], p))
        })
    }

    fn walk(&self, walk: &CaveWalk, p: Vec3) -> f32 {
        let flat = Vec2::new(p.x, p.z);
        // Nearest point of the whole path: one floor height, without pits
        // where two stretches meet.
        let mut near = (f32::MAX, 0.0, 0.0);
        for (i, pair) in walk.path.windows(2).enumerate() {
            let a = Vec2::new(pair[0].x, pair[0].z);
            let ab = Vec2::new(pair[1].x, pair[1].z) - a;
            let t = ((flat - a).dot(ab) / ab.length_squared().max(f32::EPSILON)).clamp(0.0, 1.0);
            let away = flat.distance_squared(a + ab * t);
            if away < near.0 {
                let half =
                    walk.half_widths[i] + (walk.half_widths[i + 1] - walk.half_widths[i]) * t;
                near = (away, pair[0].y + (pair[1].y - pair[0].y) * t, half);
            }
        }
        let (away, floor, half) = (near.0.sqrt(), near.1, near.2);
        let Some(&center) = walk.path.last() else {
            return f32::MAX;
        };
        let out = flat.distance(Vec2::new(center.x, center.z));
        let radius = walk.chamber_radius;
        let height = walk.chamber_height;
        let near_passage = away < half + 2.0;
        let near_chamber = out < radius + 2.0;
        if !near_passage && !near_chamber {
            return f32::MAX;
        }
        let rough = self.noise.get3(p.x, p.y, p.z);

        let mut sdf = f32::MAX;
        if near_passage {
            let tall = half * CAVE_HEIGHT_RATIO;
            // Arch: an ellipse centred above the floor, cut flat below.
            let (middle, semi) = (floor + tall * 0.35, tall * 0.65);
            let q = (away / half).hypot((p.y - middle) / semi);
            let wall = (q - 1.0) * half.min(semi) + rough * WALL_ROUGH;
            sdf = wall.max(floor - p.y);
        }
        if near_chamber {
            let q = (out / radius).hypot((p.y - center.y).max(0.0) / height);
            let wall = (q - 1.0) * radius.min(height) + rough * DOME_ROUGH;
            let mut ground = center.y;
            for pool in &walk.pools {
                let r = flat.distance(Vec2::new(pool.center.x, pool.center.z)) / pool.radius;
                if r < 1.0 {
                    ground = ground.min(center.y - POOL_DEPTH * (1.0 - r * r));
                }
            }
            sdf = sdf.min(wall.max(ground - p.y));
        }
        // Spikes are rock left inside the air.
        if near_chamber && sdf < 0.0 {
            for spike in &walk.spikes {
                let r = flat.distance(Vec2::new(spike.base.x, spike.base.z));
                if r >= SPIKE_BASE {
                    continue;
                }
                let grown = if spike.hanging {
                    spike.base.y - p.y
                } else {
                    p.y - spike.base.y
                };
                if grown > spike.length || grown < -SPIKE_ROOT {
                    continue;
                }
                let t = (grown / spike.length).clamp(0.0, 1.0);
                let thick = SPIKE_BASE + (SPIKE_TIP - SPIKE_BASE) * t;
                let solid = (thick - r).min(spike.length - grown);
                sdf = sdf.max(solid);
            }
        }
        sdf
    }
}

fn boxes_of(walk: &CaveWalk) -> impl Iterator<Item = (Vec3, Vec3)> + '_ {
    let passage = walk.path.windows(2).enumerate().map(|(i, pair)| {
        let half = walk.half_widths[i].max(walk.half_widths[i + 1]) + 1.0;
        (
            pair[0].min(pair[1]) - Vec3::new(half, 1.0, half),
            pair[0].max(pair[1]) + Vec3::new(half, half * CAVE_HEIGHT_RATIO, half),
        )
    });
    let chamber = walk.path.last().map(|&center| {
        let reach = walk.chamber_radius + 1.0;
        (
            center - Vec3::new(reach, 1.0, reach),
            center + Vec3::new(reach, walk.chamber_height + 1.0, reach),
        )
    });
    passage.chain(chamber)
}
