//! Mapa de biomas: el suelo (pradera, bosque, desierto) sale de temperatura y
//! humedad, y la nieve corona las montañas.
//!
//! Con porcentajes (`BiomesConfig::shares`) un campo de regiones amplias se
//! reparte por cuantiles entre los biomas de suelo. La nieve no es un reparto:
//! cubre las cimas y, en los mundos gigantes, también el pie de las montañas.

use glam::Vec2;

use crate::config::plains_height;
use crate::field::{LandGrade, smoothstep};
use crate::noise::{FractalType, Noise};
use crate::planner::{FeatureKind, MountainShape, Site};
use crate::scale::{desert_limited, world_radius};
use crate::seed::domain_seed;

mod regions;

use regions::{GRID, RegionGrid, RegionOrder};

/// Biomas soportados. El orden es parte del contrato (prioridad de huecos);
/// no reordenar sin romper mundos ya generados.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Biome {
    /// Pradera (hierba). Suelo por defecto.
    Grassland,
    /// Bosque (hierba; los árboles llegan con el scatter).
    Forest,
    /// Desierto (arena).
    Desert,
    /// Nieve de las montañas; no se reparte como los biomas de suelo.
    Snow,
}

impl Biome {
    /// Índice canónico del bioma.
    #[inline]
    #[must_use]
    pub fn index(self) -> usize {
        match self {
            Self::Grassland => 0,
            Self::Forest => 1,
            Self::Desert => 2,
            Self::Snow => 3,
        }
    }

    /// Todos los biomas en orden canónico.
    pub const ALL: [Biome; 4] = [Biome::Grassland, Biome::Forest, Biome::Desert, Biome::Snow];
}

/// Orden de las bandas de suelo por porcentaje.
const SHARE_BAND_ORDER: [Biome; 3] = [Biome::Desert, Biome::Grassland, Biome::Forest];
/// Amplitud (celdas de rejilla) del desplazamiento que curva las fronteras.
const SHARE_WARP_CELLS: f32 = 3.6;
/// Frecuencia del desplazamiento relativa al campo de regiones.
const SHARE_WARP_SCALE: f32 = 3.8;
/// Altura relativa de una montaña desde la que está nevada, y media transición.
const SNOW_RISE: f32 = 0.40;
const SNOW_RISE_BLEND: f32 = 0.06;
/// Lado de mundo desde el que la nieve rodea además el pie de las montañas.
pub const GIANT_WORLD_M: f32 = 1000.0;
/// Ancho de ese faldón nevado a [`GIANT_WORLD_M`] y al doble (m).
pub const SNOW_APRON_M: (f32, f32) = (15.0, 60.0);
/// Cuánto entra y sale su borde, en anchos de faldón.
const SNOW_APRON_WAVE: f32 = 0.45;

/// Ancho medio de la nieve alrededor del pie de las montañas en un mundo de
/// `side` metros; `0` si no es gigante.
#[must_use]
pub fn snow_apron_m(side: f32) -> f32 {
    if side < GIANT_WORLD_M - 0.5 {
        return 0.0;
    }
    let t = ((side - GIANT_WORLD_M) / GIANT_WORLD_M).clamp(0.0, 1.0);
    SNOW_APRON_M.0 + (SNOW_APRON_M.1 - SNOW_APRON_M.0) * t
}
/// Margen del desierto alrededor de cualquier agua, como fracción del radio
/// del disco: unas 6 celdas de la rejilla de regiones, a la escala de sus
/// manchas y transiciones.
const DESERT_WATER_BUFFER_SCALE: f32 = 0.10;
/// Margen mínimo del desierto respecto al agua (metros).
const DESERT_WATER_BUFFER_MIN_M: f32 = 18.0;
/// Margen máximo del desierto respecto al agua (metros).
const DESERT_WATER_BUFFER_MAX_M: f32 = 96.0;
/// Compensación por la costa irregular del lago: el radio efectivo puede
/// encogerse hasta ~0.55, así que el margen en `norm_dist` se agranda.
const DESERT_LAKE_SHORE_FACTOR: f32 = 0.75;
/// Media anchura del agua de un río en múltiplos de su semiancho (como
/// `water::RIVER_BAND` y `field::valley`).
const RIVER_WATER_BAND: f32 = 1.3;
/// El bosque solo vive en la mitad alta, cerca del agua: banda de agua como
/// fracción del radio visible, entre estos límites (m).
const FOREST_WATER_BUFFER_SCALE: f32 = 0.12;
const FOREST_WATER_BUFFER_MIN_M: f32 = 18.0;
const FOREST_WATER_BUFFER_MAX_M: f32 = 90.0;
/// El desierto solo existe en la mitad baja de la rampa (`0` = borde bajo):
/// entera, para que quepa el 50 % en un mapa seco.
const DESERT_ZONE: f32 = 0.50;
/// Cuánto ondula su límite por encima de esa mitad y en cuánto se funde, en
/// fracciones de la rampa.
const DESERT_ZONE_WAVE: f32 = 0.04;
const DESERT_ZONE_FADE: f32 = 0.02;
/// Muestras por eje para medir cuánto desierto quedó.
const DESERT_SAMPLES: u32 = 96;
/// Diferencia de superficie a partir de la que se avisa del recorte.
const DESERT_SHORTFALL_TOLERANCE: f32 = 0.03;

