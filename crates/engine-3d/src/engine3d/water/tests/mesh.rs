use std::collections::HashMap;

use glam::Vec3;

use crate::engine3d::mesh::Vertex;

use super::super::*;
use super::{
    assert_last_row_reaches, filled_water_grid, flat_floor, mesh_position_checksum, triangles,
};

/// Toda la malla (tapa + fila final) sale de un único campo de alturas:
/// un mismo punto de rejilla (incluidos los puntos medios del recorte) tiene
/// una sola altura, compartida por las caras que lo tocan.
#[test]
fn surface_and_final_row_share_the_same_heightfield() {
    let mut water = WaterSystem::default();
    water.add_source(1, [0.25, 0.25, 0.25], 0.5);
    for _ in 0..20 {
        let floors = flat_floor(&water);
        water.step(&floors);
    }
    let floors = flat_floor(&water);
    let (vertices, indices, _, _) = water.build_mesh(&floors, 1.0, 1);
    let cs = water.cell_size();
    // Cuantización fina: el corte del círculo cae en posiciones arbitrarias
    // dentro de la celda, así que agrupar por media celda daría falsos
    // choques entre un vértice mojado y un punto de corte cercano.
    let key = |v: &Vertex| {
        (
            (v.position[0] / cs * 1000.0).round() as i32,
            (v.position[2] / cs * 1000.0).round() as i32,
        )
    };

    let mut heights: HashMap<(i32, i32), f32> = HashMap::new();
    let mut faces = 0;
    for tri in triangles(&vertices, &indices) {
        faces += 1;
        for vertex in tri {
            assert!(
                vertex.normal[1] > 0.0,
                "cara vertical en {:?}: normal {:?}",
                key(vertex),
                vertex.normal
            );
            match heights.get(&key(vertex)) {
                Some(&previous) => assert!(
                    (previous - vertex.position[1]).abs() < 1.0e-5,
                    "altura distinta para el mismo vértice {:?}: {previous} vs {}",
                    key(vertex),
                    vertex.position[1]
                ),
                None => {
                    heights.insert(key(vertex), vertex.position[1]);
                }
            }
        }
    }
    assert!(faces > 4, "el charco debe tener varias caras: {faces}");
}

/// El contorno es circular: los puntos de la orilla están a la misma
/// distancia euclídea de la fuente en todos los sectores, sin huecos. El
/// radio es una celda menor que el alcance del autómata (6 → 5). Con la
/// propagación Manhattan pura el rombo daba ~4.2 en diagonales por 6 en
/// los ejes; ahora todos los sectores rondan el mismo valor.
#[test]
fn border_follows_a_circular_contour() {
    let mut water = WaterSystem::default();
    water.add_source(1, [0.25, 0.25, 0.25], 0.5);
    for _ in 0..20 {
        let floors = flat_floor(&water);
        water.step(&floors);
    }
    let floors = flat_floor(&water);
    let (vertices, _, _, _) = water.build_mesh(&floors, 1.0, 1);
    let cs = water.cell_size();
    let source = &water.sources[0];
    let sx = (source.cell.0 as f32 + 0.5) * cs;
    let sz = (source.cell.2 as f32 + 0.5) * cs;

    const SECTORS: usize = 16;
    let mut sector_radius = [0.0f32; SECTORS];
    let mut contour_points = 0;
    for vertex in &vertices {
        if (vertex.position[1] - EDGE_LIFT).abs() > 1.0e-4 {
            continue;
        }
        contour_points += 1;
        let dx = (vertex.position[0] - sx) / cs;
        let dz = (vertex.position[2] - sz) / cs;
        let angle = dz.atan2(dx);
        let slice = 2.0 * std::f32::consts::PI / SECTORS as f32;
        let sector =
            (((angle + std::f32::consts::PI) / slice).floor() as usize).clamp(0, SECTORS - 1);
        sector_radius[sector] = sector_radius[sector].max(dx.hypot(dz));
    }
    assert!(
        contour_points > 16,
        "pocos puntos de contorno: {contour_points}"
    );
    for (sector, &radius) in sector_radius.iter().enumerate() {
        assert!(radius > 0.0, "hueco en el contorno, sector {sector}");
        assert!(
            (radius - 5.0).abs() < 5.0 * 0.12,
            "sector {sector}: radio {radius}, esperado ~5"
        );
    }
}

