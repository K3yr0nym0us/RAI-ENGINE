//! Formas grandes: una capa de ruido deformada por otro ruido y, sobre ella,
//! erosión por agua (cárcavas, canales, sedimento) y térmica (taludes).
//!
//! Se calcula una vez al crear el mundo como un desnivel sobre una rejilla, que
//! después se interpola: cada altura cuesta una lectura bilineal. La
//! simulación es de un solo hilo y sale de la semilla, así que reabrir un
//! mundo da la misma forma. Solo existe con `terrain.erosion > 0`.

use crate::config::{TERRAIN_FLOOR, WorldGenConfig};
use crate::noise::{FractalType, Noise};
use crate::seed::{SALT_EROSION, domain_seed};

/// Lado mínimo de una celda (metros).
const CELL_M: f32 = 2.0;
/// Celdas máximas por eje: en mundos grandes la celda crece.
const MAX_CELLS: f32 = 768.0;
/// Amplitud de la capa deformada (metros) y desplazamiento de la deformación.
const SHAPE_M: f32 = 3.2;
const WARP_M: f32 = 30.0;
/// Cambio máximo que hace la erosión en un punto (metros).
const MAX_CHANGE_M: f32 = 2.5;
/// Gotas por celda con fuerza 1, y tope total.
const DROPS_PER_CELL: f32 = 0.9;
const MAX_DROPS: usize = 300_000;
const DROP_LIFE: usize = 40;
/// Pendiente a partir de la cual el material se desliza (~38°).
const TALUS: f32 = 0.78;
const TALUS_PASSES: usize = 12;
const SMOOTH_PASSES: usize = 1;

/// Desnivel de erosión del mundo.
#[derive(Debug)]
pub(crate) struct Erosion {
    cell: f32,
    cols: usize,
    rows: usize,
    delta: Vec<f32>,
}

impl Erosion {
    /// `None` si la configuración no pide erosión. `height` es el terreno sin
    /// relieve y `keep` (`0..=1`) protege lagos, ríos y llanuras.
    pub(crate) fn build(
        config: &WorldGenConfig,
        height: impl Fn(f32, f32) -> f32 + Sync,
        keep: impl Fn(f32, f32) -> f32 + Sync,
    ) -> Option<Self> {
        let strength = config.terrain.erosion_strength();
        if strength <= 0.0 {
            return None;
        }
        let width = config.bounds.width.max(1.0);
        let length = config.bounds.length.max(1.0);
        let cell = CELL_M.max(width.max(length) / MAX_CELLS);
        let cols = (width / cell).ceil() as usize + 1;
        let rows = (length / cell).ceil() as usize + 1;
        let seed = domain_seed(config.seed, SALT_EROSION);

        let warp_x = Noise::new(seed).frequency(1.0 / 70.0);
        let warp_z = Noise::new(seed.wrapping_add(1)).frequency(1.0 / 70.0);
        let shape = Noise::new(seed.wrapping_add(2))
            .frequency(1.0 / 85.0)
            .fractal(FractalType::FBm, 3, 0.45, 0.0);
        // (altura original, capa deformada, protección) por nodo.
        let mut nodes = vec![[0.0f32; 3]; cols * rows];
        crate::parallel::fill_rows(&mut nodes, cols, |row, out| {
            let z = row as f32 * cell;
            for (col, node) in out.iter_mut().enumerate() {
                let x = col as f32 * cell;
                let keep = keep(x, z);
                let wx = x + WARP_M * warp_x.get2(x, z);
                let wz = z + WARP_M * warp_z.get2(x, z);
                *node = [height(x, z), SHAPE_M * shape.get2(wx, wz) * keep, keep];
            }
        });

        let shaped: Vec<f32> = nodes.iter().map(|n| n[0] + n[1]).collect();
        let mut ground = Grid {
            cols,
            rows,
            heights: shaped.clone(),
        };
        let drops = ((cols * rows) as f32 * DROPS_PER_CELL * strength) as usize;
        ground.rain(drops.min(MAX_DROPS), seed as u32);
        ground.slide(TALUS * cell);

        // Cada gota deja marcas de una celda: se suaviza el cambio, no la forma.
        for (after, before) in ground.heights.iter_mut().zip(&shaped) {
            *after -= before;
        }
        for _ in 0..SMOOTH_PASSES {
            ground.smooth();
        }

        let delta = nodes
            .iter()
            .zip(&ground.heights)
            .map(|(node, change)| {
                let change = change.clamp(-MAX_CHANGE_M, MAX_CHANGE_M);
                let total = node[1] + change * node[2];
                // El suelo del mundo no se perfora.
                total.max((TERRAIN_FLOOR - node[0]).min(0.0))
            })
            .collect();
        Some(Self {
            cell,
            cols,
            rows,
            delta,
        })
    }

