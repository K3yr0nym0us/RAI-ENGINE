//! Splat mapping (F5): pesos de material por punto de superficie + albedo de
//! preview por chunk.
//!
//! - **Splat RGBA8** (R=pradera, G=roca, B=arena, A=nieve): pesos por texel que
//!   el shader de terreno mezcla con las capas Grass, Stone, Sand y Snow.
//!   Tierra y arcilla salen de la pradera según la pendiente y parches.
//!   El bosque usa un peso secundario (R del buffer de bosque) y su propia textura.
//!   Toda la cuenca mojada de lagos y ríos (fondo, muros y orillas) y un cuadro
//!   de tierra húmeda alrededor dejan el resto
//!   (`1 - pradera-roca-arena-nieve-bosque`) para la capa Mud. El interior de una
//!   cueva no se pinta aquí (el splat es 2D por columna): el mesher marca esos
//!   vértices y el shader usa la capa Stone.
//! - **Albedo de preview** (RGBA): color plano sintetizado de los pesos con la
//!   paleta; el alpha lleva el peso de bosque para que el engine lo suba como
//!   splat secundario.

use glam::Vec2;

use crate::biomes::{Biome, BiomeMap};
use crate::chunks::CHUNK_SIZE;
use crate::field::{DensityField, smoothstep};
use crate::parallel::fill_rows;
use crate::planner::{FeatureKind, FeaturePlan, RiverPath, Site};
use crate::water::WaterColumns;

/// `true` si `p` cae sobre una poza de cueva: su agua no está en la superficie.
pub(crate) fn under_cave_pool(plan: &FeaturePlan, p: Vec2) -> bool {
    plan.caves.iter().any(|cave| {
        cave.walk
            .pools
            .iter()
            .any(|pool| p.distance(Vec2::new(pool.center.x, pool.center.z)) < pool.radius + 1.0)
    })
}

/// Tierra húmeda más allá del borde del agua (m): un cuadro del mundo.
pub const MUD_BAND_M: f32 = 1.0;
/// Tras ese cuadro el lodo se funde con el suelo en esta distancia (m).
pub const MUD_FADE_M: f32 = 0.75;
/// Semiancho del cajón de un cauce (sus muros), en anchos de río.
const CHANNEL_BANK: f32 = 1.3;

/// Resolución del splat por chunk (texels por lado, lod 0).
pub const SPLAT_DIM: u32 = 64;
/// Paso de muestreo de pendiente (metros).
const SLOPE_STEP: f32 = 2.0;
/// Parte de tierra oscura en el fondo de una hondonada.
const HOLLOW_SOIL: f32 = 0.32;

/// Pesos de material de superficie normalizados (suman 255).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplatWeights {
    /// Hierba de pradera.
    pub grass: u8,
    /// Roca (pendiente alta / montañas).
    pub rock: u8,
    /// Arena (desierto / playas).
    pub sand: u8,
    /// Nieve (zona nevada / altitud).
    pub snow: u8,
    /// Suelo de bosque (canal secundario).
    pub forest: u8,
}

impl SplatWeights {
    /// RGBA8 primario en orden (R=pradera, G=roca, B=arena, A=nieve).
    #[inline]
    #[must_use]
    pub const fn to_rgba(self) -> [u8; 4] {
        [self.grass, self.rock, self.sand, self.snow]
    }

    /// RGBA8 secundario: R=peso de bosque.
    #[inline]
    #[must_use]
    pub const fn to_forest_rgba(self) -> [u8; 4] {
        [self.forest, 0, 0, 0]
    }

    /// Lodo del vaso del lago o del cauce: el resto que no ocupan pradera/roca/arena/nieve/bosque.
    #[inline]
    #[must_use]
    pub const fn mud(self) -> u8 {
        let used = self.grass as u16
            + self.rock as u16
            + self.sand as u16
            + self.snow as u16
            + self.forest as u16;
        255u16.saturating_sub(used) as u8
    }
}

