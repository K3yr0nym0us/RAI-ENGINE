use std::collections::HashMap;

use glam::{Vec2, Vec3};

use super::super::constants::liquid_depth_ramp_rgba;
use super::super::system::WaterSystem;
use super::super::*;
use super::rest::{Scene, top_area};

/// Upward triangles of the mesh, projected on XZ.
fn top_triangles(water: &WaterSystem) -> Vec<[Vec2; 3]> {
    let (vertices, indices, _, _) = water.build_mesh();
    indices
        .chunks(3)
        .filter_map(|t| {
            let p = [0, 1, 2].map(|i| Vec3::from(vertices[t[i] as usize].position));
            let up = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero().y;
            (up > 0.5).then(|| p.map(|p| Vec2::new(p.x, p.z)))
        })
        .collect()
}

/// Triangles covering each point of a grid that never lands on their edges.
fn coverage(water: &WaterSystem, min: f32, max: f32) -> Vec<(Vec2, usize)> {
    let triangles = top_triangles(water);
    let mut out = Vec::new();
    let mut x = min + 0.01371;
    while x < max {
        let mut z = min + 0.00913;
        while z < max {
            let p = Vec2::new(x, z);
            let hits = triangles
                .iter()
                .filter(|t| (0..3).all(|i| (t[(i + 1) % 3] - t[i]).perp_dot(p - t[i]) < 0.0))
                .count();
            out.push((p, hits));
            z += 0.0531;
        }
        x += 0.0531;
    }
    out
}