    /// Metros a sumar en `(x, z)`.
    #[inline]
    pub(crate) fn offset(&self, x: f32, z: f32) -> f32 {
        let gx = (x / self.cell).clamp(0.0, (self.cols - 1) as f32);
        let gz = (z / self.cell).clamp(0.0, (self.rows - 1) as f32);
        let (x0, z0) = (gx as usize, gz as usize);
        let (x1, z1) = ((x0 + 1).min(self.cols - 1), (z0 + 1).min(self.rows - 1));
        let (fx, fz) = (gx - x0 as f32, gz - z0 as f32);
        let at = |col: usize, row: usize| self.delta[row * self.cols + col];
        let top = at(x0, z0) + (at(x1, z0) - at(x0, z0)) * fx;
        let bottom = at(x0, z1) + (at(x1, z1) - at(x0, z1)) * fx;
        top + (bottom - top) * fz
    }
}

struct Grid {
    cols: usize,
    rows: usize,
    heights: Vec<f32>,
}

/// Generador determinista de posiciones (xorshift).
struct Rng(u32);

impl Rng {
    fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16_777_216.0
    }
}

impl Grid {
    /// Altura y gradiente (por celda) en una posición interior.
    fn sample(&self, x: f32, z: f32) -> (f32, f32, f32) {
        let (col, row) = (x as usize, z as usize);
        let (fx, fz) = (x - col as f32, z - row as f32);
        let i = row * self.cols + col;
        let h = &self.heights;
        let (a, b, c, d) = (h[i], h[i + 1], h[i + self.cols], h[i + self.cols + 1]);
        (
            a * (1.0 - fx) * (1.0 - fz) + b * fx * (1.0 - fz) + c * (1.0 - fx) * fz + d * fx * fz,
            (b - a) * (1.0 - fz) + (d - c) * fz,
            (c - a) * (1.0 - fx) + (d - b) * fx,
        )
    }

    /// Reparte `amount` entre los cuatro nodos que rodean la posición.
    fn add(&mut self, x: f32, z: f32, amount: f32) {
        let (col, row) = (x as usize, z as usize);
        let (fx, fz) = (x - col as f32, z - row as f32);
        let i = row * self.cols + col;
        self.heights[i] += amount * (1.0 - fx) * (1.0 - fz);
        self.heights[i + 1] += amount * fx * (1.0 - fz);
        self.heights[i + self.cols] += amount * (1.0 - fx) * fz;
        self.heights[i + self.cols + 1] += amount * fx * fz;
    }