/// El desierto ocupa menos de lo pedido: no cabe en la zona baja lejos del agua.
/// Fracciones del suelo del disco.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DesertShortfall {
    pub requested: f32,
    pub actual: f32,
}

/// Punto de muestreo de suelo útil con lo que no depende del `RegionGrid`
/// precalculado (malla deformada, agua, zona y reglas de bosque).
struct ShareSample {
    gx: f32,
    gz: f32,
    desert_keep: f32,
    forest_allowed: bool,
    desert_ok: bool,
}

/// Río del mapa de biomas: polilínea XZ y semiancho del cauce.
#[derive(Debug, Clone)]
struct RiverZone {
    path: Vec<Vec2>,
    width: f32,
}

/// Mapa de biomas del mundo.
#[derive(Debug, Clone)]
pub struct BiomeMap {
    temperature: Noise,
    moisture: Noise,
    /// Regiones grandes del reparto por porcentajes (pocas octavas).
    regions: Noise,
    enabled: [bool; 4],
    plains_y: f32,
    /// Regiones de los biomas de suelo del reparto por porcentajes.
    shares: Option<RegionGrid>,
    /// Montañas del plan, donde cae la nieve.
    summits: Vec<Site>,
    lakes: Vec<Site>,
    rivers: Vec<RiverZone>,
    /// Pozas de las cuevas: centro XZ y radio.
    pools: Vec<(Vec2, f32)>,
    grade: LandGrade,
    desert_shortfall: Option<DesertShortfall>,
    radius: f32,
    center: (f32, f32),
}

impl BiomeMap {
    /// Construye el mapa a partir de la config (tras `fit_config_to_world`).
    #[must_use]
    pub fn new(config: &crate::config::WorldGenConfig) -> Self {
        let mut map = Self::dry(config);
        map.apply_shares(config);
        map
    }

    fn apply_shares(&mut self, config: &crate::config::WorldGenConfig) {
        if let Some(shares) = desert_limited(config).shares {
            self.shares = self.share_bands(shares);
        }
    }

    /// Mapa sin agua ni reparto por porcentajes todavía.
    fn dry(config: &crate::config::WorldGenConfig) -> Self {
        let biomes = desert_limited(config);
        let radius = world_radius(&config.bounds).max(32.0);
        // Más ciclos en mundos grandes: si no, un mapa de 1 km queda en un
        // solo clima (casi todo desierto o todo hierba).
        let cycles = (2.6 + radius / 160.0).clamp(2.6, 7.0);
        let diameter = radius * 2.0;
        let temp_freq = cycles / diameter;
        let moist_freq = (cycles * 1.3) / diameter;
        Self {
            temperature: Noise::new(domain_seed(config.seed, crate::seed::SALT_BIOME))
                .frequency(temp_freq)
                .fractal(FractalType::FBm, 3, 0.5, 0.0),
            moisture: Noise::new(domain_seed(config.seed, crate::seed::SALT_MOISTURE))
                .frequency(moist_freq)
                .fractal(FractalType::FBm, 3, 0.55, 0.0),
            regions: Noise::new(domain_seed(config.seed, crate::seed::SALT_BIOME_REGIONS))
                .frequency((1.9 + radius / 320.0).clamp(1.9, 4.2) / diameter)
                .fractal(FractalType::FBm, 3, 0.42, 0.0),
            // Sin biomas de suelo queda la pradera; la nieve está siempre.
            enabled: [
                biomes.grassland || !(biomes.forest || biomes.desert),
                biomes.forest,
                biomes.desert,
                true,
            ],
            plains_y: plains_height(),
            shares: None,
            summits: Vec::new(),
            lakes: Vec::new(),
            rivers: Vec::new(),
            pools: Vec::new(),
            grade: LandGrade::from_config(config),
            desert_shortfall: None,
            radius: world_radius(&config.bounds),
            center: (config.bounds.width * 0.5, config.bounds.length * 0.5),
        }
    }