/// Contour segments of a flat spread: edges between two rim vertices that
/// belong to one triangle only.
fn contour(water: &WaterSystem) -> Vec<(Vec2, Vec2)> {
    let (vertices, indices, _, _) = water.build_mesh();
    let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
    for t in indices.chunks(3) {
        for i in 0..3 {
            let (a, b) = (t[i], t[(i + 1) % 3]);
            *edges.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let rim = |i: u32| vertices[i as usize].uv[1] < 0.003;
    let at = |i: u32| {
        let p = vertices[i as usize].position;
        Vec2::new(p[0], p[2])
    };
    edges
        .into_iter()
        .filter(|&((a, b), used)| used == 1 && rim(a) && rim(b))
        .map(|((a, b), _)| (at(a), at(b)))
        .collect()
}

fn spread(cubes: f32) -> Scene {
    let mut scene = Scene::new();
    scene.pour(1, [0.25, 0.25, 0.25], cubes);
    scene
}

#[test]
fn circular_spread_has_a_round_shore_without_staircase() {
    for cubes in [1.0, 2.0, 4.0] {
        let scene = spread(cubes);
        let segments = contour(&scene.water);
        let center = Vec2::splat(0.25);
        let (low, high) = segments
            .iter()
            .map(|s| s.0.distance(center))
            .fold((f32::MAX, 0.0f32), |(l, h), r| (l.min(r), h.max(r)));
        assert!(high - low < 0.4, "{cubes} cubes: radius {low}..{high}");
        let aligned = segments
            .iter()
            .filter(|(a, b)| (a.x - b.x).abs() < 1.0e-3 || (a.y - b.y).abs() < 1.0e-3)
            .count();
        assert!(
            aligned * 5 < segments.len(),
            "{cubes} cubes: {aligned} of {} segments follow the grid",
            segments.len()
        );
        // Each rim point joins two segments that barely turn.
        for &(a, b) in &segments {
            let next: Vec<Vec2> = segments
                .iter()
                .filter(|&&s| s != (a, b))
                .filter_map(|&(c, d)| {
                    if c.distance(b) < 1.0e-4 {
                        Some(d - c)
                    } else if d.distance(b) < 1.0e-4 {
                        Some(c - d)
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(next.len(), 1, "open contour at {b}");
            let turn = (b - a).angle_to(next[0]).abs().to_degrees();
            assert!(turn < 60.0, "{cubes} cubes: {turn} degrees at {b}");
        }
    }
}

#[test]
fn surface_never_overlaps_itself() {
    let mut scene = spread(2.0);
    for flow in [0.3, 0.6, 1.0] {
        scene.water.flow = flow;
        assert!(coverage(&scene.water, -8.0, 8.5).iter().all(|c| c.1 <= 1));
    }
}

#[test]
fn pool_is_watertight_against_its_walls() {
    let mut scene = Scene::new();
    scene.basin(0.0, 5);
    scene.pour(1, [0.25, 0.25, 0.25], 3.0);
    for (p, hits) in coverage(&scene.water, -1.0, 3.5) {
        let inside = p.min_element() > 0.0 && p.max_element() < 2.5;
        // Past the center of a wall column it would show through the wall.
        let beyond = p.min_element() < -0.25 || p.max_element() > 2.75;
        assert!(!inside || hits == 1, "gap or overlap at {p}: {hits}");
        assert!(!beyond || hits == 0, "through the wall at {p}");
    }
    let (vertices, ..) = scene.water.build_mesh();
    assert!(
        vertices.iter().all(|v| v.normal[1] > 0.5),
        "side in a basin"
    );
}

#[test]
fn shore_grows_without_popping() {
    let mut scene = Scene::new();
    scene.water.add_source(1, [0.25, 0.25, 0.25], 0.5);
    scene.tick();
    let mut areas = Vec::new();
    for step in 0..=100 {
        scene.water.flow = step as f32 / 100.0;
        areas.push(top_area(&scene.water));
    }
    let end = areas[100];
    for pair in areas.windows(2) {
        assert!(pair[1] >= pair[0] - 0.01, "shrinks {pair:?}");
        assert!(pair[1] - pair[0] < end * 0.06, "jumps {pair:?} of {end}");
    }
}

#[test]
fn another_cube_grows_the_shore_from_where_it_was() {
    let mut scene = spread(1.0);
    let mut areas = vec![top_area(&scene.water)];
    scene.water.add_source(2, [0.25, 0.25, 0.25], 0.5);
    scene.tick();
    for step in 0..=100 {
        scene.water.flow = step as f32 / 100.0;
        areas.push(top_area(&scene.water));
    }
    let end = areas[areas.len() - 1];
    for pair in areas.windows(2) {
        assert!(pair[1] >= pair[0] - 0.05, "shrinks {pair:?}");
        assert!(pair[1] - pair[0] < end * 0.06, "jumps {pair:?} of {end}");
    }
}

#[test]
fn deep_water_over_a_drop_has_a_side_under_the_contour() {
    // Large columns: the reach holds the water some 20 cm deep.
    let mut scene = Scene::new();
    scene.water.add_source(1, [1.0, 0.25, 1.0], 2.0);
    scene.settle();
    let (vertices, ..) = scene.water.build_mesh();
    let sides: Vec<_> = vertices.iter().filter(|v| v.normal[1] == 0.0).collect();
    assert!(!sides.is_empty());
    assert!(sides.iter().all(|v| v.position[1] >= -0.001));
}

#[test]
fn far_camera_draws_a_coarser_shore() {
    let mut scene = spread(2.0);
    let near = scene.water.build_mesh().0.len();
    assert!(!scene.water.update_detail(Vec3::new(0.0, 5.0, 0.0)));
    assert!(scene.water.update_detail(Vec3::new(400.0, 5.0, 0.0)));
    assert!(scene.water.build_mesh().0.len() < near);
    assert!(!scene.water.update_detail(Vec3::new(400.0, 5.0, 0.0)));
}

/// `WATER_IMAGE=path cargo test ... shore_image -- --ignored`
#[test]
#[ignore = "manual look at the outline"]
fn shore_image() {
    let mut scene = Scene::new();
    scene.boxed([-2.6, 1.0, 1.0], [0.4, 1.0, 1.7]);
    scene.pour(1, [0.25, 0.25, 0.25], 2.0);
    scene.pour(2, [6.25, 0.25, 0.25], 1.0);
    let (vertices, indices, min, max) = scene.water.build_mesh();
    let scale = 1200.0 / (max[0] - min[0]).max(max[2] - min[2]);
    let size = |a: f32| (a * scale) as u32 + 20;
    let under = [60u8, 50, 40];
    let mut image =
        image::RgbImage::from_pixel(size(max[0] - min[0]), size(max[2] - min[2]), under.into());
    let ramp = liquid_depth_ramp_rgba(DEFAULT_LIQUID_COLOR);
    for t in indices.chunks(3) {
        let p = [0, 1, 2].map(|i| {
            let v = &vertices[t[i] as usize];
            let q = Vec2::new(v.position[0] - min[0], v.position[2] - min[2]) * scale + 10.0;
            (q, v.uv[1])
        });
        let area = (p[1].0 - p[0].0).perp_dot(p[2].0 - p[0].0);
        if area.abs() < 1.0e-3 {
            continue;
        }
        let low = p[0].0.min(p[1].0).min(p[2].0);
        let high = p[0].0.max(p[1].0).max(p[2].0);
        for x in low.x as u32..=high.x as u32 {
            for y in low.y as u32..=high.y as u32 {
                let q = Vec2::new(x as f32, y as f32);
                let w = [0, 1, 2].map(|i| {
                    (p[(i + 2) % 3].0 - p[(i + 1) % 3].0).perp_dot(q - p[(i + 1) % 3].0) / area
                });
                if w.iter().all(|&w| w >= -0.001) && x < image.width() && y < image.height() {
                    let v: f32 = (0..3).map(|i| w[i] * p[i].1).sum();
                    let row = (v * 63.0).round().clamp(0.0, 63.0) as usize * 4;
                    let alpha = ramp[row + 3] as f32 / 255.0;
                    let rgb = [0, 1, 2].map(|c| {
                        (ramp[row + c] as f32 * alpha + under[c] as f32 * (1.0 - alpha)) as u8
                    });
                    image.put_pixel(x, y, rgb.into());
                }
            }
        }
    }
    let path = std::env::var("WATER_IMAGE").unwrap_or_else(|_| "water_shore.png".into());
    image.save(path).unwrap();
}
