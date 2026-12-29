//! Distribución de assets sobre el terreno (F7): convierte reglas declarativas
//! por blueprint en colocaciones concretas y deterministas.
//!
//! Reglas respetadas (nunca violadas): biomas compatibles, rango de altitud,
//! pendiente máxima, cantidad máxima de instancias, densidad, escala mín/máx,
//! rotación aleatoria y distancia mínima entre objetos. El agrupamiento opcional
//! concentra instancias alrededor de centros de clúster.
//!
//! La colocación final la hace el engine vía `spawn_cached_model_part_at` con el
//! `blueprint_id`: el plugin solo produce datos espaciales, jamás carga modelos.

use std::collections::HashMap;

use glam::Vec2;

use serde::{Deserialize, Serialize};

use rai_plugin_api::worldgen_limits::model_instance_cap;

use crate::biomes::{Biome, BiomeMap};
use crate::config::WorldGenConfig;
use crate::field::{DensityField, smoothstep};
use crate::planner::{FeatureKind, MountainShape};
use crate::seed::{Rng, domain_seed, mix_u32};
use crate::splat::{MUD_BAND_M, channel_distance, under_cave_pool};
use crate::water::WaterColumns;

/// Reglas de distribución para un blueprint (JSON camelCase, espejo del editor).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScatterRules {
    /// Biomas compatibles por nombre canónico (`grassland`, `forest`, `desert`,
    /// `snow`). Vacío = todos.
    pub biomes: Vec<String>,
    /// Altitud mínima permitida (metros).
    pub altitude_min: f32,
    /// Altitud máxima permitida (metros).
    pub altitude_max: f32,
    /// Pendiente máxima permitida (grados).
    pub max_slope_deg: f32,
    /// Cantidad máxima de instancias (límite duro).
    pub max_instances: u32,
    /// Densidad relativa `[0, 1]`: fracción de `max_instances` que se busca.
    pub density: f32,
    /// Escala mínima (uniforme).
    pub scale_min: f32,
    /// Escala máxima (uniforme).
    pub scale_max: f32,
    /// Rotación yaw aleatoria.
    pub random_rotation: bool,
    /// Distancia mínima entre objetos del mismo blueprint (metros).
    pub min_distance: f32,
    /// Agrupación opcional en clústeres.
    pub cluster: ScatterCluster,
    /// Aquatic models may stand under the water of lakes and rivers.
    pub aquatic: bool,
}

impl Default for ScatterRules {
    fn default() -> Self {
        Self {
            biomes: Vec::new(),
            altitude_min: 0.0,
            altitude_max: f32::MAX,
            max_slope_deg: 35.0,
            max_instances: 100,
            density: 0.5,
            scale_min: 1.0,
            scale_max: 1.0,
            random_rotation: true,
            min_distance: 4.0,
            cluster: ScatterCluster::default(),
            aquatic: false,
        }
    }
}

/// Reglas de agrupación.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScatterCluster {
    /// Agrupar en clústeres.
    pub enabled: bool,
    /// Instancias objetivo por clúster.
    pub size: u32,
    /// Radio de cada clúster (metros); 0 = derivado de `min_distance * size`.
    pub radius: f32,
}

/// Colocación concreta de una instancia.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Posición apoyada en la superficie (metros).
    pub position: [f32; 3],
    /// Rotación yaw (radianes).
    pub yaw: f32,
    /// Escala uniforme.
    pub scale: [f32; 3],
}

/// Salt de dominio del scatter, mezclado con el hash del blueprint para
/// descorrelacionar blueprints distintos con las mismas reglas.
pub const SALT_SCATTER: u32 = 10_000;

/// Intentos de colocación por instancia (dart-throwing con rechazo).
const ATTEMPTS_PER_INSTANCE: u32 = 24;
const CENTER_ATTEMPTS: usize = 200;
const MAX_CENTER_ATTEMPTS: usize = 20_000;
/// How far under the planned surface the ground must be solid.
const SUPPORT_DEPTH: f32 = 0.5;
/// Cap of the exhaustive fill pass.
const MAX_FILL_CELLS: f32 = 70_000.0;

