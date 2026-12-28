//! Relieve de 1–10 m por bioma (lomas, hondonadas, dunas, ventisqueros,
//! escalones), sumado a la altura del terreno.
//!
//! Solo existe en mundos con `terrain.version >= 2`: los guardados antes
//! conservan su forma. Los pesos de bioma y la atenuación junto al agua se
//! calculan una vez en una rejilla gruesa, así que por altura solo cuesta unas
//! pocas muestras de ruido.

use glam::Vec2;

use crate::biomes::{Biome, BiomeMap};
use crate::config::{WorldGenConfig, plains_height};
use crate::field::smoothstep;
use crate::noise::{FractalType, Noise};
use crate::planner::{FeatureKind, FeaturePlan};
use crate::scale::snow_line_meters;
use crate::seed::{SALT_RELIEF, domain_seed};

/// Lado mínimo de una celda de la rejilla (metros).
const CELL_M: f32 = 4.0;
/// Celdas máximas por eje: en mundos grandes la celda crece.
const MAX_CELLS: f32 = 768.0;
/// Altura de un escalón volcánico (metros).
const STEP_M: f32 = 0.5;

/// Datos de una celda de la rejilla.
#[derive(Debug, Clone, Copy, Default)]
struct Cell {
    weights: [f32; 5],
    /// `0` junto al agua (sin relieve), `1` en terreno libre.
    keep: f32,
}

/// Relieve medio y pequeño del mundo.
#[derive(Debug)]
pub(crate) struct Relief {
    strength: f32,
    snow_line: f32,
    cell: f32,
    cols: usize,
    rows: usize,
    cells: Vec<Cell>,
    mound: Noise,
    hollow: Noise,
    fine: Noise,
    patch: Noise,
}

impl Relief {
    /// `None` si la configuración no pide relieve.
    pub(crate) fn build(config: &WorldGenConfig, plan: &FeaturePlan) -> Option<Self> {
        let strength = config.terrain.relief_strength();
        // La erosión usa la misma protección de lagos y ríos.
        if strength <= 0.0 && config.terrain.erosion_strength() <= 0.0 {
            return None;
        }
        let width = config.bounds.width.max(1.0);
        let length = config.bounds.length.max(1.0);
        let cell = CELL_M.max(width.max(length) / MAX_CELLS);
        let cols = (width / cell).ceil() as usize + 1;
        let rows = (length / cell).ceil() as usize + 1;
        let biomes = BiomeMap::for_plan(config, plan);
        let mut cells = vec![Cell::default(); cols * rows];
        crate::parallel::fill_rows(&mut cells, cols, |row, out| {
            let z = row as f32 * cell;
            for (col, value) in out.iter_mut().enumerate() {
                let x = col as f32 * cell;
                *value = Cell {
                    weights: biomes.biome_weights(x, z, plains_height()),
                    keep: site_keep(plan, x, z),
                };
            }
        });
        let seed = domain_seed(config.seed, SALT_RELIEF);
        let mut relief = Self {
            strength,
            snow_line: snow_line_meters(config),
            cell,
            cols,
            rows,
            cells,
            mound: Noise::new(seed)
                .frequency(1.0 / 12.0)
                .fractal(FractalType::FBm, 2, 0.45, 0.0),
            hollow: Noise::new(seed.wrapping_add(1)).frequency(1.0 / 14.0),
            fine: Noise::new(seed.wrapping_add(2)).frequency(1.0 / 6.0),
            patch: Noise::new(seed.wrapping_add(3)).frequency(1.0 / 45.0),
        };
        relief.keep_off_rivers(plan);
        Some(relief)
    }

    /// Los ríos se planifican sin relieve: se apaga a lo largo del cauce.
    fn keep_off_rivers(&mut self, plan: &FeaturePlan) {
        for river in &plan.rivers {
            let half = river.width.max(1.0);
            let reach = half * 2.6 + 2.0;
            for pair in river.points.windows(2) {
                let (a, b) = (pair[0].0, pair[1].0);
                let first = ((a.min(b) - Vec2::splat(reach)) / self.cell).floor();
                let last = ((a.max(b) + Vec2::splat(reach)) / self.cell).ceil();
                let cols = first.x.max(0.0) as usize..=(last.x.max(0.0) as usize);
                for row in first.y.max(0.0) as usize..=(last.y.max(0.0) as usize) {
                    for col in cols.clone() {
                        if row >= self.rows || col >= self.cols {
                            continue;
                        }
                        let point = Vec2::new(col as f32, row as f32) * self.cell;
                        let keep = smoothstep(half, reach, segment_distance(a, b, point));
                        let cell = &mut self.cells[row * self.cols + col];
                        cell.keep = cell.keep.min(keep);
                    }
                }
            }
        }
    }

