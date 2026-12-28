//! Caves of terrain version 2: a ramp that can be walked back up, ending in a
//! chamber with stalactites, stalagmites and pools.
//!
//! They are planned on the finished terrain, so the floor meets the surface
//! the mesh really has.

use glam::{Vec2, Vec3};

use crate::config::{TERRAIN_FLOOR, WorldGenConfig, plains_height};
use crate::field::LandGrade;
use crate::seed::{Rng, SALT_CAVES, domain_seed};

use super::caves::{cave_inward_dir, nearest_high_mass, pick_cave_mouth};
use super::placement::{self, inside_playable_disk};
use super::{CaveRoom, CaveSystem, FeaturePlan, RiverPath, TunnelSegment};

/// Descent per metre walked (16.7°); the character climbs up to 45°.
pub const CAVE_GRADE: f32 = 0.30;
/// Passage height in half widths.
pub const CAVE_HEIGHT_RATIO: f32 = 1.6;
/// Water below the floor around a pool, and depth of its bowl (m).
pub const POOL_FREEBOARD: f32 = 0.15;
pub const POOL_DEPTH: f32 = 0.55;
/// Radius of a stalactite or stalagmite at its base and tip (m). The tip stays
/// above 0.71 so the 1 m lattice never cuts a spike in two.
pub const SPIKE_BASE: f32 = 1.3;
pub const SPIKE_TIP: f32 = 0.75;
/// Half width of the corridor across the chamber that stays clear (m).
const CORRIDOR: f32 = 2.0;
const STEP: f32 = 1.5;
/// A path longer than this gives up.
const MAX_LENGTH: f32 = 90.0;
/// The roof has to be under ground within this distance.
const OPEN_LENGTH: f32 = 36.0;
/// Rock kept over the chamber (m).
const CHAMBER_COVER: f32 = 2.5;

/// Walkable layout of a cave.
#[derive(Debug, Clone)]
pub struct CaveWalk {
    /// Floor from the mouth to the middle of the chamber.
    pub path: Vec<Vec3>,
    /// Half width of the passage at each point of `path`.
    pub half_widths: Vec<f32>,
    /// Floor radius and dome height of the chamber around the last point.
    pub chamber_radius: f32,
    pub chamber_height: f32,
    pub spikes: Vec<CaveSpike>,
    pub pools: Vec<CavePool>,
}

/// A stalagmite on the floor, or a stalactite hanging from the ceiling.
#[derive(Debug, Clone, Copy)]
pub struct CaveSpike {
    /// Where it grows from: floor or ceiling of the chamber.
    pub base: Vec3,
    pub length: f32,
    pub hanging: bool,
}

/// A bowl in the chamber floor.
#[derive(Debug, Clone, Copy)]
pub struct CavePool {
    /// Middle of the pool at the level of the surrounding floor.
    pub center: Vec3,
    pub radius: f32,
}

/// Everything a new cave has to stay away from.
struct Land<'a> {
    height_at: &'a dyn Fn(f32, f32) -> f32,
    extent: Vec2,
    plan: &'a FeaturePlan,
}

impl Land<'_> {
    fn surface(&self, p: Vec2) -> f32 {
        (self.height_at)(p.x, p.y)
    }

    /// No water and no other cave within `reach` of `p`.
    fn free(&self, p: Vec2, reach: f32) -> bool {
        let dry = self
            .plan
            .lakes
            .iter()
            .all(|lake| lake.pos.distance(p) > lake.radius * 1.05 + reach)
            && self
                .plan
                .rivers
                .iter()
                .all(|river: &RiverPath| river.distance(p) > river.width * 1.5 + reach);
        dry && inside_playable_disk(p, self.extent)
            && self.plan.caves.iter().all(|other| {
                other.walk.as_ref().is_none_or(|walk| {
                    let end = walk.path.len().saturating_sub(1);
                    walk.path.iter().enumerate().all(|(i, q)| {
                        let own = if i == end {
                            walk.chamber_radius
                        } else {
                            walk.half_widths[i]
                        };
                        Vec2::new(q.x, q.z).distance(p) > own + reach + 3.0
                    })
                })
            })
    }

    /// The chamber fits under ground around `center`.
    fn holds_chamber(&self, center: Vec2, floor: f32, radius: f32, height: f32) -> bool {
        let roof = floor + height + CHAMBER_COVER;
        self.free(center, radius)
            && self.surface(center) >= roof
            && [0.5, 1.0].iter().all(|ring| {
                (0..12).all(|k| {
                    let angle = k as f32 / 12.0 * std::f32::consts::TAU;
                    let p = center + Vec2::from_angle(angle) * radius * *ring;
                    // Towards the rim the dome is lower.
                    let dome = height * (1.0 - ring * ring * 0.75).sqrt();
                    self.surface(p) >= floor + dome + CHAMBER_COVER
                })
            })
    }
}

