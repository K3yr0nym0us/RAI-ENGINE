//! F7: distribución de blueprints (scatter) — reglas nunca violadas,
//! máximos respetados y determinismo.

use glam::Vec2;

use rai_worldgen::config::WorldGenConfig;
use rai_worldgen::field::DensityField;
use rai_worldgen::planner::FeatureKind;
use rai_worldgen::scatter::{
    ScatterCluster, ScatterRules, biome_name, blueprint_hash, is_tree_blueprint, scatter,
    summit_weight, thin_summit_trees,
};
use rai_worldgen::water::generate_water;

fn scatter_config() -> WorldGenConfig {
    let mut config = WorldGenConfig {
        seed: 31415,
        ..WorldGenConfig::default()
    };
    config.bounds.width = 512.0;
    config.bounds.length = 512.0;
    config.bounds.height = 128.0;
    config.biomes.grassland = true;
    config.biomes.forest = true;
    config.biomes.desert = true;
    config.biomes.snow = true;
    config
}

fn base_rules() -> ScatterRules {
    ScatterRules {
        biomes: Vec::new(),
        altitude_min: 0.0,
        altitude_max: f32::MAX,
        max_slope_deg: 90.0,
        max_instances: 200,
        density: 1.0,
        scale_min: 1.0,
        scale_max: 1.0,
        random_rotation: true,
        min_distance: 6.0,
        cluster: ScatterCluster::default(),
        aquatic: false,
    }
}

#[test]
fn scatter_is_deterministic_per_blueprint() {
    let config = scatter_config();
    let field = DensityField::new(&config);
    let rules = base_rules();
    let hash = blueprint_hash("model_tree_oak_01");
    let a = scatter(&field, &config, &rules, hash, None);
    let b = scatter(&field, &config, &rules, hash, None);
    assert_eq!(a, b, "mismo seed+reglas ⇒ mismas colocaciones");
    // Blueprints distintos ⇒ secuencias distintas (mayormente).
    let other = scatter(
        &field,
        &config,
        &rules,
        blueprint_hash("model_rock_02"),
        None,
    );
    let same_positions = a
        .iter()
        .zip(&other)
        .filter(|(p, q)| p.position == q.position)
        .count();
    assert!(
        same_positions < a.len() / 2,
        "blueprints distintos deben descorrelacionarse ({same_positions} iguales)"
    );
}

#[test]
fn density_caps_the_instance_quota() {
    let config = scatter_config();
    let field = DensityField::new(&config);
    let mut rules = base_rules();
    rules.max_instances = 80;
    rules.density = 0.5;
    rules.max_slope_deg = 90.0;
    let out = scatter(&field, &config, &rules, blueprint_hash("bp-density"), None);
    assert!(
        out.len() <= 40,
        "density 0.5 debe recortar el cupo, devolvió {}",
        out.len()
    );
    assert!(
        !out.is_empty(),
        "con terreno amplio debe colocar alguna instancia"
    );
}

#[test]
fn max_instances_is_a_hard_limit() {
    let config = scatter_config();
    let field = DensityField::new(&config);
    let mut rules = base_rules();
    rules.max_instances = 50;
    let out = scatter(&field, &config, &rules, blueprint_hash("bp"), None);
    assert!(out.len() <= 50, "el scatter devolvió {} (> 50)", out.len());
    rules.max_instances = 10_000;
    rules.density = 1.0;
    let out = scatter(&field, &config, &rules, blueprint_hash("bp"), None);
    assert!(out.len() <= 10_000);
}

#[test]
fn min_distance_is_respected() {
    let config = scatter_config();
    let field = DensityField::new(&config);
    let mut rules = base_rules();
    rules.min_distance = 10.0;
    rules.max_instances = 400;
    let out = scatter(&field, &config, &rules, blueprint_hash("bp"), None);
    assert!(
        out.len() >= 50,
        "el mundo debería admitir >50 objetos a 10 m"
    );
    for (i, a) in out.iter().enumerate() {
        for b in out.iter().skip(i + 1) {
            let d =
                Vec2::new(a.position[0] - b.position[0], a.position[2] - b.position[2]).length();
            assert!(
                d >= 10.0 - 0.01,
                "colocaciones a {d} m violan la distancia mínima de 10 m"
            );
        }
    }
}

#[test]
fn slope_constraint_is_respected() {
    let config = scatter_config();
    let field = DensityField::new(&config);
    let mut rules = base_rules();
    rules.max_slope_deg = 15.0; // Solo zonas llanas.
    rules.max_instances = 500;
    let out = scatter(&field, &config, &rules, blueprint_hash("bp"), None);
    assert!(!out.is_empty());
    for p in &out {
        let eps = 2.0;
        let gx = (field.height_at(p.position[0] + eps, p.position[2])
            - field.height_at(p.position[0] - eps, p.position[2]))
            / (2.0 * eps);
        let gz = (field.height_at(p.position[0], p.position[2] + eps)
            - field.height_at(p.position[0], p.position[2] - eps))
            / (2.0 * eps);
        let slope = gx.hypot(gz).atan().to_degrees();
        assert!(
            slope <= 15.0 + 0.5,
            "colocación en pendiente {slope:.1}° (> 15°)"
        );
    }
}

