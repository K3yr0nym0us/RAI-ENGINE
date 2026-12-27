use super::*;
use crate::editor::assets::AssetEntry;
use serde_json::{Value, json};

#[test]
fn default_panel_keeps_three_biomes_with_shares_summing_100() {
    let panel = PanelState::default();
    assert!(panel.replace_world);
    assert_eq!(panel.biomes.iter().filter(|enabled| **enabled).count(), 3);
    assert_eq!(panel.biome_shares.iter().sum::<u32>(), 100);
    assert!(
        panel
            .biome_shares
            .iter()
            .zip(panel.biomes)
            .filter(|(_, enabled)| *enabled)
            .all(|(share, _)| *share >= MIN_BIOME_SHARE)
    );
}

#[test]
fn biome_slots_grow_with_radius() {
    assert_eq!(max_biome_slots(64.0), 2);
    assert_eq!(max_biome_slots(128.0), 3);
    assert_eq!(max_biome_slots(1000.0), 5);
}

#[test]
fn rebalance_keeps_total_at_100() {
    let panel = PanelState::default();
    let shares = rebalance_biome_shares(&panel.biome_shares, &panel.biomes, 1, 60);
    assert_eq!(shares.iter().sum::<u32>(), 100);
    assert_eq!(shares[1], 60);
}

#[test]
fn config_json_has_expected_shape() {
    let config: Value = serde_json::from_str(&PanelState::default().config_json()).unwrap();
    assert_eq!(config["bounds"]["width"], json!(SIZE_DEFAULT));
    assert_eq!(config["resolution"]["lodEnabled"], json!(true));
    assert!(config["biomes"]["shares"].is_object());
    assert!(config["mountains"].is_object());
}

#[test]
fn scatter_distribution_enqueues_one_model_per_active_biome() {
    let mut state = WorldGenState {
        library_path: Some("/plugins/world-gen/rai_worldgen.dll".to_string()),
        ..WorldGenState::default()
    };
    state.panel.biomes = [true, false, true, false, false];
    state.panel.biome_scatter_entries = default_biome_scatter_entries(&state.panel.biomes);
    let models = vec![
        AssetEntry {
            name: "Grass Clumps".to_string(),
            path: resolve_worldgen_env_model_path(
                "/plugins/world-gen/rai_worldgen.dll",
                "grass_clumps",
            )
            .unwrap()
            .to_string_lossy()
            .into_owned(),
            model_id: Some("grass_clumps".to_string()),
            asset: None,
            category: Some("environment".to_string()),
            state: Some("ready".to_string()),
            scene_id: None,
        },
        AssetEntry {
            name: "Tundra Grass".to_string(),
            path: resolve_worldgen_env_model_path(
                "/plugins/world-gen/rai_worldgen.dll",
                "tundra_grass",
            )
            .unwrap()
            .to_string_lossy()
            .into_owned(),
            model_id: Some("tundra_grass".to_string()),
            asset: None,
            category: Some("environment".to_string()),
            state: Some("ready".to_string()),
            scene_id: None,
        },
    ];
    state.start_distribution(&models);
    assert!(state.distributing);
    assert!(state.toast.is_none());
    assert_eq!(state.commands.len(), 4);
    assert_eq!(state.commands[0]["cmd"], json!("register_blueprint"));
    assert_eq!(state.commands[1]["cmd"], json!("world_gen_scatter"));
    let rules: Value =
        serde_json::from_str(state.commands[1]["rules_json"].as_str().unwrap()).unwrap();
    assert_eq!(rules["biomes"], json!(["grassland"]));
    assert!(
        state.commands[0]["blueprint"]["model"]
            .as_str()
            .unwrap()
            .contains("grass_clumps")
    );
    let rules2: Value =
        serde_json::from_str(state.commands[3]["rules_json"].as_str().unwrap()).unwrap();
    assert_eq!(rules2["biomes"], json!(["snow"]));
}

