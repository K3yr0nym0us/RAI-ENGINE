//! Colinas: se colocan después de llanuras, lagos y ríos para preferir
//! desierto/llanura y evitar agua y montañas.

use glam::Vec2;

use crate::biomes::{Biome, BiomeMap};
use crate::config::WorldGenConfig;
use crate::field::smoothstep;
use crate::scale::world_radius;
use crate::seed::Rng;

use super::placement::{budget_sites, dist, rng_pos, site_margin};
use super::{FeatureKind, FeaturePlan, RiverPath, Site};

/// Sorteos máximos por colina antes de dejar esa plaza vacía.
const ATTEMPTS_PER_HILL: usize = 64;
/// Rejilla de anclas preferidas (desierto o llanura planificada).
const ANCHOR_GRID: usize = 24;
/// Fracción de candidatas que parten de un ancla preferida en vez de caer al
/// azar en todo el rectángulo jugable.
const ANCHOR_CHANCE: f32 = 0.65;
/// Dispersión de la candidata alrededor del centro de su celda de ancla.
const ANCHOR_JITTER: f32 = 0.35;
/// Umbrales para considerar una posición preferida (desierto o llanura): deja
/// de buscarse más y sirve de ancla.
const DESERT_THRESHOLD: f32 = 0.5;
const PLAIN_THRESHOLD: f32 = 0.15;
/// Pesos de afinidad: desierto, pradera/llanura, sitio de llanura y relieve bajo.
const DESERT_WEIGHT: f32 = 3.0;
const GRASSLAND_WEIGHT: f32 = 1.2;
const PLAIN_WEIGHT: f32 = 2.5;
const FLAT_WEIGHT: f32 = 1.5;
/// Desnivel local (m) que anula la afinidad por terreno llano.
const RELIEF_SCALE_M: f32 = 5.0;
/// Holgura del corredor del río, en semianchos de cauce (como `field::relief`)
/// más un margen fijo.
const RIVER_CORRIDOR_BAND: f32 = 2.6;
const RIVER_CORRIDOR_PAD: f32 = 2.0;
/// Terreno libre entre el pie de una colina y el agua o una montaña: fracción
/// del lado visible, entre estos límites (m).
const CLEARANCE_SHARE: f32 = 0.04;
const CLEARANCE_MIN_M: f32 = 6.0;
const CLEARANCE_MAX_M: f32 = 60.0;

/// Semiancho del corredor que un río reserva a su alrededor.
#[inline]
fn river_corridor(river: &RiverPath) -> f32 {
    river.width * RIVER_CORRIDOR_BAND + RIVER_CORRIDOR_PAD
}

/// Coloca las colinas respetando cuotas, separación y evitando montañas,
/// lagos y ríos. La afinidad por desierto/llanura/terreno llano es una
/// tendencia: si no hay sitio preferido válido se usa el mejor disponible.
pub(super) fn place_hills(
    config: &WorldGenConfig,
    density: f32,
    rng: &mut Rng,
    plan: &FeaturePlan,
    terrain_height: &dyn Fn(f32, f32) -> f32,
) -> Vec<Site> {
    let feature = &config.hills.base;
    let mut placed: Vec<Site> = Vec::new();
    if !feature.enabled || feature.max_count == 0 {
        return placed;
    }
    let budget = budget_sites(feature.max_count, density);
    if budget == 0 {
        return placed;
    }
    let extent = Vec2::new(config.bounds.width, config.bounds.length);
    let biomes = BiomeMap::for_plan(config, plan);
    let mountains: Vec<Site> = plan
        .sites
        .iter()
        .copied()
        .filter(|site| site.kind == FeatureKind::Mountain)
        .collect();
    let lakes: Vec<Site> = plan
        .sites
        .iter()
        .copied()
        .filter(|site| site.kind == FeatureKind::Lake)
        .collect();
    let plains: Vec<Site> = plan
        .sites
        .iter()
        .copied()
        .filter(|site| site.kind == FeatureKind::Plain)
        .collect();

    let clearance = (world_radius(&config.bounds) * 2.0 * CLEARANCE_SHARE)
        .clamp(CLEARANCE_MIN_M, CLEARANCE_MAX_M);
    let margin = site_margin(extent);
    let min = Vec2::splat(margin);
    let max = extent - Vec2::splat(margin);
    let span = Vec2::new((max.x - min.x).max(0.0), (max.y - min.y).max(0.0));
    let cell = Vec2::new(span.x / ANCHOR_GRID as f32, span.y / ANCHOR_GRID as f32);
    let mid_radius = 0.5 * (feature.min_size + feature.max_size);
    let mid_rise = config.hills.max_height * 0.75;
    let mut anchors: Vec<Vec2> = Vec::new();
    if span.x > 0.0 && span.y > 0.0 {
        for iz in 0..ANCHOR_GRID {
            for ix in 0..ANCHOR_GRID {
                let pos = Vec2::new(
                    min.x + (ix as f32 + 0.5) * cell.x,
                    min.y + (iz as f32 + 0.5) * cell.y,
                );
                let affinity =
                    affinity_at(&biomes, &plains, terrain_height, pos, mid_radius, mid_rise);
                if affinity.preferred {
                    anchors.push(pos);
                }
            }
        }
    }

    for _ in 0..budget {
        let mut best: Option<(f32, Site)> = None;
        for _ in 0..ATTEMPTS_PER_HILL {
            let radius = rng.range_f32(feature.min_size, feature.max_size);
            let pos = if !anchors.is_empty() && rng.chance(ANCHOR_CHANCE) {
                let anchor = anchors[rng.range_i32(0, anchors.len() as i32 - 1) as usize];
                let jitter = Vec2::new(
                    rng.range_f32(-cell.x * ANCHOR_JITTER, cell.x * ANCHOR_JITTER),
                    rng.range_f32(-cell.y * ANCHOR_JITTER, cell.y * ANCHOR_JITTER),
                );
                Vec2::new(
                    (anchor.x + jitter.x).clamp(min.x, max.x),
                    (anchor.y + jitter.y).clamp(min.y, max.y),
                )
            } else {
                rng_pos(rng, extent)
            };
            let candidate = Site {
                kind: FeatureKind::Hill,
                pos,
                radius,
                value: config.hills.max_height * rng.range_f32(0.5, 1.0),
                ridge: 0.5,
            };
            if !hill_fits(
                &candidate,
                &placed,
                &mountains,
                &lakes,
                &plan.rivers,
                feature.min_separation,
                clearance,
            ) {
                continue;
            }
            let affinity = affinity_at(
                &biomes,
                &plains,
                terrain_height,
                candidate.pos,
                candidate.radius,
                candidate.value,
            );
            if best
                .as_ref()
                .is_none_or(|(best_score, _)| affinity.score > *best_score)
            {
                best = Some((affinity.score, candidate));
            }
            if affinity.preferred {
                break;
            }
        }
        if let Some((_, hill)) = best {
            placed.push(hill);
        }
    }
    placed
}