    /// Mapa del campo terminado, con el recorte del desierto medido.
    #[must_use]
    pub fn for_field(
        config: &crate::config::WorldGenConfig,
        field: &crate::field::DensityField,
    ) -> Self {
        let mut map = Self::for_plan(config, field.plan());
        map.desert_shortfall = map.measure_desert(desert_limited(config).shares);
        map
    }

    /// Recorte del desierto respecto a lo pedido; solo lo mide
    /// [`Self::for_field`].
    #[must_use]
    pub fn desert_shortfall(&self) -> Option<DesertShortfall> {
        self.desert_shortfall
    }

    fn measure_desert(
        &self,
        shares: Option<crate::config::BiomeShares>,
    ) -> Option<DesertShortfall> {
        if !self.enabled[Biome::Desert.index()] {
            return None;
        }
        let (cx, cz) = self.center;
        let step = (self.radius * 2.0) / DESERT_SAMPLES as f32;
        let (mut total, mut got, mut climate) = (0u32, 0u32, 0u32);
        for iz in 0..DESERT_SAMPLES {
            for ix in 0..DESERT_SAMPLES {
                let x = cx - self.radius + (ix as f32 + 0.5) * step;
                let z = cz - self.radius + (iz as f32 + 0.5) * step;
                if !self.is_usable_ground(x, z) {
                    continue;
                }
                total += 1;
                got += u32::from(self.biome_at(x, z, self.plains_y) == Biome::Desert);
                climate += u32::from(self.climate_desert(x, z, self.plains_y));
            }
        }
        let total = total.max(1) as f32;
        // Con porcentajes se pidió una cuota; sin ellos, lo que daba el clima.
        let requested = match shares {
            Some(shares) => {
                let ground = f32::from(shares.desert)
                    + if self.enabled[Biome::Grassland.index()] {
                        f32::from(shares.grassland)
                    } else {
                        0.0
                    }
                    + if self.enabled[Biome::Forest.index()] {
                        f32::from(shares.forest)
                    } else {
                        0.0
                    };
                f32::from(shares.desert) / ground.max(1.0)
            }
            None => climate as f32 / total,
        };
        let actual = got as f32 / total;
        (actual + DESERT_SHORTFALL_TOLERANCE < requested)
            .then_some(DesertShortfall { requested, actual })
    }

    /// Lo que el clima daría como desierto, sin mirar zona ni agua.
    fn climate_desert(&self, x: f32, z: f32, y: f32) -> bool {
        let (temp, moist) = self.climate(x, z, y);
        temp > 0.78 && moist < 0.28
    }

    /// Temperatura y humedad `0..1` en `(x, z, y)`.
    fn climate(&self, x: f32, z: f32, y: f32) -> (f32, f32) {
        let temp = (self.temperature.get2(x, z) * 0.5 + 0.5).clamp(0.0, 1.0);
        let moist = (self.moisture.get2(x, z) * 0.5 + 0.5 + 0.14).clamp(0.0, 1.0);
        let above = (y - self.plains_y).max(0.0);
        ((temp - above / 90.0).clamp(0.0, 1.0), moist)
    }

    /// Mapa con los rasgos del plan y la nieve aún sin ajustar al relieve.
    pub(crate) fn for_plan(
        config: &crate::config::WorldGenConfig,
        plan: &crate::planner::FeaturePlan,
    ) -> Self {
        let mut map = Self::dry(config);
        map.summits = plan
            .sites
            .iter()
            .copied()
            .filter(|site| site.kind == FeatureKind::Mountain)
            .collect();
        map.pools = plan
            .caves
            .iter()
            .flat_map(|cave| &cave.walk.pools)
            .map(|pool| (Vec2::new(pool.center.x, pool.center.z), pool.radius))
            .collect();
        map.lakes = plan
            .sites
            .iter()
            .copied()
            .filter(|site| site.kind == FeatureKind::Lake)
            .collect();
        map.rivers = plan
            .rivers
            .iter()
            .map(|river| RiverZone {
                path: river.points.iter().map(|(pos, _)| *pos).collect(),
                width: river.width,
            })
            .collect();
        // Las regiones se reparten sabiendo dónde está el agua.
        map.apply_shares(config);
        map
    }