/// Dos fuentes cercanas se unen hacia AFUERA: en la bisectriz la orilla
/// llega más lejos que con `min` puro. Con centros a 7 celdas y radio 5,
/// la unión dura daría sqrt(5² − 3.5²) ≈ 3.57 celdas; el redondeo debe
/// superar ese valor para borrar el pico cóncavo.
#[test]
fn nearby_sources_merge_with_an_outward_blend() {
    let mut water = WaterSystem::default();
    water.add_source(1, [0.25, 0.25, 0.25], 0.5);
    water.add_source(2, [3.75, 0.25, 0.25], 0.5);
    for _ in 0..60 {
        let floors = flat_floor(&water);
        water.step(&floors);
    }
    let floors = flat_floor(&water);
    let (vertices, _, _, _) = water.build_mesh(&floors, 1.0, 1);
    let cs = water.cell_size();
    let middle_x = 2.0f32;
    let middle_z = 0.25f32;

    let mut widest_at_seam = 0.0f32;
    let mut points_at_seam = 0;
    for vertex in &vertices {
        if (vertex.position[1] - EDGE_LIFT).abs() > 1.0e-4 {
            continue;
        }
        if (vertex.position[0] - middle_x).abs() > cs * 0.5 {
            continue;
        }
        points_at_seam += 1;
        widest_at_seam = widest_at_seam.max((vertex.position[2] - middle_z).abs() / cs);
    }
    assert!(points_at_seam > 0, "no hay orilla en la unión");
    assert!(
        widest_at_seam > 3.9,
        "la unión quedó cóncava: {widest_at_seam} celdas (min puro daría ~3.57)"
    );
}

/// El charco ya no termina en una línea vertical: la última fila de celdas
/// secas baja en rampa desde la superficie hasta apoyarse justo por encima
/// del suelo, con margen para no hacer z-fighting con el terreno.
#[test]
fn puddle_ends_with_a_sloped_row_instead_of_a_vertical_wall() {
    let mut water = WaterSystem::default();
    water.add_source(1, [0.25, 0.25, 0.25], 0.5);
    for _ in 0..20 {
        let floors = flat_floor(&water);
        water.step(&floors);
    }
    let floors = flat_floor(&water);
    let (vertices, indices, _, _) = water.build_mesh(&floors, 1.0, 1);
    assert_last_row_reaches(
        &water,
        &vertices,
        &indices,
        0.0 + EDGE_LIFT,
        "el charco debe cerrarse con una fila en rampa",
    );
}

/// El margen anti-z-fighting se mide sobre el suelo del raycast, no sobre un
/// suelo imaginario en y=0: con el terreno a otra altura la fila final debe
/// seguir quedando justo por encima de él.
#[test]
fn final_row_clears_a_nonzero_terrain_floor() {
    let mut water = WaterSystem::default();
    water.add_source(1, [0.25, 1.25, 0.25], 0.5);
    let mut floors: HashMap<(i32, i32), f32> = flat_floor(&water)
        .into_keys()
        .map(|column| (column, 1.0))
        .collect();
    for _ in 0..20 {
        water.step(&floors);
        floors = flat_floor(&water)
            .into_keys()
            .map(|column| (column, 1.0))
            .collect();
    }
    let (vertices, indices, _, _) = water.build_mesh(&floors, 1.0, 1);
    assert_last_row_reaches(
        &water,
        &vertices,
        &indices,
        1.0 + EDGE_LIFT,
        "la fila final se superpone con el terreno",
    );
}

