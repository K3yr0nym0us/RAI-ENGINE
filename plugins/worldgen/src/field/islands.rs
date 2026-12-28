//! Limpieza de la versión 2: borra el terreno que queda suelto en el aire.
//!
//! El mapa de alturas siempre está unido al fondo; solo las cuevas y las rocas
//! aditivas pueden dejar trozos sueltos. Se inunda desde el suelo la retícula
//! del mallado en las columnas que tocan, así que todos los chunks ven lo mismo
//! y quitar una isla no mueve la superficie que queda (sus vecinos son aire).

use std::collections::{HashMap, HashSet};

use glam::Vec3;

/// Puntos de la retícula que hay que tratar como aire.
#[derive(Debug, Default)]
pub(crate) struct Islands {
    voxel: f32,
    removed: HashSet<(i32, i32, i32)>,
}

struct Column {
    x: i32,
    z: i32,
    /// Primer nivel evaluado; por debajo no hay formas y es macizo.
    low: i32,
    solid: Vec<bool>,
}

impl Islands {
    /// `boxes`: cajas de las formas que excavan o añaden. `height` es el mapa
    /// de alturas y `solid` la densidad final (con su altura ya evaluada).
    pub(crate) fn find(
        voxel: f32,
        size: (f32, f32),
        boxes: impl Iterator<Item = (Vec3, Vec3)>,
        height: impl Fn(f32, f32) -> f32 + Sync,
        solid: impl Fn(f32, f32, f32, f32) -> bool + Sync,
    ) -> Self {
        let last = |length: f32| (length / voxel).ceil() as i32;
        let (nx, nz) = (last(size.0), last(size.1));
        // Columnas tocadas, cada una con las alturas que ocupan sus formas.
        let mut ranges: HashMap<(i32, i32), Vec<(f32, f32)>> = HashMap::new();
        for (min, max) in boxes {
            let cell = |v: f32| (v / voxel).floor() as i32;
            for z in cell(min.z).max(0)..=cell(max.z).saturating_add(1).min(nz) {
                for x in cell(min.x).max(0)..=cell(max.x).saturating_add(1).min(nx) {
                    ranges.entry((x, z)).or_default().push((min.y, max.y));
                }
            }
        }
        let mut keys: Vec<_> = ranges.into_iter().collect();
        keys.sort_unstable_by_key(|(key, _)| *key);
        let mut columns: Vec<Column> = keys
            .iter()
            .map(|&((x, z), _)| Column {
                x,
                z,
                low: 0,
                solid: Vec::new(),
            })
            .collect();
        crate::parallel::fill_rows(&mut columns, 64, |row, out| {
            for (offset, column) in out.iter_mut().enumerate() {
                let spans = &keys[row * 64 + offset].1;
                let (low_y, high_y) = spans
                    .iter()
                    .fold((f32::MAX, f32::MIN), |a, s| (a.0.min(s.0), a.1.max(s.1)));
                let (x, z) = (column.x as f32 * voxel, column.z as f32 * voxel);
                let surface = height(x, z);
                // Bajo la forma más honda y la superficie todo es macizo.
                let low = ((low_y.min(surface) / voxel).floor() as i32 - 1).max(0);
                let high = (surface.max(high_y) / voxel).ceil() as i32 + 1;
                column.low = low;
                column.solid = (low..=high)
                    .map(|y| {
                        let y = y as f32 * voxel;
                        // Fuera de las formas manda el mapa de alturas.
                        if spans.iter().any(|s| y >= s.0 - voxel && y <= s.1 + voxel) {
                            solid(x, y, z, surface)
                        } else {
                            y < surface
                        }
                    })
                    .collect();
            }
        });

        let index: HashMap<(i32, i32), usize> = columns
            .iter()
            .enumerate()
            .map(|(i, c)| ((c.x, c.z), i))
            .collect();
        let at = |c: &Column, y: i32| {
            y < c.low || c.solid.get((y - c.low) as usize).copied() == Some(true)
        };
        let mut seen: Vec<Vec<bool>> = columns.iter().map(|c| vec![false; c.solid.len()]).collect();
        let mut stack = Vec::new();
        // Apoyos: el primer nivel de cada columna y lo que toca terreno intacto.
        for (i, column) in columns.iter().enumerate() {
            let mut open = Vec::new();
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (x, z) = (column.x + dx, column.z + dz);
                if (0..=nx).contains(&x) && (0..=nz).contains(&z) && !index.contains_key(&(x, z)) {
                    open.push(height(x as f32 * voxel, z as f32 * voxel));
                }
            }
            let ground = open.into_iter().fold(f32::MIN, f32::max);
            for (k, &filled) in column.solid.iter().enumerate() {
                let y = column.low + k as i32;
                if filled && (k == 0 || (y as f32 * voxel) < ground) {
                    seen[i][k] = true;
                    stack.push((i, k));
                }
            }
        }
        while let Some((i, k)) = stack.pop() {
            let column = &columns[i];
            let y = column.low + k as i32;
            let mut visit = |j: usize, level: i32, stack: &mut Vec<(usize, usize)>| {
                let other = &columns[j];
                if level >= other.low && at(other, level) {
                    let m = (level - other.low) as usize;
                    if !seen[j][m] {
                        seen[j][m] = true;
                        stack.push((j, m));
                    }
                }
            };
            visit(i, y - 1, &mut stack);
            visit(i, y + 1, &mut stack);
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if let Some(&j) = index.get(&(column.x + dx, column.z + dz)) {
                    visit(j, y, &mut stack);
                }
            }
        }

        let mut removed = HashSet::new();
        for (column, seen) in columns.iter().zip(&seen) {
            for (k, (&filled, &held)) in column.solid.iter().zip(seen).enumerate() {
                if filled && !held {
                    removed.insert((column.x, column.low + k as i32, column.z));
                }
            }
        }
        Self { voxel, removed }
    }

    pub(crate) fn contains(&self, x: f32, y: f32, z: f32) -> bool {
        if self.removed.is_empty() {
            return false;
        }
        let cell = |v: f32| (v / self.voxel).round() as i32;
        self.removed.contains(&(cell(x), cell(y), cell(z)))
    }
}
