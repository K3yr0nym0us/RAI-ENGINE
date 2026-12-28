use glam::{Vec2, Vec3};

use crate::config::WorldGenConfig;
use crate::field::LandGrade;
use crate::seed::Rng;

use super::placement::{dist, inside_playable_disk, lerp, rng_pos_half};
use super::{CaveRoom, CaveSystem, FeatureKind, LakeInfo, RiverPath, Site, TunnelSegment};

/// Genera un sistema de cuevas: descenso casi vertical, poca deriva XZ, y una
/// sala al fondo. Puede bajar del piso del volumen; el motor ensancha el
/// límite inferior al terminar.
pub(super) fn walk_cave(
    config: &WorldGenConfig,
    height_at: &dyn Fn(f32, f32) -> f32,
    rng: &mut Rng,
    lakes: &[LakeInfo],
    sites: &[Site],
    existing: &[CaveSystem],
    rivers: &[RiverPath],
    grade: LandGrade,
) -> Option<CaveSystem> {
    let caves = &config.caves;
    let extent = Vec2::new(config.bounds.width, config.bounds.length);
    let river_gap = caves.radius + 8.0;

    let (mut pos, picked_host) = pick_cave_mouth(
        rng, extent, height_at, lakes, sites, rivers, river_gap, grade,
    )?;
    if !cave_mouth_clear(pos, existing) {
        return None;
    }
    if near_rivers(pos, rivers, river_gap) {
        return None;
    }
    let mouth_xz = pos;
    let mouth_surface = height_at(pos.x, pos.y);
    if mouth_surface <= crate::config::plains_height() + 6.0 {
        return None;
    }

    let host = picked_host.or_else(|| nearest_high_mass(pos, sites));
    let mut dir = cave_inward_dir(pos, host, height_at, rng);
    if dir.length_squared() < 1e-6 {
        dir = Vec2::from_angle(rng.range_f32(0.0, std::f32::consts::TAU));
    }

    let cavern_radius = terminal_cavern_radius(config);
    let want_floor = crate::config::TERRAIN_FLOOR - cavern_radius * 0.45;
    let target_depth = rng
        .range_f32(caves.depth_min, caves.depth_max)
        .max((mouth_surface - want_floor).max(caves.depth_min));
    let base_radius = caves.radius;
    let cave_floor_y = mouth_surface - target_depth;
    let mut system = CaveSystem {
        target_depth,
        ..CaveSystem::default()
    };

    let mut prev = Vec3::new(pos.x, mouth_surface - 0.3, pos.y);
    let mut y = prev.y;
    let mut segments = 0u32;
    let total = caves.segments.max(8);

    while segments < total {
        let buried = mouth_surface - y;
        let opening = segments < 4 || buried < 6.5;
        let progress = segments as f32 / (total - 1).max(1) as f32;
        let step = rng.range_f32(1.6, 2.8);
        dir = steer_cave_dir(dir, pos, host, rng);
        let mut next_xz = pos + dir * step;
        if !inside_playable_disk(next_xz, extent) {
            break;
        }
        if lakes
            .iter()
            .any(|lake| dist(lake.pos, next_xz) <= lake.radius * 1.05)
        {
            break;
        }
        if near_rivers(next_xz, rivers, river_gap) {
            break;
        }
        if let Some(site) = host {
            let next_out = dist(next_xz, site.pos);
            if next_out > dist(mouth_xz, site.pos) {
                dir = (site.pos - pos).normalize_or_zero();
                let redirected = pos + dir * step;
                if inside_playable_disk(redirected, extent)
                    && !near_rivers(redirected, rivers, river_gap)
                    && lakes
                        .iter()
                        .all(|lake| dist(lake.pos, redirected) > lake.radius * 1.05)
                {
                    next_xz = redirected;
                } else {
                    break;
                }
            }
        }

        let local_h = height_at(next_xz.x, next_xz.y);
        let radius = cave_segment_radius(base_radius, segments, total, rng);
        let ceiling = if opening {
            local_h - 0.4
        } else {
            local_h - radius - 1.8
        };
        let desired_y = lerp(
            mouth_surface - 0.3,
            cave_floor_y,
            crate::field::smoothstep(0.0, 0.42, progress),
        )
        .min(ceiling);
        let pull = if opening { 0.62 } else { 0.9 };
        let max_pitch = if opening { 0.85 } else { 2.4 };
        let mut next_y = lerp(y, desired_y, pull).clamp(y - step * max_pitch, y);
        next_y = next_y.min(ceiling);
        if !opening && next_y > local_h - radius - 0.8 {
            break;
        }

        let next = Vec3::new(next_xz.x, next_y, next_xz.y);
        system.segments.push(TunnelSegment {
            a: prev,
            b: next,
            radius,
            entrance: opening,
        });

        pos = next_xz;
        y = next_y;
        prev = next;
        segments += 1;
    }

    if system.segments.len() < 5 {
        return None;
    }
    let cavern_center = prev + Vec3::new(0.0, -cavern_radius * 0.35, 0.0);
    if !near_rivers(
        Vec2::new(cavern_center.x, cavern_center.z),
        rivers,
        river_gap,
    ) {
        system.rooms.push(CaveRoom {
            center: cavern_center,
            radius: cavern_radius,
        });
    }
    Some(system)
}