    /// Regiones para que cada bioma de suelo cubra su porcentaje del disco.
    fn share_bands(&self, shares: crate::config::BiomeShares) -> Option<RegionGrid> {
        let percent = |biome: Biome| -> f32 {
            if !self.enabled[biome.index()] {
                return 0.0;
            }
            f32::from(match biome {
                Biome::Grassland => shares.grassland,
                Biome::Forest => shares.forest,
                Biome::Desert => shares.desert,
                Biome::Snow => 0,
            })
        };
        let active: Vec<(Biome, f32)> = SHARE_BAND_ORDER
            .iter()
            .map(|biome| (*biome, percent(*biome)))
            .filter(|(_, value)| *value > 0.0)
            .collect();
        if active.is_empty() {
            return None;
        }
        let (ox, oz, cell) = self.grid_frame();
        let (cx, cz) = self.center;
        let blocks_desert = active.iter().any(|(biome, _)| *biome == Biome::Desert);
        let blocks_forest = active.iter().any(|(biome, _)| *biome == Biome::Forest);
        let mut values = Vec::with_capacity(GRID * GRID);
        let mut usable = Vec::with_capacity(GRID * GRID);
        let mut desert_blocked = Vec::with_capacity(GRID * GRID);
        let mut forest_blocked = Vec::with_capacity(GRID * GRID);
        for iz in 0..GRID {
            for ix in 0..GRID {
                let x = ox + (ix as f32 + 0.5) * cell;
                let z = oz + (iz as f32 + 0.5) * cell;
                // Tres escalas anisotrópicas: un solo FBM suave da
                // cuantiles casi circulares (el desierto parecía un disco).
                let n1 = self.regions.get2(x, z);
                let n2 = self.regions.get2(x * 1.7 + 71.0, z * 0.58 - 43.0);
                let n3 = self.regions.get2(x * 0.52 - 19.0, z * 1.45 + 88.0);
                values.push(n1 * 0.48 + n2 * 0.32 + n3 * 0.20);
                let ground = self.is_usable_ground(x, z);
                usable.push(ground);
                // El desierto solo ocupa suelo útil libre: fuera de la mitad
                // baja, lejos del agua y de las pozas.
                desert_blocked.push(
                    blocks_desert
                        && (!ground
                            || self.desert_zone(x, z) < 0.5
                            || self.near_surface_water(x, z)
                            || self.near_pool(x, z)),
                );
                // El bosque solo ocupa suelo útil de la mitad alta y junto al
                // agua de ríos y lagos.
                forest_blocked.push(blocks_forest && (!ground || !self.forest_allowed(x, z)));
            }
        }
        let mut bands = active.clone();
        let total: f32 = bands.iter().map(|(_, share)| *share).sum();
        let desert_band = bands.iter().position(|(biome, _)| *biome == Biome::Desert);
        let target_desert = desert_band.map_or(0.0, |index| bands[index].1 / total.max(1.0));
        let others_total: f32 = bands
            .iter()
            .filter(|(biome, _)| *biome != Biome::Desert)
            .map(|(_, share)| *share)
            .sum();
        let order = RegionOrder::new(&values, &usable, &desert_blocked, &forest_blocked);
        let mut grid =
            RegionGrid::build(&usable, &bands, &desert_blocked, &forest_blocked, &order)?;
        if let (Some(index), true) = (desert_band, others_total > 0.0 && target_desert > 0.0) {
            // El objetivo nunca se supera: el reparto final es el mejor medido
            // por debajo de `target_desert` (medido en suelo útil, igual que
            // `measure_desert`). Bracketed secant con margen bajo el tope: 8
            // evaluaciones como mucho, reutilizando el orden de celdas y los
            // puntos de muestreo entre builds.
            const TARGET_ERROR: f32 = 0.008;
            const EVALUATIONS: usize = 8;
            let goal = (target_desert - 0.006).max(0.0);
            let (samples, sample_total) = self.share_samples();
            let mut low = (0.0f32, 0.0f32);
            let mut high: Option<(f32, f32)> = None;
            let mut best: Option<(RegionGrid, f32)> = None;
            let mut candidate = target_desert;
            let mut scaled_tried = false;
            for step in 0..EVALUATIONS {
                let actual = self.sampled_desert_share(&grid, &samples, sample_total);
                if actual <= target_desert {
                    if actual >= low.1 {
                        low = (candidate, actual);
                        if best
                            .as_ref()
                            .is_none_or(|(_, best_actual)| actual >= *best_actual)
                        {
                            best = Some((grid.clone(), actual));
                        }
                    }
                    if target_desert - actual <= TARGET_ERROR {
                        break;
                    }
                } else if high.is_none_or(|(_, most)| actual < most) {
                    high = Some((candidate, actual));
                }
                if step + 1 == EVALUATIONS {
                    break;
                }
                let next = if let Some((x_high, y_high)) = high {
                    if low.0 <= 1.0e-6 {
                        if !scaled_tried {
                            scaled_tried = true;
                            let scaled = x_high * goal / y_high.max(1.0e-6);
                            if (1.0e-4..x_high).contains(&scaled) {
                                scaled
                            } else {
                                0.5 * x_high
                            }
                        } else {
                            0.5 * x_high
                        }
                    } else if y_high > low.1 + 1.0e-4 && x_high > low.0 + 1.0e-4 {
                        let mut x = low.0 + (goal - low.1) * (x_high - low.0) / (y_high - low.1);
                        let lo = low.0 + 1.0e-4;
                        let hi = x_high - 1.0e-4;
                        if lo < hi {
                            x = x.clamp(lo, hi);
                        }
                        let width = x_high - low.0;
                        if !x.is_finite() || (x - low.0).abs() < 0.02 * width {
                            // Evita quedarse pegado al extremo bajo.
                            0.5 * (low.0 + x_high)
                        } else {
                            x
                        }
                    } else {
                        0.5 * (low.0 + x_high)
                    }
                } else if low.1 > 1.0e-4 {
                    low.0 * goal / low.1
                } else {
                    low.0 + 0.25
                };
                let lower = (low.0 + 1.0e-4).max(1.0e-4);
                if lower >= 0.98 {
                    break;
                }
                let next = next.clamp(lower, 0.98);
                if (next - candidate).abs() < 1.0e-4 {
                    break;
                }
                candidate = next;
                bands[index].1 = (others_total * candidate / (1.0 - candidate)).max(0.01);
                grid =
                    RegionGrid::build(&usable, &bands, &desert_blocked, &forest_blocked, &order)?;
            }
            match best {
                Some((best_grid, _)) => grid = best_grid,
                None => {
                    // Ninguna banda probada quedó por debajo: sin desierto es
                    // el único valor que no supera el límite.
                    bands[index].1 = 0.0;
                    grid = RegionGrid::build(
                        &usable,
                        &bands,
                        &desert_blocked,
                        &forest_blocked,
                        &order,
                    )?;
                }
            }
        }
        let _ = (cx, cz);
        Some(grid)
    }