/// Paleta de albedo de preview por material (RGB lineal 0..255).
const GRASS_RGB: [f32; 3] = [78.0, 132.0, 62.0];
const ROCK_RGB: [f32; 3] = [108.0, 102.0, 96.0];
const SAND_RGB: [f32; 3] = [196.0, 174.0, 116.0];
const SNOW_RGB: [f32; 3] = [236.0, 240.0, 244.0];
const FOREST_RGB: [f32; 3] = [52.0, 92.0, 44.0];
const MUD_RGB: [f32; 3] = [28.0, 22.0, 16.0];

/// Contexto de splat: mapa de biomas + sitios (lagos) y ríos (cauces de lodo).
pub struct SplatContext<'a> {
    field: &'a DensityField,
    biomes: &'a BiomeMap,
    rivers: &'a [RiverPath],
    /// Huella de cada lago y su nivel de agua.
    lakes: Vec<(Site, f32)>,
    /// Columnas mojadas reales.
    water: Option<&'a WaterColumns>,
    /// Altura del mundo (para líneas de nieve/roca por altitud).
    world_max_y: f32,
    /// Tamaño de voxel del mundo (ancho real de chunk = CHUNK_SIZE * voxel).
    voxel_size: f32,
}

impl<'a> SplatContext<'a> {
    /// Construye el contexto reutilizando el índice de sitios del campo y un
    /// mapa de biomas ya construido (una vez por mundo, no por columna).
    #[must_use]
    pub fn new(
        field: &'a DensityField,
        biomes: &'a BiomeMap,
        world_max_y: f32,
        voxel_size: f32,
    ) -> Self {
        Self {
            field,
            biomes,
            rivers: field.plan().rivers.as_slice(),
            lakes: field
                .plan()
                .sites
                .iter()
                .filter(|site| site.kind == FeatureKind::Lake)
                .filter_map(|site| {
                    let lake = field.plan().lakes.iter().find(|l| l.pos == site.pos)?;
                    Some((*site, lake.water_level))
                })
                .collect(),
            water: None,
            world_max_y,
            voxel_size,
        }
    }

    /// Añade el agua generada: el lodo sigue su borde real.
    #[must_use]
    pub fn with_water(mut self, water: &'a WaterColumns) -> Self {
        self.water = Some(water);
        self
    }

    /// Lodo `0..=1` de la cuenca de ríos y lagos en un punto de superficie.
    fn basin_mud(&self, x: f32, z: f32, y: f32) -> f32 {
        // Con voxels grandes el texel pasa de un metro: el cuadro lo sigue.
        let band = MUD_BAND_M.max(self.voxel_size * 0.5);
        let end = band + MUD_FADE_M;
        let in_lake = self
            .lakes
            .iter()
            .any(|(site, level)| y <= level + 0.1 && site.norm_dist(x, z) < 1.0);
        if in_lake {
            return 1.0;
        }
        let mut shore = 0.0f32;
        if self.water.is_none() {
            // Sin el agua generada, la orilla sale de la huella del lago.
            for (site, _) in &self.lakes {
                shore = shore.max(1.0 - smoothstep(0.76, 1.14, site.norm_dist(x, z)));
            }
        }
        let mut away = channel_distance(self.rivers, x, z);
        if let Some(water) = self.water {
            // Las pozas están bajo tierra: no mojan la superficie.
            let plan = self.field.plan();
            away = away.min(water.distance(x, z, end, |p| under_cave_pool(plan, p)));
        }
        shore.max(1.0 - smoothstep(band, end, away))
    }

    /// Pendiente en grados a partir de la altura con plan.
    #[must_use]
    pub fn slope_deg(&self, x: f32, z: f32) -> f32 {
        self.shape_at(x, z).0
    }

    /// Pendiente en grados y altura media de los cuatro vecinos.
    fn shape_at(&self, x: f32, z: f32) -> (f32, f32) {
        let east = self.field.height_at(x + SLOPE_STEP, z);
        let west = self.field.height_at(x - SLOPE_STEP, z);
        let south = self.field.height_at(x, z + SLOPE_STEP);
        let north = self.field.height_at(x, z - SLOPE_STEP);
        let gx = (east - west) / (2.0 * SLOPE_STEP);
        let gz = (south - north) / (2.0 * SLOPE_STEP);
        (
            gx.hypot(gz).atan().to_degrees(),
            (east + west + south + north) * 0.25,
        )
    }

