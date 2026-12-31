use super::*;

/// Eye at 2 m looking down -Z, square 90° view, two cascades split at 50 m.
fn culling(light: Vec3, reach: f32, thresholds: &[f32]) -> ShadowCulling {
    culling_over(f32::NEG_INFINITY, light, reach, thresholds)
}

fn culling_over(floor: f32, light: Vec3, reach: f32, thresholds: &[f32]) -> ShadowCulling {
    let camera = CascadeCamera {
        eye: Vec3::new(0.0, 2.0, 0.0),
        forward: Vec3::NEG_Z,
        right: Vec3::X,
        up: Vec3::Y,
        tan_half_fov_y: 1.0,
        aspect: 1.0,
        near: 0.1,
        shadow_far: 200.0,
    };
    ShadowCulling::new(
        &camera,
        &[50.0, 200.0],
        &[40.0, 200.0],
        1000,
        light,
        reach,
        floor,
        thresholds,
    )
}

fn holds(volume: &CasterVolume, point: Vec3) -> bool {
    volume.intersects_aabb(point, Vec3::splat(0.5))
}

#[test]
fn casters_up_sun_of_the_view_are_kept_and_the_rest_dropped() {
    // Sun behind the camera, 45° up.
    let union = culling(Vec3::new(0.0, 1.0, 1.0), 500.0, &[]).union.unwrap();
    assert!(holds(&union, Vec3::new(0.0, 2.0, -20.0)), "on screen");
    assert!(holds(&union, Vec3::new(0.0, 40.0, 20.0)), "up the sun ray");
    assert!(!holds(&union, Vec3::new(0.0, 2.0, 60.0)), "low behind");
    assert!(
        !holds(&union, Vec3::new(0.0, 2.0, -260.0)),
        "past the reach"
    );
    assert!(
        !holds(&union, Vec3::new(300.0, 2.0, -20.0)),
        "off to the side"
    );

    // Sun in front: its shadows come toward the camera from far away.
    let union = culling(Vec3::new(0.0, 0.2, -1.0), 500.0, &[])
        .union
        .unwrap();
    assert!(holds(&union, Vec3::new(0.0, 60.0, -300.0)));
    assert!(!holds(&union, Vec3::new(0.0, 2.0, 60.0)));
}

#[test]
fn the_reach_bounds_the_sweep() {
    let light = Vec3::new(1.0, 0.1, 0.0);
    let beside = Vec3::new(120.0, 12.0, -20.0);
    let far = culling(light, 500.0, &[]).union.unwrap();
    assert!(holds(&far, beside));
    let near = culling(light, 10.0, &[]).union.unwrap();
    assert!(!holds(&near, beside));
}

#[test]
fn a_shadow_does_not_reach_under_the_scene() {
    let light = Vec3::new(0.0, 1.0, 1.0);
    let low = Vec3::new(120.0, 2.0, -20.0);
    // Its ray only meets the view far below the ground.
    assert!(holds(&culling(light, 500.0, &[]).union.unwrap(), low));
    let grounded = culling_over(0.0, light, 500.0, &[]).union.unwrap();
    assert!(!holds(&grounded, low));
    assert!(
        holds(&grounded, Vec3::new(0.0, 40.0, 20.0)),
        "up the sun ray"
    );
}

#[test]
fn each_cascade_takes_its_slice_and_detail() {
    let shadows = culling(Vec3::Y, 500.0, &[40.0, 100.0, 150.0]);
    let [close, far] = shadows.cascades.as_slice() else {
        panic!("two cascades");
    };
    assert!(holds(&close.volume, Vec3::new(0.0, 2.0, -20.0)));
    assert!(!holds(&close.volume, Vec3::new(0.0, 2.0, -120.0)));
    assert!(holds(&far.volume, Vec3::new(0.0, 2.0, -120.0)));
    // Seen at 50 m from the eye on a corner of the screen, at 26 m of depth.
    assert!(holds(&far.volume, Vec3::new(25.0, 27.0, -30.0)));
    assert!(!holds(&far.volume, Vec3::new(0.0, 2.0, -10.0)));
    assert_eq!((close.level, close.min_radius), (0, 0.0));
    assert_eq!((far.level, far.min_radius), (1, 0.8));

    let full = culling(Vec3::Y, 500.0, &[]);
    assert!(
        full.cascades
            .iter()
            .all(|c| c.level == 0 && c.min_radius == 0.0)
    );
}

#[test]
fn point_light_culling_reaches_only_casters_inside_its_range() {
    let mut lights = PointLightCulling::default();
    assert!(lights.is_empty());
    assert!(!lights.intersects_aabb(Vec3::ZERO, Vec3::ONE));

    lights.set(1, Vec3::new(10.0, 0.0, 0.0), 5.0);
    assert!(!lights.is_empty());
    assert!(lights.intersects_aabb(Vec3::new(14.0, 0.0, 0.0), Vec3::splat(1.0)));
    assert!(!lights.intersects_aabb(Vec3::new(20.0, 0.0, 0.0), Vec3::splat(1.0)));
    assert!(lights.get(1).is_some());
    assert!(lights.get(0).is_none());
}