    /// Puntos de la rejilla de `measure_desert` que son suelo útil y no nieve,
    /// con lo que no depende del reparto ya calculado.
    fn share_samples(&self) -> (Vec<ShareSample>, u32) {
        let (ox, oz, cell) = self.grid_frame();
        let warp = SHARE_WARP_CELLS * cell;
        let step = (self.radius * 2.0) / DESERT_SAMPLES as f32;
        let (mut total, mut samples) = (0u32, Vec::new());
        for iz in 0..DESERT_SAMPLES {
            for ix in 0..DESERT_SAMPLES {
                let x = self.center.0 - self.radius + (ix as f32 + 0.5) * step;
                let z = self.center.1 - self.radius + (iz as f32 + 0.5) * step;
                if !self.is_usable_ground(x, z) {
                    continue;
                }
                total += 1;
                if self.snow_weight(x, z) > 0.5 {
                    continue;
                }
                let (sx, sz) = (x * SHARE_WARP_SCALE, z * SHARE_WARP_SCALE);
                let wx = x + self.regions.get2(sx + 113.0, sz) * warp;
                let wz = z + self.regions.get2(sx, sz - 271.0) * warp;
                samples.push(ShareSample {
                    gx: (wx - ox) / cell - 0.5,
                    gz: (wz - oz) / cell - 0.5,
                    desert_keep: if self.near_surface_water(x, z) || self.near_pool(x, z) {
                        0.0
                    } else {
                        self.desert_zone(x, z)
                    },
                    forest_allowed: self.forest_allowed(x, z),
                    desert_ok: self.enabled[Biome::Desert.index()] && !self.desert_blocked(x, z),
                });
            }
        }
        (samples, total)
    }