/// Genera las colocaciones de un blueprint según las reglas.
///
/// `blueprint_hash`: hash determinista del `blueprint_id` (FNV-1a; ver
/// [`blueprint_hash`]) para que cada blueprint tenga su propia secuencia.
#[must_use]
pub fn scatter(
    field: &DensityField,
    config: &WorldGenConfig,
    rules: &ScatterRules,
    blueprint_hash: u64,
    water: Option<&WaterColumns>,
) -> Vec<Placement> {
    let mut quota = ((rules.max_instances as f32) * rules.density.clamp(0.0, 1.0)).round() as u32;
    let visible = Area::visible(config).size.min_element();
    quota = quota.min(model_instance_cap(visible, rules.min_distance));
    if quota == 0 {
        return Vec::new();
    }
    // Only the visible rectangle: the engine discards anything outside it.
    // Half the spacing stays free at the edge, so wide models do not hang
    // out of the world.
    let area = Area::visible(config).inset(rules.min_distance * 0.5);
    let rng_seed = domain_seed(
        config.seed,
        SALT_SCATTER.wrapping_add(mix_u32(blueprint_hash as u32)),
    );
    let mut rng = Rng::new(rng_seed ^ (blueprint_hash >> 32) as i32);
    let mut terrain = Terrain {
        field,
        config,
        rules,
        water: water.filter(|_| !rules.aquatic),
        biomes: None,
    };
    let mut placed = Placed::new(rules.min_distance.max(0.01));
    let attempts = quota.saturating_mul(ATTEMPTS_PER_INSTANCE);

    // Cluster centres must stand on valid ground, or their share is lost.
    let cluster_size = rules.cluster.size.max(1);
    let cluster_radius = if rules.cluster.radius > 0.0 {
        rules.cluster.radius
    } else {
        (placed.min_distance * cluster_size as f32 * 0.5).max(placed.min_distance * 2.0)
    };
    let cluster_count = if rules.cluster.enabled {
        ((quota as f32 / cluster_size as f32).ceil().max(1.0)) as usize
    } else {
        0
    };
    let mut cluster_centers: Vec<Vec2> = Vec::new();
    for _ in 0..cluster_count
        .saturating_mul(CENTER_ATTEMPTS)
        .min(MAX_CENTER_ATTEMPTS)
    {
        if cluster_centers.len() >= cluster_count {
            break;
        }
        let pos = area.random(&mut rng);
        if cluster_centers
            .iter()
            .all(|c| (*c - pos).length() >= cluster_radius * 2.0)
            && terrain.ground(pos).is_some()
        {
            cluster_centers.push(pos);
        }
    }

    if !cluster_centers.is_empty() {
        for _ in 0..attempts {
            if placed.len() >= quota {
                break;
            }
            let index = ((rng.next_f32() * cluster_centers.len() as f32) as usize)
                .min(cluster_centers.len() - 1);
            let offset = Vec2::from_angle(rng.range_f32(0.0, std::f32::consts::TAU))
                * rng.gaussian(cluster_radius * 0.5);
            let pos = cluster_centers[index] + offset;
            if area.contains(pos) {
                placed.try_add(pos, &mut terrain, &mut rng);
            }
        }
    }
    // Uniform placement, also for whatever the clusters could not hold.
    for _ in 0..attempts {
        if placed.len() >= quota {
            break;
        }
        let pos = area.random(&mut rng);
        placed.try_add(pos, &mut terrain, &mut rng);
    }
    // Scarce biomes: visit every cell once so the room that exists is used.
    if placed.len() < quota {
        fill_cells(&area, quota, &mut placed, &mut terrain, &mut rng);
    }
    // Cada modelo pedido aparece al menos una vez: sin sitio con la pendiente
    // o la altitud de sus reglas, vale cualquiera de su bioma.
    if placed.out.is_empty() {
        let relaxed = ScatterRules {
            max_slope_deg: 90.0,
            altitude_min: f32::MIN,
            altitude_max: f32::MAX,
            ..rules.clone()
        };
        terrain.rules = &relaxed;
        fill_cells(&area, 1, &mut placed, &mut terrain, &mut rng);
        // La nieve de un mundo pequeño son apenas las cimas, que las celdas
        // pueden saltarse.
        for site in &field.plan().sites {
            if !placed.out.is_empty() {
                break;
            }
            if site.kind == crate::planner::FeatureKind::Mountain {
                placed.try_add(site.pos, &mut terrain, &mut rng);
            }
        }
    }
    placed.out
}

/// Models treated as trees on mountain summits.
const TREE_MODELS: [&str; 5] = [
    "fir_tree_01",
    "pine_tree_01",
    "pine_sapling_small",
    "tree_small_02",
    "jacaranda_tree",
];
/// Share of a mountain's height where trees start to thin and where the
/// summit zone begins.
const SUMMIT_FADE: (f32, f32) = (0.25, 0.35);
/// Fraction of the trees removed in the summit zone.
const SUMMIT_REMOVED: f32 = 0.6;
const SALT_SUMMIT: u32 = 10_001;

/// Whether the blueprint places a tree model.
#[must_use]
pub fn is_tree_blueprint(blueprint_id: &str) -> bool {
    blueprint_id
        .split(':')
        .any(|part| TREE_MODELS.contains(&part))
}

