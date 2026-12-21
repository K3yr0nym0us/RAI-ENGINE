use glam::Vec2;

use crate::config::WorldGenConfig;
use crate::field::LandGrade;
use crate::scale::SITE_EDGE_MARGIN;
use crate::seed::Rng;

use super::placement::{dist, inside_playable_disk, site_margin, world_radius_from_extent};
use super::{FeatureKind, LakeInfo, RiverPath, Site};

/// Río que nace en una montaña o en el borde alto del disco, baja y **siempre**
/// desemboca en un lago o en el borde del mapa.
pub(super) fn walk_river(
    config: &WorldGenConfig,
    height_at: &dyn Fn(f32, f32) -> f32,
    rng: &mut Rng,
    lakes: &[LakeInfo],
    sites: &[Site],
    grade: LandGrade,
) -> RiverPath {
    let extent = Vec2::new(config.bounds.width, config.bounds.length);
    let mut river = RiverPath {
        width: config.rivers.width,
        depth: config.rivers.depth,
        ..RiverPath::default()
    };
    let Some(mut pos) = pick_river_source(rng, extent, height_at, lakes, sites, grade) else {
        return river;
    };

    let grade_down = grade.low_dir();
    let mut dir = (grade_down + Vec2::from_angle(rng.range_f32(0.0, std::f32::consts::TAU)) * 0.18)
        .normalize_or_zero();
    let mut height = height_at(pos.x, pos.y);
    river.points.push((pos, height));

    let max_length = config.rivers.length_max;
    let mut traveled = 0.0f32;
    let step_min = 4.5;
    let step_max = 7.5;

    while traveled < max_length {
        if in_lake(pos, lakes, sites) && river.points.len() >= 2 {
            break;
        }
        if rim_clearance(pos, extent) <= 8.0 && river.points.len() >= 8 && grade.is_low_half(pos) {
            break;
        }
        let eps = 3.0;
        let gx = height_at(pos.x + eps, pos.y) - height_at(pos.x - eps, pos.y);
        let gz = height_at(pos.x, pos.y + eps) - height_at(pos.x, pos.y - eps);
        let downhill = Vec2::new(-gx, -gz);
        let mouth = mouth_dir(pos, extent, lakes, height_at, grade);
        let mut target = grade_down;
        if downhill.length_squared() > f32::EPSILON {
            target = (grade_down * 0.62 + downhill.normalize() * 0.38).normalize_or_zero();
        }
        let mouth_w = 0.22 + 0.5 * (traveled / max_length.max(1.0)).clamp(0.0, 1.0);
        if mouth.length_squared() > 0.0 {
            target = (target * (1.0 - mouth_w) + mouth * mouth_w).normalize_or_zero();
        }
        let tangent = Vec2::new(-target.y, target.x);
        dir = (dir * 0.16 + target * 0.84 + tangent * rng.gaussian(0.12)).normalize_or_zero();

        let step = rng.range_f32(step_min, step_max);
        let next = pos + dir * step;
        if !inside_playable_disk(next, extent) {
            let rim = clamp_to_rim(next, extent);
            river.points.push((rim, height_at(rim.x, rim.y)));
            break;
        }
        if in_lake(next, lakes, sites) {
            river.points.push((next, height_at(next.x, next.y)));
            break;
        }

        let next_height = height_at(next.x, next.y);
        if next_height > height + 0.85 {
            dir = if downhill.length_squared() > f32::EPSILON {
                (grade_down * 0.7 + downhill.normalize() * 0.3).normalize_or_zero()
            } else {
                grade_down
            };
            traveled += step * 0.2;
            continue;
        }
        let drop = height - next_height;
        if drop > config.waterfalls.min_drop {
            river.waterfalls.push(next);
        }

        pos = next;
        height = next_height;
        traveled += step;
        river.points.push((pos, height));
    }

    if !finish_river_to_mouth(
        &mut river,
        height_at,
        extent,
        lakes,
        sites,
        config.rivers.length_max * 0.9,
        grade,
    ) {
        river.points.clear();
        river.waterfalls.clear();
        return river;
    }
    let Some(&(end, end_h)) = river.points.last() else {
        return river;
    };
    let start = river.points[0].0;
    let start_h = river.points[0].1;
    let along_drop = grade.along(start) - grade.along(end);
    let ended_in_lake = in_lake(end, lakes, sites);
    let went_downslope = along_drop >= 0.04 || (ended_in_lake && along_drop >= -0.02);
    if !river_reaches_mouth(end, extent, lakes, sites) || end_h > start_h + 0.5 || !went_downslope {
        river.points.clear();
        river.waterfalls.clear();
        return river;
    }
    soften_river_grade(&mut river);
    river
}

