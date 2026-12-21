use super::light_matrix::{
    light_shadow_extent_for, light_up_for_cardinal, light_view_proj_for_bounds,
    light_view_proj_from,
};
use super::shadow::{
    DEFAULT_LIGHT_COLOR, SHADOW_CASTER_MARGIN_MIN_M, shadow_caster_margin_from,
    shadow_grazing_scale, shadow_ortho_extent_m, shadow_world_texel_from,
};
use super::sun::{
    SUN_CYCLE_SECONDS_PER_UNIT, SUN_HALO_REFERENCE_DISTANCE_M, SunRiseCardinal,
    TWILIGHT_BAND_FRACTION, day_factor, sun_color_for_sun_height, sun_cycle_direction,
    sun_halo_radius_m, sun_local_direction, sun_orbit_center, sun_orbit_distance_from,
    sun_phase_from_direction, sun_position_from_bounds, sun_world_y,
};
use crate::engine3d::config_3d::world_bounds::{SKY_SPHERE_RADIUS, WorldBounds3D};
use glam::{Mat4, Vec3};

#[test]
fn shadow_ortho_matches_world_aabb_diagonal() {
    let radius = 50.0;
    let expected = (radius * 2.0 * 3.0_f32.sqrt()).max(48.0) * 0.55;
    assert!((shadow_ortho_extent_m(radius) - expected).abs() < 1e-5);
}

#[test]
fn caster_margin_grows_with_grazing_sun() {
    let high = shadow_caster_margin_from(32.0, 1.0, None, true);
    let low = shadow_caster_margin_from(32.0, 0.05, None, true);
    assert!(low > high, "rasante {low} debe ser mayor que cenit {high}");
    assert!(high >= SHADOW_CASTER_MARGIN_MIN_M);
}

#[test]
fn caster_margin_can_be_disabled_or_overridden() {
    assert_eq!(shadow_caster_margin_from(32.0, 0.05, None, false), 0.0);
    assert_eq!(
        shadow_caster_margin_from(32.0, 0.05, Some(17.0), true),
        17.0
    );
    assert_eq!(shadow_caster_margin_from(32.0, 0.05, Some(-4.0), true), 0.0);
}

#[test]
fn caster_margin_never_exceeds_twice_the_shadow_extent() {
    let extent = shadow_ortho_extent_m(900.0) * shadow_grazing_scale(0.0);
    let margin = shadow_caster_margin_from(900.0, 0.0, None, true);
    assert!(
        margin <= extent * 2.0 + 1e-4,
        "{margin} vs {}",
        extent * 2.0
    );
}

#[test]
fn shadow_texel_grows_with_world_and_shrinks_with_map() {
    let small = shadow_world_texel_from(shadow_ortho_extent_m(50.0), 1024);
    let large = shadow_world_texel_from(shadow_ortho_extent_m(250.0), 1024);
    let fine = shadow_world_texel_from(shadow_ortho_extent_m(250.0), 4096);
    assert!(large > small);
    assert!(fine < large);
    assert!(small > 0.05 && small < 1.0);
}

#[test]
fn sun_orbit_radius_is_fixed_to_the_sky_sphere_for_every_world() {
    // El radio ya NO se calcula con la diagonal de la caja: un mundo con
    // techo alto y laterales bajos no debe acercar el sol.
    let worlds = [
        ("por defecto", WorldBounds3D::default()),
        ("pequeño", WorldBounds3D::new_square(30.0)),
        ("grande", WorldBounds3D::new_square(2000.0)),
        (
            "techo alto",
            WorldBounds3D::with_faces(20.0, 20.0, 20.0, 20.0, 640.0),
        ),
    ];
    for (name, bounds) in worlds {
        let distance = sun_orbit_distance_from(&bounds);
        let sky_radius = bounds.sky_uniform().center_radius[3];
        assert!(
            (distance - SKY_SPHERE_RADIUS * 0.85).abs() < 1e-3,
            "{name}: radio {distance} != 1360"
        );
        assert!(
            distance < sky_radius,
            "{name}: el sol debe quedar dentro de la esfera ({distance} < {sky_radius})"
        );
    }
}