    fn sample(&self, x: f32, z: f32) -> Cell {
        let gx = (x / self.cell).clamp(0.0, (self.cols - 1) as f32);
        let gz = (z / self.cell).clamp(0.0, (self.rows - 1) as f32);
        let (x0, z0) = (gx as usize, gz as usize);
        let (x1, z1) = ((x0 + 1).min(self.cols - 1), (z0 + 1).min(self.rows - 1));
        let (fx, fz) = (gx - x0 as f32, gz - z0 as f32);
        let at = |col: usize, row: usize| &self.cells[row * self.cols + col];
        let (a, b, c, d) = (at(x0, z0), at(x1, z0), at(x0, z1), at(x1, z1));
        let blend = |a: f32, b: f32, c: f32, d: f32| {
            let top = a + (b - a) * fx;
            top + (c + (d - c) * fx - top) * fz
        };
        let mut out = Cell {
            keep: blend(a.keep, b.keep, c.keep, d.keep),
            ..Cell::default()
        };
        for (i, weight) in out.weights.iter_mut().enumerate() {
            *weight = blend(a.weights[i], b.weights[i], c.weights[i], d.weights[i]);
        }
        out
    }

    /// `0` junto al agua, `1` en terreno libre.
    pub(crate) fn keep(&self, x: f32, z: f32) -> f32 {
        self.sample(x, z).keep
    }

    /// Metros a sumar en `(x, z)` sobre un terreno de altura `height`.
    pub(crate) fn offset(&self, x: f32, z: f32, height: f32) -> f32 {
        if self.strength <= 0.0 {
            return 0.0;
        }
        let cell = self.sample(x, z);
        if cell.keep <= 0.0 {
            return 0.0;
        }
        let snow = smoothstep(self.snow_line - 4.0, self.snow_line + 2.0, height);
        // El ruido de parches evita que el relieve sea igual en todas partes.
        let patch = self.patch.get2(x, z);
        let mound = self.mound.get2(x, z);
        let fine = self.fine.get2(x, z);
        let mut total = 0.0;
        for biome in Biome::ALL {
            let mut weight = cell.weights[biome.index()] * (1.0 - snow);
            if biome == Biome::Snow {
                weight += snow;
            }
            if weight <= 1.0e-3 {
                continue;
            }
            total += weight
                * match biome {
                    Biome::Grassland => 0.6 * mound + 0.12 * fine,
                    Biome::Forest => {
                        let dip = smoothstep(0.1, 0.8, -self.hollow.get2(x, z));
                        0.5 * mound - 0.75 * dip + 0.22 * fine
                    }
                    Biome::Desert => {
                        // Crestas alargadas y curvadas: dunas.
                        let ridge = 1.0 - self.mound.get2(x + 9.0 * patch, z * 0.45).abs();
                        1.1 * ridge * ridge - 0.55 + 0.04 * fine
                    }
                    Biome::Snow => 0.45 * self.hollow.get2(x * 0.6, z * 1.3) + 0.05 * fine,
                    Biome::Volcanic => {
                        let level = (mound + 1.0) * 0.8 / STEP_M;
                        let step = level.floor() + smoothstep(0.35, 1.0, level.fract());
                        step * STEP_M - 0.8 + 0.25 * (0.5 - fine.abs())
                    }
                };
        }
        total * self.strength * cell.keep * (1.0 + 0.45 * patch)
    }
}

/// Atenuación por lagos (sin relieve) y llanuras planificadas (poco).
fn site_keep(plan: &FeaturePlan, x: f32, z: f32) -> f32 {
    let mut keep = 1.0f32;
    for site in &plan.sites {
        match site.kind {
            FeatureKind::Lake => {
                keep = keep.min(smoothstep(1.0, 1.6, site.norm_dist(x, z)));
            }
            FeatureKind::Plain => {
                let inside = 1.0 - smoothstep(0.45, 1.0, site.norm_dist(x, z));
                keep = keep.min(1.0 - 0.65 * inside);
            }
            _ => {}
        }
    }
    keep
}

fn segment_distance(a: Vec2, b: Vec2, point: Vec2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_squared();
    let t = if len2 <= f32::EPSILON {
        0.0
    } else {
        ((point - a).dot(ab) / len2).clamp(0.0, 1.0)
    };
    (a + ab * t - point).length()
}