/// Suaviza las cotas del cauce para que las bajadas no sean un escalón a plomo.
fn soften_river_grade(river: &mut RiverPath) {
    let n = river.points.len();
    if n < 3 {
        return;
    }
    let mut heights: Vec<f32> = river.points.iter().map(|point| point.1).collect();
    let mut next = heights.clone();
    for _ in 0..2 {
        next.clone_from(&heights);
        for i in 1..n - 1 {
            let avg = (heights[i - 1] + heights[i] * 2.0 + heights[i + 1]) * 0.25;
            next[i] = avg.min(next[i - 1] - 0.015);
        }
        next[n - 1] = next[n - 1].min(next[n - 2] - 0.015);
        heights.clone_from(&next);
    }
    for (point, height) in river.points.iter_mut().zip(heights) {
        point.1 = height;
    }
}

fn in_lake(pos: Vec2, lakes: &[LakeInfo], sites: &[Site]) -> bool {
    lakes
        .iter()
        .any(|lake| dist(lake.pos, pos) < lake.radius * 0.82)
        || sites
            .iter()
            .filter(|site| site.kind == FeatureKind::Lake)
            .any(|site| site.norm_dist(pos.x, pos.y) < 0.92)
}

fn rim_clearance(pos: Vec2, extent: Vec2) -> f32 {
    let margin = site_margin(extent);
    (pos.x - margin)
        .min(extent.x - margin - pos.x)
        .min(pos.y - margin)
        .min(extent.y - margin - pos.y)
        .max(0.0)
}

fn river_reaches_mouth(pos: Vec2, extent: Vec2, lakes: &[LakeInfo], sites: &[Site]) -> bool {
    in_lake(pos, lakes, sites) || rim_clearance(pos, extent) <= 8.0
}

fn clamp_to_rim(pos: Vec2, extent: Vec2) -> Vec2 {
    let margin = site_margin(extent);
    Vec2::new(
        pos.x.clamp(margin, (extent.x - margin).max(margin)),
        pos.y.clamp(margin, (extent.y - margin).max(margin)),
    )
}

fn mouth_dir(
    pos: Vec2,
    extent: Vec2,
    lakes: &[LakeInfo],
    height_at: &dyn Fn(f32, f32) -> f32,
    grade: LandGrade,
) -> Vec2 {
    let here = height_at(pos.x, pos.y);
    let here_along = grade.along(pos);
    let rim = clamp_to_rim(pos + grade.low_dir() * 96.0, extent);
    let mut best = rim - pos;
    let mut best_score = best.length()
        + (height_at(rim.x, rim.y) - here).max(0.0) * 8.0
        + (grade.along(rim) - here_along).max(0.0) * 240.0;
    for lake in lakes {
        let to_lake = lake.pos - pos;
        let d = (to_lake.length() - lake.radius * 0.7).max(0.0);
        let climb = (lake.water_level - here).max(0.0);
        let uphill = (grade.along(lake.pos) - here_along).max(0.0);
        let score = d + climb * 8.0 + uphill * 280.0;
        if score < best_score {
            best_score = score;
            best = to_lake;
        }
    }
    best.normalize_or_zero()
}