#[test]
fn water_lod_step_for_distance_uses_documented_thresholds() {
    assert_eq!(WATER_LOD_STEP2_MIN_DISTANCE_M, 128.0);
    assert_eq!(WATER_LOD_STEP4_MIN_DISTANCE_M, 256.0);
    for (distance, expected_step) in [
        (0.0, 1),
        (64.0, 1),
        (127.9, 1),
        (128.0, 2),
        (200.0, 2),
        (255.9, 2),
        (256.0, 4),
        (10_000.0, 4),
        (f32::INFINITY, 4),
        (f32::NAN, 1),
        (-1.0, 1),
    ] {
        assert_eq!(
            water_lod_step_for_distance(distance),
            expected_step,
            "distancia {distance} m"
        );
    }
}

#[test]
fn lod_step_for_camera_uses_the_water_center() {
    let mut water = WaterSystem::default();
    // Sin fuentes ni celdas no hay centro: paso exacto sin LOD.
    assert_eq!(water.lod_step_for_camera(Vec3::new(9_999.0, 0.0, 0.0)), 1);
    water.add_source(1, [0.25, 0.25, 0.25], 0.5);
    // Sin celdas vivas el centro es el de las fuentes (0,25; 0,25; 0,25).
    assert_eq!(water.lod_step_for_camera(Vec3::new(0.25, 0.25, 0.25)), 1);
    assert_eq!(water.lod_step_for_camera(Vec3::new(200.25, 0.25, 0.25)), 2);
    assert_eq!(water.lod_step_for_camera(Vec3::new(300.25, 0.25, 0.25)), 4);
}

/// Contrato de emisión actual: el paso 1 subdivide cada celda 2×2 con
/// vértices soldados (mismo orden de vértices que la malla gruesa sin
/// soldar, ~4× índices), el paso 2 muestrea bloques de 2×2 celdas y el 4
/// de 4×4, todos soldados. Conteos y checksum fijan este diseño exacto
/// en una rejilla llena; las bandas de ratio admiten el perímetro de la
/// fila final, que escala con el paso.
#[test]
fn lod_step_reduces_vertices_on_full_grid() {
    let (mut water, floors) = filled_water_grid();
    let volume_before: u32 = water.cells.values().map(|&level| level as u32 + 1).sum();

    let (step1_vertices, step1_indices, _, _) = water.build_mesh(&floors, 1.0, 1);
    assert_eq!(step1_vertices.len(), 18_765, "vértices de la línea base");
    assert_eq!(step1_indices.len(), 110_943, "índices de la línea base");
    assert_eq!(
        mesh_position_checksum(&step1_vertices),
        3_252_499_735,
        "paso 1 debe dar el multiset de vértices soldados a media celda"
    );
    // Un paso inválido se trata como 1 (muestreo exacto).
    let (invalid_vertices, _, _, _) = water.build_mesh(&floors, 1.0, 3);
    assert_eq!(invalid_vertices.len(), step1_vertices.len());

    let (step2_vertices, step2_indices, _, _) = water.build_mesh(&floors, 1.0, 2);
    let (step4_vertices, step4_indices, _, _) = water.build_mesh(&floors, 1.0, 4);
    let ratio2 = step2_vertices.len() as f32 / step1_vertices.len() as f32;
    let ratio4 = step4_vertices.len() as f32 / step1_vertices.len() as f32;
    assert!(
        (0.03..=0.16).contains(&ratio2),
        "paso 2 (bloques 2×2 soldados) ≈ 1/15 de paso 1: ratio {ratio2} ({} vértices)",
        step2_vertices.len()
    );
    assert!(
        (0.008..=0.08).contains(&ratio4),
        "paso 4 (bloques 4×4 soldados) ≈ 1/52 de paso 1: ratio {ratio4} ({} vértices)",
        step4_vertices.len()
    );
    eprintln!(
        "water LOD rejilla 64x64: paso1 {} verts/{} idx, paso2 {} verts/{} idx, paso4 {} verts/{} idx",
        step1_vertices.len(),
        step1_indices.len(),
        step2_vertices.len(),
        step2_indices.len(),
        step4_vertices.len(),
        step4_indices.len()
    );
    assert!(step4_vertices.len() < step2_vertices.len() / 2);
    assert!(step2_indices.len() < step1_indices.len() / 2);
    assert!(step4_indices.len() < step2_indices.len() / 2);

    // `water_sync_mesh` copia estos conteos a `WaterStats` (con el paso):
    // así viajan al overlay del editor igual que antes.
    water.record_mesh_stats(step4_vertices.len(), step4_indices.len(), 4);
    assert_eq!(water.stats().mesh_vertices, step4_vertices.len());
    assert_eq!(water.stats().mesh_indices, step4_indices.len());
    assert_eq!(water.stats().mesh_lod_step, 4);

    // Construir la malla no toca el solver: el volumen se conserva.
    let volume_after: u32 = water.cells.values().map(|&level| level as u32 + 1).sum();
    assert_eq!(volume_after, volume_before);
    assert_eq!(water.cell_count(), 64 * 64);
}