#[test]
fn sun_orbit_radius_is_constant_for_every_phase() {
    // Si el sol pareciera acercarse al bajar sería perspectiva, no geometría.
    let bounds = WorldBounds3D::default();
    let center = sun_orbit_center(&bounds);
    let distance = sun_orbit_distance_from(&bounds);
    for phase in [0.0, 0.1, 0.25, 0.5, 0.75] {
        let position = sun_position_from_bounds(&bounds, phase, SunRiseCardinal::East);
        let radius = (position - center).length();
        assert!(
            (radius - distance).abs() < 1e-3,
            "fase {phase}: radio {radius} != {distance}"
        );
    }
}

#[test]
fn sun_halo_keeps_its_angular_size_at_the_fixed_orbit() {
    let orbit = sun_orbit_distance_from(&WorldBounds3D::default());
    let reference = sun_halo_radius_m(1.0, SUN_HALO_REFERENCE_DISTANCE_M);
    let current = sun_halo_radius_m(1.0, orbit);

    // Misma relación radio/distancia: el tamaño aparente no cambia aunque
    // la órbita pase de ~88 m a 1360 m.
    let ratio_ref = reference / SUN_HALO_REFERENCE_DISTANCE_M;
    let ratio_now = current / orbit;
    assert!(
        (ratio_now - ratio_ref).abs() < 1e-6,
        "tamaño angular {ratio_now} != {ratio_ref}"
    );
    assert!(
        current > reference * 10.0,
        "halo {current} no escaló con la órbita {orbit}"
    );
    // La escala del transform sigue pudiendo agrandar el halo.
    assert!(sun_halo_radius_m(2.0, orbit) > current);
}

#[test]
fn sun_orbit_center_is_on_the_ground_with_a_tall_world() {
    // 1000 m de altura pedida (el constructor la limita a 640) no debe
    // desplazar el ancla: el sol orbita alrededor del suelo.
    let bounds = WorldBounds3D::with_faces(80.0, 30.0, 60.0, 20.0, 1000.0);
    let center = sun_orbit_center(&bounds);
    assert!(
        center.y.abs() < 1e-6,
        "el centro debe estar en y=0: {center}"
    );
    assert!((center.x - bounds.center().x).abs() < 1e-6);
    assert!((center.z - bounds.center().z).abs() < 1e-6);
    // El centro de la CAJA sí está a media altura: no es el que buscamos.
    let box_center = (bounds.min_corner() + bounds.max_corner()) * 0.5;
    assert!(box_center.y > 0.0);
    assert!((box_center.y - center.y).abs() > 1.0);
}

#[test]
fn light_camera_looks_at_ground_center() {
    let bounds = WorldBounds3D::with_faces(50.0, 50.0, 50.0, 50.0, 1000.0);
    let ground = sun_orbit_center(&bounds);
    let dir = sun_cycle_direction(0.0, SunRiseCardinal::East); // sol en el horizonte
    let extent = light_shadow_extent_for(&bounds, dir.y);
    let m = light_view_proj_for_bounds(&bounds, dir, extent, 1024, SunRiseCardinal::East);

    // Reconstruimos un punto del centro de la imagen: el eje de la cámara
    // de luz debe pasar por el suelo, no por media altura.
    let inv = Mat4::from_cols_array_2d(&m).inverse();
    let p = inv * glam::Vec4::new(0.0, 0.0, 0.0, 1.0);
    let p = Vec3::new(p.x / p.w, p.y / p.w, p.z / p.w);
    assert!(
        p.y.abs() < 1e-3,
        "la cámara de luz mira a y={}, no al suelo",
        p.y
    );
    assert!((p.z - ground.z).abs() < 1e-3);
    assert!((p.y - bounds.height * 0.5).abs() > 1.0);
}

