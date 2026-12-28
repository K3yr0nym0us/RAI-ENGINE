use super::*;
use crate::engine3d::water::shore::tint;

const WORLD: [f32; 4] = [-64.0, -64.0, 64.0, 64.0];

fn element(size: [f32; 2], level: f32) -> MassWater {
    MassWater {
        id: 1,
        position: [0.0, 0.0, 0.0],
        size,
        level,
        color: [0.1, 0.3, 0.4],
    }
}

fn filled(water: MassWater, floor: impl Fn(f32, f32) -> Option<f32>) -> MassBody {
    let mut body = MassBody::element(&water, WORLD);
    let keys: Vec<_> = body.tiles.keys().copied().collect();
    for key in keys {
        body.fill_tile(key, water.level, &floor);
    }
    body
}

#[test]
fn terrain_above_the_level_stays_dry() {
    // A wall east of x = 4 rises above the level.
    let body = filled(element([16.0, 16.0], 1.0), |x, _| {
        Some(if x > 4.0 { 3.0 } else { 0.0 })
    });
    assert!(body.wet(body.index(0.0, 0.0)).is_some());
    assert!(body.wet(body.index(6.0, 0.0)).is_none());
    assert_eq!(body.wet_columns(), 12 * 16);
}

#[test]
fn zero_size_is_a_sea_up_to_the_world_limits() {
    let body = filled(element([0.0, 0.0], 1.0), |_, _| None);
    assert_eq!(body.wet_columns(), 128 * 128);
    assert!(body.wet(body.index(63.5, -63.5)).is_some());
    assert!(body.wet(body.index(70.0, 0.0)).is_none());
}

#[test]
fn large_areas_use_larger_columns() {
    let world = [-1000.0, -1000.0, 1000.0, 1000.0];
    let body = MassBody::element(&element([0.0, 0.0], 1.0), world);
    assert_eq!(body.cell, 4.0);
    assert!(body.tiles.len() <= 17 * 17);
}

#[test]
fn flat_open_water_is_a_few_quads() {
    let body = filled(element([0.0, 0.0], 1.0), |_, _| Some(-10.0));
    let open = mesh::build(&body, (1, 1), 1);
    assert_eq!(open.indices.len(), 6);
    let far = mesh::build(&body, (1, 1), 4);
    assert_eq!(far.indices.len(), 6);
    assert_eq!(open.bounds().0[1], 1.0);
    assert!(tint(11.0) > 0.0);
}

fn column(x: i32, level: f32) -> rai_plugin_api::WgWaterColumn {
    rai_plugin_api::WgWaterColumn {
        x,
        z: 0,
        floor: level - 2.0,
        level,
        flow: [1.0, 0.0],
    }
}

#[test]
fn generated_rivers_slope_and_flow() {
    let mut mass = MassWaters::default();
    mass.set_world(WORLD);
    let columns = [column(0, 2.0), column(1, 1.8), column(2, 1.6)];
    mass.set_generated(&columns, 1.0, [0.0; 3], [0.1, 0.3, 0.4]);
    assert_eq!(mass.surface_at(1.5, 0.5).map(|s| s.0), Some(1.8));
    let surface = mesh::build(&mass.bodies[0], (0, 0), 1);
    // Negative handedness marks flowing water.
    assert!(surface.vertices.iter().any(|v| v.tangent[3] < 0.0));
    mass.clear_generated();
    assert!(mass.is_empty());
}

#[test]
fn distant_river_cells_keep_one_sloped_surface() {
    let mut mass = MassWaters::default();
    mass.set_world(WORLD);
    // 0.11 m per column: 0.88 m between cells of eight columns.
    let columns: Vec<_> = (0..24)
        .flat_map(|x| (0..8).map(move |z| (x, z)))
        .map(|(x, z)| {
            let mut column = column(x, 8.0 - x as f32 * 0.11);
            column.z = z;
            column
        })
        .collect();
    mass.set_generated(&columns, 1.0, [0.0; 3], [0.1, 0.3, 0.4]);
    let surface = mesh::build(&mass.bodies[0], (0, 0), 8);
    // No vertical sides of falls.
    assert!(surface.vertices.iter().all(|v| v.normal[1] > 0.5));
}

#[test]
fn digging_the_bank_extends_generated_water() {
    let mut mass = MassWaters::default();
    mass.set_world(WORLD);
    mass.set_generated(&[column(0, 2.0)], 1.0, [0.0; 3], [0.1, 0.3, 0.4]);
    let body = &mut mass.bodies[0];
    body.reshape([1.0, 0.0, 3.0, 0.9], |_, _| Some(0.0));
    assert!(body.wet((2, 0)).is_some());
    // Ground above the level stays dry.
    body.reshape([-3.0, 0.0, -1.0, 0.9], |_, _| Some(5.0));
    assert!(body.wet((-1, 0)).is_none());
}

#[test]
fn editing_an_element_replaces_it() {
    let mut mass = MassWaters::default();
    mass.set_world(WORLD);
    assert_eq!(mass.put(1, Some(element([8.0, 8.0], 1.0))), None);
    let old = mass.put(1, Some(element([16.0, 16.0], 2.0)));
    assert_eq!(old.map(|w| w.level), Some(1.0));
    assert_eq!((mass.elements().len(), mass.bodies.len()), (1, 1));
    mass.put(1, None);
    assert!(mass.is_empty());
}