#[test]
fn scatter_distribution_uses_configured_entry_rules() {
    let mut state = WorldGenState {
        library_path: Some("/plugins/world-gen/rai_worldgen.dll".to_string()),
        ..WorldGenState::default()
    };
    state.panel.biomes = [true, false, false, false, false];
    state.panel.biome_scatter_entries = std::array::from_fn(|_| Vec::new());
    state.panel.biome_scatter_entries[0] = vec![BiomeScatterEntry {
        id: "wg-biome-0-custom".to_string(),
        model_id: "boxwood".to_string(),
        rules: ScatterRules {
            max_instances: 77,
            density: 25,
            min_distance: 9.5,
            altitude_min: 12.0,
            altitude_max: 88.0,
            max_slope_deg: 21.0,
            scale_min: 50,
            scale_max: 175,
            random_rotation: false,
            cluster_enabled: true,
            cluster_size: 4,
        },
    }];
    let models = vec![AssetEntry {
        name: "Boxwood".to_string(),
        path: resolve_worldgen_env_model_path("/plugins/world-gen/rai_worldgen.dll", "boxwood")
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        model_id: Some("boxwood".to_string()),
        asset: None,
        category: Some("environment".to_string()),
        state: Some("ready".to_string()),
        scene_id: None,
    }];
    state.start_distribution(&models);
    assert_eq!(state.commands.len(), 2);
    let rules: Value =
        serde_json::from_str(state.commands[1]["rules_json"].as_str().unwrap()).unwrap();
    assert_eq!(
        rules["blueprintId"],
        json!("worldgen:biome:grassland:boxwood:wg-biome-0-custom")
    );
    assert_eq!(rules["biomes"], json!(["grassland"]));
    assert_eq!(rules["maxInstances"], json!(77));
    assert_eq!(rules["density"], json!(0.25));
    assert_eq!(rules["minDistance"], json!(9.5));
    assert_eq!(rules["altitudeMin"], json!(12.0));
    assert_eq!(rules["altitudeMax"], json!(88.0));
    assert_eq!(rules["maxSlopeDeg"], json!(21.0));
    assert_eq!(rules["scaleMin"], json!(0.5));
    assert_eq!(rules["scaleMax"], json!(1.75));
    assert_eq!(rules["randomRotation"], json!(false));
    assert_eq!(
        rules["cluster"],
        json!({"enabled": true, "size": 4, "radius": 0})
    );
}

#[test]
fn empty_distribution_toasts_world_ready() {
    let mut state = WorldGenState {
        library_path: Some("/plugins/world-gen/rai_worldgen.dll".to_string()),
        ..WorldGenState::default()
    };
    state.panel.biomes = [false; 5];
    state.panel.biome_scatter_entries = std::array::from_fn(|_| Vec::new());
    state.start_distribution(&[]);
    assert!(!state.distributing);
    let toast = state.toast.expect("toast");
    assert_eq!(toast.kind, WorldGenToastKind::Success);
    assert_eq!(toast.message, "World ready");
}

#[test]
fn scatter_distribution_imports_missing_plugin_models_before_scatter() {
    let library_path = "/plugins/world-gen/rai_worldgen.dll".to_string();
    let mut state = WorldGenState {
        library_path: Some(library_path.clone()),
        ..WorldGenState::default()
    };
    state.panel.biomes = [true, false, false, false, false];
    state.panel.biome_scatter_entries = std::array::from_fn(|_| Vec::new());
    state.panel.biome_scatter_entries[0] = vec![BiomeScatterEntry {
        id: "wg-biome-0-0".to_string(),
        model_id: "grass_clumps".to_string(),
        rules: biome_scatter_rules(0),
    }];

    state.start_distribution(&[]);
    assert!(state.distributing);
    assert_eq!(state.pending_scatter, 0);
    assert_eq!(state.pending_scatters.len(), 1);
    assert_eq!(state.commands.len(), 1);
    assert_eq!(state.commands[0]["cmd"], json!("load_model_asset"));
    assert!(
        state.commands[0]["path"]
            .as_str()
            .unwrap()
            .contains("Grass_Clumps")
    );

    let source_path = resolve_worldgen_env_model_path(&library_path, "grass_clumps")
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let models = vec![AssetEntry {
        name: "Grass Clumps".to_string(),
        path: source_path,
        model_id: Some("grass_clumps".to_string()),
        asset: None,
        category: Some("environment".to_string()),
        state: Some("ready".to_string()),
        scene_id: None,
    }];
    state.sync_pending_models(&models);
    assert_eq!(state.pending_scatters.len(), 0);
    assert_eq!(state.pending_scatter, 1);
    assert_eq!(state.commands.len(), 3);
    assert_eq!(state.commands[1]["cmd"], json!("register_blueprint"));
    assert_eq!(state.commands[2]["cmd"], json!("world_gen_scatter"));
}

#[test]
fn preload_requests_each_missing_model_of_the_enabled_biomes_once() {
    let mut state = WorldGenState {
        library_path: Some("/plugins/world-gen/rai_worldgen.dll".to_string()),
        ..WorldGenState::default()
    };
    let entry = |biome: usize, model: &str| BiomeScatterEntry {
        id: format!("wg-biome-{biome}-{model}"),
        model_id: model.to_string(),
        rules: biome_scatter_rules(biome),
    };
    state.panel.biomes = [true, true, false, false, false];
    state.panel.biome_scatter_entries = std::array::from_fn(|_| Vec::new());
    state.panel.biome_scatter_entries[0] = vec![entry(0, "boxwood"), entry(0, "grass_clumps")];
    state.panel.biome_scatter_entries[1] = vec![entry(1, "boxwood")];
    // Disabled biome: its models are not needed.
    state.panel.biome_scatter_entries[2] = vec![entry(2, "tundra_grass")];

    state.preload_scatter_models(&[]);
    state.preload_scatter_models(&[]);
    let names: Vec<_> = state
        .commands
        .iter()
        .map(|command| {
            assert_eq!(command["cmd"], json!("load_model_asset"));
            command["name"].as_str().unwrap()
        })
        .collect();
    assert_eq!(names, ["Boxwood", "Grass Clumps"]);
}
