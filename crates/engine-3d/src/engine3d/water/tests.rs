use std::collections::HashMap;

use crate::engine3d::mesh::Vertex;

use super::*;

mod mesh;
mod rest;
mod sim;

fn flat_floor(cells: &WaterSystem) -> HashMap<(i32, i32), f32> {
    cells
        .columns_to_query()
        .iter()
        .copied()
        .map(|column| (column, 0.0))
        .collect()
}

/// Itera los triángulos de la malla (tapa y fila final pueden tener
/// polígonos de 3 a 6 vértices, no solo quads).
fn triangles<'a>(
    vertices: &'a [Vertex],
    indices: &'a [u32],
) -> impl Iterator<Item = [&'a Vertex; 3]> + 'a {
    indices.chunks(3).map(move |tri| {
        [
            &vertices[tri[0] as usize],
            &vertices[tri[1] as usize],
            &vertices[tri[2] as usize],
        ]
    })
}

/// Rejilla llena 64×64 a nivel mínimo con fuentes cada 6 celdas (los
/// círculos de radio 5 se solapan y cubren todo el cuadrado): sirve para
/// medir el coste de la malla con paso de LOD sin depender del solver.
fn filled_water_grid() -> (WaterSystem, HashMap<(i32, i32), f32>) {
    let mut water = WaterSystem::default();
    let mut id = 1u64;
    for sz in (2..64).step_by(6) {
        for sx in (2..64).step_by(6) {
            water.add_source(
                id,
                [(sx as f32 + 0.5) * 0.5, 0.25, (sz as f32 + 0.5) * 0.5],
                0.5,
            );
            id += 1;
        }
    }
    for iz in 0..64 {
        for ix in 0..64 {
            water.cells.insert((ix, 0, iz), 0);
            water.prev_units.insert((ix, 0, iz), 1);
        }
    }
    water.refresh_query_cache();
    let floors = flat_floor(&water);
    (water, floors)
}

/// Suma (independiente del orden) de posiciones y normales cuantizadas a
/// 1/1000: dos mallas con el mismo multiset de vértices dan el mismo valor.
fn mesh_position_checksum(vertices: &[Vertex]) -> i64 {
    vertices.iter().fold(0i64, |acc, v| {
        acc.wrapping_add((v.position[0] * 1000.0).round() as i64 * 3)
            .wrapping_add((v.position[1] * 1000.0).round() as i64 * 5)
            .wrapping_add((v.position[2] * 1000.0).round() as i64 * 7)
            .wrapping_add((v.normal[0] * 1000.0).round() as i64 * 11)
            .wrapping_add((v.normal[1] * 1000.0).round() as i64 * 13)
            .wrapping_add((v.normal[2] * 1000.0).round() as i64 * 17)
    })
}

/// Comprueba que la malla tiene una orilla apoyada en `ground_y` (suelo +
/// margen anti-z-fighting) y que desde ahí sube en rampa hasta el agua.
fn assert_last_row_reaches(
    _water: &WaterSystem,
    vertices: &[Vertex],
    _indices: &[u32],
    ground_y: f32,
    message: &str,
) {
    let lowest = vertices
        .iter()
        .map(|v| v.position[1])
        .fold(f32::MAX, f32::min);
    let highest = vertices
        .iter()
        .map(|v| v.position[1])
        .fold(f32::MIN, f32::max);
    assert!(
        (lowest - ground_y).abs() < 1.0e-4,
        "{message}: borde en {lowest} (esperado {ground_y})"
    );
    assert!(
        highest > lowest + 1.0e-3,
        "{message}: no hay rampa (de {lowest} a {highest})"
    );
}