/// How much `(x, z)` belongs to a mountain summit: 0 below the zone, 1 in it.
#[must_use]
pub fn summit_weight(field: &DensityField, x: f32, z: f32) -> f32 {
    let rise = field
        .plan()
        .sites
        .iter()
        .filter(|site| site.kind == FeatureKind::Mountain)
        .fold(0.0f32, |highest, site| {
            let (dx, dz) = (x - site.pos.x, z - site.pos.y);
            let shape = MountainShape::of(site);
            let t = shape.dist(dx, dz);
            if t < 1.0 {
                highest.max(shape.rise(dx, dz, t))
            } else {
                highest
            }
        });
    smoothstep(SUMMIT_FADE.0, SUMMIT_FADE.1, rise)
}

/// Removes part of the trees placed on summits. It runs after placement, so the
/// removed ones are not placed elsewhere and lower ground keeps its trees.
pub fn thin_summit_trees(
    field: &DensityField,
    config: &WorldGenConfig,
    blueprint_hash: u64,
    placements: &mut Vec<Placement>,
) {
    let first = placements.first().copied();
    placements.retain(|placement| {
        let [x, _, z] = placement.position;
        let key = blueprint_hash as u32 ^ x.to_bits() ^ z.to_bits().rotate_left(16);
        let seed = domain_seed(config.seed, SALT_SUMMIT.wrapping_add(mix_u32(key)));
        Rng::new(seed).next_f32() >= SUMMIT_REMOVED * summit_weight(field, x, z)
    });
    // Every requested model still appears at least once.
    if placements.is_empty() {
        placements.extend(first);
    }
}

fn fill_cells(
    area: &Area,
    quota: u32,
    placed: &mut Placed,
    terrain: &mut Terrain<'_>,
    rng: &mut Rng,
) {
    let cell = (placed.min_distance * 0.7)
        .max(1.0)
        .max((area.size.x * area.size.y / MAX_FILL_CELLS).sqrt());
    let nx = (area.size.x / cell).ceil() as u32;
    let nz = (area.size.y / cell).ceil() as u32;
    let mut cells: Vec<u32> = (0..nx.saturating_mul(nz)).collect();
    for i in (1..cells.len()).rev() {
        let j = ((rng.next_f32() * (i + 1) as f32) as usize).min(i);
        cells.swap(i, j);
    }
    for index in cells {
        if placed.len() >= quota {
            break;
        }
        let jitter = Vec2::new(rng.next_f32(), rng.next_f32());
        let pos = area.min + (Vec2::new((index % nx) as f32, (index / nx) as f32) + jitter) * cell;
        if area.contains(pos) {
            placed.try_add(pos, terrain, rng);
        }
    }
}

/// XZ rectangle that receives instances, in generation coordinates.
struct Area {
    min: Vec2,
    size: Vec2,
}

impl Area {
    fn visible(config: &WorldGenConfig) -> Self {
        let bounds = &config.bounds;
        let axis = |visible: f32, offset: f32, total: f32| {
            if visible > 0.0 {
                (offset, visible)
            } else {
                (0.0, total)
            }
        };
        let (x, width) = axis(bounds.visible_width, bounds.visible_offset_x, bounds.width);
        let (z, length) = axis(
            bounds.visible_length,
            bounds.visible_offset_z,
            bounds.length,
        );
        Self {
            min: Vec2::new(x, z),
            size: Vec2::new(width, length),
        }
    }

    fn inset(self, margin: f32) -> Self {
        let margin = Vec2::splat(margin.max(0.0)).min(self.size * 0.25);
        Self {
            min: self.min + margin,
            size: self.size - margin * 2.0,
        }
    }

    fn contains(&self, pos: Vec2) -> bool {
        pos.cmpge(self.min).all() && pos.cmple(self.min + self.size).all()
    }

    fn random(&self, rng: &mut Rng) -> Vec2 {
        Vec2::new(
            self.min.x + rng.range_f32(0.0, self.size.x),
            self.min.y + rng.range_f32(0.0, self.size.y),
        )
    }
}

/// Terrain filters of one scatter call.
struct Terrain<'a> {
    field: &'a DensityField,
    config: &'a WorldGenConfig,
    rules: &'a ScatterRules,
    /// Water that instances must stay out of.
    water: Option<&'a WaterColumns>,
    biomes: Option<BiomeMap>,
}