/// Comprueba separación entre colinas y evitación de montañas, lagos y ríos.
fn hill_fits(
    candidate: &Site,
    placed: &[Site],
    mountains: &[Site],
    lakes: &[Site],
    rivers: &[RiverPath],
    min_separation: f32,
    clearance: f32,
) -> bool {
    // Cuenta la falda entera, no solo la cima.
    let reach = candidate.footprint_reach() + clearance;
    let min_same = min_separation.max((candidate.radius + candidate.radius) * 0.75);
    if placed.iter().any(|site| {
        dist(site.pos, candidate.pos) < min_same.max((site.radius + candidate.radius) * 0.75)
    }) {
        return false;
    }
    if mountains
        .iter()
        .any(|site| dist(site.pos, candidate.pos) < site.footprint_reach() + reach)
    {
        return false;
    }
    if lakes
        .iter()
        .any(|site| dist(site.pos, candidate.pos) < site.footprint_reach() + reach)
    {
        return false;
    }
    if rivers
        .iter()
        .any(|river| river.distance(candidate.pos) < river_corridor(river) + reach)
    {
        return false;
    }
    true
}

/// Afinidad de una colina en `(x, z)` y si cae en terreno preferido (desierto o
/// llanura planificada), con las mismas reglas de clima/regiones que `BiomeMap`.
struct Affinity {
    score: f32,
    preferred: bool,
}

fn affinity_at(
    biomes: &BiomeMap,
    plains: &[Site],
    terrain_height: &dyn Fn(f32, f32) -> f32,
    pos: Vec2,
    radius: f32,
    rise: f32,
) -> Affinity {
    let x = pos.x;
    let z = pos.y;
    let y = terrain_height(x, z) + rise;
    let weights = biomes.biome_weights(x, z, y);
    let desert = weights[Biome::Desert.index()];
    let grassland = weights[Biome::Grassland.index()];
    let plain = plains.iter().fold(0.0f32, |most, site| {
        let t = site.norm_dist(x, z);
        let weight = if t < 1.0 {
            1.0 - smoothstep(0.35, 1.0, t)
        } else {
            0.0
        };
        most.max(weight)
    });
    let flat = local_flatness(terrain_height, pos, radius);
    Affinity {
        score: 1.0
            + DESERT_WEIGHT * desert
            + GRASSLAND_WEIGHT * grassland
            + PLAIN_WEIGHT * plain
            + FLAT_WEIGHT * flat,
        preferred: desert >= DESERT_THRESHOLD || plain >= PLAIN_THRESHOLD,
    }
}

/// `1` en terreno local llano, `0` si el desnivel alrededor supera la escala.
fn local_flatness(terrain_height: &dyn Fn(f32, f32) -> f32, pos: Vec2, radius: f32) -> f32 {
    let reach = (radius * 0.6).max(6.0);
    let mut low = f32::MAX;
    let mut high = f32::MIN;
    for (dx, dz) in [(reach, 0.0), (-reach, 0.0), (0.0, reach), (0.0, -reach)] {
        let h = terrain_height(pos.x + dx, pos.y + dz);
        low = low.min(h);
        high = high.max(h);
    }
    let range = high - low;
    (1.0 - (range / RELIEF_SCALE_M).clamp(0.0, 1.0)).clamp(0.0, 1.0)
}