#[test]
fn point_light_face_test_matches_the_shader_face_wedge() {
    let light = PointLightCull::new(Vec3::ZERO, 20.0, POINT_LIGHT_NEAR, 0.0);
    // Box on +X: face 0, not face 1/2/4.
    let plus_x = Vec3::new(6.0, 0.0, 0.0);
    assert!(light.face_intersects_aabb(0, plus_x, Vec3::splat(1.0)));
    assert!(!light.face_intersects_aabb(1, plus_x, Vec3::splat(1.0)));
    assert!(!light.face_intersects_aabb(2, plus_x, Vec3::splat(1.0)));
    assert!(!light.face_intersects_aabb(4, plus_x, Vec3::splat(1.0)));

    // Beyond range is rejected even on the right face.
    assert!(!light.face_intersects_aabb(0, Vec3::new(25.0, 0.0, 0.0), Vec3::splat(1.0)));
    // Behind the +X face (inside -X) is rejected by face 0.
    assert!(!light.face_intersects_aabb(0, Vec3::new(-6.0, 0.0, 0.0), Vec3::splat(1.0)));

    // AABB crossing face boundaries is accepted by both faces (conservative).
    let corner = Vec3::new(4.0, 0.0, 6.0);
    assert!(light.face_intersects_aabb(0, corner, Vec3::splat(4.0)));
    assert!(light.face_intersects_aabb(4, corner, Vec3::splat(4.0)));
}

#[test]
fn point_light_spans_skip_ranges_outside_the_face() {
    let light = PointLightCull::new(Vec3::ZERO, 20.0, POINT_LIGHT_NEAR, 0.0);
    let range = |start, x, z, radius| CasterRange {
        start,
        count: 100,
        center: Vec3::new(x, 0.0, z),
        half: Vec3::splat(1.0),
        radius,
    };
    let ranges = [
        range(0, 8.0, 0.0, 1.0),
        range(100, 10.0, 0.0, 1.0),
        range(200, -8.0, 0.0, 1.0),
        range(300, 30.0, 0.0, 1.0),
    ];
    let mut plus_x = Vec::new();
    point_light_spans(&ranges, &light, 0, |first, count| {
        plus_x.push((first, count))
    });
    assert_eq!(plus_x, [(0, 200)], "adjacent runs merge; others are culled");
    let mut minus_x = Vec::new();
    point_light_spans(&ranges, &light, 1, |first, count| {
        minus_x.push((first, count))
    });
    assert_eq!(minus_x, [(200, 100)]);
}

#[test]
fn skinned_face_runs_keep_only_contiguous_visible_instances() {
    let light = PointLightCull::new(Vec3::ZERO, 20.0, POINT_LIGHT_NEAR, 0.0);
    let bounds = [
        (Vec3::new(6.0, 0.0, 0.0), Vec3::splat(1.0)),
        (Vec3::new(-6.0, 0.0, 0.0), Vec3::splat(1.0)),
        (Vec3::new(8.0, 0.0, 0.0), Vec3::splat(1.0)),
        (Vec3::new(9.0, 0.0, 0.0), Vec3::splat(1.0)),
    ];
    let mut runs = Vec::new();
    face_instance_runs(&bounds, &light, 0, |first, count| runs.push((first, count)));
    assert_eq!(runs, [(0, 1), (2, 2)]);
}

#[test]
fn point_light_skips_its_host_geometry_inside_the_occluder_sphere() {
    // Fire at the origin with a 0.35 m host bubble (logs/lantern) and near plane.
    let light = PointLightCull::new(Vec3::ZERO, 8.0, 0.35, 0.35);
    // A log/lantern AABB enclosing the flame is the host: excluded.
    assert!(!light.intersects_aabb(Vec3::ZERO, Vec3::splat(0.5)));
    assert!(!light.face_intersects_aabb(0, Vec3::ZERO, Vec3::splat(0.3)));
    // Nearby entities outside the bubble still cast shadows.
    assert!(light.intersects_aabb(Vec3::new(1.0, 0.0, 0.0), Vec3::splat(0.3)));
    assert!(light.face_intersects_aabb(0, Vec3::new(1.0, 0.0, 0.0), Vec3::splat(0.3)));
    // The near plane is carried into the face wedge (used by the projection).
    assert_eq!(light.near, 0.35);
    // A regular Light orb has no occluder bubble.
    let orb = PointLightCull::new(Vec3::ZERO, 8.0, POINT_LIGHT_NEAR, 0.0);
    assert!(orb.intersects_aabb(Vec3::ZERO, Vec3::splat(0.3)));
}

#[test]
fn spans_skip_what_a_cascade_cannot_see() {
    let shadows = culling(Vec3::Y, 500.0, &[40.0, 100.0]);
    let range = |start, z, radius| CasterRange {
        start,
        count: 100,
        center: Vec3::new(0.0, 2.0, z),
        half: Vec3::splat(1.0),
        radius,
    };
    let ranges = [
        range(0, -120.0, 5.0),
        range(100, -130.0, 0.1),
        range(200, -140.0, 5.0),
        range(300, -10.0, 5.0),
    ];
    let spans = |cascade| {
        let mut all = Vec::new();
        caster_spans(&ranges, cascade, |first, count| all.push((first, count)));
        all
    };
    assert_eq!(spans(&shadows.cascades[0]), [(300, 100)]);
    assert_eq!(spans(&shadows.cascades[1]), [(0, 100), (200, 100)]);

    let mut merged = Vec::new();
    push_range(&mut merged, range(0, -10.0, 1.0));
    push_range(&mut merged, range(100, -10.0, 1.0));
    push_range(&mut merged, range(200, -20.0, 1.0));
    assert_eq!(merged.len(), 2);
    assert_eq!(merged[0].count, 200);
}