    /// Fracción de desierto que queda de verdad sobre el suelo útil tras el
    /// desplazamiento de fronteras y el recorte junto al agua. Usa la misma
    /// rejilla que `measure_desert` para que el límite se cumpla en esa medida.
    fn sampled_desert_share(
        &self,
        regions: &RegionGrid,
        samples: &[ShareSample],
        total: u32,
    ) -> f32 {
        let grass = self.enabled[Biome::Grassland.index()];
        let forest_enabled = self.enabled[Biome::Forest.index()];
        let desert = Biome::Desert.index();
        let forest = Biome::Forest.index();
        let grass_index = Biome::Grassland.index();
        let mut count = 0u32;
        for sample in samples {
            let mut weights = regions.sample(sample.gx, sample.gz);
            let desert_weight = weights[desert];
            if desert_weight > 0.0 {
                let moved = desert_weight * (1.0 - sample.desert_keep);
                weights[desert] -= moved;
                let forest_ok = forest_enabled && sample.forest_allowed;
                if !grass && forest_ok {
                    weights[forest] += moved;
                } else if grass {
                    weights[grass_index] += moved;
                } else if forest_ok {
                    weights[forest] += moved;
                } else {
                    weights[grass_index] += moved;
                }
            }
            let forest_weight = weights[forest];
            if forest_weight > 0.0 && !sample.forest_allowed {
                weights[forest] = 0.0;
                if grass {
                    weights[grass_index] += forest_weight;
                } else if sample.desert_ok {
                    weights[desert] += forest_weight;
                } else {
                    weights[grass_index] += forest_weight;
                }
            }
            let picked = SHARE_BAND_ORDER
                .into_iter()
                .max_by(|a, b| weights[a.index()].total_cmp(&weights[b.index()]))
                .unwrap_or(Biome::Grassland);
            if picked == Biome::Desert {
                count += 1;
            }
        }
        count as f32 / total.max(1) as f32
    }

    /// Esquina mínima y tamaño de celda de la rejilla de regiones.
    fn grid_frame(&self) -> (f32, f32, f32) {
        let (cx, cz) = self.center;
        let cell = (self.radius * 2.0).max(1.0) / GRID as f32;
        (cx - self.radius, cz - self.radius, cell)
    }

    /// Pesos de los biomas de suelo en `(x, z)`, con las fronteras curvadas
    /// por un desplazamiento suave para que no sigan la rejilla.
    fn region_weights(&self, regions: &RegionGrid, x: f32, z: f32) -> [f32; 4] {
        let (ox, oz, cell) = self.grid_frame();
        let warp = SHARE_WARP_CELLS * cell;
        let (sx, sz) = (x * SHARE_WARP_SCALE, z * SHARE_WARP_SCALE);
        let wx = x + self.regions.get2(sx + 113.0, sz) * warp;
        let wz = z + self.regions.get2(sx, sz - 271.0) * warp;
        regions.sample((wx - ox) / cell - 0.5, (wz - oz) / cell - 0.5)
    }

    /// Peso de nieve `0..=1` en `(x, z)`: las cimas de las montañas y, en los
    /// mundos gigantes, la montaña entera y el suelo alrededor de su pie.
    fn snow_weight(&self, x: f32, z: f32) -> f32 {
        let apron = snow_apron_m(self.radius * 2.0);
        let edge = if apron > 0.0 {
            let wave = self.regions.get2(x * 9.0 + 401.0, z * 9.0 - 177.0) * 1.4;
            apron * (1.0 + SNOW_APRON_WAVE * wave.clamp(-1.0, 1.0))
        } else {
            0.0
        };
        let point = Vec2::new(x, z);
        let snow = self.summits.iter().fold(0.0f32, |most, site| {
            let away = point - site.pos;
            let distance = away.length();
            if distance > site.radius + edge + 2.0 {
                return most;
            }
            let shape = MountainShape::of(site);
            let t = shape.dist(away.x, away.y);
            let weight = if apron > 0.0 {
                // Metros más allá del pie.
                let past = if t > 1.0 {
                    distance * (1.0 - 1.0 / t)
                } else {
                    0.0
                };
                1.0 - smoothstep((edge - 2.0).max(0.0), edge + 2.0, past)
            } else if t < 1.0 {
                smoothstep(
                    SNOW_RISE - SNOW_RISE_BLEND,
                    SNOW_RISE + SNOW_RISE_BLEND,
                    shape.rise(away.x, away.y, t),
                )
            } else {
                0.0
            };
            most.max(weight)
        });
        // La nieve nunca baja al desierto: ni el faldón ni la parte baja de una
        // montaña que se sale de la mitad alta de la rampa.
        snow * smoothstep(0.50, 0.52, self.grade.along(Vec2::new(x, z)))
    }

    /// `true` si el reparto sale de los porcentajes de la config.
    #[inline]
    #[must_use]
    pub fn uses_shares(&self) -> bool {
        self.shares.is_some()
    }

    /// `true` si el bioma está activo en la config.
    #[inline]
    #[must_use]
    pub fn is_enabled(&self, biome: Biome) -> bool {
        self.enabled[biome.index()]
    }