/// Superficie nivelada: normales verticales y `uv.y` de profundidad
/// uniforme en el interior, mínima en la orilla apoyada en el suelo.
#[test]
fn surface_normals_are_vertical_on_a_level_surface() {
    let (water, floors) = filled_water_grid();
    let (vertices, _, _, _) = water.build_mesh(&floors, 1.0, 1);
    let interior: Vec<&Vertex> = vertices
        .iter()
        .filter(|v| {
            v.position[0] > 4.0
                && v.position[0] < 28.0
                && v.position[2] > 4.0
                && v.position[2] < 28.0
        })
        .collect();
    assert!(!interior.is_empty(), "sin vértices interiores");
    for vertex in &interior {
        assert!(
            vertex.normal[1] > 0.999
                && vertex.normal[0].abs() < 0.05
                && vertex.normal[2].abs() < 0.05,
            "superficie plana con normal torcida: {:?} en {:?}",
            vertex.normal,
            vertex.position
        );
    }
    let interior_uv_min = interior.iter().map(|v| v.uv[1]).fold(f32::MAX, f32::min);
    assert!(
        interior_uv_min > 0.1,
        "el interior debe salir más hondo que la orilla: uv.y mínimo {interior_uv_min}"
    );
    let edge_uv_max = vertices
        .iter()
        .filter(|v| (v.position[1] - EDGE_LIFT).abs() < 1.0e-4)
        .map(|v| v.uv[1])
        .fold(0.0f32, f32::max);
    assert!(
        edge_uv_max < 0.05,
        "la orilla apoyada en el suelo debe salir somera: uv.y máximo {edge_uv_max}"
    );
}

