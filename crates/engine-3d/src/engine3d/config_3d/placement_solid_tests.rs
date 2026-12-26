use glam::{Quat, Vec3};

use super::{Obb, Placement, exit_distance};

const UNIT: ([f32; 3], [f32; 3]) = ([-0.5; 3], [0.5; 3]);

fn cube(center: Vec3, size: f32) -> Obb {
    Obb::from_local_bounds(center, Quat::IDENTITY, Vec3::splat(size), UNIT)
}

fn place(ghost: Obb, contact: Vec3, normal: Vec3, obstacles: &[Obb]) -> Vec3 {
    Placement {
        ghost,
        contact,
        normal,
        obstacles,
        floor: Some(0.0),
        grid_cell: None,
    }
    .solve()
}

fn overlaps(ghost: Obb, position: Vec3, obstacles: &[Obb]) -> bool {
    let ghost = Obb {
        center: position + ghost.center,
        ..ghost
    };
    obstacles
        .iter()
        .any(|obstacle| exit_distance(&ghost, Vec3::Y, obstacle).is_some())
}

#[test]
fn every_face_keeps_the_ghost_flush_outside() {
    let target = cube(Vec3::new(0.0, 5.0, 0.0), 2.0);
    let ghost = cube(Vec3::ZERO, 1.0);
    for normal in [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z] {
        let contact = target.center + normal;
        let position = place(ghost, contact, normal, &[target]);
        assert!(
            position.abs_diff_eq(contact + normal * 0.5, 1e-3),
            "{normal}"
        );
        assert!(!overlaps(ghost, position, &[target]));
    }
}

#[test]
fn ghost_slides_along_the_face_with_the_mouse() {
    let target = cube(Vec3::new(0.0, 1.0, 0.0), 2.0);
    let position = place(
        cube(Vec3::ZERO, 1.0),
        Vec3::new(1.0, 1.7, 0.4),
        Vec3::X,
        &[target],
    );
    assert!(position.abs_diff_eq(Vec3::new(1.5, 1.7, 0.4), 1e-3));
}

#[test]
fn low_point_of_a_side_face_rests_on_the_floor() {
    let target = cube(Vec3::new(0.0, 1.0, 0.0), 2.0);
    let position = place(
        cube(Vec3::ZERO, 1.0),
        Vec3::new(1.0, 0.1, 0.0),
        Vec3::X,
        &[target],
    );
    assert!(position.abs_diff_eq(Vec3::new(1.5, 0.5, 0.0), 1e-3));
}

#[test]
fn rotated_target_is_touched_on_its_tilted_face() {
    let rotation = Quat::from_rotation_y(45_f32.to_radians());
    let target = Obb::from_local_bounds(Vec3::new(0.0, 1.0, 0.0), rotation, Vec3::splat(2.0), UNIT);
    let origin = Vec3::new(10.0, 1.0, 10.0);
    let direction = (target.center - origin).normalize();
    let (distance, normal) = target.ray_entry(origin, direction).expect("hit");
    let ghost = cube(Vec3::ZERO, 1.0);
    let position = place(ghost, origin + direction * distance, normal, &[target]);

    assert!(!overlaps(ghost, position, &[target]));
    let gap = (position - target.center).dot(normal) - ghost.support(normal) - 1.0;
    assert!(gap.abs() < 1e-3, "gap={gap}");
}

#[test]
fn rotated_ghost_with_off_center_pivot_uses_its_real_extent() {
    // Pivot at the feet and 2 m long, lying on its side.
    let bounds = ([-0.25, 0.0, -0.25], [0.25, 2.0, 0.25]);
    let rotation = Quat::from_rotation_z(90_f32.to_radians());
    let ghost = Obb::from_local_bounds(Vec3::ZERO, rotation, Vec3::ONE, bounds);
    let target = cube(Vec3::new(0.0, 1.0, 0.0), 2.0);
    let position = place(ghost, Vec3::new(1.0, 1.0, 0.0), Vec3::X, &[target]);

    assert!(
        position.abs_diff_eq(Vec3::new(3.0, 1.0, 0.0), 1e-3),
        "{position}"
    );
    assert!(!overlaps(ghost, position, &[target]));
}

#[test]
fn aiming_at_the_ground_beside_an_entity_pushes_out_to_touch_it() {
    let target = cube(Vec3::new(0.0, 1.0, 0.0), 2.0);
    let ghost = cube(Vec3::ZERO, 1.0);
    let position = place(ghost, Vec3::new(1.2, 0.0, 0.0), Vec3::Y, &[target]);

    assert!(
        position.abs_diff_eq(Vec3::new(1.5, 0.5, 0.0), 1e-3),
        "{position}"
    );
}

#[test]
fn a_second_obstacle_is_resolved_too() {
    let target = cube(Vec3::new(0.0, 1.0, 0.0), 2.0);
    // Sits where the ghost would go on the +X face.
    let second = cube(Vec3::new(1.5, 1.0, 0.6), 1.0);
    let ghost = cube(Vec3::ZERO, 1.0);
    let obstacles = [target, second];
    let position = place(ghost, Vec3::new(1.0, 1.0, 0.0), Vec3::X, &obstacles);

    assert!(!overlaps(ghost, position, &obstacles), "{position}");
    assert!(
        (position.x - 1.5).abs() < 1e-3,
        "stays on the face: {position}"
    );
    assert!((position.z + 0.4).abs() < 1e-3, "{position}");
}

#[test]
fn a_boxed_in_spot_never_yields_a_penetrating_position() {
    let obstacles: Vec<Obb> = (-3..=3)
        .flat_map(|x| (-3..=3).map(move |z| cube(Vec3::new(x as f32, 0.5, z as f32), 1.0)))
        .collect();
    let ghost = cube(Vec3::ZERO, 1.0);
    let position = place(ghost, Vec3::ZERO, Vec3::Y, &obstacles);

    assert!(!overlaps(ghost, position, &obstacles), "{position}");
    assert!(position.y >= 0.5 - 1e-3);
}

#[test]
fn under_a_face_without_room_moves_out_instead_of_sinking() {
    let target = cube(Vec3::new(0.0, 1.5, 0.0), 2.0);
    let ghost = cube(Vec3::ZERO, 1.0);
    let position = place(ghost, Vec3::new(0.0, 0.5, 0.0), -Vec3::Y, &[target]);

    assert!(!overlaps(ghost, position, &[target]), "{position}");
    assert!(position.y >= 0.5 - 1e-3, "{position}");
}

#[test]
fn grid_snap_only_slides_along_the_face() {
    let target = cube(Vec3::new(0.3, 1.0, 0.0), 2.0);
    let position = Placement {
        ghost: cube(Vec3::ZERO, 1.0),
        contact: Vec3::new(1.3, 1.0, 0.8),
        normal: Vec3::X,
        obstacles: &[target],
        floor: Some(0.0),
        grid_cell: Some(1.0),
    }
    .solve();

    // X stays flush with the face; Z snaps an edge to the grid.
    assert!(
        position.abs_diff_eq(Vec3::new(1.8, 1.0, 0.5), 1e-3),
        "{position}"
    );
}