    /// Erosión hidráulica: gotas que bajan, arrancan y depositan.
    fn rain(&mut self, drops: usize, seed: u32) {
        if self.cols < 3 || self.rows < 3 {
            return;
        }
        let mut rng = Rng(seed | 1);
        let (max_x, max_z) = ((self.cols - 1) as f32, (self.rows - 1) as f32);
        let inside = |x: f32, z: f32| x >= 0.0 && z >= 0.0 && x < max_x && z < max_z;
        for _ in 0..drops {
            let (mut x, mut z) = (rng.unit() * max_x, rng.unit() * max_z);
            let (mut dx, mut dz) = (0.0f32, 0.0f32);
            let (mut speed, mut water, mut load) = (1.0f32, 1.0f32, 0.0f32);
            for _ in 0..DROP_LIFE {
                if !inside(x, z) {
                    break;
                }
                let (height, gx, gz) = self.sample(x, z);
                dx = dx * 0.3 - gx * 0.7;
                dz = dz * 0.3 - gz * 0.7;
                let length = (dx * dx + dz * dz).sqrt();
                if length < 1.0e-6 {
                    break;
                }
                (dx, dz) = (dx / length, dz / length);
                let (from_x, from_z) = (x, z);
                (x, z) = (x + dx, z + dz);
                if !inside(x, z) {
                    break;
                }
                let drop = height - self.sample(x, z).0;
                let capacity = drop.max(0.02) * speed * water * 2.0;
                if load > capacity || drop < 0.0 {
                    // Al subir rellena el hoyo; si va sobrada, deja sedimento.
                    let settle = if drop < 0.0 {
                        load.min(-drop)
                    } else {
                        (load - capacity) * 0.3
                    };
                    load -= settle;
                    self.add(from_x, from_z, settle);
                } else {
                    let taken = ((capacity - load) * 0.3).min(drop);
                    load += taken;
                    self.add(from_x, from_z, -taken);
                }
                speed = (speed * speed + drop * 4.0).max(0.0).sqrt().min(4.0);
                water *= 0.96;
            }
            if inside(x, z) {
                self.add(x, z, load);
            }
        }
    }

    /// Media 1-2-1 en cada eje (los bordes se quedan).
    fn smooth(&mut self) {
        for (step, lines, line, length) in [
            (1, self.rows, self.cols, self.cols),
            (self.cols, self.cols, 1, self.rows),
        ] {
            for at in 0..lines {
                let mut before = self.heights[at * line];
                for i in 1..length.saturating_sub(1) {
                    let index = at * line + i * step;
                    let here = self.heights[index];
                    let next = self.heights[index + step];
                    self.heights[index] = (before + 2.0 * here + next) * 0.25;
                    before = here;
                }
            }
        }
    }

    /// Erosión térmica: lo que supera el talud cae al vecino más bajo.
    fn slide(&mut self, limit: f32) {
        for _ in 0..TALUS_PASSES {
            for row in 1..self.rows.saturating_sub(1) {
                for col in 1..self.cols - 1 {
                    let i = row * self.cols + col;
                    let lowest = [i - 1, i + 1, i - self.cols, i + self.cols]
                        .into_iter()
                        .min_by(|&a, &b| self.heights[a].total_cmp(&self.heights[b]))
                        .unwrap_or(i);
                    let excess = self.heights[i] - self.heights[lowest] - limit;
                    if excess > 0.0 {
                        self.heights[i] -= excess * 0.25;
                        self.heights[lowest] += excess * 0.25;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slope_with_bumps() -> Grid {
        let (cols, rows) = (64, 64);
        let heights = (0..cols * rows)
            .map(|i| {
                let (x, z) = ((i % cols) as f32, (i / cols) as f32);
                20.0 - z * 0.25 + (x * 0.7).sin() * 0.3
            })
            .collect();
        Grid {
            cols,
            rows,
            heights,
        }
    }

    #[test]
    fn rain_carves_and_settles_the_same_way_every_time() {
        let before = slope_with_bumps().heights;
        let run = || {
            let mut grid = slope_with_bumps();
            grid.rain(3_000, 7);
            grid.heights
        };
        let after = run();
        assert_eq!(after, run());
        let change: Vec<f32> = after.iter().zip(&before).map(|(a, b)| a - b).collect();
        assert!(change.iter().any(|&c| c < -0.1), "sin cárcavas");
        assert!(change.iter().any(|&c| c > 0.1), "sin sedimento");
        assert!(change.iter().all(|c| c.is_finite()));
    }

    #[test]
    fn sliding_softens_a_step_and_keeps_the_material() {
        let (cols, rows) = (16, 16);
        let heights = (0..cols * rows)
            .map(|i| if i % cols < 8 { 10.0 } else { 0.0 })
            .collect();
        let mut grid = Grid {
            cols,
            rows,
            heights,
        };
        let total: f32 = grid.heights.iter().sum();
        grid.slide(1.0);
        let step = grid.heights[8 * cols + 7] - grid.heights[8 * cols + 8];
        assert!(step < 6.0, "escalón {step}");
        assert!((grid.heights.iter().sum::<f32>() - total).abs() < 0.1);
    }
}
