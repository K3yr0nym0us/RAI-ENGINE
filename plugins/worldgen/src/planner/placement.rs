use glam::Vec2;

use crate::config::FeatureConfig;
use crate::field::LandGrade;
use crate::scale::SITE_EDGE_MARGIN;
use crate::seed::Rng;

use super::Site;

/// Multiplicador de intentos por sitio aceptado (dart-throwing con rechazo).
const ATTEMPTS_PER_SITE: u32 = 12;

/// Coloca sitios repartidos (las montañas no se apilan).
pub(super) fn place_spread_sites<F, P>(
    config: &FeatureConfig,
    density: f32,
    rng: &mut Rng,
    make: F,
    sample_pos: P,
) -> Vec<Site>
where
    F: Fn(&mut Rng, f32, Vec2) -> Site,
    P: Fn(&mut Rng, u32, u32) -> Vec2,
{
    let mut placed: Vec<Site> = Vec::new();
    if !config.enabled || config.max_count == 0 {
        return placed;
    }
    let max_count = budget_sites(config.max_count, density);
    let sectors = max_count.max(1);
    for index in 0..sectors {
        if placed.len() as u32 >= max_count {
            break;
        }
        for _ in 0..ATTEMPTS_PER_SITE {
            let radius = rng.range_f32(config.min_size, config.max_size);
            let pos = sample_pos(rng, index, sectors);
            let candidate = make(rng, radius, pos);
            let min_same = config.min_separation.max((radius + radius) * 0.85);
            let ok_same = placed.iter().all(|s| {
                dist(s.pos, candidate.pos) >= min_same.max((s.radius + candidate.radius) * 0.85)
            });
            if ok_same {
                placed.push(candidate);
                break;
            }
        }
    }
    placed
}

/// Presupuesto de sitios para el área generada: conserva la densidad del mundo
/// visible aunque el plan cubra un rectángulo mayor.
#[inline]
pub(super) fn budget_sites(max_count: u32, density: f32) -> u32 {
    if max_count == 0 {
        return 0;
    }
    ((max_count as f32) * density).round().max(1.0) as u32
}

/// Coloca sitios de una clase respetando `max_count` (límite duro), tamaños y
/// separación mínima entre ellos y con los sitios existentes filtrados por
/// `cross_ok`. Dart-throwing con rechazo: nunca excede el máximo.
pub(super) fn place_sites<F, G>(
    config: &FeatureConfig,
    density: f32,
    rng: &mut Rng,
    existing: &[Site],
    cross_ok: F,
    mut make: G,
) -> Vec<Site>
where
    F: Fn(&Site, &Site, f32) -> bool,
    G: FnMut(&mut Rng, f32) -> Site,
{
    let mut placed: Vec<Site> = Vec::new();
    if !config.enabled || config.max_count == 0 {
        return placed;
    }
    let max_count = budget_sites(config.max_count, density);
    let attempts = max_count.saturating_mul(ATTEMPTS_PER_SITE);
    for _ in 0..attempts {
        if placed.len() as u32 >= max_count {
            break;
        }
        let radius = rng.range_f32(config.min_size, config.max_size);
        let candidate = make(rng, radius);
        let min_same = config.min_separation.max((radius + radius) * 0.75);
        let ok_same = placed.iter().all(|s| {
            dist(s.pos, candidate.pos) >= min_same.max((s.radius + candidate.radius) * 0.75)
        });
        let ok_cross = existing
            .iter()
            .all(|s| cross_ok(s, &candidate, dist(s.pos, candidate.pos)));
        if ok_same && ok_cross {
            placed.push(candidate);
        }
    }
    placed
}

/// Distancia euclídea XZ.
#[inline]
pub(super) fn dist(a: Vec2, b: Vec2) -> f32 {
    (a - b).length()
}

#[inline]
pub(super) fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Margen interior del rectángulo jugable (m).
pub(super) fn site_margin(extent: Vec2) -> f32 {
    SITE_EDGE_MARGIN.min(extent.x * 0.25).min(extent.y * 0.25)
}

/// Posición aleatoria dentro del rectángulo jugable (sin margen de borde).
pub(super) fn rng_pos(rng: &mut Rng, extent: Vec2) -> Vec2 {
    let margin = site_margin(extent);
    let min = Vec2::splat(margin);
    let max = extent - Vec2::splat(margin);
    Vec2::new(
        rng.range_f32(min.x, max.x.max(min.x)),
        rng.range_f32(min.y, max.y.max(min.y)),
    )
}

pub(super) fn rng_pos_half(rng: &mut Rng, extent: Vec2, grade: LandGrade, high: bool) -> Vec2 {
    for _ in 0..16 {
        let pos = rng_pos(rng, extent);
        if grade.is_high_half(pos) == high {
            return pos;
        }
    }
    grade.mirror_to_half(rng_pos(rng, extent), high)
}

pub(super) fn rng_pos_along_half(
    rng: &mut Rng,
    extent: Vec2,
    grade: LandGrade,
    high: bool,
    index: u32,
    sectors: u32,
) -> Vec2 {
    // Reparte por franjas perpendiculares al eje de la rampa y coloca cada sitio
    // en la mitad (alta o baja) solicitada, dentro del rectángulo.
    let dir = grade.high_dir();
    let grade_along_x = dir.x.abs() > dir.y.abs();
    let sectors = sectors.max(1);
    let slot = index % sectors;
    let margin = site_margin(extent);
    let (along_len, perp_len) = if grade_along_x {
        (extent.x, extent.y)
    } else {
        (extent.y, extent.x)
    };
    let perp_span = (perp_len - 2.0 * margin).max(0.01);
    let t = (slot as f32 + rng.range_f32(0.15, 0.85)) / sectors as f32;
    let perp_pos = margin + t.clamp(0.0, 1.0) * perp_span;

    let positive_high = if grade_along_x {
        dir.x > 0.0
    } else {
        dir.y > 0.0
    };
    let (lo, hi) = if high == positive_high {
        (along_len * 0.5, along_len - margin)
    } else {
        (margin, along_len * 0.5)
    };
    let along_pos = rng.range_f32(lo.min(hi).max(margin), hi.max(lo).max(margin));

    if grade_along_x {
        Vec2::new(along_pos, perp_pos)
    } else {
        Vec2::new(perp_pos, along_pos)
    }
}

pub(super) fn world_radius_from_extent(extent: Vec2) -> f32 {
    extent.x.min(extent.y) * 0.5
}

/// Dentro del rectángulo jugable (con margen de borde).
pub(super) fn inside_playable_disk(pos: Vec2, extent: Vec2) -> bool {
    let margin = site_margin(extent);
    pos.x >= margin && pos.x <= extent.x - margin && pos.y >= margin && pos.y <= extent.y - margin
}