    /// Pesos en la superficie, con la tierra de las hondonadas en los mundos
    /// con relieve.
    fn surface_weights(&self, x: f32, z: f32, y: f32) -> SplatWeights {
        self.surface_weights_and_biome(x, z, y).0
    }

    /// Surface weights and the index of their dominant biome.
    fn surface_weights_and_biome(&self, x: f32, z: f32, y: f32) -> (SplatWeights, u8) {
        let (slope_deg, around) = self.shape_at(x, z);
        let hollow = if self.field.has_relief() {
            smoothstep(0.03, 0.18, around - y)
        } else {
            0.0
        };
        self.weights(x, z, y, slope_deg, hollow)
    }

    /// Pesos de material en el punto de superficie `(x, z)` a la altitud `y`.
    #[must_use]
    pub fn weights_at(&self, x: f32, z: f32, y: f32) -> SplatWeights {
        self.surface_weights(x, z, y)
    }

    /// Igual que [`weights_at`] con la pendiente ya calculada (un muestreo por texel).
    #[must_use]
    pub fn weights_with_slope(&self, x: f32, z: f32, y: f32, slope_deg: f32) -> SplatWeights {
        self.weights(x, z, y, slope_deg, 0.0).0
    }

    fn weights(&self, x: f32, z: f32, y: f32, slope_deg: f32, hollow: f32) -> (SplatWeights, u8) {
        // Roca: pendiente alta o altitud de alta montaña.
        let rock_alt = smoothstep(self.world_max_y * 0.60, self.world_max_y * 0.72, y);
        let mut rock = crate::field::smoothstep(24.0, 42.0, slope_deg).max(rock_alt);

        let biome = self.biomes.biome_weights(x, z, y);
        let mut dominant = 0usize;
        // La nieve no cuenta: se distingue por los pesos, no por columna.
        for (index, weight) in biome.iter().enumerate().take(Biome::Snow.index()) {
            if *weight > biome[dominant] {
                dominant = index;
            }
        }
        let mut snow = biome[Biome::Snow.index()];

        // Arena: solo desierto. El lodo de la cuenca tapa roca, nieve y arena.
        let mut sand = biome[Biome::Desert.index()];
        let bed = self.basin_mud(x, z, y);
        // La nieve cubre la roca por empinada que sea la cima: las laderas de
        // las montañas pasan de 60° y si no se verían grises.
        rock *= 1.0 - snow;
        sand *= 1.0 - rock;

        // Tierra en las hondonadas, no sobre nieve ni arena.
        let mud = bed.max(hollow * HOLLOW_SOIL * (1.0 - snow) * (1.0 - sand).max(0.0));
        let keep = (1.0 - mud).max(0.0);
        let mut grass = (1.0 - rock - snow - sand).max(0.0);
        rock *= keep;
        snow *= keep;
        sand *= keep;
        grass *= keep;

        let grassland_biome = biome[Biome::Grassland.index()];
        let forest_biome = biome[Biome::Forest.index()];
        let veg = (grassland_biome + forest_biome).max(0.0);
        let forest_share = if veg > 1.0e-5 {
            (forest_biome / veg).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mut forest = grass * forest_share;
        let mut grassland = grass - forest;

        let covered = rock + snow + sand + grassland + forest;
        if covered <= 0.0 && mud <= 0.0 {
            grassland = 1.0;
            forest = 0.0;
        }
        let scale = if (rock + snow + sand + grassland + forest) > 1.0 {
            1.0 / (rock + snow + sand + grassland + forest)
        } else {
            1.0
        };
        let to_u8 = |v: f32| (v * scale * 255.0).round().clamp(0.0, 255.0) as u8;
        (
            SplatWeights {
                grass: to_u8(grassland),
                rock: to_u8(rock),
                sand: to_u8(sand),
                snow: to_u8(snow),
                forest: to_u8(forest),
            },
            dominant as u8,
        )
    }

    /// Albedo de preview (RGB) de los pesos.
    #[must_use]
    pub fn albedo_from_weights(w: SplatWeights) -> [u8; 3] {
        let f = |v: u8| v as f32 / 255.0;
        let (wg, wf, wr, ws, wn) = (f(w.grass), f(w.forest), f(w.rock), f(w.sand), f(w.snow));
        let wm = f(w.mud());
        let mut rgb = [0.0f32; 3];
        for i in 0..3 {
            rgb[i] = wg * GRASS_RGB[i]
                + wf * FOREST_RGB[i]
                + wr * ROCK_RGB[i]
                + ws * SAND_RGB[i]
                + wn * SNOW_RGB[i]
                + wm * MUD_RGB[i];
        }
        [
            rgb[0].round() as u8,
            rgb[1].round() as u8,
            rgb[2].round() as u8,
        ]
    }
}

/// Genera el splat y el albedo de un chunk (columna XZ; el splat es por columna
/// de superficie, compartido por todos los chunks Y de la misma).
///
/// Devuelve `(splat_rgba, albedo_rgba, dim, biome)`: dos buffers de
/// `dim² * 4` bytes, fila 0 = borde z mínimo, x más rápido (convención de
/// `upload_rgba_layer`), y el índice del bioma dominante de la columna
/// (`Biome::index`). `splat_rgba` = [pradera, roca, arena, nieve].
/// `albedo_rgba` = preview RGB y alpha = peso de bosque (0..255), que el
/// engine usa como splat secundario.
#[must_use]
pub fn chunk_splat(
    field: &DensityField,
    ctx: &SplatContext<'_>,
    chunk_x: i32,
    chunk_z: i32,
    lod: u32,
) -> (Vec<u8>, Vec<u8>, u32, u8) {
    let dim = SPLAT_DIM.checked_shr(lod.min(3)).unwrap_or(8).max(8);
    let cell = CHUNK_SIZE as f32 * ctx.voxel_size;
    let origin_x = chunk_x as f32 * cell;
    let origin_z = chunk_z as f32 * cell;
    let step = cell / dim as f32;

    let side = dim as usize;
    let mut texels = vec![([0u8; 4], [0u8; 4], 0u8); side * side];

    fill_rows(&mut texels, side, |tz, row| {
        let z = origin_z + (tz as f32 + 0.5) * step;
        for (tx, texel) in row.iter_mut().enumerate() {
            let x = origin_x + (tx as f32 + 0.5) * step;
            let y = field.height_at(x, z);
            let (w, biome) = ctx.surface_weights_and_biome(x, z, y);
            let rgb = SplatContext::albedo_from_weights(w);
            *texel = (w.to_rgba(), [rgb[0], rgb[1], rgb[2], w.forest], biome);
        }
    });
    let mut counts = [0u32; Biome::ALL.len()];
    for texel in &texels {
        counts[texel.2 as usize] += 1;
    }
    let biome = counts
        .iter()
        .enumerate()
        .max_by_key(|(_, count)| **count)
        .map_or(0, |(index, _)| index) as u8;
    let splat = texels.iter().flat_map(|texel| texel.0).collect();
    let albedo = texels.iter().flat_map(|texel| texel.1).collect();
    (splat, albedo, dim, biome)
}

/// Distancia al cajón del cauce más cercano (`0` dentro de sus muros).
pub(crate) fn channel_distance(rivers: &[RiverPath], x: f32, z: f32) -> f32 {
    let point = Vec2::new(x, z);
    rivers.iter().fold(f32::MAX, |least, river| {
        let away = polyline_distance(&river.points, point) - river.width.max(1.0) * CHANNEL_BANK;
        least.min(away.max(0.0))
    })
}

fn polyline_distance(points: &[(Vec2, f32)], point: Vec2) -> f32 {
    if points.is_empty() {
        return f32::INFINITY;
    }
    if points.len() == 1 {
        return (points[0].0 - point).length();
    }
    let mut best = f32::MAX;
    for pair in points.windows(2) {
        let a = pair[0].0;
        let b = pair[1].0;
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
