use super::*;
use crate::editor::assets::AssetEntry;
use serde_json::{Value, json};

#[test]
fn engine_blueprints_event_replaces_generated_blueprint_list() {
    let mut state = WorldGenState::default();
    state.apply_engine_blueprints(&json!({
        "blueprints": [{
            "id": "worldgen:biome:forest:fir_tree_01:0",
            "name": "Fir Tree",
            "model": "C:/models/fir_tree_01.glb",
            "category": "environment",
            "colision": true,
            "physics_enabled": true,
            "physics_type": "static",
            "scale": [1.0, 2.0, 1.0],
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "scripts": [{ "id": "s1", "name": "tree.rhai", "source": "print(1);" }],
            "ground_blend": 0.25,
            "worldgen": true
        }]
    }));
    let entry = state
        .find_engine_blueprint("worldgen:biome:forest:fir_tree_01:0")
        .expect("blueprint");
    assert_eq!(entry["name"], json!("Fir Tree"));
    assert_eq!(entry["category"], json!("environment"));
    assert_eq!(entry["entity_category"], json!("environment"));
    assert_eq!(entry["physics_enabled"], json!(true));
    assert_eq!(entry["colision"], json!(true));
    assert_eq!(entry["ground_blend"], json!(0.25));
    assert_eq!(entry["generated"], json!(true));
    assert_eq!(entry["scripts"][0]["id"], json!("s1"));

    state.apply_engine_blueprints(&json!({ "blueprints": [] }));
    assert!(state.engine_blueprints.is_empty());
}

#[test]
fn engine_blueprint_local_patch_mirrors_physics_and_category() {
    let mut state = WorldGenState::default();
    state.apply_engine_blueprints(&json!({
        "blueprints": [{
            "id": "worldgen:biome:forest:fir_tree_01:0",
            "name": "Fir Tree",
            "category": "environment",
            "colision": false,
            "physics_enabled": false,
            "physics_type": "static",
            "worldgen": true
        }]
    }));
    state.update_engine_blueprint_local(
        "worldgen:biome:forest:fir_tree_01:0",
        &json!({ "name": "Pine", "category": "object", "physics_enabled": true }),
    );
    let entry = state
        .find_engine_blueprint("worldgen:biome:forest:fir_tree_01:0")
        .expect("blueprint");
    assert_eq!(entry["name"], json!("Pine"));
    assert_eq!(entry["category"], json!("object"));
    assert_eq!(entry["entity_category"], json!("object"));
    assert_eq!(entry["physics_enabled"], json!(true));
    assert_eq!(entry["colision"], json!(true));
}

#[test]
fn default_panel_keeps_three_biomes_with_shares_summing_100() {
    let panel = PanelState::default();
    assert!(panel.replace_world);
    assert_eq!(
        GROUND_BIOMES.iter().filter(|i| panel.biomes[**i]).count(),
        3
    );
    assert_eq!(panel.biome_shares.iter().sum::<u32>(), 100);
    assert!(
        GROUND_BIOMES
            .iter()
            .all(|i| panel.biome_shares[*i] >= MIN_BIOME_SHARE)
    );
}

#[test]
fn biome_slots_grow_with_radius() {
    assert_eq!(max_biome_slots(64.0), 2);
    assert_eq!(max_biome_slots(128.0), 3);
    assert_eq!(max_biome_slots(1000.0), 3);
}

#[test]
fn snow_is_always_on_and_takes_no_slot_nor_share() {
    let panel = PanelState::default();
    assert_eq!(panel.biomes, [true; 4]);
    assert_eq!(panel.biome_shares[SNOW_BIOME], 0);
    let small = panel.clamp_to_size(SIZE_MIN);
    assert_eq!(small.biomes, [true, true, true, false]);
    assert_eq!(small.biome_shares.iter().sum::<u32>(), 100);
    assert_eq!(small.biome_shares[SNOW_BIOME..], [0, 0]);
    let off = clamp_biomes(&[false; 4], 500.0);
    assert_eq!(off, [true, false, true, false]);
}

