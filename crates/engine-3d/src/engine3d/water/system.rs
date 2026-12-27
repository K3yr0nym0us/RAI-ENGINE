use std::collections::{HashMap, HashSet};

use glam::Vec3;

use super::constants::{
    DEFAULT_CELL_SIZE, DEFAULT_COHESION, DEFAULT_LIQUID_COLOR, DEFAULT_VISCOSITY, MAX_CELL,
    MIN_CELL, SOURCE_VOLUME, water_lod_step_for_distance,
};
use super::model::{Cell, TerrainBoundary, WaterSource, WaterStats, snap};

/// Rejilla de agua + estado de render. Toda la lógica del autómata es pura
/// (recibe las alturas de suelo ya consultadas por el motor).
#[derive(Default)]
pub struct WaterSystem {
    pub(super) sources: Vec<WaterSource>,
    pub(super) cells: HashMap<Cell, u8>,
    /// Unidades (1..=8) justo antes del último tick. La malla interpola entre
    /// este estado y `cells` para que el agua salga suavemente de la celda
    /// anterior en vez de aparecer de golpe.
    pub(super) prev_units: HashMap<Cell, u32>,
    /// Volumen aún no vertido por cada fuente (unidades de 1/8 de celda).
    pub(super) reservoir: HashMap<u64, u32>,
    /// B2 — velocidad horizontal por celda (unidades de celda/tick). Da inercia
    /// al reparto: el agua puede seguir avanzando poco después de nivelarse.
    pub(super) velocity: HashMap<Cell, [f32; 2]>,
    pub(super) cell_size: f32,
    /// Propiedades del líquido compartidas por el charco (las pone la última
    /// fuente alta/editada; una sola malla implica un solo color por charco).
    pub(super) color: [f32; 3],
    pub(super) viscosity: f32,
    pub(super) cohesion: f32,
    /// Suelo ya consultado por columna: el raycast contra el trimesh del terreno
    /// es caro y la altura de una columna no cambia mientras no se regenere.
    pub(super) floor_cache: HashMap<(i32, i32), f32>,
    /// Height each cached floor was queried from; missing = query again.
    pub(super) floor_refs: HashMap<(i32, i32), f32>,
    /// Static geometry seen on the last tick.
    pub(super) solids: crate::engine3d::config_3d::physics_3d::StaticSolids,
    /// Ticks since the last wake; inertia is dropped when it gets long.
    pub(super) awake_ticks: u32,
    /// Nothing changes: no simulation, meshing or uploads.
    pub(super) asleep: bool,
    /// B5 — frontera muestreada del terreno para el solver de partículas.
    pub(super) terrain: TerrainBoundary,
    /// Columnas que hay que consultar, recalculadas solo cuando cambia la
    /// rejilla. Evita reconstruir un `HashSet` nuevo en cada tick (5 Hz).
    pub(super) query_cache: HashSet<(i32, i32)>,
    /// B9 — contadores del último estado conocido.
    pub(super) stats: WaterStats,
    pub tick_accum: f32,
    /// `true` cuando la rejilla cambió y la malla hay que subirla de nuevo.
    pub dirty: bool,
    /// Entidad ECS con la malla de agua (una para todo el charco).
    pub(super) entity: Option<crate::engine3d::ecs::EntityId>,
    pub(super) mesh_idx: Option<usize>,
    pub(super) tex_idx: Option<usize>,
    /// Textura-rampa de profundidad de la superficie (uv.y = profundidad) y el
    /// color con el que se generó; se reconstruye solo si cambia el líquido.
    pub(super) surface_ramp_tex: Option<usize>,
    pub(super) surface_ramp_color: Option<[f32; 3]>,
}