    /// Peso `[0, 1]` de cada bioma (índice canónico) en `(x, z, y)`; suma 1.
    ///
    /// Con porcentajes las fronteras se funden en una banda estrecha; sin
    /// ellos el suelo es único por punto.
    #[must_use]
    pub fn biome_weights(&self, x: f32, z: f32, y: f32) -> [f32; 4] {
        let mut weights = [0.0f32; 4];
        if let Some(regions) = &self.shares {
            weights = self.region_weights(regions, x, z);
            weights[Biome::Snow.index()] = 0.0;
            self.keep_desert_away_from_water(&mut weights, x, z);
            self.keep_forest_near_water(&mut weights, x, z);
        } else {
            weights[self.ground_at(x, z, y).index()] = 1.0;
        }
        let snow = self.snow_weight(x, z);
        weights = weights.map(|weight| weight * (1.0 - snow));
        weights[Biome::Snow.index()] = snow;
        weights
    }

    /// Bioma en la columna `(x, z)` a la altitud `y`.
    #[must_use]
    pub fn biome_at(&self, x: f32, z: f32, y: f32) -> Biome {
        if self.snow_weight(x, z) > 0.5 {
            return Biome::Snow;
        }
        self.ground_at(x, z, y)
    }

    /// Bioma de suelo, sin contar la nieve.
    fn ground_at(&self, x: f32, z: f32, y: f32) -> Biome {
        if let Some(regions) = &self.shares {
            let mut weights = self.region_weights(regions, x, z);
            self.keep_desert_away_from_water(&mut weights, x, z);
            self.keep_forest_near_water(&mut weights, x, z);
            return SHARE_BAND_ORDER
                .into_iter()
                .max_by(|a, b| weights[a.index()].total_cmp(&weights[b.index()]))
                .unwrap_or(Biome::Grassland);
        }

        let (temp, moist) = self.climate(x, z, y);

        if self.enabled[Biome::Desert.index()]
            && self.climate_desert(x, z, y)
            && !self.desert_blocked(x, z)
        {
            return Biome::Desert;
        }
        if self.enabled[Biome::Forest.index()]
            && moist > 0.50
            && (0.22..0.82).contains(&temp)
            && self.forest_allowed(x, z)
        {
            return Biome::Forest;
        }
        if self.enabled[Biome::Grassland.index()] {
            return Biome::Grassland;
        }
        let fallback = self.first_enabled_ground();
        if fallback == Biome::Desert && self.desert_blocked(x, z) {
            Biome::Grassland
        } else {
            fallback
        }
    }

    /// Margen en metros que debe separar cualquier desierto del agua.
    fn desert_water_buffer(&self) -> f32 {
        (self.radius * DESERT_WATER_BUFFER_SCALE)
            .clamp(DESERT_WATER_BUFFER_MIN_M, DESERT_WATER_BUFFER_MAX_M)
            .min(self.radius * 0.3)
    }

    /// `1` en la zona baja de la rampa, `0` por encima del límite del
    /// desierto, con un borde ondulado.
    fn desert_zone(&self, x: f32, z: f32) -> f32 {
        let wave = (self.regions.get2(x * 2.3 + 11.0, z * 2.3 - 7.0) * 0.5 + 0.5).clamp(0.0, 1.0);
        let full = DESERT_ZONE + DESERT_ZONE_WAVE * wave;
        1.0 - smoothstep(
            full,
            full + DESERT_ZONE_FADE,
            self.grade.along(Vec2::new(x, z)),
        )
    }

    /// `true` si el desierto no puede estar en el punto: zona alta o agua.
    fn desert_blocked(&self, x: f32, z: f32) -> bool {
        self.desert_zone(x, z) < 0.5 || self.near_surface_water(x, z) || self.near_pool(x, z)
    }

    /// `true` en el pie de una montaña (roca/nieve, no es suelo útil).
    fn in_mountain(&self, x: f32, z: f32) -> bool {
        self.summits.iter().any(|site| site.dome_dist(x, z) < 1.0)
    }

    /// `true` sobre el agua visible de lagos, ríos o pozas de cueva.
    fn in_water(&self, x: f32, z: f32) -> bool {
        let point = Vec2::new(x, z);
        self.lakes.iter().any(|lake| lake.norm_dist(x, z) < 1.0)
            || self
                .rivers
                .iter()
                .any(|river| polyline_distance(&river.path, point) < river.width * RIVER_WATER_BAND)
            || self
                .pools
                .iter()
                .any(|&(center, radius)| center.distance(point) < radius)
    }

    /// Suelo útil: dentro del mundo visible y fuera de montañas y agua.
    fn is_usable_ground(&self, x: f32, z: f32) -> bool {
        let (cx, cz) = self.center;
        (x - cx).hypot(z - cz) <= self.radius && !self.in_mountain(x, z) && !self.in_water(x, z)
    }