/// Fills `plan.caves` from the finished terrain.
pub(super) fn generate(
    config: &WorldGenConfig,
    height_at: &dyn Fn(f32, f32) -> f32,
    plan: &mut FeaturePlan,
    grade: LandGrade,
) {
    let extent = Vec2::new(config.bounds.width, config.bounds.length);
    let density = crate::scale::generation_density(&config.bounds);
    let wanted = placement::budget_sites(config.caves.max_count, density);
    let mut rng = Rng::new(domain_seed(config.seed, SALT_CAVES));
    for _ in 0..wanted.saturating_mul(8).max(8) {
        if plan.caves.len() as u32 >= wanted {
            break;
        }
        let system = {
            let land = Land {
                height_at,
                extent,
                plan,
            };
            dig(config, &land, grade, &mut rng)
        };
        plan.caves.extend(system);
    }
}

fn dig(
    config: &WorldGenConfig,
    land: &Land<'_>,
    grade: LandGrade,
    rng: &mut Rng,
) -> Option<CaveSystem> {
    let plan = land.plan;
    let (mouth, host) = pick_cave_mouth(
        rng,
        land.extent,
        land.height_at,
        &plan.lakes,
        &plan.sites,
        &plan.rivers,
        config.caves.radius + 8.0,
        grade,
    )?;
    if land.surface(mouth) <= plains_height() + 6.0 {
        return None;
    }
    let host = host.or_else(|| nearest_high_mass(mouth, &plan.sites));
    let inward = cave_inward_dir(mouth, host, land.height_at, rng);
    let jitter = u64::from(rng.range_i32(0, i32::MAX - 1) as u32);
    [0.0f32, 0.6, -0.6, 1.2, -1.2, std::f32::consts::PI]
        .iter()
        .find_map(|&turn| {
            let dir = Vec2::from_angle(turn).rotate(inward);
            walk(config, land, mouth, dir, &mut Rng::from_u64(jitter))
        })
}

fn walk(
    config: &WorldGenConfig,
    land: &Land<'_>,
    mouth: Vec2,
    dir: Vec2,
    rng: &mut Rng,
) -> Option<CaveSystem> {
    // 90 % of the size of the version 1 tunnels.
    let mouth_half = (config.caves.radius * 1.5).max(4.6) * 0.9;
    let span = config.bounds.width.min(config.bounds.length);
    let radius = ((span * 0.02).clamp(6.0, 12.0) * 0.72).max(mouth_half * 1.5);
    let height = (radius * 0.95).max(mouth_half * CAVE_HEIGHT_RATIO + 1.5);

    let (mut pos, mut heading, mut turned) = (mouth, dir.normalize_or_zero(), 0.0f32);
    let mut floor = land.surface(mouth);
    let mut path = vec![Vec3::new(pos.x, floor, pos.y)];
    let mut half_widths = vec![mouth_half];
    let (mut length, mut buried) = (0.0, false);
    loop {
        if length >= 18.0 && buried {
            // Flat ground past the rough rim, so no ledge forms on the ramp.
            let reach = radius + STEP;
            let center = pos + heading * reach;
            if land.holds_chamber(center, floor, radius, height) {
                // Flat from here to the middle of the chamber.
                let steps = (reach / STEP).ceil() as u32;
                for i in 1..=steps {
                    let p = pos.lerp(center, i as f32 / steps as f32);
                    path.push(Vec3::new(p.x, floor, p.y));
                    half_widths.push(*half_widths.last()?);
                }
                break;
            }
        }
        if length > MAX_LENGTH || (!buried && length > OPEN_LENGTH) {
            return None;
        }
        let turn = rng.gaussian(0.06).clamp(-0.12, 0.12);
        if (turned + turn).abs() < 0.9 {
            turned += turn;
            heading = Vec2::from_angle(turn).rotate(heading);
        }
        pos += heading * STEP;
        length += STEP;
        floor = (floor - CAVE_GRADE * STEP).max(TERRAIN_FLOOR - 0.5);
        let half = mouth_half * (1.0 + 0.08 * crate::field::smoothstep(4.0, 24.0, length))
            + rng.range_f32(-0.15, 0.15);
        let side = heading.perp() * half * 0.6;
        // There has to be ground under the walkway.
        let under = land.surface(pos);
        let previous = *path.last()?;
        let sinks = (1..=3).any(|i| {
            let t = i as f32 / 3.0;
            let p = Vec2::new(previous.x, previous.z).lerp(pos, t);
            land.surface(p) < previous.y + (floor - previous.y) * t - 0.05
        });
        if sinks
            || (length > 6.0
                && land.surface(pos + side).min(land.surface(pos - side)) < floor - 0.1)
            || !land.free(pos, half)
        {
            return None;
        }
        let tall = half * CAVE_HEIGHT_RATIO;
        let cover = under.min(land.surface(pos + side).min(land.surface(pos - side))) - floor;
        if cover >= tall + 1.5 {
            buried = true;
        } else if buried && cover < tall + 1.0 {
            return None;
        }
        path.push(Vec3::new(pos.x, floor, pos.y));
        half_widths.push(half);
    }

    let end = *path.last()?;
    let mut walk = CaveWalk {
        path,
        half_widths,
        chamber_radius: radius,
        chamber_height: height,
        spikes: Vec::new(),
        pools: Vec::new(),
    };
    furnish(&mut walk, heading, rng);

    let segments = walk
        .path
        .windows(2)
        .zip(&walk.half_widths)
        .map(|(pair, &half)| {
            let lift = Vec3::Y * half * CAVE_HEIGHT_RATIO * 0.5;
            let mid = pair[0].lerp(pair[1], 0.5);
            let roof = mid.y + half * CAVE_HEIGHT_RATIO;
            TunnelSegment {
                a: pair[0] + lift,
                b: pair[1] + lift,
                radius: half,
                entrance: (land.height_at)(mid.x, mid.z) < roof,
            }
        })
        .collect();
    Some(CaveSystem {
        segments,
        rooms: vec![CaveRoom {
            center: end + Vec3::Y * height * 0.4,
            radius,
        }],
        target_depth: walk.path[0].y - end.y,
        walk: Some(walk),
    })
}