impl WaterSystem {
    pub fn cell_size(&self) -> f32 {
        if self.cell_size > 0.0 {
            self.cell_size
        } else {
            DEFAULT_CELL_SIZE
        }
    }

    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }

    pub fn sources(&self) -> &[WaterSource] {
        &self.sources
    }

    pub fn cell_count(&self) -> usize {
        self.cells.len()
    }

    /// B9 — instantánea de contadores (sin cronómetros, coste despreciable).
    /// La consume el futuro panel de perfilado; se mantiene disponible mientras
    /// no haya interfaz que la muestre.
    pub fn stats(&self) -> WaterStats {
        self.stats
    }

    /// Anota el tamaño y el paso de la última malla subida (lo llama
    /// `water_sync_mesh` tras construirla; así `WaterStats` refleja el LOD).
    pub(super) fn record_mesh_stats(
        &mut self,
        vertex_count: usize,
        index_count: usize,
        lod_step: i32,
    ) {
        self.stats.mesh_vertices = vertex_count;
        self.stats.mesh_indices = index_count;
        self.stats.mesh_lod_step = lod_step;
    }

    /// Centro (mundo) del cuerpo de agua para el LOD por distancia: centro
    /// del bbox de las celdas vivas, o el de las fuentes si aún no hay agua.
    fn lod_center(&self) -> Option<Vec3> {
        let cs = self.cell_size();
        if !self.cells.is_empty() {
            let mut min = [i32::MAX; 3];
            let mut max = [i32::MIN; 3];
            for &(ix, iy, iz) in self.cells.keys() {
                let cell = [ix, iy, iz];
                for axis in 0..3 {
                    min[axis] = min[axis].min(cell[axis]);
                    max[axis] = max[axis].max(cell[axis]);
                }
            }
            return Some(Vec3::new(
                (min[0] as f32 + max[0] as f32 + 1.0) * 0.5 * cs,
                (min[1] as f32 + max[1] as f32 + 1.0) * 0.5 * cs,
                (min[2] as f32 + max[2] as f32 + 1.0) * 0.5 * cs,
            ));
        }
        let mut min = [f32::MAX; 3];
        let mut max = [f32::MIN; 3];
        for source in &self.sources {
            for axis in 0..3 {
                min[axis] = min[axis].min(source.position[axis]);
                max[axis] = max[axis].max(source.position[axis]);
            }
        }
        self.sources.first().map(|_| {
            Vec3::new(
                (min[0] + max[0]) * 0.5,
                (min[1] + max[1]) * 0.5,
                (min[2] + max[2]) * 0.5,
            )
        })
    }

    /// Paso de LOD para un ojo de cámara dado: distancia al centro del agua
    /// (ver `water_lod_step_for_distance`). Sin agua ni fuentes, paso 1.
    pub fn lod_step_for_camera(&self, camera_position: Vec3) -> i32 {
        match self.lod_center() {
            Some(center) => water_lod_step_for_distance(camera_position.distance(center)),
            None => 1,
        }
    }

    /// ¿Queda una transición entre ticks por dibujar? Mientras sea `true` la
    /// malla se reinterpola cada frame con el alpha del acumulador.
    pub fn is_animating(&self) -> bool {
        self.prev_units.len() != self.cells.len()
            || self
                .cells
                .iter()
                .any(|(&cell, &level)| self.prev_units.get(&cell) != Some(&(level as u32 + 1)))
    }

    /// Fuentes pickables por el viewport: comparte el cableado de hover y click
    /// derecho de los emisores (F5).
    pub fn pickable(&self) -> Vec<(u64, [f32; 3])> {
        self.sources
            .iter()
            .map(|source| (source.id, source.position))
            .collect()
    }

    /// Alta o reemplazo de una fuente con propiedades de líquido por defecto.
    pub fn add_source(&mut self, id: u64, position: [f32; 3], cell_size: f32) {
        self.add_liquid_source(
            id,
            position,
            cell_size,
            DEFAULT_LIQUID_COLOR,
            DEFAULT_VISCOSITY,
            DEFAULT_COHESION,
        );
    }

    /// Alta o reemplazo con propiedades configurables. Todas las fuentes
    /// comparten el tamaño de celda y el color de la más reciente.
    pub fn add_liquid_source(
        &mut self,
        id: u64,
        position: [f32; 3],
        cell_size: f32,
        color: [f32; 3],
        viscosity: f32,
        cohesion: f32,
    ) {
        let cell_size = cell_size.clamp(MIN_CELL, MAX_CELL);
        self.color = [
            color[0].clamp(0.0, 1.0),
            color[1].clamp(0.0, 1.0),
            color[2].clamp(0.0, 1.0),
        ];
        self.viscosity = viscosity.clamp(0.0, 1.0);
        self.cohesion = cohesion.clamp(0.0, 1.0);
        if self.cell_size != cell_size {
            self.cell_size = cell_size;
            self.floor_cache.clear();
            self.floor_refs.clear();
            self.terrain.invalidate();
            // Las celdas son índices de rejilla: con otro tamaño de celda los
            // mismos índices apuntan a otra parte del mundo (y sin nivelación
            // entre celdas jamás se drenarían). Se reconstruye desde cero.
            self.cells.clear();
            self.prev_units.clear();
            for source in &mut self.sources {
                source.cell_size = cell_size;
                source.cell = snap(source.position, cell_size);
            }
        }
        if self.cell_size == 0.0 {
            self.cell_size = cell_size;
        }
        match self.sources.iter_mut().find(|source| source.id == id) {
            Some(source) => {
                *source =
                    WaterSource::with_liquid(id, position, cell_size, color, viscosity, cohesion)
            }
            None => self.sources.push(WaterSource::with_liquid(
                id, position, cell_size, color, viscosity, cohesion,
            )),
        }
        // Una fuente nueva trae su propio cubo: se recarga el reservorio.
        self.reservoir.insert(id, SOURCE_VOLUME);
        self.refresh_query_cache();
        self.dirty = true;
    }

    pub fn remove_source(&mut self, id: u64) {
        let before = self.sources.len();
        self.sources.retain(|source| source.id != id);
        self.reservoir.remove(&id);
        if self.sources.len() != before && self.sources.is_empty() {
            self.cells.clear();
            self.prev_units.clear();
        }
        self.refresh_query_cache();
        self.dirty = true;
    }

    pub fn clear(&mut self) {
        self.sources.clear();
        self.cells.clear();
        self.prev_units.clear();
        self.reservoir.clear();
        self.velocity.clear();
        self.floor_cache.clear();
        self.floor_refs.clear();
        self.asleep = false;
        self.terrain.invalidate();
        self.refresh_query_cache();
        self.dirty = true;
    }

    /// Columnas XZ que hay que consultar: celdas vivas, las 24 columnas que las
    /// rodean (el anillo en rampa usa su suelo) y las fuentes.
    /// Se recalcula solo cuando cambia la rejilla; reutiliza la capacidad del
    /// `HashSet` anterior en vez de asignar uno nuevo en cada tick.
    pub(super) fn refresh_query_cache(&mut self) {
        let mut out = std::mem::take(&mut self.query_cache);
        out.clear();
        let mut add = |cell: Cell| {
            for dx in -2..=2 {
                for dz in -2..=2 {
                    out.insert((cell.0 + dx, cell.2 + dz));
                }
            }
        };
        for &cell in self.cells.keys() {
            add(cell);
        }
        for source in &self.sources {
            add(source.cell);
        }
        self.query_cache = out;
    }

    /// Cache de columnas del estado actual (ver `refresh_query_cache`).
    pub fn columns_to_query(&self) -> &HashSet<(i32, i32)> {
        &self.query_cache
    }

    /// Quita del caché de suelos las columnas que ya no están cerca del agua.
    /// Sin esto, mover fuentes acumularía raycasts viejos indefinidamente.
    pub(super) fn prune_floor_cache(&mut self) {
        self.floor_cache
            .retain(|column, _| self.query_cache.contains(column));
        self.floor_refs
            .retain(|column, _| self.query_cache.contains(column));
    }
}
