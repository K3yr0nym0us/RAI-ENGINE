use std::collections::HashMap;

use crate::engine3d::mesh::Vertex;

use super::super::*;
use super::flat_floor;

#[test]
fn surface_rgba_uses_the_configured_liquid_color() {
    let rgba = liquid_rgba(DEFAULT_LIQUID_COLOR, 0);
    assert_eq!(rgba, [20, 71, 107, 255]);
    // La superficie aplica además el tinte del preset `water` de la demo.
    assert_eq!(
        liquid_surface_rgba(DEFAULT_LIQUID_COLOR),
        [20, 77, 120, 255]
    );
    let rose = liquid_rgba([0.9, 0.2, 0.4], 0);
    assert_eq!(rose, [230, 51, 102, 255]);
    // El boost solo aclara las gotas; con 255 la superficie siempre salía blanca.
    assert_eq!(liquid_rgba(DEFAULT_LIQUID_COLOR, 255), [255, 255, 255, 255]);
}

#[test]
fn source_spreads_and_a_finite_puddle_forms() {
    let mut water = WaterSystem::default();
    water.add_source(1, [0.25, 0.25, 0.25], 0.5);
    for _ in 0..60 {
        let floors = flat_floor(&water);
        water.step(&floors);
    }
    // El cubo se reparte: el volumen total se conserva y la fuente se agota.
    let total: u32 = water.cells.values().map(|&level| level as u32 + 1).sum();
    assert_eq!(total, SOURCE_VOLUME, "el volumen debe conservarse: {total}");
    assert_eq!(water.reservoir[&1], 0, "la fuente debe agotarse");
    assert!(water.cell_count() > 20, "el charco debe extenderse");
    assert!(water.cell_count() < MAX_CELLS, "el charco debe ser finito");
    assert!(water.cells.values().all(|&level| level <= SOURCE_LEVEL));
    assert!(
        water
            .cells
            .get(&(0, 0, 0))
            .is_some_and(|&level| level < SOURCE_LEVEL),
        "la altura de la fuente debe bajar al repartirse"
    );
}

/// Entre ticks la malla interpola: la celda que cede agua baja y las
/// nuevas crecen desde 0, en vez de aparecer completas de golpe.
#[test]
fn new_cells_grow_from_zero_between_ticks() {
    let mut water = WaterSystem::default();
    water.add_source(1, [0.25, 0.25, 0.25], 0.5);
    let floors = flat_floor(&water);
    water.step(&floors); // cubo inicial, entero
    water.step(&floors); // las celdas vecinas salen de él
    assert!(water.is_animating());

    let (at_start, _, _, _) = water.build_mesh(&floors, 0.0, 1);
    let (at_half, _, _, _) = water.build_mesh(&floors, 0.5, 1);
    let (at_end, _, _, _) = water.build_mesh(&floors, 1.0, 1);

    let highest = |vertices: &[Vertex]| {
        vertices
            .iter()
            .map(|v| v.position[1])
            .fold(f32::MIN, f32::max)
    };
    let start = highest(&at_start);
    let half = highest(&at_half);
    let end = highest(&at_end);
    assert!(
        start > half && half > end,
        "la altura debe bajar suavemente en la fuente: {start} > {half} > {end}"
    );
}

/// El cubo inicial aparece él solo; las celdas vecinas salen de él en el
/// tick siguiente, no en el mismo en que se coloca la fuente.
/// B1 + B2: el volumen sigue conservándose exactamente y se genera
/// velocidad a partir del gradiente de altura, que se amortigua al asentarse.
#[test]
fn curvature_and_inertia_keep_conservation_and_velocity_bounded() {
    let mut water = WaterSystem::default();
    water.add_source(1, [0.25, 0.25, 0.25], 0.5);
    let mut peak_speed = 0.0f32;
    for _ in 0..60 {
        let floors = flat_floor(&water);
        water.step(&floors);
        for &v in water.velocity.values() {
            peak_speed = peak_speed.max(v[0].hypot(v[1]));
        }
    }
    let total: u32 = water.cells.values().map(|&level| level as u32 + 1).sum();
    assert_eq!(total, SOURCE_VOLUME, "el volumen debe conservarse: {total}");
    assert!(
        peak_speed > 0.0,
        "debe generarse velocidad por el gradiente"
    );
    assert!(
        peak_speed <= SW_MAX_SPEED + 1.0e-5,
        "la velocidad debe estar acotada: {peak_speed}"
    );
    let settled_speed = water
        .velocity
        .values()
        .map(|&v| v[0].hypot(v[1]))
        .fold(0.0f32, f32::max);
    assert!(
        settled_speed < peak_speed,
        "la velocidad debe amortiguarse: {settled_speed} vs {peak_speed}"
    );
}

