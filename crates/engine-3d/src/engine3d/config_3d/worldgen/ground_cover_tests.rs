use super::super::ground_cover_branches::{BRANCH_MODEL, islands, load, unit_size};
use super::super::ground_cover_meshes::{PEBBLE_REACH, TUFT_TEXTURE_SIDE, tuft_texture};
use super::*;

/// Terreno inclinado de 32 m con vértices cada metro, como un chunk.
struct Slope {
    positions: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
    weights: Vec<Weights>,
}

impl Slope {
    fn new(rise: f32, weights: Weights) -> Self {
        const SIDE: u32 = 33;
        let mut slope = Self {
            positions: Vec::new(),
            uvs: Vec::new(),
            indices: Vec::new(),
            weights: vec![weights; WEIGHT_SIDE * WEIGHT_SIDE],
        };
        for z in 0..SIDE {
            for x in 0..SIDE {
                slope.positions.push([x as f32, x as f32 * rise, z as f32]);
                slope.uvs.push([x as f32 / 32.0, z as f32 / 32.0]);
            }
        }
        for z in 0..SIDE - 1 {
            for x in 0..SIDE - 1 {
                let a = z * SIDE + x;
                slope
                    .indices
                    .extend([a, a + SIDE, a + 1, a + 1, a + SIDE, a + SIDE + 1]);
            }
        }
        slope
    }

    fn patch(&self) -> SurfacePatch<'_> {
        SurfacePatch {
            positions: &self.positions,
            uvs: &self.uvs,
            indices: &self.indices,
            offset: Vec3::new(0.0, 5.0, 0.0),
            weights: Some(&self.weights),
            desert_column: false,
        }
    }
}

const GRASS: Weights = [255, 0, 0, 0, 0];
const SNOW: Weights = [0, 0, 0, 255, 0];
const FOREST: Weights = [0, 0, 0, 0, 255];

fn positions(instances: &[InstanceData]) -> Vec<Vec3> {
    instances
        .iter()
        .map(|i| Mat4::from_cols_array_2d(&i.model).w_axis.truncate())
        .collect()
}

#[test]
fn pieces_rest_on_the_surface() {
    let slope = Slope::new(0.3, FOREST);
    let (cell, _) = build_cell((1, 1), &[slope.patch()], 1.0, 1);
    assert!(tufts(&cell).is_empty());
    assert!(branches(&cell) > 0);
    for instances in &cell {
        for p in positions(instances) {
            assert!((8.0..16.0).contains(&p.x) && (8.0..16.0).contains(&p.z));
            let ground = 5.0 + p.x * 0.3;
            assert!((p.y - ground).abs() < 0.05, "{p} sobre {ground}");
        }
    }
}

#[test]
fn a_cell_is_the_same_every_time_it_is_built() {
    let slope = Slope::new(0.1, GRASS);
    let build = || {
        let (cell, _) = build_cell((0, 2), &[slope.patch()], 1.0, 1);
        positions(&tufts(&cell))
    };
    assert_eq!(build(), build());
    assert!(build().len() > 40);
}

#[test]
fn snow_and_walls_stay_bare() {
    let snow = Slope::new(0.1, SNOW);
    let wall = Slope::new(2.0, GRASS);
    for slope in [snow, wall] {
        let (cell, _) = build_cell((1, 1), &[slope.patch()], 2.0, 1);
        assert!(cell.iter().all(Vec::is_empty));
    }
}

fn pebbles(cell: &[Vec<InstanceData>; MESHES]) -> usize {
    cell[PEBBLE].len() + cell[KINDS..TUFT_EXTRA].iter().map(Vec::len).sum::<usize>()
}

fn branches(cell: &[Vec<InstanceData>; MESHES]) -> usize {
    cell[BRANCH].len() + cell[BRANCH_EXTRA..].iter().map(Vec::len).sum::<usize>()
}

fn tufts(cell: &[Vec<InstanceData>; MESHES]) -> Vec<InstanceData> {
    let mut all = cell[TUFT].clone();
    all.extend(cell[TUFT_EXTRA..BRANCH_EXTRA].iter().flatten().copied());
    all
}