#[test]
fn shadow_extent_covers_the_world_from_the_ground_center() {
    // Con el ancla en el suelo la tapa alta queda más lejos: la ortho debe
    // seguir conteniendo las 8 esquinas para cualquier altura del sol.
    let bounds = WorldBounds3D::with_faces(50.0, 50.0, 50.0, 50.0, 640.0);
    let min = bounds.min_corner();
    let max = bounds.max_corner();
    for dy in [0.0_f32, 0.5, 1.0] {
        let dir = Vec3::new((1.0 - dy * dy).sqrt(), dy, 0.0);
        let extent = light_shadow_extent_for(&bounds, dir.y);
        let m = light_view_proj_for_bounds(&bounds, dir, extent, 1024, SunRiseCardinal::East);
        let proj = Mat4::from_cols_array_2d(&m);
        for x in [min.x, max.x] {
            for y in [min.y, max.y] {
                for z in [min.z, max.z] {
                    let c = proj * glam::Vec4::new(x, y, z, 1.0);
                    let (nx, ny, nz) = (c.x / c.w, c.y / c.w, c.z / c.w);
                    assert!(nx.abs() <= 1.0 + 1e-4, "x={nx} fuera de la ortho");
                    assert!(ny.abs() <= 1.0 + 1e-4, "y={ny} fuera de la ortho");
                    assert!(
                        (-1.0..=1.0).contains(&nz),
                        "z={nz} fuera del rango de profundidad"
                    );
                }
            }
        }
    }
}

#[test]
fn sun_cycle_phase_maps_to_a_full_orbit_and_back() {
    for cardinal in [
        SunRiseCardinal::East,
        SunRiseCardinal::North,
        SunRiseCardinal::West,
        SunRiseCardinal::South,
    ] {
        for phase in [0.0, 0.125, 0.25, 0.5, 0.75, 0.999] {
            let dir = sun_cycle_direction(phase, cardinal);
            assert!((dir.length() - 1.0).abs() < 1e-5);
            assert!((sun_phase_from_direction(dir, cardinal) - phase).abs() < 1e-4);
        }
    }
    // El ciclo cubre la vuelta completa: hay fases sobre y bajo el horizonte.
    assert!(sun_cycle_direction(0.25, SunRiseCardinal::East).y > 0.0);
    assert!(sun_cycle_direction(0.75, SunRiseCardinal::East).y < 0.0);
}

#[test]
fn sun_reaches_the_bottom_of_the_world_without_sideways_drift() {
    let bounds = WorldBounds3D::default();
    let center = sun_orbit_center(&bounds);
    let distance = sun_orbit_distance_from(&bounds);

    for cardinal in [
        SunRiseCardinal::East,
        SunRiseCardinal::North,
        SunRiseCardinal::West,
        SunRiseCardinal::South,
    ] {
        let lowest = sun_cycle_direction(0.75, cardinal);
        // El punto más bajo está exactamente bajo el centro (sin deriva XZ).
        assert!(
            (lowest.x).abs() < 1e-5 && (lowest.z).abs() < 1e-5,
            "el sol se desvía de la vertical: {lowest:?}"
        );
        assert!((lowest.y + 1.0).abs() < 1e-5);

        let position = center + lowest * distance;
        assert!(position.y < 0.0, "el sol debe bajar bajo el suelo");
        assert!((position.x - center.x).abs() < 1e-4);
        assert!((position.z - center.z).abs() < 1e-4);
    }
}

#[test]
fn sun_rise_cardinal_matches_the_world_compass() {
    let east = sun_cycle_direction(0.0, SunRiseCardinal::East);
    let north = sun_cycle_direction(0.0, SunRiseCardinal::North);
    let west = sun_cycle_direction(0.0, SunRiseCardinal::West);
    let south = sun_cycle_direction(0.0, SunRiseCardinal::South);
    assert!((east.x - 1.0).abs() < 1e-5); // +X = Este
    assert!((north.z + 1.0).abs() < 1e-5); // -Z = Norte
    assert!((west.x + 1.0).abs() < 1e-5); // -X = Oeste
    assert!((south.z - 1.0).abs() < 1e-5); // +Z = Sur
}