#[test]
fn rebalance_keeps_total_at_100() {
    let panel = PanelState::default();
    let shares = rebalance_biome_shares(&panel.biome_shares, &panel.biomes, 1, 60);
    assert_eq!(shares.iter().sum::<u32>(), 100);
    assert_eq!(shares[1], 60);
}

#[test]
fn water_shrinks_the_desert_and_the_others_take_the_excess() {
    let mut panel = PanelState {
        size: 500,
        rivers: 0,
        lakes: 0,
        biomes: [true; 4],
        biome_shares: [20, 30, 0, 50],
        ..PanelState::default()
    };
    for (rivers, lakes, most) in [(0, 0, 50), (1, 2, 37), (2, 4, 23), (3, 6, 10)] {
        (panel.rivers, panel.lakes) = (rivers, lakes);
        assert_eq!(panel.desert_cap(), most);
        let (mut shares, mut biomes) = (panel.biome_shares, panel.biomes);
        limit_desert_share(&mut shares, &mut biomes, most);
        assert_eq!(shares[3], most);
        assert_eq!(shares.iter().sum::<u32>(), 100);
        assert_eq!(shares[SNOW_BIOME], 0, "snow has no share");
        assert!(GROUND_BIOMES.iter().all(|i| shares[*i] >= MIN_BIOME_SHARE));
    }
}