fn finish_river_to_mouth(
    river: &mut RiverPath,
    height_at: &dyn Fn(f32, f32) -> f32,
    extent: Vec2,
    lakes: &[LakeInfo],
    sites: &[Site],
    extra: f32,
    grade: LandGrade,
) -> bool {
    let Some(&(mut pos, _)) = river.points.last() else {
        return false;
    };
    if river_reaches_mouth(pos, extent, lakes, sites) && river.points.len() >= 8 {
        return true;
    }
    let mut height = height_at(pos.x, pos.y);
    let mut traveled = 0.0;
    let step = 6.0;
    while traveled < extra.max(24.0) {
        let eps = 3.0;
        let gx = height_at(pos.x + eps, pos.y) - height_at(pos.x - eps, pos.y);
        let gz = height_at(pos.x, pos.y + eps) - height_at(pos.x, pos.y - eps);
        let downhill = Vec2::new(-gx, -gz);
        let mouth = mouth_dir(pos, extent, lakes, height_at, grade);
        let grade_down = grade.low_dir();
        let mut dir = if downhill.length_squared() > f32::EPSILON {
            (grade_down * 0.55 + downhill.normalize() * 0.45).normalize_or_zero()
        } else {
            grade_down
        };
        if mouth.length_squared() > 0.0 {
            dir = (dir * 0.32 + mouth * 0.68).normalize_or_zero();
        }
        if dir.length_squared() <= f32::EPSILON {
            break;
        }
        let next = pos + dir * step;
        let next_height = if !inside_playable_disk(next, extent) {
            let rim = clamp_to_rim(next, extent);
            let h = height_at(rim.x, rim.y);
            if h > height + 2.8 {
                break;
            }
            river.points.push((rim, h));
            return river.points.len() >= 8;
        } else {
            height_at(next.x, next.y)
        };
        if next_height > height + 2.8 {
            let along_mouth = pos + mouth * step;
            let mouth_h = height_at(along_mouth.x, along_mouth.y);
            if mouth.length_squared() > 0.0 && mouth_h <= height + 2.8 {
                pos = along_mouth;
                height = mouth_h;
                traveled += step;
                river.points.push((pos, height));
            } else {
                break;
            }
        } else if in_lake(next, lakes, sites) {
            river.points.push((next, next_height));
            return river.points.len() >= 8;
        } else {
            pos = next;
            height = next_height;
            traveled += step;
            river.points.push((pos, height));
        }
        if river_reaches_mouth(pos, extent, lakes, sites) {
            return river.points.len() >= 8;
        }
    }
    river_reaches_mouth(pos, extent, lakes, sites) && river.points.len() >= 8
}

/// Fuente: ladera de una montaña (drenaje) o el borde alto del disco.
fn pick_river_source(
    rng: &mut Rng,
    extent: Vec2,
    height_at: &dyn Fn(f32, f32) -> f32,
    lakes: &[LakeInfo],
    sites: &[Site],
    grade: LandGrade,
) -> Option<Vec2> {
    let mountains: Vec<&Site> = sites
        .iter()
        .filter(|s| s.kind == FeatureKind::Mountain)
        .collect();
    let in_lake = |p: Vec2| lakes.iter().any(|l| dist(l.pos, p) <= l.radius * 1.1);
    let floor = source_height_floor(lakes);

    if !mountains.is_empty() && rng.chance(0.82) {
        let idx = rng.range_i32(0, mountains.len() as i32 - 1) as usize;
        let mountain = mountains[idx];
        let mut best = None;
        let mut best_h = f32::MAX;
        for k in 0..12 {
            let ang = (k as f32 + rng.next_f32()) * (std::f32::consts::TAU / 12.0);
            let p = mountain.pos
                + Vec2::from_angle(ang) * (mountain.radius * rng.range_f32(0.48, 0.78));
            if !inside_playable_disk(p, extent) || in_lake(p) || !grade.is_high_half(p) {
                continue;
            }
            let h = height_at(p.x, p.y);
            if h < floor {
                continue;
            }
            if h < best_h {
                best_h = h;
                best = Some(p);
            }
        }
        if best.is_some() {
            return best;
        }
    }

    let center = extent * 0.5;
    let playable = (world_radius_from_extent(extent) - SITE_EDGE_MARGIN).max(8.0);
    let rim = (playable - 16.0).max(8.0);
    let mut best = None;
    let mut best_h = f32::MIN;
    for _ in 0..24 {
        let p = center + Vec2::from_angle(rng.range_f32(0.0, std::f32::consts::TAU)) * rim;
        if in_lake(p) || !grade.is_high_half(p) {
            continue;
        }
        let h = height_at(p.x, p.y);
        if h < floor {
            continue;
        }
        if h > best_h {
            best_h = h;
            best = Some(p);
        }
    }
    if best.is_some() {
        return best;
    }
    let fallback = center + grade.high_dir() * rim;
    (!in_lake(fallback)).then_some(fallback)
}

fn source_height_floor(lakes: &[LakeInfo]) -> f32 {
    if lakes.is_empty() {
        return crate::config::plains_height() + 2.0;
    }
    lakes
        .iter()
        .map(|lake| lake.water_level)
        .fold(f32::MAX, f32::min)
        + 4.0
}