#[test]
fn sun_goes_below_the_world_at_night() {
    // Con la órbita centrada en el suelo, el punto más bajo queda por
    // debajo de y = 0 para cualquier tamaño de mundo.
    for bounds in [
        WorldBounds3D::default(),
        WorldBounds3D::with_faces(5.0, 5.0, 5.0, 5.0, 10.0),
        WorldBounds3D::with_faces(1000.0, 1000.0, 1000.0, 1000.0, 2000.0),
    ] {
        let center = sun_orbit_center(&bounds);
        let distance = sun_orbit_distance_from(&bounds);
        let lowest_y = center.y + sun_cycle_direction(0.75, SunRiseCardinal::East).y * distance;
        assert!(
            lowest_y < 0.0,
            "el sol debe ponerse bajo el suelo (y={lowest_y:.1})"
        );
        // Y seguir dentro de la esfera de cielo en todo momento.
        let radius = bounds.sky_uniform().center_radius[3];
        assert!(distance < radius);
    }
}

#[test]
fn sun_cycle_ui_2000_means_two_hours() {
    assert!((2000.0 * SUN_CYCLE_SECONDS_PER_UNIT - 7200.0).abs() < 1e-3);
}

#[test]
fn horizon_uses_the_sun_height_not_dir_y() {
    let bounds = WorldBounds3D::default();
    let distance = sun_orbit_distance_from(&bounds);

    // Fase 0.25: mediodía, sol en lo alto → día pleno.
    let noon = sun_cycle_direction(0.25, SunRiseCardinal::East);
    let noon_y = sun_world_y(&bounds, noon, distance);
    assert!(noon_y > 0.0);
    assert!((day_factor(noon_y, distance) - 1.0).abs() < 1e-5);

    // Fase 0.5: puesta exacta en el suelo (y = 0) → el sol todavía está
    // arriba, así que el cielo sigue a pleno día; el crepúsculo empieza a
    // partir del horizonte, no medio cielo antes.
    let horizon = sun_cycle_direction(0.5, SunRiseCardinal::East);
    let horizon_y = sun_world_y(&bounds, horizon, distance);
    // f32 redondea π, así que sin(π) no es exactamente 0 (≈1e-4 m a 1360 m).
    assert!(horizon_y.abs() < 1e-2);
    assert!((day_factor(horizon_y, distance) - 1.0).abs() < 1e-5);

    // Solo se oscurece del todo cuando el sol baja bajo el suelo.
    let dusk = sun_cycle_direction(0.62, SunRiseCardinal::East);
    let dusk_y = sun_world_y(&bounds, dusk, distance);
    assert!(dusk_y < 0.0);
    assert!(day_factor(dusk_y, distance) < 1e-5);
}

#[test]
fn sun_sets_at_the_horizon_when_dir_y_is_zero() {
    let bounds = WorldBounds3D::with_faces(1000.0, 1000.0, 1000.0, 1000.0, 1000.0);
    let distance = sun_orbit_distance_from(&bounds);

    let y = sun_world_y(&bounds, Vec3::X, distance);
    assert!(
        y.abs() < 1e-6,
        "con dir.y = 0 el sol debe estar en el suelo (y={y})"
    );
    // La posición orbital confirma la misma altura en el amanecer.
    let pos = sun_position_from_bounds(&bounds, 0.0, SunRiseCardinal::East);
    assert!((pos.y - y).abs() < 1e-5);
    // Y no depende de la altura del mundo.
    assert!(sun_world_y(&WorldBounds3D::default(), Vec3::X, distance).abs() < 1e-6);
}