#[test]
fn altitude_constraint_is_respected() {
    let config = scatter_config();
    let field = DensityField::new(&config);
    let mut rules = base_rules();
    rules.altitude_max = 50.0;
    rules.max_instances = 500;
    let out = scatter(&field, &config, &rules, blueprint_hash("bp"), None);
    assert!(!out.is_empty());
    for p in &out {
        assert!(
            p.position[1] <= 50.0,
            "colocación a altitud {} (> 50 m)",
            p.position[1]
        );
    }
}

#[test]
fn biome_constraint_is_respected() {
    let config = scatter_config();
    let field = DensityField::new(&config);
    let mut rules = base_rules();
    rules.biomes = vec![biome_name(rai_worldgen::biomes::Biome::Snow).to_string()];
    rules.max_instances = 500;
    let out = scatter(&field, &config, &rules, blueprint_hash("bp"), None);
    assert!(!out.is_empty(), "las cimas nevadas admiten modelos");
    for p in &out {
        let biome = rai_worldgen::biomes::BiomeMap::for_field(&config, &field).biome_at(
            p.position[0],
            p.position[2],
            p.position[1],
        );
        assert_eq!(
            biome,
            rai_worldgen::biomes::Biome::Snow,
            "colocación fuera del bioma permitido en ({}, {})",
            p.position[0],
            p.position[2]
        );
    }
}

#[test]
fn scale_and_rotation_follow_rules() {
    let config = scatter_config();
    let field = DensityField::new(&config);
    let mut rules = base_rules();
    rules.scale_min = 0.8;
    rules.scale_max = 1.25;
    rules.random_rotation = false;
    rules.max_instances = 100;
    let out = scatter(&field, &config, &rules, blueprint_hash("bp"), None);
    for p in &out {
        let s = p.scale[0];
        assert!((0.78..=1.27).contains(&s), "escala {s} fuera de rango");
        assert_eq!(p.scale[0], p.scale[1]);
        assert_eq!(p.scale[1], p.scale[2]);
        assert_eq!(p.yaw, 0.0, "random_rotation=false ⇒ yaw 0");
    }
}

#[test]
fn cluster_mode_places_grouped_instances() {
    let config = scatter_config();
    let field = DensityField::new(&config);
    let mut rules = base_rules();
    rules.max_instances = 120;
    rules.cluster = ScatterCluster {
        enabled: true,
        size: 12,
        radius: 30.0,
    };
    let out = scatter(&field, &config, &rules, blueprint_hash("bp"), None);
    assert!(!out.is_empty());
    // Con clústeres, las distancias medias son menores que en modo uniforme
    // (heurística robusta: hay pares muy cercanos).
    let mut min_pair = f32::MAX;
    for (i, a) in out.iter().enumerate() {
        for b in out.iter().skip(i + 1) {
            let d =
                Vec2::new(a.position[0] - b.position[0], a.position[2] - b.position[2]).length();
            min_pair = min_pair.min(d);
        }
    }
    let mut rules_uniform = rules.clone();
    rules_uniform.cluster.enabled = false;
    let out_uniform = scatter(&field, &config, &rules_uniform, blueprint_hash("bp"), None);
    let mut min_pair_uniform = f32::MAX;
    for (i, a) in out_uniform.iter().enumerate() {
        for b in out_uniform.iter().skip(i + 1) {
            let d =
                Vec2::new(a.position[0] - b.position[0], a.position[2] - b.position[2]).length();
            min_pair_uniform = min_pair_uniform.min(d);
        }
    }
    assert!(
        min_pair <= min_pair_uniform,
        "el modo clúster debe concentrar más los objetos ({min_pair} vs {min_pair_uniform})"
    );
}

/// Editor setup of a 256 m world: a 768 m generation area around it.
fn visible_config() -> WorldGenConfig {
    let mut config = scatter_config();
    config.bounds.width = 768.0;
    config.bounds.length = 768.0;
    config.bounds.visible_width = 256.0;
    config.bounds.visible_length = 256.0;
    config.bounds.visible_offset_x = 256.0;
    config.bounds.visible_offset_z = 256.0;
    config
}

