//! Cubo de líquidos: autómata celular en CPU con volumen conservado y
//! superficie continua.
//!
//! Cada celda de la rejilla guarda un nivel 0..=7 (7 = fuente infinita). En cada
//! tick el agua cae sin perder nivel si hay hueco debajo y, si no, se reparte a
//! los cuatro vecinos horizontales con nivel −1. El resultado es exactamente el
//! comportamiento buscado: al colocar un cubo, el agua se distribuye por su
//! espacio, baja por los desniveles del terreno y se detiene sola.
//!
//! El terreno NO se modifica: solo se consulta por raycast descendente para
//! saber dónde es sólida cada columna (los colisionadores ya existentes del
//! viewport). Esto es independiente del generador de mundos.
//!
//! La malla se reconstruye únicamente cuando la rejilla cambia (el agua quieta
//! duerme, ver `rest`), y se dibuja como
//! una entidad estática con material semitransparente. Nada de esto pasa por el
//! sistema de partículas GPU (el antiguo «cubo de agua» era un salpicador).

mod constants;
mod mesh;
mod model;
mod rest;
mod sim;
mod state;
mod system;
#[cfg(test)]
mod tests;

pub use constants::{
    DEFAULT_CELL_SIZE, DEFAULT_COHESION, DEFAULT_LIQUID_COLOR, DEFAULT_VISCOSITY, LIQUID_WIRE,
    TICK_INTERVAL, WATER_LOD_STEP2_MIN_DISTANCE_M, WATER_LOD_STEP4_MIN_DISTANCE_M,
    water_lod_step_for_distance,
};
pub use model::{TerrainBoundary, WaterSource, WaterStats};
pub use system::WaterSystem;

#[cfg(test)]
use constants::{
    EDGE_LIFT, MAX_CELLS, SOURCE_LEVEL, SOURCE_VOLUME, SW_MAX_SPEED, liquid_rgba,
    liquid_surface_rgba,
};