#[test]
fn a_desert_on_its_own_brings_the_grassland_in() {
    let (mut shares, mut biomes) = ([0, 0, 0, 100], [false, false, false, true]);
    limit_desert_share(&mut shares, &mut biomes, 23);
    assert_eq!(biomes, [true, false, false, true]);
    assert_eq!(shares, [77, 0, 0, 23]);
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
fn mountain_defaults_follow_the_wide_proportions() {
    let panel = PanelState {
        size: 500,
        ..PanelState::default()
    };
    let config: Value = serde_json::from_str(&panel.config_json()).unwrap();
    assert_eq!(config["mountains"]["minSize"], json!(125));
    assert_eq!(config["mountains"]["maxSize"], json!(150));
    // Rule 2: height is about 0.34 x the maximum base width (0.60 x the side),
    // which is about 0.20 x the world side (~100 m at 500 m).
    let expected_height = 0.34 * 0.60 * f64::from(panel.size);
    let max_height = config["mountains"]["maxHeight"].as_f64().unwrap();
    assert!(
        (max_height - expected_height).abs() <= 2.0,
        "maxHeight {max_height}, esperado ~{expected_height}"
    );
}

const MODEL: &str = "grass_vegitation_mix";

static STARTUP_CONFIG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Temp engine layout (`<root>/assets/models-library`) with the plugin library
/// path in `<root>`, optionally holding one catalog model file.
struct PluginDir {
    _lock: std::sync::MutexGuard<'static, ()>,
    _config: rai_engine_core::startup_config::StartupConfigRestore,
    dir: std::path::PathBuf,
}

impl PluginDir {
    fn new(tag: &str, with_model: bool) -> Self {
        let lock = STARTUP_CONFIG_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let dir = std::env::temp_dir().join(format!("rai-wg-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("assets/models-library/environment")).unwrap();
        let config = rai_engine_core::startup_config::configure_scoped(
            rai_engine_core::startup_config::StartupConfig {
                extract_dir: None,
                start_from_save: false,
                build_dir: Some(dir.clone()),
            },
        );
        let plugin = Self {
            _lock: lock,
            _config: config,
            dir,
        };
        if with_model {
            let model = plugin.model_path();
            std::fs::create_dir_all(std::path::Path::new(&model).parent().unwrap()).unwrap();
            std::fs::write(model, "{}").unwrap();
        }
        plugin
    }

    fn library(&self) -> String {
        self.dir
            .join("rai_worldgen.dll")
            .to_string_lossy()
            .into_owned()
    }

    fn model_path(&self) -> String {
        resolve_worldgen_env_model_path(&self.library(), MODEL)
            .unwrap()
            .to_string_lossy()
            .into_owned()
    }

    fn ready_model(&self) -> AssetEntry {
        AssetEntry {
            id: None,
            name: "Grass Vegetation Mix".to_string(),
            path: self.model_path(),
            model_id: Some(MODEL.to_string()),
            asset: None,
            category: Some("environment".to_string()),
            state: Some("ready".to_string()),
            scene_id: None,
        }
    }

    /// Grassland with one entry of the default catalog model.
    fn state(&self) -> WorldGenState {
        let mut state = WorldGenState {
            library_path: Some(self.library()),
            ..WorldGenState::default()
        };
        state.panel.biomes = [true, false, false, false];
        state.panel.biome_scatter_entries = std::array::from_fn(|_| Vec::new());
        state.panel.biome_scatter_entries[0] = vec![BiomeScatterEntry {
            id: "wg-biome-0-0".to_string(),
            model_id: MODEL.to_string(),
            rules: biome_scatter_rules(0),
            customized: true,
        }];
        state
    }
}

impl Drop for PluginDir {
    fn drop(&mut self) {
        let _ = (&self._lock, &self._config);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn default_entries_are_allowed_in_their_biome_and_follow_the_density_rules() {
    let entries = default_biome_scatter_entries();
    let count = |list: &[BiomeScatterEntry], model: &str| {
        list.iter()
            .find(|entry| entry.model_id == model)
            .map_or(0, |entry| entry.rules.max_instances)
    };
    for (biome, list) in entries.iter().enumerate() {
        assert!(!list.is_empty());
        let allowed = worldgen_env_models_for_biome(biome);
        assert!(list.iter().all(|e| allowed.contains(&e.model_id.as_str())));
        let total: u32 = list.iter().map(|e| e.rules.max_instances).sum();
        assert!(total > 0, "biome {biome}: sin cupo");
    }
    // Rule 14: grassland grass is 2400 each at the 256 m reference side and
    // stops growing at 40 000 each on the largest worlds.
    for model in ["grass_medium_01", "grass_medium_02"] {
        assert_eq!(count(&entries[0], model), 2400, "{model} a 256 m");
        let largest = default_biome_scatter_entries_at_size(SIZE_MAX);
        assert_eq!(
            count(&largest[0], model),
            40_000,
            "{model} al tamaño máximo"
        );
    }
}

#[test]
fn default_panel_keeps_scatter_entries_of_disabled_biomes() {
    let panel = PanelState::default().clamp_to_size(SIZE_MIN);
    assert!(!panel.biomes[3], "the smallest size leaves desert disabled");
    for (biome, list) in panel.biome_scatter_entries.iter().enumerate() {
        let expected: Vec<&str> = default_worldgen_env_models_for_biome(biome).to_vec();
        let actual: Vec<&str> = list.iter().map(|e| e.model_id.as_str()).collect();
        assert_eq!(actual, expected, "biome {biome}");
    }
    assert!(
        panel.biome_scatter_entries[3]
            .iter()
            .any(|entry| entry.model_id == "dead_quiver_trunk")
    );
}

#[test]
fn empty_saved_biome_lists_get_defaults_and_existing_entries_are_kept() {
    let mut entries: [Vec<BiomeScatterEntry>; 4] = std::array::from_fn(|_| Vec::new());
    entries[0].push(BiomeScatterEntry {
        id: "custom".to_string(),
        model_id: MODEL.to_string(),
        rules: biome_scatter_rules(0),
        customized: true,
    });
    let mut normalized = normalize_biome_scatter_entries(&entries, &[true, true, true, false]);
    seed_empty_biome_scatter_entries_at_size(&mut normalized, SIZE_DEFAULT);
    assert_eq!(normalized[0].len(), 1);
    assert_eq!(normalized[0][0].id, "custom");
    assert_eq!(normalized[0][0].model_id, MODEL);
    for (biome, list) in normalized.iter().enumerate().skip(1) {
        let actual: Vec<&str> = list.iter().map(|e| e.model_id.as_str()).collect();
        assert_eq!(
            actual,
            default_worldgen_env_models_for_biome(biome),
            "biome {biome}"
        );
    }
}

#[test]
fn every_catalog_model_ships_with_the_engine_library() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models-library");
    for model in WORLDGEN_ENV_MODELS {
        assert!(root.join(model.relative_path).is_file(), "{}", model.id);
        assert!(model.relative_path.starts_with("environment/"));
    }
}

#[test]
fn saved_desert_lists_keep_the_succulent_and_lose_small_stones() {
    let mut entries: [Vec<BiomeScatterEntry>; 4] = std::array::from_fn(|_| Vec::new());
    for model in [
        "cheiridopsis_succulent",
        "sand_rocks_small_01",
        "boulder_01",
    ] {
        entries[3].push(BiomeScatterEntry {
            id: model.to_string(),
            model_id: model.to_string(),
            rules: biome_scatter_rules(3),
            customized: true,
        });
    }
    let normalized = normalize_biome_scatter_entries(&entries, &[true; 4]);
    let kept: Vec<&str> = normalized[3].iter().map(|e| e.model_id.as_str()).collect();
    assert_eq!(kept, ["cheiridopsis_succulent", "boulder_01"]);
}

#[test]
fn disallowed_default_models_of_saved_projects_are_dropped_and_user_models_kept() {
    let mut entries: [Vec<BiomeScatterEntry>; 4] = std::array::from_fn(|_| Vec::new());
    for model in ["sand_rocks_small_01", "model_user_rock", MODEL] {
        entries[0].push(BiomeScatterEntry {
            id: model.to_string(),
            model_id: model.to_string(),
            rules: biome_scatter_rules(0),
            customized: true,
        });
    }
    let normalized = normalize_biome_scatter_entries(&entries, &[true; 4]);
    let kept: Vec<&str> = normalized[0]
        .iter()
        .map(|entry| entry.model_id.as_str())
        .collect();
    assert_eq!(kept, ["model_user_rock", MODEL]);
}

#[test]
fn engine_models_are_offered_and_named_from_the_asset_list() {
    use crate::editor::assets::AssetLists;
    let mut assets = AssetLists::default();
    assets.models.push(AssetEntry {
        id: None,
        name: "User Rock".to_string(),
        path: "C:/models-library/object/user_rock.glb".to_string(),
        model_id: Some("model_user_rock".to_string()),
        asset: None,
        category: Some("object".to_string()),
        state: Some("ready".to_string()),
        scene_id: None,
    });
    assets.models.push(AssetEntry {
        id: None,
        name: "Broken".to_string(),
        path: "C:/models-library/object/broken.glb".to_string(),
        model_id: Some("model_broken".to_string()),
        asset: None,
        category: Some("object".to_string()),
        state: Some("failed".to_string()),
        scene_id: None,
    });
    let ids = worldgen_model_ids_for_biome(0, &assets);
    assert_eq!(ids.first().map(String::as_str), Some("grass_medium_01"));
    assert!(ids.iter().any(|id| id == "model_user_rock"));
    assert!(!ids.iter().any(|id| id == "model_broken"));
    let locale = crate::editor::cli::Locale::default();
    assert_eq!(
        worldgen_model_display_name(locale, "model_user_rock", &assets.models),
        "User Rock"
    );
}

#[test]
fn scatter_distribution_resolves_ready_engine_model_by_id() {
    let plugin = PluginDir::new("engine-ready", false);
    let source = plugin
        .dir
        .join("assets/models-library/object/user_rock/user_rock.glb");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, "{}").unwrap();
    let source = source.to_string_lossy().into_owned();
    let model = AssetEntry {
        id: None,
        name: "User Rock".to_string(),
        path: source.clone(),
        model_id: Some("model_user_rock".to_string()),
        asset: None,
        category: Some("object".to_string()),
        state: Some("ready".to_string()),
        scene_id: None,
    };
    let mut state = plugin.state();
    state.panel.biome_scatter_entries[0] = vec![BiomeScatterEntry {
        id: "wg-biome-0-user".to_string(),
        model_id: "model_user_rock".to_string(),
        rules: biome_scatter_rules(0),
        customized: true,
    }];
    state.start_distribution(&[model]);
    assert!(state.distributing);
    assert_eq!(state.commands.len(), 2);
    assert_eq!(state.commands[0]["cmd"], json!("register_blueprint"));
    assert_eq!(state.commands[0]["blueprint"]["model"], json!(source));
    assert_eq!(
        state.commands[0]["blueprint"]["template_name"],
        json!("User Rock")
    );
    assert_eq!(state.commands[0]["blueprint"]["category"], json!("object"));
    assert_eq!(
        state.commands[0]["blueprint"]["blueprint_id"],
        json!("worldgen:biome:grassland:model_user_rock:wg-biome-0-user")
    );
    assert_eq!(state.commands[1]["cmd"], json!("world_gen_scatter"));
}

#[test]
fn scatter_distribution_uses_configured_entry_rules() {
    let plugin = PluginDir::new("rules", true);
    let mut state = plugin.state();
    state.panel.biome_scatter_entries[0] = vec![BiomeScatterEntry {
        id: "wg-biome-0-custom".to_string(),
        model_id: MODEL.to_string(),
        customized: true,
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
            collision: true,
            ..ScatterRules::default()
        },
    }];
    state.start_distribution(&[plugin.ready_model()]);
    assert!(state.distributing);
    assert!(state.toast.is_none());
    assert_eq!(state.commands.len(), 2);
    assert_eq!(state.commands[0]["cmd"], json!("register_blueprint"));
    assert_eq!(state.commands[0]["blueprint"]["colision"], json!(true));
    assert_eq!(state.commands[1]["cmd"], json!("world_gen_scatter"));
    let rules: Value =
        serde_json::from_str(state.commands[1]["rules_json"].as_str().unwrap()).unwrap();
    assert_eq!(rules["collision"], json!(true));
    assert_eq!(
        rules["blueprintId"],
        json!("worldgen:biome:grassland:grass_vegitation_mix:wg-biome-0-custom")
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
fn collision_command_covers_a_scatter_model_blueprint() {
    let command = collision_command(1, "fir_tree_01", true).expect("command");
    assert_eq!(command["cmd"], json!("set_blueprint_collision"));
    assert_eq!(
        command["blueprint_id"],
        json!("worldgen:biome:forest:fir_tree_01:")
    );
    assert_eq!(command["collision"], json!(true));
    let off = collision_command(0, "fern_02", false).expect("command");
    assert_eq!(
        off["blueprint_id"],
        json!("worldgen:biome:grassland:fern_02:")
    );
    assert_eq!(off["collision"], json!(false));
}

#[test]
fn empty_distribution_toasts_world_ready() {
    let mut state = WorldGenState {
        library_path: Some("/plugins/world-gen/rai_worldgen.dll".to_string()),
        ..WorldGenState::default()
    };
    state.panel.biomes = [false; 4];
    state.panel.biome_scatter_entries = std::array::from_fn(|_| Vec::new());
    state.start_distribution(&[]);
    assert!(!state.distributing);
    let toast = state.toast.expect("toast");
    assert_eq!(toast.kind, WorldGenToastKind::Success);
    assert_eq!(toast.message, "World ready");
}

#[test]
fn missing_model_file_is_skipped() {
    let plugin = PluginDir::new("missing", false);
    let mut state = plugin.state();
    state.preload_scatter_models(&[]);
    state.start_distribution(&[]);
    assert!(state.commands.is_empty());
    assert!(!state.distributing);
    assert_eq!(state.toast.expect("toast").message, "World ready");
}

#[test]
fn scatter_distribution_imports_missing_plugin_models_before_scatter() {
    let plugin = PluginDir::new("import", true);
    let mut state = plugin.state();

    state.start_distribution(&[]);
    assert!(state.distributing);
    assert_eq!(state.pending_scatter, 0);
    assert_eq!(state.pending_scatters.len(), 1);
    assert_eq!(state.commands.len(), 1);
    assert_eq!(state.commands[0]["cmd"], json!("load_model_asset"));

    state.sync_pending_models(&[plugin.ready_model()]);
    assert_eq!(state.pending_scatters.len(), 0);
    assert_eq!(state.pending_scatter, 1);
    assert_eq!(state.commands.len(), 3);
    assert_eq!(state.commands[1]["cmd"], json!("register_blueprint"));
    assert_eq!(state.commands[2]["cmd"], json!("world_gen_scatter"));
}

#[test]
fn preload_requests_each_missing_model_of_the_enabled_biomes_once() {
    let plugin = PluginDir::new("preload", true);
    let mut state = plugin.state();
    let entry = state.panel.biome_scatter_entries[0][0].clone();
    state.panel.biome_scatter_entries[0].push(entry);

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
    assert_eq!(names, ["Grass Vegetation Mix"]);
}

#[test]
fn distribution_reports_how_many_objects_fit() {
    let plugin = PluginDir::new("fit", true);
    let mut state = plugin.state();
    state.start_distribution(&[plugin.ready_model()]);
    let requested = state.requested_instances;
    assert!(requested > 3);
    state.apply_event("world_gen_scatter_done", &json!({"count": 3}));
    let toast = state.toast.expect("toast");
    assert_eq!(toast.kind, WorldGenToastKind::Info);
    assert!(toast.message.contains(&format!("3 of {requested}")));
}

/// Runs the real generator with what the panel sends, as the engine frames it
/// (the visible world in the middle of three times its side), and returns how
/// many instances each entry of an enabled biome got.
fn distribute(panel: &PanelState) -> Vec<(String, usize)> {
    let mut config: rai_worldgen::config::WorldGenConfig =
        serde_json::from_str(&panel.config_json()).unwrap();
    let side = panel.size as f32;
    config.bounds.width = side * 3.0;
    config.bounds.length = side * 3.0;
    config.bounds.visible_width = side;
    config.bounds.visible_length = side;
    config.bounds.visible_offset_x = side;
    config.bounds.visible_offset_z = side;
    let field = rai_worldgen::field::DensityField::new(&config);
    let water = rai_worldgen::water::generate_water(&field, &config);
    let mut placed = Vec::new();
    for (index, biome) in BIOME_IDS.iter().enumerate() {
        if !panel.biomes[index] {
            continue;
        }
        for entry in &panel.biome_scatter_entries[index] {
            let id = format!("worldgen:biome:{biome}:{}", entry.model_id);
            let pending = PendingWorldgenScatter {
                source_path: String::new(),
                model_name: String::new(),
                category: String::new(),
                biome_id: (*biome).to_string(),
                blueprint_id: id.clone(),
                rules: entry.rules.clone(),
            };
            let command = super::state::scatter_commands(&pending);
            let rules = serde_json::from_str(command[1]["rules_json"].as_str().unwrap()).unwrap();
            let hash = rai_worldgen::scatter::blueprint_hash(&id);
            let spots = rai_worldgen::scatter::scatter(&field, &config, &rules, hash, Some(&water));
            placed.push((id, spots.len()));
        }
    }
    placed
}

#[test]
fn every_bundled_model_is_a_default_entry() {
    // Bundled but offered in no biome: small stones of the desert.
    const RETIRED: &str = "sand_rocks_small_01";
    for model in WORLDGEN_ENV_MODELS {
        if model.id == RETIRED {
            continue;
        }
        assert!(
            (0..4).any(|biome| worldgen_env_models_for_biome(biome).contains(&model.id)),
            "{} is in no biome",
            model.id
        );
    }
}

#[test]
fn every_default_model_of_an_enabled_biome_is_placed() {
    // Every ground biome that fits, and the snow of the summits.
    for (size, seeds) in [(64, 1..4), (128, 1..3), (256, 1..4), (576, 1..2)] {
        for seed in seeds {
            let mut panel = PanelState {
                seed,
                ..PanelState::default()
            };
            panel.biomes = [true; 4];
            panel.biome_scatter_entries = default_biome_scatter_entries();
            let panel = panel.clamp_to_size(size);
            let placed = distribute(&panel);
            let missing: Vec<_> = placed.iter().filter(|(_, count)| *count == 0).collect();
            assert!(
                !placed.is_empty() && missing.is_empty(),
                "size {size}, seed {seed}: {missing:?}"
            );
        }
    }
}

#[test]
fn requested_counts_are_cut_to_the_cap_of_the_size() {
    let default = PanelState::default();
    assert_eq!(default.mountains, 2);
    let panel = PanelState {
        mountains: 9,
        ..default
    };
    let small = panel.clamp_to_size(64);
    assert_eq!(small.mountains, 1);
    let sent: Value = serde_json::from_str(&small.config_json()).unwrap();
    assert_eq!(sent["mountains"]["maxCount"], json!(1));
    // Growing the world again does not ask for more on its own.
    assert_eq!(small.clamp_to_size(1024).mountains, 1);
}