/// Escalón de niveles en +X: la normal se inclina ladera abajo (-X) en la
/// banda del escalón y vuelve a vertical en las mesetas a ambos lados.
#[test]
fn surface_normals_tilt_downhill_on_a_height_step() {
    let mut water = WaterSystem::default();
    let mut id = 1u64;
    for sz in (2..16).step_by(6) {
        for sx in (2..32).step_by(6) {
            water.add_source(
                id,
                [(sx as f32 + 0.5) * 0.5, 0.25, (sz as f32 + 0.5) * 0.5],
                0.5,
            );
            id += 1;
        }
    }
    for iz in 0..16 {
        for ix in 0..32 {
            let level: u8 = if ix < 16 { 1 } else { 5 };
            water.cells.insert((ix, 0, iz), level);
            water.prev_units.insert((ix, 0, iz), level as u32 + 1);
        }
    }
    water.refresh_query_cache();
    let floors = flat_floor(&water);
    let (vertices, _, _, _) = water.build_mesh(&floors, 1.0, 1);

    let mean_normal_x = |x_min: f32, x_max: f32| -> (usize, f32, f32) {
        let mut count = 0usize;
        let mut sum_x = 0.0f32;
        let mut sum_z = 0.0f32;
        for vertex in &vertices {
            if vertex.position[0] >= x_min
                && vertex.position[0] <= x_max
                && vertex.position[2] >= 3.75
                && vertex.position[2] <= 4.75
            {
                count += 1;
                sum_x += vertex.normal[0];
                sum_z += vertex.normal[2];
                assert!(
                    vertex.normal[1] > 0.9,
                    "normal volcada: {:?}",
                    vertex.normal
                );
            }
        }
        (
            count,
            sum_x / count.max(1) as f32,
            sum_z / count.max(1) as f32,
        )
    };

    // El escalón está en ix=16 (x = 8 m): la banda [7.25, 8.75] baja hacia -X.
    let (count, mean_x, mean_z) = mean_normal_x(7.25, 8.75);
    assert!(count > 10, "pocos vértices en el escalón: {count}");
    assert!(
        mean_x < -0.05,
        "la normal debe inclinarse ladera abajo (-X): nx media {mean_x}"
    );
    assert!(mean_z.abs() < 0.02, "sin pendiente en Z: nz media {mean_z}");

    // Mesetas a ambos lados: de nuevo verticales.
    for (x_min, x_max) in [(2.0f32, 5.0f32), (11.0f32, 14.0f32)] {
        let (count, mean_x, _) = mean_normal_x(x_min, x_max);
        assert!(count > 10, "pocos vértices en meseta: {count}");
        assert!(
            mean_x.abs() < 0.02,
            "meseta plana con nx media {mean_x} en [{x_min}, {x_max}]"
        );
    }
}

/// Una fuente aislada genera un campo simétrico: las normales en puntos
/// especulares respecto al centro se espejan (x cambia de signo).
#[test]
fn surface_normals_mirror_around_an_isolated_source() {
    let mut water = WaterSystem::default();
    water.add_source(1, [0.25, 0.25, 0.25], 0.5);
    for _ in 0..20 {
        let floors = flat_floor(&water);
        water.step(&floors);
    }
    let floors = flat_floor(&water);
    let (vertices, _, _, _) = water.build_mesh(&floors, 1.0, 1);
    let centre = [0.25f32, 0.25f32];
    let nearest = |x: f32, z: f32| -> &Vertex {
        let mut best: Option<(&Vertex, f32)> = None;
        for vertex in &vertices {
            let d = (vertex.position[0] - x).powi(2) + (vertex.position[2] - z).powi(2);
            if best.is_none_or(|(_, best_d)| d < best_d) {
                best = Some((vertex, d));
            }
        }
        let (vertex, dist2) = best.expect("malla vacía");
        assert!(
            dist2.sqrt() < 0.06,
            "sin vértice junto a ({x}, {z}): a {:.3} m",
            dist2.sqrt()
        );
        vertex
    };

    for (ox, oz) in [(0.5f32, 0.25f32), (0.25, 0.5), (0.75, 0.75), (1.0, 0.25)] {
        let here = nearest(centre[0] + ox, centre[1] + oz);
        let mirrored_x = nearest(centre[0] - ox, centre[1] + oz);
        let mirrored_z = nearest(centre[0] + ox, centre[1] - oz);
        assert!(
            (here.normal[0] + mirrored_x.normal[0]).abs() < 0.05
                && (here.normal[2] - mirrored_x.normal[2]).abs() < 0.05
                && (here.normal[1] - mirrored_x.normal[1]).abs() < 0.05,
            "sin espejo en X para ({ox}, {oz}): {:?} vs {:?}",
            here.normal,
            mirrored_x.normal
        );
        assert!(
            (here.normal[2] + mirrored_z.normal[2]).abs() < 0.05
                && (here.normal[0] - mirrored_z.normal[0]).abs() < 0.05
                && (here.normal[1] - mirrored_z.normal[1]).abs() < 0.05,
            "sin espejo en Z para ({ox}, {oz}): {:?} vs {:?}",
            here.normal,
            mirrored_z.normal
        );
    }
}