/// B5: el muestreador produce puntos sobre el heightfield con la altura
/// interpolada y un espaciado regular, y se puede regenerar.
/// B7: las gotas se generan, se simulan y se reciclan al caducar; la malla
/// devuelve el placeholder cuando no queda ninguna.
#[test]
fn liquid_properties_are_applied_and_exported() {
    let mut water = WaterSystem::default();
    water.add_liquid_source(1, [0.25, 0.25, 0.25], 0.5, [0.9, 0.2, 0.4], 0.7, 0.25);
    assert_eq!(water.color, [0.9, 0.2, 0.4]);
    assert_eq!(water.viscosity, 0.7);
    assert_eq!(water.cohesion, 0.25);
    let source = &water.sources()[0];
    assert_eq!(source.color, [0.9, 0.2, 0.4]);
    assert_eq!(source.viscosity, 0.7);
    assert_eq!(source.cohesion, 0.25);
}

#[test]
fn step_is_deterministic_for_identical_scenes() {
    fn run() -> WaterSystem {
        let mut water = WaterSystem::default();
        // Fuentes a distintas alturas, dos de ellas en la misma columna:
        // sus caídas compiten por el mismo hueco en varios ticks.
        water.add_source(1, [0.25, 2.25, 0.25], 0.5);
        water.add_source(2, [3.25, 0.25, 0.25], 0.5);
        water.add_source(3, [0.25, 0.25, 3.25], 0.5);
        water.add_source(4, [3.75, 1.25, 3.75], 0.5);
        water.add_source(5, [0.25, 3.25, 0.25], 0.5);
        for _ in 0..80 {
            let floors = flat_floor(&water);
            water.step(&floors);
        }
        water
    }
    let a = run();
    let b = run();
    assert!(!a.cells.is_empty(), "la escena debe tener trabajo");
    assert_eq!(a.cells, b.cells, "mismo estado → mismas celdas exactas");
    assert_eq!(a.reservoir, b.reservoir);
    assert_eq!(a.velocity, b.velocity);
    assert_eq!(a.stats().steps, b.stats().steps);
    assert_eq!(a.stats().cells, b.stats().cells);
}

/// Medición relativa del tick (perfil dev, misma máquina/sesión): escena
/// fija con 40 fuentes en rejilla separadas 12 celdas para que los charcos
/// no se fusionen al principio. Solo se ejecuta a mano con `--ignored`.
/// El orden Morton/z-sort se midió neutro (17,44 vs 17,48 ms/tick, dev)
/// y se mantiene el orden lexicográfico original.
#[test]
#[ignore = "medición manual de rendimiento del solver de agua"]
fn water_step_perf_measure() {
    let mut water = WaterSystem::default();
    let mut id = 1u64;
    for gz in 0..5 {
        for gx in 0..8 {
            // `position / cell_size` (0.5) cae en la celda (gx*12, 0, gz*12).
            water.add_source(
                id,
                [
                    (gx * 12) as f32 * 0.5 + 0.25,
                    0.25,
                    (gz * 12) as f32 * 0.5 + 0.25,
                ],
                0.5,
            );
            id += 1;
        }
    }
    // Calentamiento fuera de la medición: los charcos ya están extendidos.
    for _ in 0..60 {
        let floors = flat_floor(&water);
        water.step(&floors);
    }
    // Suelo plano fijo y amplio (0.0, igual que `flat_floor`); construirlo
    // fuera del tramo cronometrado deja solo `step()` en la medida.
    let mut floors: HashMap<(i32, i32), f32> = HashMap::new();
    for ix in -10..110 {
        for iz in -10..80 {
            floors.insert((ix, iz), 0.0);
        }
    }
    let start = std::time::Instant::now();
    for _ in 0..200 {
        water.step(&floors);
    }
    let elapsed = start.elapsed();
    let stats = water.stats();
    let volume: u32 = water.cells.values().map(|&level| level as u32 + 1).sum();
    eprintln!(
        "water_step_perf_measure: {:.3} ms/tick ({} ticks, {:.3} ms total) stats={stats:?} volume={volume}",
        elapsed.as_secs_f64() * 1_000.0 / 200.0,
        stats.steps - 60,
        elapsed.as_secs_f64() * 1_000.0,
    );
    assert!(stats.cells > 0, "la escena de medición debe tener trabajo");
    assert_eq!(volume, 40 * SOURCE_VOLUME, "el volumen se conserva");
}

#[test]
fn stats_track_simulation_state() {
    let mut water = WaterSystem::default();
    water.add_source(1, [0.25, 0.25, 0.25], 0.5);
    for _ in 0..20 {
        let floors = flat_floor(&water);
        water.step(&floors);
    }
    let stats = water.stats();
    assert!(stats.steps >= 20);
    assert_eq!(stats.cells, water.cell_count());
}