#[test]
fn sun_tint_band_scales_with_the_fixed_orbit() {
    let bounds = WorldBounds3D::default();
    let distance = sun_orbit_distance_from(&bounds);
    let band = distance * 0.08;
    assert!((band - 108.8).abs() < 1e-3);

    // El tinte solo aparece cerca del suelo (~109 m), no desde 400 m.
    let tint = |y: f32| sun_color_for_sun_height(y, distance, Vec3::NEG_X).z;
    assert!((tint(band) - DEFAULT_LIGHT_COLOR.z).abs() < 1e-3);
    assert!(tint(0.0) < DEFAULT_LIGHT_COLOR.z);
    assert!((tint(band * 5.0) - DEFAULT_LIGHT_COLOR.z).abs() < 1e-6);
}

#[test]
fn day_factor_keeps_the_day_lit_until_the_sun_sets_and_fades_below() {
    let bounds = WorldBounds3D::default();
    let distance = sun_orbit_distance_from(&bounds);

    // Mientras el sol está sobre el suelo (dir.y >= 0) no hay
    // oscurecimiento del cielo: la luz directa ya cae con N·L.
    for dir_y in [1.0_f32, 0.8, 0.6, 0.4, 0.2, 0.0] {
        let factor = day_factor(dir_y * distance, distance);
        assert!(
            (factor - 1.0).abs() < 1e-5,
            "dir.y={dir_y}: el cielo se apaga con el sol sobre el suelo ({factor})"
        );
    }

    // Bajo el horizonte el crepúsculo es monótono, sin saltos, y acaba en noche.
    let mut previous = 1.0;
    let mut y = 0.0;
    while y >= -distance * 0.25 {
        let factor = day_factor(y, distance);
        assert!(
            factor <= previous + 1e-6,
            "el crepúsculo se encendió al bajar el sol en y={y}: {previous} → {factor}"
        );
        assert!(
            previous - factor < 0.2,
            "salto de brillo en y={y}: {previous} → {factor}"
        );
        previous = factor;
        y -= distance * 0.01;
    }
    assert!(
        previous < 1e-4,
        "de noche debería quedar apagado: {previous}"
    );

    // El punto medio cae bajo el suelo, no en el horizonte.
    let half = day_factor(-distance * TWILIGHT_BAND_FRACTION * 0.5, distance);
    assert!(
        (half - 0.5).abs() < 1e-5,
        "el crepúsculo debe repartirse bajo el horizonte: {half}"
    );
}

#[test]
fn sun_color_is_white_at_dawn_and_reddish_at_dusk() {
    let bounds = WorldBounds3D::default();
    let distance = sun_orbit_distance_from(&bounds);
    let color_at = |phase: f32| {
        let local = sun_local_direction(phase);
        sun_color_for_sun_height(sun_world_y(&bounds, local, distance), distance, local)
    };

    let dawn = color_at(0.93); // subiendo, cerca del suelo
    let dusk = color_at(0.58); // bajando, cerca del suelo
    let noon = color_at(0.25);

    // Amanecer: blanco (canal azul sube respecto al neutro).
    assert!(dawn.z > DEFAULT_LIGHT_COLOR.z);
    // Puesta: rojizo (cae el azul, sube el rojo).
    assert!(dusk.z < DEFAULT_LIGHT_COLOR.z);
    assert!(dusk.x >= dawn.x);
    // Mediodía (fase 0.25): color neutro histórico.
    assert!((noon - DEFAULT_LIGHT_COLOR).length() < 1e-5);
    // Fase 0.5 ya es la puesta (sol en el suelo): rojizo, no neutro.
    assert!(color_at(0.5).z < DEFAULT_LIGHT_COLOR.z);
}

#[test]
fn shadow_extent_grows_at_grazing_angles() {
    assert!((shadow_grazing_scale(1.0) - 1.0).abs() < 1e-6);
    assert!(shadow_grazing_scale(0.1) > shadow_grazing_scale(0.5));
    assert!(shadow_grazing_scale(0.5) > 1.0);
}