/// Splat real del desierto: arena pura, roca de ladera que la tapa en parte o
/// del todo, y la franja de mezcla con la pradera.
#[test]
fn the_desert_biome_has_no_tufts_nor_pebbles() {
    let samples: [(Weights, bool); 4] = [
        ([0, 0, 255, 0, 0], true),
        ([0, 191, 64, 0, 0], true),
        ([0, 255, 0, 0, 0], true),
        ([166, 0, 89, 0, 0], false),
    ];
    for (weights, desert_column) in samples {
        let slope = Slope::new(0.1, weights);
        let patch = SurfacePatch {
            desert_column,
            ..slope.patch()
        };
        let (cell, _) = build_cell((1, 1), &[patch], 2.0, 1);
        assert!(tufts(&cell).is_empty(), "{weights:?}");
        assert_eq!(pebbles(&cell), 0, "{weights:?}");
    }
    // La misma roca fuera del desierto sí tiene piedrecitas.
    let rock = Slope::new(0.1, [0, 255, 0, 0, 0]);
    let (cell, _) = build_cell((1, 1), &[rock.patch()], 2.0, 1);
    assert!(pebbles(&cell) > 0);
}

#[test]
fn pebble_shapes_are_distinct_cheap_and_sit_on_the_ground() {
    let meshes = cover_meshes();
    let shapes: Vec<_> = std::iter::once(&meshes[PEBBLE])
        .chain(&meshes[KINDS..TUFT_EXTRA])
        .collect();
    assert_eq!(shapes.len(), PEBBLE_SHAPES);
    for (i, (vertices, indices)) in shapes.iter().enumerate() {
        assert_eq!(indices.len(), 240);
        let reach = vertices
            .iter()
            .map(|v| Vec2::new(v.position[0], v.position[2]).length())
            .fold(0.0, f32::max);
        assert!((reach - PEBBLE_REACH).abs() < 1.0e-4, "{reach}");
        let low = vertices
            .iter()
            .map(|v| v.position[1])
            .fold(f32::MAX, f32::min);
        assert!(low.abs() < 1.0e-6, "{low}");
        for (other, _) in &shapes[i + 1..] {
            assert!(
                vertices
                    .iter()
                    .zip(other)
                    .any(|(a, b)| a.position != b.position)
            );
        }
    }
}

#[test]
fn tuft_shapes_are_bounded_and_rise_from_the_ground() {
    let meshes = cover_meshes();
    let shapes = std::iter::once(&meshes[TUFT]).chain(&meshes[TUFT_EXTRA..BRANCH_EXTRA]);
    let triangles: Vec<usize> = shapes
        .map(|(vertices, indices)| {
            let low = vertices
                .iter()
                .map(|v| v.position[1])
                .fold(f32::MAX, f32::min);
            assert!(low.abs() < 1.0e-6, "{low}");
            assert!(indices.iter().all(|&i| (i as usize) < vertices.len()));
            indices.len() / 3
        })
        .collect();
    assert_eq!(triangles, [18, 33, 24, 20, 25]);
}

#[test]
fn blades_are_darker_at_the_foot_than_at_the_tip() {
    let texture = tuft_texture();
    let side = TUFT_TEXTURE_SIDE as usize;
    assert_eq!(texture.len(), side * side * 4);
    let green = |row: usize| texture[(row * side + 4) * 4 + 1];
    assert!(green(0) < green(side - 1));
}

#[test]
fn thinning_pebbles_leaves_the_other_pieces_alone() {
    const ROLLS: u32 = 100_000;
    let mut counts = [0u32; KINDS];
    for i in 0..ROLLS {
        let roll = (i as f32 + 0.5) / ROLLS as f32;
        if let Some(kind) = pick_kind(GRASS, false, 1.0, 1.0, 1.0, roll) {
            counts[kind] += 1;
        }
    }
    // Matas 0,75; piedrecitas 0,015 x 0,85; ramas secas 0,005.
    for (kind, expected) in [(TUFT, 75_000), (PEBBLE, 1_275), (BRANCH, 500)] {
        assert!(counts[kind].abs_diff(expected) <= 2, "{counts:?}");
    }
}

#[test]
fn dry_branches_are_far_rarer_on_grass_than_in_forest_and_keep_off_the_desert() {
    let count = |weights, desert_column| {
        (0..100_000)
            .map(|i| (i as f32 + 0.5) / 100_000.0)
            .filter(|&roll| pick_kind(weights, desert_column, 1.0, 1.0, 1.0, roll) == Some(BRANCH))
            .count()
    };
    assert!(count(FOREST, false).abs_diff(2_700) <= 2);
    assert!(count(GRASS, false).abs_diff(500) <= 2);
    // El desierto lo decide el peso de arena del punto (más del 25% entre
    // pradera, arena y bosque), no el bioma de la columna.
    assert_eq!(count([0, 0, 255, 0, 0], false), 0);
    assert_eq!(count([166, 0, 89, 0, 0], false), 0);
}

#[test]
fn tufts_fade_out_into_the_forest() {
    let count = |weights| {
        (0..100_000)
            .map(|i| (i as f32 + 0.5) / 100_000.0)
            .filter(|&roll| pick_kind(weights, false, 1.0, 1.0, 1.0, roll) == Some(TUFT))
            .count()
    };
    assert_eq!(count(FOREST), 0);
    let blend = count([128, 0, 0, 0, 127]);
    assert!(blend > 0 && blend < count(GRASS), "{blend}");
}