#[test]
fn terrain_boundary_samples_the_heightfield() {
    let mut water = WaterSystem::default();
    water.add_source(1, [0.25, 1.25, 0.25], 0.5);
    let floors: HashMap<(i32, i32), f32> = flat_floor(&water)
        .into_keys()
        .map(|column| (column, 1.0))
        .collect();
    let cell = water.cell_size();
    water.terrain.rebuild(&floors, cell, cell * 0.5);

    assert!(water.terrain.points().len() > 4);
    assert_eq!(water.terrain.points().len(), water.terrain.volumes().len());
    assert!(
        water.terrain.points().iter().all(|point| {
            let column = (
                (point[0] / cell - 0.5).floor() as i32,
                (point[2] / cell - 0.5).floor() as i32,
            );
            // Fuera de la región consultada el suelo vale 0 por defecto.
            !floors.contains_key(&column) || (point[1] - 1.0).abs() < 1.0e-4
        }),
        "los puntos sobre columnas conocidas deben apoyarse en el terreno"
    );
    let first = water.terrain.points()[0];
    let second = water.terrain.points()[1];
    assert!(
        (second[2] - first[2]).abs() > 0.0,
        "debe haber espaciado en Z"
    );
    assert!(water.terrain.volumes().iter().all(|&volume| volume > 0.0));
}

#[test]
fn floor_cache_discards_columns_away_from_the_water() {
    let mut water = WaterSystem::default();
    water.add_source(1, [0.25, 0.25, 0.25], 0.5);
    water.floor_cache.insert((0, 0), 0.0);
    water.floor_cache.insert((50, 50), 0.0); // columna vieja de otra fuente
    water.prune_floor_cache();
    assert!(water.floor_cache.contains_key(&(0, 0)));
    assert!(!water.floor_cache.contains_key(&(50, 50)));
}

#[test]
fn source_cell_precedes_its_neighbors() {
    let mut water = WaterSystem::default();
    water.add_source(1, [0.25, 0.25, 0.25], 0.5);
    let floors = flat_floor(&water);

    water.step(&floors);
    assert_eq!(
        water.cells.len(),
        1,
        "el primer tick solo debe crear el cubo"
    );
    assert!(water.cells.contains_key(&(0, 0, 0)));
    assert!(
        !water.is_animating(),
        "el cubo inicial se muestra entero desde el primer frame"
    );

    water.step(&floors);
    assert!(
        water.cells.len() > 1,
        "las celdas vecinas deben salir en el tick siguiente"
    );
    assert!(water.is_animating());
}

#[test]
fn water_height_flattens_as_it_spreads() {
    let mut water = WaterSystem::default();
    water.add_source(1, [0.25, 0.25, 0.25], 0.5);
    assert_eq!(water.reservoir[&1], SOURCE_VOLUME, "el cubo nace lleno");
    for _ in 0..120 {
        let floors = flat_floor(&water);
        water.step(&floors);
    }
    let source_level = water.cells.get(&(0, 0, 0)).copied().unwrap();
    assert!(
        source_level <= 1,
        "la fuente debe perder altura al repartirse: {source_level}"
    );
    let max_level = water.cells.values().copied().max().unwrap();
    let average_units = water
        .cells
        .values()
        .map(|&level| level as u32 + 1)
        .sum::<u32>()
        / water.cell_count() as u32;
    assert!(
        max_level <= 4 && average_units <= 3,
        "todas las capas deben quedar cerca de la altura mínima: max {max_level}, media {average_units}"
    );
}

#[test]
fn water_falls_until_it_hits_the_floor() {
    let mut water = WaterSystem::default();
    water.add_source(1, [0.25, 4.25, 0.25], 0.5);
    for _ in 0..30 {
        let floors = flat_floor(&water);
        water.step(&floors);
    }
    assert!(
        water
            .cells
            .keys()
            .any(|&(ix, iy, iz)| ix == 0 && iz == 0 && iy == 0),
        "el agua debe llegar al suelo"
    );
    assert!(
        water
            .cells
            .keys()
            .any(|&(ix, iy, iz)| iy == 0 && (ix != 0 || iz != 0)),
        "al llegar al suelo debe extenderse"
    );
}

#[test]
fn buried_source_moves_above_the_terrain() {
    let mut water = WaterSystem::default();
    water.add_source(1, [0.25, 0.25, 0.25], 0.5);
    let floors = flat_floor(&water)
        .into_keys()
        .map(|column| (column, 1.0))
        .collect();
    water.step(&floors);
    let source_cell = water.sources[0].cell;
    assert!(
        source_cell.1 >= 2,
        "la fuente enterrada debe subir sobre el terreno: {source_cell:?}"
    );
    assert!(
        water.cells.contains_key(&source_cell),
        "la fuente debe verter agua en su celda: {source_cell:?}"
    );
}

#[test]
fn removing_the_last_source_empties_the_pool() {
    let mut water = WaterSystem::default();
    water.add_source(1, [0.25, 0.25, 0.25], 0.5);
    for _ in 0..10 {
        let floors = flat_floor(&water);
        water.step(&floors);
    }
    assert!(water.cell_count() > 0);
    water.remove_source(1);
    assert!(water.cell_count() == 0 && water.is_empty());
}