#[test]
fn light_up_is_fixed_per_cardinal() {
    // El eje up sale del plano de órbita del sol: nunca depende de dir.y.
    assert_eq!(light_up_for_cardinal(SunRiseCardinal::East), Vec3::Z);
    assert_eq!(light_up_for_cardinal(SunRiseCardinal::West), Vec3::Z);
    assert_eq!(light_up_for_cardinal(SunRiseCardinal::North), Vec3::X);
    assert_eq!(light_up_for_cardinal(SunRiseCardinal::South), Vec3::X);
}

#[test]
fn light_view_proj_follows_the_sun_direction() {
    let center = Vec3::new(0.0, 10.0, 0.0);
    let east = light_view_proj_from(center, Vec3::X, 100.0, 1024, Vec3::Z);
    let west = light_view_proj_from(center, Vec3::NEG_X, 100.0, 1024, Vec3::Z);
    let zenith = light_view_proj_from(center, Vec3::Y, 100.0, 1024, Vec3::Z);

    assert_ne!(
        east, west,
        "la matriz debe cambiar al mover el sol al otro lado"
    );
    assert_ne!(east, zenith);
    assert_ne!(west, zenith);
}

#[test]
fn light_basis_does_not_flip_across_zenith_threshold() {
    // El antiguo `up = if |dir.y| > 0.99 { X } else { Y }` giraba la base
    // 180° al cruzar 0.99, reflejando el shadow map. Con up fijo (normal de
    // la órbita) la proyección de un punto debe variar suave en todo el barrido.
    let center = Vec3::new(0.0, 50.0, 0.0);
    let extent = 60.97;
    let p = Vec3::new(5.0, 1.0, 5.0);
    let mut prev: Option<f32> = None;
    for i in 0..200 {
        let a = i as f32 / 199.0;
        let dy = 0.98 + a * 0.019; // 0.98 → 0.999, cruzando el viejo umbral 0.99
        let dx = -(1.0 - dy * dy).sqrt();
        let dir = Vec3::new(dx, dy, 0.0);
        let m = light_view_proj_from(center, dir, extent, 1024, Vec3::Z);
        let clip_x = m[0][0] * p.x + m[1][0] * p.y + m[2][0] * p.z + m[3][0];
        if let Some(prev_x) = prev {
            assert!(
                (clip_x - prev_x).abs() < 0.01,
                "la base de la luz giró de golpe en dir.y={dy}"
            );
        }
        prev = Some(clip_x);
    }
}

#[test]
fn shadow_anchor_lands_on_texel_center() {
    // El centro del suelo debe caer siempre en un centro de texel del shadow
    // map, aunque la dirección del sol varíe: asi la rejilla no se desliza
    // subpíxel y el depth comparison no oscila (temblor de la sombra).
    let center = Vec3::new(0.0, 50.0, 0.0);
    let extent = 60.97;
    let map = 1024u32;
    let half = map as f32 * 0.5;
    let anchor = glam::Vec4::new(center.x, 0.0, center.z, 1.0);
    for i in 0..256 {
        let n = i as f32 * 1e-5;
        let dir = Vec3::new(-0.05 + n, 0.998 + n * 0.1, 0.0).normalize();
        let m = light_view_proj_from(center, dir, extent, map, Vec3::Z);
        let clip_x = m[0][0] * anchor.x + m[1][0] * anchor.y + m[2][0] * anchor.z + m[3][0];
        let clip_y = m[0][1] * anchor.x + m[1][1] * anchor.y + m[2][1] * anchor.z + m[3][1];
        let clip_w = m[0][3] * anchor.x + m[1][3] * anchor.y + m[2][3] * anchor.z + m[3][3];
        let px = (clip_x / clip_w) * half;
        let py = (clip_y / clip_w) * half;
        assert!(
            (px - px.round()).abs() < 1e-3,
            "el ancla no cae en centro de texel en X (px={px})"
        );
        assert!(
            (py - py.round()).abs() < 1e-3,
            "el ancla no cae en centro de texel en Y (py={py})"
        );
    }
}
