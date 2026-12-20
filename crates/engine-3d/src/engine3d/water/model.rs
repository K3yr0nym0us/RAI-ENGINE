use std::collections::HashMap;

/// Celda de la rejilla (índices X, Y, Z).
pub(super) type Cell = (i32, i32, i32);

/// Fuente colocada desde la UI. Guarda su posición para poder reconstruir la
/// rejilla al cargar una escena o al cambiar el tamaño de celda.
#[derive(Debug, Clone)]
pub struct WaterSource {
    pub id: u64,
    pub position: [f32; 3],
    pub cell_size: f32,
    /// Propiedades del líquido de esta fuente.
    pub color: [f32; 3],
    pub viscosity: f32,
    pub cohesion: f32,
    /// Celda snapped (puede moverse hacia arriba si el terreno la tapa).
    pub(super) cell: Cell,
}

impl WaterSource {
    pub(super) fn with_liquid(
        id: u64,
        position: [f32; 3],
        cell_size: f32,
        color: [f32; 3],
        viscosity: f32,
        cohesion: f32,
    ) -> Self {
        let cell = snap(position, cell_size);
        Self {
            id,
            position,
            cell_size,
            color,
            viscosity,
            cohesion,
            cell,
        }
    }
}

pub(super) fn snap(position: [f32; 3], cell_size: f32) -> Cell {
    (
        (position[0] / cell_size).floor() as i32,
        (position[1] / cell_size).floor() as i32,
        (position[2] / cell_size).floor() as i32,
    )
}

pub(super) fn cell_bottom(cell: Cell, cell_size: f32) -> f32 {
    cell.1 as f32 * cell_size
}

/// ¿Hay terreno en esta celda? El suelo de cada columna viene del raycast.
pub(super) fn is_solid(cell: Cell, cell_size: f32, floors: &HashMap<(i32, i32), f32>) -> bool {
    let floor = floors.get(&(cell.0, cell.2)).copied().unwrap_or(0.0);
    cell_bottom(cell, cell_size) + 1.0e-3 < floor
}

/// B9 — contadores ligeros del sistema de agua, para medir coste sin tocar el
/// resultado de la simulación.
#[derive(Default, Debug, Clone, Copy)]
pub struct WaterStats {
    pub steps: u64,
    pub cells: usize,
    pub mesh_vertices: usize,
    pub mesh_indices: usize,
    /// Paso de LOD aplicado en la última malla sincronizada (1, 2 o 4);
    /// 0 = todavía sin sincronizar.
    pub mesh_lod_step: i32,
    pub terrain_points: usize,
}

/// Altura del terreno en un punto arbitrario, interpolada bilinealmente desde
/// el centro de las columnas ya consultadas por raycast.
pub(super) fn terrain_height_at(
    x: f32,
    z: f32,
    floors: &HashMap<(i32, i32), f32>,
    cell_size: f32,
) -> f32 {
    let fx = x / cell_size - 0.5;
    let fz = z / cell_size - 0.5;
    let ix = fx.floor() as i32;
    let iz = fz.floor() as i32;
    let tx = fx - ix as f32;
    let tz = fz - iz as f32;
    let h00 = floors.get(&(ix, iz)).copied().unwrap_or(0.0);
    let h10 = floors.get(&(ix + 1, iz)).copied().unwrap_or(h00);
    let h01 = floors.get(&(ix, iz + 1)).copied().unwrap_or(h00);
    let h11 = floors.get(&(ix + 1, iz + 1)).copied().unwrap_or(h00);
    (h00 * (1.0 - tx) + h10 * tx) * (1.0 - tz) + (h01 * (1.0 - tx) + h11 * tx) * tz
}

/// B5 — Nube de puntos que muestrea la superficie del terreno. Se construye
/// una sola vez y se reutiliza como frontera del solver de partículas, de modo
/// que el agua choque con el heightfield real y no con una caja genérica.
#[derive(Default)]
pub struct TerrainBoundary {
    pub(super) points: Vec<[f32; 3]>,
    pub(super) volumes: Vec<f32>,
    pub(super) dirty: bool,
}

impl TerrainBoundary {
    pub(super) fn invalidate(&mut self) {
        self.dirty = true;
    }

    /// Vuelve a muestrear la región cubierta por `floors` con separación de
    /// dos radios de partícula (o media celda, la que sea mayor).
    pub(super) fn rebuild(
        &mut self,
        floors: &HashMap<(i32, i32), f32>,
        cell_size: f32,
        particle_radius: f32,
    ) {
        self.points.clear();
        self.volumes.clear();
        self.dirty = false;
        let Some(&(min_ix, min_iz)) = floors.keys().min_by_key(|column| (column.0, column.1))
        else {
            return;
        };
        let Some(&(max_ix, max_iz)) = floors.keys().max_by_key(|column| (column.0, column.1))
        else {
            return;
        };
        let spacing = (particle_radius * 2.0).max(cell_size * 0.5).max(0.01);
        let x0 = min_ix as f32 * cell_size - spacing;
        let x1 = (max_ix as f32 + 1.0) * cell_size + spacing;
        let z0 = min_iz as f32 * cell_size - spacing;
        let z1 = (max_iz as f32 + 1.0) * cell_size + spacing;
        let volume = spacing * spacing * spacing;
        let mut x = x0;
        while x <= x1 + 1.0e-4 {
            let mut z = z0;
            while z <= z1 + 1.0e-4 {
                let y = terrain_height_at(x, z, floors, cell_size);
                self.points.push([x, y, z]);
                self.volumes.push(volume);
                z += spacing;
            }
            x += spacing;
        }
    }

    pub fn points(&self) -> &[[f32; 3]] {
        &self.points
    }

    pub fn volumes(&self) -> &[f32] {
        &self.volumes
    }
}