/// Pools and spikes of the chamber, away from the way in.
fn furnish(walk: &mut CaveWalk, heading: Vec2, rng: &mut Rng) {
    let Some(&center) = walk.path.last() else {
        return;
    };
    let (radius, height) = (walk.chamber_radius, walk.chamber_height);
    let middle = Vec2::new(center.x, center.z);
    // The corridor runs from the passage, behind `heading`, to the middle.
    let entry = middle - heading * radius;
    let off_corridor = |p: Vec2| {
        let along = middle - entry;
        let t = ((p - entry).dot(along) / along.length_squared()).clamp(0.0, 1.0);
        p.distance(entry + along * t)
    };
    let at = |angle: f32, reach: f32| middle + Vec2::from_angle(angle).rotate(heading) * reach;

    let pool_count = rng.range_i32(1, 2);
    for _ in 0..24 {
        if walk.pools.len() as i32 >= pool_count {
            break;
        }
        let size = rng.range_f32(1.8, (radius * 0.28).clamp(1.9, 2.8));
        let reach = radius - size - 0.8;
        let p = at(
            rng.range_f32(-2.2, 2.2),
            rng.range_f32((size + CORRIDOR - 0.5).min(reach), reach),
        );
        let apart = walk.pools.iter().all(|other| {
            p.distance(Vec2::new(other.center.x, other.center.z)) > size + other.radius + 1.0
        });
        if apart && off_corridor(p) >= size + CORRIDOR - 0.5 {
            walk.pools.push(CavePool {
                center: Vec3::new(p.x, center.y, p.y),
                radius: size,
            });
        }
    }

    let wanted = (radius * 1.4) as usize;
    for _ in 0..wanted * 6 {
        if walk.spikes.len() >= wanted {
            break;
        }
        let hanging = rng.next_f32() < 0.6;
        let reach = rng.range_f32(1.0, radius * 0.82);
        let p = at(rng.range_f32(0.0, std::f32::consts::TAU), reach);
        let ceiling = height * (1.0 - (reach / radius).powi(2)).max(0.0).sqrt();
        let beside = off_corridor(p) >= CORRIDOR + SPIKE_BASE;
        // Over the corridor only stalactites that leave head room.
        let head_room = if beside { 1.6 } else { 3.0 };
        let longest = if hanging {
            (ceiling - head_room).min(3.5)
        } else {
            (ceiling - 1.5).min(2.6)
        };
        if longest < 1.2 || (!hanging && !beside) {
            continue;
        }
        let dry = walk.pools.iter().all(|pool| {
            p.distance(Vec2::new(pool.center.x, pool.center.z)) > pool.radius + SPIKE_BASE
        });
        let apart = walk.spikes.iter().all(|other| {
            other.hanging != hanging
                || p.distance(Vec2::new(other.base.x, other.base.z)) > SPIKE_BASE * 1.8
        });
        if !apart || (!hanging && !dry) {
            continue;
        }
        let base = if hanging {
            center.y + ceiling
        } else {
            center.y
        };
        // The lattice column under the axis keeps the spike in one piece.
        walk.spikes.push(CaveSpike {
            base: Vec3::new(p.x.round(), base, p.y.round()),
            length: rng.range_f32(1.2, longest),
            hanging,
        });
    }
}
