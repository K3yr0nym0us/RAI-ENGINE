use glam::Vec2;

use crate::config::FeatureConfig;
use crate::field::LandGrade;
use crate::scale::SITE_EDGE_MARGIN;
use crate::seed::Rng;

use super::Site;

/// Multiplicador de intentos por sitio aceptado (dart-throwing con rechazo).
const ATTEMPTS_PER_SITE: u32 = 12;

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

/// Dentro del rectángulo jugable (con margen de borde).
pub(super) fn inside_playable_disk(pos: Vec2, extent: Vec2) -> bool {
    let margin = site_margin(extent);
    pos.x >= margin && pos.x <= extent.x - margin && pos.y >= margin && pos.y <= extent.y - margin
}