    /// Banda alrededor de ríos y lagos donde puede vivir el bosque.
    fn forest_water_band(&self) -> f32 {
        (self.radius * FOREST_WATER_BUFFER_SCALE)
            .clamp(FOREST_WATER_BUFFER_MIN_M, FOREST_WATER_BUFFER_MAX_M)
            .min(self.radius * 0.3)
    }

    /// `true` cerca del agua de ríos o lagos (dentro de la banda del bosque).
    fn near_forest_water(&self, x: f32, z: f32) -> bool {
        let band = self.forest_water_band();
        let point = Vec2::new(x, z);
        self.lakes.iter().any(|lake| {
            let reach = 1.0 + band / (lake.radius.max(1.0) * DESERT_LAKE_SHORE_FACTOR);
            lake.norm_dist(x, z) < reach
        }) || self.rivers.iter().any(|river| {
            polyline_distance(&river.path, point) < river.width * RIVER_WATER_BAND + band
        })
    }

    /// `true` en la mitad alta (desde el borde superior del desierto) y cerca
    /// de agua: única zona donde puede spawnear bosque.
    fn forest_allowed(&self, x: f32, z: f32) -> bool {
        let along = self.grade.along(Vec2::new(x, z));
        along >= 0.5 && self.desert_zone(x, z) < 0.5 && self.near_forest_water(x, z)
    }

    fn near_pool(&self, x: f32, z: f32) -> bool {
        let buffer = self.desert_water_buffer();
        let point = Vec2::new(x, z);
        self.pools
            .iter()
            .any(|&(center, radius)| center.distance(point) < radius + buffer)
    }

    /// `true` si el punto cae en el agua o dentro del margen de exclusión del
    /// desierto: lagos enteros y cauces completos con un cinturón ancho.
    fn near_surface_water(&self, x: f32, z: f32) -> bool {
        let buffer = self.desert_water_buffer();
        let point = Vec2::new(x, z);
        self.lakes.iter().any(|lake| {
            let reach = 1.0 + buffer / (lake.radius.max(1.0) * DESERT_LAKE_SHORE_FACTOR);
            lake.norm_dist(x, z) < reach
        }) || self.rivers.iter().any(|river| {
            let reach = river.width * RIVER_WATER_BAND + buffer;
            polyline_distance(&river.path, point) < reach
        })
    }

    fn keep_desert_away_from_water(&self, weights: &mut [f32; 4], x: f32, z: f32) {
        let desert = weights[Biome::Desert.index()];
        if desert <= 0.0 {
            return;
        }
        let keep = if self.near_surface_water(x, z) || self.near_pool(x, z) {
            0.0
        } else {
            self.desert_zone(x, z)
        };
        let moved = desert * (1.0 - keep);
        weights[Biome::Desert.index()] -= moved;
        let forest_ok = self.enabled[Biome::Forest.index()] && self.forest_allowed(x, z);
        if !self.enabled[Biome::Grassland.index()] && forest_ok {
            weights[Biome::Forest.index()] += moved;
        } else if self.enabled[Biome::Grassland.index()] {
            weights[Biome::Grassland.index()] += moved;
        } else if forest_ok {
            weights[Biome::Forest.index()] += moved;
        } else {
            weights[Biome::Grassland.index()] += moved;
        }
    }

    fn keep_forest_near_water(&self, weights: &mut [f32; 4], x: f32, z: f32) {
        let forest = weights[Biome::Forest.index()];
        if forest <= 0.0 || self.forest_allowed(x, z) {
            return;
        }
        weights[Biome::Forest.index()] = 0.0;
        let desert_ok = self.enabled[Biome::Desert.index()] && !self.desert_blocked(x, z);
        if self.enabled[Biome::Grassland.index()] {
            weights[Biome::Grassland.index()] += forest;
        } else if desert_ok {
            weights[Biome::Desert.index()] += forest;
        } else {
            weights[Biome::Grassland.index()] += forest;
        }
    }

    fn first_enabled_ground(&self) -> Biome {
        Biome::ALL
            .into_iter()
            .find(|biome| *biome != Biome::Snow && self.enabled[biome.index()])
            .unwrap_or(Biome::Grassland)
    }
}

fn polyline_distance(path: &[Vec2], point: Vec2) -> f32 {
    if path.is_empty() {
        return f32::INFINITY;
    }
    if path.len() == 1 {
        return (path[0] - point).length();
    }
    let mut best = f32::MAX;
    for pair in path.windows(2) {
        let a = pair[0];
        let b = pair[1];
        let ab = b - a;
        let len2 = ab.length_squared();
        let t = if len2 <= f32::EPSILON {
            0.0
        } else {
            ((point - a).dot(ab) / len2).clamp(0.0, 1.0)
        };
        best = best.min((a + ab * t - point).length());
    }
    best
}