#[test]
fn max_instances_land_inside_the_visible_world() {
    let config = visible_config();
    let field = DensityField::new(&config);
    for clustered in [false, true] {
        let rules = ScatterRules {
            max_instances: 25,
            min_distance: 6.0,
            cluster: ScatterCluster {
                enabled: clustered,
                size: 5,
                radius: 0.0,
            },
            ..base_rules()
        };
        let out = scatter(&field, &config, &rules, blueprint_hash("bp"), None);
        assert_eq!(out.len(), 25);
        for p in &out {
            assert!((256.0..=512.0).contains(&p.position[0]));
            assert!((256.0..=512.0).contains(&p.position[2]));
        }
    }
}

#[test]
fn a_full_world_keeps_the_minimum_distance() {
    let config = visible_config();
    let field = DensityField::new(&config);
    let rules = ScatterRules {
        max_instances: 5_000,
        min_distance: 20.0,
        ..base_rules()
    };
    let out = scatter(&field, &config, &rules, blueprint_hash("bp"), None);
    // Capped by the size of the map, below a maximal packing at 20 m spacing.
    assert!((20..250).contains(&out.len()), "{}", out.len());
    for (i, a) in out.iter().enumerate() {
        for b in &out[i + 1..] {
            let a = Vec2::new(a.position[0], a.position[2]);
            let b = Vec2::new(b.position[0], b.position[2]);
            assert!(a.distance(b) >= 20.0);
        }
    }
}

#[test]
fn land_models_stay_out_of_water_and_still_fill_their_quota() {
    let config = visible_config();
    let field = DensityField::new(&config);
    let water = generate_water(&field, &config);
    let mut rules = ScatterRules {
        max_instances: 5_000,
        min_distance: 4.0,
        ..base_rules()
    };
    let hash = blueprint_hash("bp");
    let plan = field.plan();
    // Surface water only: cave pools are underground, so the surface above
    // them is land (`ScatterContext::ground` allows it unless there is a lake).
    let under_cave_pool = |x: f32, z: f32| {
        let p = Vec2::new(x, z);
        plan.caves.iter().any(|cave| {
            cave.walk
                .pools
                .iter()
                .any(|pool| p.distance(Vec2::new(pool.center.x, pool.center.z)) < pool.radius + 1.0)
        })
    };
    let in_lake = |x: f32, z: f32| {
        plan.sites
            .iter()
            .any(|site| site.kind == FeatureKind::Lake && site.norm_dist(x, z) < 1.0)
    };
    let wet = |p: &rai_worldgen::scatter::Placement| {
        let (x, z) = (p.position[0], p.position[2]);
        water.is_wet(x, z) && (!under_cave_pool(x, z) || in_lake(x, z))
    };

    let ignoring = scatter(&field, &config, &rules, hash, None);
    assert!(
        ignoring.iter().any(wet),
        "the fixture needs water in the visible world"
    );
    let dry = scatter(&field, &config, &rules, hash, Some(&water));
    assert!(!dry.iter().any(wet));

    rules.aquatic = true;
    let aquatic = scatter(&field, &config, &rules, hash, Some(&water));
    assert_eq!(aquatic, scatter(&field, &config, &rules, hash, None));
    assert!(
        aquatic.iter().any(wet),
        "aquatic models may stand under surface water"
    );

    rules.aquatic = false;
    rules.max_instances = 200;
    let quota = scatter(&field, &config, &rules, hash, Some(&water));
    assert_eq!(quota.len(), 200);
}

#[test]
fn summits_keep_at_most_half_of_their_trees() {
    let config = scatter_config();
    let field = DensityField::new(&config);
    let rules = ScatterRules {
        max_instances: 8_000,
        min_distance: 3.0,
        ..base_rules()
    };
    let hash = blueprint_hash("bp");
    let placed = scatter(&field, &config, &rules, hash, None);
    let mut thinned = placed.clone();
    thin_summit_trees(&field, &config, hash, &mut thinned);
    let weight =
        |p: &rai_worldgen::scatter::Placement| summit_weight(&field, p.position[0], p.position[2]);
    let summit = |list: &[rai_worldgen::scatter::Placement]| {
        list.iter().filter(|p| weight(p) >= 1.0).count()
    };
    let lower = |list: &[rai_worldgen::scatter::Placement]| {
        list.iter()
            .filter(|p| weight(p) <= 0.0)
            .copied()
            .collect::<Vec<_>>()
    };
    let (before, after) = (summit(&placed), summit(&thinned));
    assert!(before > 50, "the fixture needs mountain summits: {before}");
    assert!(after * 2 <= before, "{after} of {before}");
    assert_eq!(lower(&placed), lower(&thinned));
}

#[test]
fn only_tree_blueprints_are_thinned() {
    assert!(is_tree_blueprint("worldgen:biome:snow:fir_tree_01:a"));
    assert!(!is_tree_blueprint("worldgen:biome:snow:boulder_01:a"));
}
