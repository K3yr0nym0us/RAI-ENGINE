use glam::Vec2;

use crate::field::LandGrade;
use crate::seed::Rng;

use super::placement::{dist, inside_playable_disk, rng_pos_half};
use super::{FeatureKind, LakeInfo, RiverPath, Site};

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
