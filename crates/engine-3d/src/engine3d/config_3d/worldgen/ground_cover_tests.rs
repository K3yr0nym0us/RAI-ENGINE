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
    assert!(cell.iter().all(|kind| !kind.is_empty()));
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
        positions(&cell[TUFT])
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

#[test]
fn cover_is_only_read_from_versioned_configs() {
    assert_eq!(
        cover_density(r#"{"terrain":{"version":2,"cover":1.0}}"#),
        1.0
    );
    assert_eq!(
        cover_density(r#"{"terrain":{"version":1,"cover":1.0}}"#),
        0.0
    );
    assert_eq!(cover_density(r#"{"terrain":{"version":2}}"#), 0.0);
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