#[test]
fn pebbles_gather_in_groups() {
    let factors: Vec<f32> = (0..10_000)
        .map(|i| stone_factor(Vec2::new((i % 100) as f32, (i / 100) as f32) * 0.5))
        .collect();
    let grouped = factors.iter().filter(|&&f| f > 1.0).count();
    assert!((200..2_000).contains(&grouped), "{grouped}");
    // En conjunto no hay más piedras que sin agrupar.
    assert!(factors.iter().sum::<f32>() / 10_000.0 < 1.0);
}
#[test]
fn a_model_splits_into_its_loose_branches_at_unit_length() {
    let vertex = |x: f32, y: f32, u: f32| Vertex {
        position: [x, y, 0.0],
        normal: [0.0, 1.0, 0.0],
        uv: [u, 0.0],
        tangent: [1.0, 0.0, 0.0, 1.0],
    };
    // Dos triángulos unidos por una costura de UV y uno suelto.
    let vertices = [
        vertex(0.0, 0.0, 0.0),
        vertex(2.0, 0.0, 0.0),
        vertex(0.0, 1.0, 0.0),
        vertex(2.0, 0.0, 1.0),
        vertex(0.0, 1.0, 1.0),
        vertex(2.0, 1.0, 1.0),
        vertex(5.0, 0.0, 0.0),
        vertex(6.0, 0.0, 0.0),
        vertex(5.0, 1.0, 0.0),
    ];
    let mut found = islands(&vertices, &[0, 1, 2, 3, 4, 5, 6, 7, 8]);
    let sizes: Vec<usize> = found.iter().map(|(_, indices)| indices.len()).collect();
    assert_eq!(sizes, [6, 3]);
    unit_size(&mut found[0].0);
    let xs = found[0].0.iter().map(|v| v.position[0]);
    assert_eq!(xs.clone().fold(f32::MAX, f32::min), -0.5);
    assert_eq!(xs.fold(f32::MIN, f32::max), 0.5);
}

#[test]
fn dry_branches_without_their_model_are_not_drawn() {
    let mut instances: [Vec<InstanceData>; MESHES] =
        std::array::from_fn(|_| vec![InstanceData::new(Mat4::IDENTITY, 0.0, 1)]);
    apply_detail(&mut instances, [2, 3, 4, 5], None);
    assert!(instances[BRANCH].is_empty() && instances[BRANCH_EXTRA].is_empty());
    assert_eq!(instances[TUFT].len(), 1);
}

#[test]
fn the_bundled_model_holds_the_three_branches() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins/worldgen/assets")
        .join(BRANCH_MODEL);
    let branches = load(&path).unwrap();
    for [near, far] in &branches.shapes {
        assert!(!far.1.is_empty() && far.1.len() <= near.1.len());
        assert!(near.1.len() / 3 <= 700, "{}", near.1.len() / 3);
    }
}
#[test]
fn cover_is_read_from_the_terrain_block() {
    assert_eq!(cover_density(r#"{"terrain":{"cover":1.0}}"#), 1.0);
    assert_eq!(cover_density(r#"{"terrain":{}}"#), 0.0);
    assert_eq!(cover_density(r#"{"seed":1}"#), 0.0);
}

#[test]
fn the_radius_holds_a_bounded_number_of_cells() {
    for center in [Vec2::ZERO, Vec2::new(3.9, 7.9), Vec2::new(-51.0, 12.0)] {
        let cells = wanted_cells(center);
        assert!((30..=45).contains(&cells.len()), "{}", cells.len());
    }
}

/// Coste de rellenar el radio completo; se ejecuta a mano con `--ignored`.
#[test]
#[ignore = "medición"]
fn cost_of_filling_the_radius() {
    let slope = Slope::new(0.1, [180, 30, 0, 0, 45]);
    let started = std::time::Instant::now();
    let mut pieces = 0;
    for z in 0..4 {
        for x in 0..4 {
            let (cell, _) = build_cell((x, z), &[slope.patch()], 1.0, 1);
            pieces += cell.iter().map(Vec::len).sum::<usize>();
        }
    }
    let cell_us = started.elapsed().as_secs_f64() * 1.0e6 / 16.0;
    let triangles: Vec<usize> = cover_meshes().map(|(_, i)| i.len() / 3).to_vec();
    println!(
        "{cell_us:.0} µs por celda, {} piezas por celda, triángulos por tipo {triangles:?}",
        pieces / 16
    );
}