/// Boca en ladera de montaña, colina o acantilado; si no hay, el punto más alto.
pub(super) fn pick_cave_mouth(
    rng: &mut Rng,
    extent: Vec2,
    height_at: &dyn Fn(f32, f32) -> f32,
    lakes: &[LakeInfo],
    sites: &[Site],
    rivers: &[RiverPath],
    river_gap: f32,
    grade: LandGrade,
) -> Option<(Vec2, Option<Site>)> {
    let floor = crate::config::plains_height() + 6.0;
    let in_lake = |p: Vec2| {
        lakes
            .iter()
            .any(|lake| dist(lake.pos, p) <= lake.radius * 1.1)
            || near_rivers(p, rivers, river_gap)
    };
    let high: Vec<&Site> = sites
        .iter()
        .filter(|site| {
            matches!(
                site.kind,
                FeatureKind::Mountain | FeatureKind::Hill | FeatureKind::Cliff
            ) && grade.is_high_half(site.pos)
        })
        .collect();

    if !high.is_empty() {
        for _ in 0..10 {
            let idx = rng.range_i32(0, high.len() as i32 - 1) as usize;
            let site = high[idx];
            let p = site.pos
                + Vec2::from_angle(rng.range_f32(0.0, std::f32::consts::TAU))
                    * (site.radius * rng.range_f32(0.55, 0.92));
            if !inside_playable_disk(p, extent) || in_lake(p) || !grade.is_high_half(p) {
                continue;
            }
            if height_at(p.x, p.y) >= floor {
                return Some((p, Some(*site)));
            }
        }
    }

    let mut best = None;
    let mut best_h = f32::MIN;
    for _ in 0..18 {
        let p = rng_pos_half(rng, extent, grade, true);
        if in_lake(p) {
            continue;
        }
        let h = height_at(p.x, p.y);
        if h > best_h {
            best_h = h;
            best = Some(p);
        }
    }
    best.filter(|&p| best_h >= floor && grade.is_high_half(p))
        .map(|p| (p, nearest_high_mass(p, sites)))
}

pub(super) fn nearest_high_mass(pos: Vec2, sites: &[Site]) -> Option<Site> {
    sites
        .iter()
        .filter(|site| {
            matches!(
                site.kind,
                FeatureKind::Mountain | FeatureKind::Hill | FeatureKind::Cliff
            )
        })
        .min_by(|a, b| dist(a.pos, pos).total_cmp(&dist(b.pos, pos)))
        .copied()
        .filter(|site| dist(site.pos, pos) <= site.radius * 1.3)
}

pub(super) fn cave_inward_dir(
    pos: Vec2,
    host: Option<Site>,
    height_at: &dyn Fn(f32, f32) -> f32,
    rng: &mut Rng,
) -> Vec2 {
    if let Some(site) = host {
        let inward = site.pos - pos;
        if inward.length_squared() > 4.0 {
            return inward.normalize_or_zero();
        }
    }
    let e = 3.5;
    let gx = height_at(pos.x + e, pos.y) - height_at(pos.x - e, pos.y);
    let gz = height_at(pos.x, pos.y + e) - height_at(pos.x, pos.y - e);
    let uphill = Vec2::new(gx, gz).normalize_or_zero();
    if uphill.length_squared() > 1e-6 {
        uphill
    } else {
        Vec2::from_angle(rng.range_f32(0.0, std::f32::consts::TAU))
    }
}

fn cave_mouth_clear(pos: Vec2, existing: &[CaveSystem]) -> bool {
    existing.iter().all(|system| {
        let mouth = Vec2::new(system.segments[0].a.x, system.segments[0].a.z);
        dist(mouth, pos) >= 40.0
    })
}

fn steer_cave_dir(dir: Vec2, pos: Vec2, host: Option<Site>, rng: &mut Rng) -> Vec2 {
    let jitter = Vec2::from_angle(rng.gaussian(0.08));
    let heading = (dir * 0.92 + jitter * 0.08).normalize_or_zero();
    let Some(site) = host else {
        return heading;
    };
    let to_core = site.pos - pos;
    let dist_core = to_core.length();
    if dist_core < 1e-3 {
        return heading;
    }
    let inward = to_core / dist_core;
    (heading * 0.82 + inward * 0.18).normalize_or_zero()
}

/// Radio de la sala terminal: crece con el mapa, acotado para no vaciar la montaña.
#[must_use]
fn terminal_cavern_radius(config: &WorldGenConfig) -> f32 {
    let span = config.bounds.width.min(config.bounds.length);
    (span * 0.02).clamp(6.0, 12.0)
}

fn near_rivers(pos: Vec2, rivers: &[RiverPath], extra: f32) -> bool {
    rivers
        .iter()
        .any(|river| polyline_min_dist(pos, &river.points) <= river.width + extra.max(0.0))
}

fn polyline_min_dist(pos: Vec2, points: &[(Vec2, f32)]) -> f32 {
    let mut best = f32::MAX;
    for pair in points.windows(2) {
        best = best.min(point_segment_dist(pos, pair[0].0, pair[1].0));
    }
    if points.len() == 1 {
        best = best.min(dist(pos, points[0].0));
    }
    best
}

fn point_segment_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_squared();
    if len2 <= f32::EPSILON {
        return dist(p, a);
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    dist(p, a + ab * t)
}

/// Radio del tramo: boca transitable y ensancha hacia el interior (no al revés).
fn cave_segment_radius(base: f32, index: u32, total: u32, rng: &mut Rng) -> f32 {
    let progress = index as f32 / total.max(1) as f32;
    let mouth = (base * 1.5).max(4.6);
    let inner = (base * 2.5).max(mouth + 2.4);
    let wave = (progress * std::f32::consts::TAU * 2.0).sin() * 0.45;
    let mut radius = mouth + (inner - mouth) * crate::field::smoothstep(0.05, 0.8, progress) + wave;
    radius += rng.gaussian(0.18).clamp(-0.35, 0.75);
    if index > 8 && index.is_multiple_of(7) {
        radius += rng.range_f32(0.6, 1.4);
    }
    radius.clamp(mouth * 0.92, inner * 1.15)
}