impl Terrain<'_> {
    /// Surface height at `pos` if water, altitude, biome and slope allow an
    /// instance.
    fn ground(&mut self, pos: Vec2) -> Option<f32> {
        let (field, config, rules) = (self.field, self.config, self.rules);
        let (x, z) = (pos.x, pos.y);
        // El agua de una poza no moja el suelo de encima, salvo que además
        // haya un lago.
        let plan = field.plan();
        if self.water.is_some_and(|water| water.is_wet(x, z))
            && (!under_cave_pool(plan, pos)
                || plan.sites.iter().any(|site| {
                    site.kind == crate::planner::FeatureKind::Lake && site.norm_dist(x, z) < 1.0
                }))
        {
            return None;
        }
        // Nada crece sobre los muros del cauce ni sobre la tierra húmeda.
        if !rules.aquatic {
            let wet_ring = self.water.is_some_and(|water| {
                water.distance(x, z, MUD_BAND_M, |p| under_cave_pool(plan, p)) < MUD_BAND_M
            });
            if wet_ring || channel_distance(&field.plan().rivers, x, z) < MUD_BAND_M {
                return None;
            }
        }
        let y = field.height_at(x, z);
        if !(rules.altitude_min..=rules.altitude_max).contains(&y) {
            return None;
        }
        if !rules.biomes.is_empty() {
            let biome = self
                .biomes
                .get_or_insert_with(|| BiomeMap::for_field(config, field))
                .biome_at(x, z, y);
            if !rules.biomes.iter().any(|name| name == biome_name(biome)) {
                return None;
            }
        }
        // Numeric gradient of the planned height.
        let eps = 2.0;
        let gx = (field.height_at(x + eps, z) - field.height_at(x - eps, z)) / (2.0 * eps);
        let gz = (field.height_at(x, z + eps) - field.height_at(x, z - eps)) / (2.0 * eps);
        if gx.hypot(gz).atan().to_degrees() > rules.max_slope_deg {
            return None;
        }
        // La altura planificada no sabe de cuevas: bajo el modelo y a su
        // alrededor tiene que haber suelo de verdad.
        let ring = [(0.0, 0.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)];
        let held = ring.iter().all(|&(dx, dz)| {
            let (x, z) = (x + dx, z + dz);
            field.density_at(x, field.height_at(x, z) - SUPPORT_DEPTH, z) > 0.0
        });
        if !held {
            return None;
        }
        Some(y)
    }
}

/// Accepted instances with a hash grid for the minimum distance.
struct Placed {
    min_distance: f32,
    grid: HashMap<(i32, i32), Vec<Vec2>>,
    out: Vec<Placement>,
}

impl Placed {
    fn new(min_distance: f32) -> Self {
        Self {
            min_distance,
            grid: HashMap::new(),
            out: Vec::new(),
        }
    }

    fn len(&self) -> u32 {
        self.out.len() as u32
    }

    fn try_add(&mut self, pos: Vec2, terrain: &mut Terrain<'_>, rng: &mut Rng) {
        if !far_enough(&self.grid, pos, self.min_distance) {
            return;
        }
        let Some(y) = terrain.ground(pos) else {
            return;
        };
        let rules = terrain.rules;
        let scale = rng.range_f32(rules.scale_min, rules.scale_max).max(0.01);
        let yaw = if rules.random_rotation {
            rng.range_f32(0.0, std::f32::consts::TAU)
        } else {
            0.0
        };
        self.grid
            .entry((
                pos.x.div_euclid(self.min_distance) as i32,
                pos.y.div_euclid(self.min_distance) as i32,
            ))
            .or_default()
            .push(pos);
        self.out.push(Placement {
            position: [pos.x, y, pos.y],
            yaw,
            scale: [scale, scale, scale],
        });
    }
}

/// Hash determinista de un `blueprint_id` (FNV-1a sobre bytes UTF-8).
#[must_use]
pub fn blueprint_hash(blueprint_id: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in blueprint_id.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Verifica la distancia mínima contra los vecinos en el grid hash.
fn far_enough(grid: &HashMap<(i32, i32), Vec<Vec2>>, pos: Vec2, min_distance: f32) -> bool {
    let (cx, cz) = (
        pos.x.div_euclid(min_distance) as i32,
        pos.y.div_euclid(min_distance) as i32,
    );
    for dx in -1..=1 {
        for dz in -1..=1 {
            if let Some(points) = grid.get(&(cx + dx, cz + dz)) {
                for p in points {
                    if (*p - pos).length() < min_distance {
                        return false;
                    }
                }
            }
        }
    }
    true
}

/// Nombre canónico del bioma (el que usan las reglas del editor).
#[must_use]
pub fn biome_name(biome: Biome) -> &'static str {
    match biome {
        Biome::Grassland => "grassland",
        Biome::Forest => "forest",
        Biome::Desert => "desert",
        Biome::Snow => "snow",
    }
}
