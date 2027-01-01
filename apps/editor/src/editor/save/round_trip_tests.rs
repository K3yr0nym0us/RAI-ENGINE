//! Save, reopen through the editor's load path and save again: nothing may be
//! lost or rewritten. The engine is stood in for by the snapshot it reports.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{SaveTarget, write_save};
use crate::editor::app::EditorApp;
use crate::editor::cli::Cli;
use crate::editor::project_state::{ProjectState, WorldgenScatterEntryConfig};
use crate::editor::ui_screens::UiScreenLists;

fn screen(id: &str) -> Vec<Value> {
    vec![json!({ "id": id, "name": id, "script_rhai": "", "open_key": "", "scene_id": 1 })]
}

/// Every field is named on purpose: a new one must be filled in here, and is
/// then covered by the round trip.
fn authored_state(project_type: &str, files: &Path) -> ProjectState {
    let file = |name: &str| {
        let path = files.join(name);
        fs::write(&path, name).unwrap();
        path
    };
    let asset =
        |name: &str| json!({ "name": name, "path": file(name).to_string_lossy().into_owned() });
    let catalog = files.join("ui.json");
    fs::write(&catalog, r#"{"locale":"es","namespace":"ui","entries":[]}"#).unwrap();
    ProjectState {
        project_type: Some(project_type.into()),
        game_style: Some(if project_type == "3D" {
            "third-person".into()
        } else {
            "top-down".into()
        }),
        i18n: rai_engine_core::i18n::I18nConfig {
            default_language: "es".parse().unwrap(),
            fallback_language: "en".parse().unwrap(),
            catalog_paths: vec![catalog],
        },
        scenes: vec![json!({ "id": 1, "name": "Nivel", "sceneScriptRhai": "let a = 1;" })],
        active_scene_id: Some(1),
        blueprints: vec![json!({
            "id": "bp", "name": "Bloque", "category": "object", "kind": "model",
            "path": "[EditorBox]", "model": "[EditorBox]", "scale": [1.0, 1.0, 1.0]
        })],
        entity_meta: BTreeMap::new(),
        sounds: vec![asset("hit.wav")],
        textures: vec![{
            let mut texture = asset("wall.png");
            texture["category"] = json!("stone");
            texture
        }],
        items: Vec::new(),
        fonts: vec![asset("ui.ttf")],
        hud_images: vec![asset("icon.png")],
        models: Vec::new(),
        backgrounds: vec![asset("sky.png")],
        player_ui_screens: screen("hud"),
        menu_ui_screens: screen("menu"),
        belt_ui_screens: screen("belt"),
        life_ui_screens: screen("life"),
        ui_selections: vec![json!({
            "scene_id": 1, "hud": "hud", "inventory": "menu", "belt": "belt", "life": "life"
        })],
        interaction_tooltips: vec![json!({ "id": "tip", "name": "Abrir" })],
        piece_animations: Vec::new(),
        worldgen_biome_textures: std::array::from_fn(|index| {
            (index == 0).then(|| "textures/grass.png".to_string())
        }),
        worldgen_biome_scatter: Some(std::array::from_fn(|index| {
            if index > 0 {
                return Vec::new();
            }
            vec![WorldgenScatterEntryConfig {
                model_id: "tree".into(),
                customized: true,
                max_instances: 10,
                density: 2,
                min_distance: 1.5,
                altitude_min: 0.0,
                altitude_max: 40.0,
                max_slope_deg: 30.0,
                scale_min: 80,
                scale_max: 120,
                random_rotation: true,
                cluster_enabled: false,
                cluster_size: 3,
                blend_ground: true,
                blend_height: 0.3,
                collision: true,
            }]
        })),
        worldgen_mud_texture: Some("textures/wet_mud.png".to_string()),
        worldgen_mud_footstep: Some("footstep_dirt_1".to_string()),
        worldgen_biome_footsteps: Some([
            "snd_custom".into(),
            "footstep_forest_2".into(),
            String::new(),
            "footstep_sand_1".into(),
        ]),
        footsteps: Default::default(),
    }
}

/// One element of every kind the User Interface saves.
fn hud_elements(scene: &mut Value) {
    let base = |id: u32| {
        let mut element = json!({
            "scope": "life", "screen_id": "life", "id": id, "label": "k", "role": "", "visible": true,
            "font_path": "", "font_name": "", "font_size": 12.0, "padding_x": 0.0,
            "padding_y": 0.0, "center_x": 0.5, "center_y": 0.5, "width": 0.25, "height": 0.125,
            "source_aspect": 1.0, "z_index": 1, "locked": false,
            "exit_animation": "none", "exit_animation_duration": 0.6,
            "exit_animation_delay": 0.0, "exit_animation_loop": false,
            "text": { "kind": "literal", "value": "Ana" }, "text_color": [1.0, 1.0, 1.0, 1.0],
            "placeholder": "", "max_length": 8, "read_only": false
        });
        let rest = json!({
            "value": 1.0, "min": 0.0, "max": 2.0, "step": 0.5,
            "options": [], "selected": 0,
            "type": "rectangle", "round": 0.0, "script_rhai": "",
            "background_color": [0.0, 0.0, 0.0, 1.0], "transparency_background": 0.0,
            "transparency_text": 0.0, "border_color": [0.0, 0.0, 0.0, 1.0],
            "border_weight": 0.0, "image_path": "", "image_name": "",
            "vertices": [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], "fill_color": [1.0, 0.0, 0.0, 1.0],
            "show_text": true,
            "transparency_fill": 0.0
        });
        element
            .as_object_mut()
            .unwrap()
            .extend(rest.as_object().unwrap().clone());
        element
    };
    for (index, key) in [
        "player_ui_text_boxes",
        "player_ui_buttons",
        "player_ui_images",
        "player_ui_objects",
        "player_ui_text_inputs",
        "player_ui_ranges",
        "player_ui_selects",
        "player_ui_radios",
        "player_ui_life_bars",
    ]
    .into_iter()
    .enumerate()
    {
        scene[key] = json!([base(index as u32 + 1)]);
    }
    scene["player_life"] = json!({ "max_health": 150.0 });
}

/// What the engine reports once the project is loaded. `reversed` stands for
/// its hash maps, which list the same content in another order every run.
fn engine_scene(project_type: &str, state: &ProjectState, reversed: bool) -> Value {
    let mut sprites = vec![
        json!({ "name": "a", "path": "[Ground]" }),
        json!({ "name": "b", "path": "[Player]" }),
    ];
    let mut sounds = state.sounds.clone();
    if reversed {
        sprites.reverse();
        sounds.reverse();
    }
    let mut scene = json!({
        "world": {
            "world_width": 20.0, "world_height": 20.0, "world_depth": 20.0,
            "world_radius": 10.0, "grid_visible": true, "grid_cell_size": 1.0,
            "gravity": 9.5, "target_fps": 60
        },
        "entities": [],
        "sprites": sprites,
        "models": [],
        "sounds": sounds,
        "fonts": state.fonts,
        "hud_images": state.hud_images,
        "backgrounds": state.backgrounds
    });
    hud_elements(&mut scene);
    // The first session still holds the demo; a reopened project never does.
    if !reversed {
        let demo = json!({
            "id": 90, "name": "Demo", "category": "object", "kind": "model",
            "model": "[Ball]", "path": "[Ball]", "position": [0.0, 0.0, 0.0],
            "rotation": [0.0, 0.0, 0.0, 1.0], "scale": [1.0, 1.0, 1.0]
        });
        scene["entities"] = json!([demo]);
        scene["template_content"] = json!({ "entities": [[1, 90]] });
    }
    if project_type == "3D" {
        scene["world_gen_3d"] = json!({ "config": null, "terraformEdits": [[]] });
    }
    scene
}

fn files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let relative = path.strip_prefix(root).unwrap().to_path_buf();
                out.insert(relative, fs::read(&path).unwrap());
            }
        }
    }
    out
}

fn save(app: &EditorApp, scene: &Value, project: &Path, session: &Path) {
    let mut state = app.project_state.clone();
    app.collect_editor_state(&mut state);
    let project_type = app.project_type_string(&state);
    write_save(
        scene,
        &state,
        &project_type,
        &app.game_style_string(&state),
        SaveTarget::Project(project),
        Some(session),
    )
    .unwrap();
}

/// The editor as launched on a saved project.
fn reopen(project: &Path) -> (EditorApp, PathBuf) {
    let opened = crate::editor::save_open::open_project(project).unwrap();
    let app = EditorApp::new(Cli {
        context: crate::editor::context::ProjectContext::new(
            opened.project_type,
            opened.game_style.map(|style| style.as_str()),
        ),
        project_dir: Some(opened.root.to_string_lossy().into_owned()),
        extract_dir: Some(opened.extract_dir.to_string_lossy().into_owned()),
        ..Cli::default()
    });
    (app, opened.extract_dir)
}

fn round_trip(project_type: &str) {
    let base = std::env::temp_dir().join(format!(
        "rai-round-trip-{project_type}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&base);
    let sources = base.join("sources");
    fs::create_dir_all(&sources).unwrap();
    let project = base.join("Game");

    let authored = authored_state(project_type, &sources);
    let mut app = EditorApp::new(Cli::default());
    app.ui_screens = UiScreenLists::from_state(&authored);
    app.scene_scripts = BTreeMap::from([(1, "let a = 1;".to_string())]);
    app.project_state = authored.clone().into();
    save(
        &app,
        &engine_scene(project_type, &authored, false),
        &project,
        &sources,
    );
    let first = files(&project);
    let level: Value = serde_json::from_slice(&first[Path::new("scenes/scene-1.json")]).unwrap();
    assert_eq!(level["entities"], json!([]));

    let document: Value = serde_json::from_slice(&first[Path::new("project.rai.json")]).unwrap();
    let saved = document["project"].as_object().unwrap();
    for (key, value) in saved {
        let empty = value.is_null()
            || value.as_array().is_some_and(Vec::is_empty)
            || value.as_object().is_some_and(serde_json::Map::is_empty);
        // 3D models come from the engine registry, which is not stood in for.
        assert!(!empty || key == "resources", "{key} no se guardó");
    }
    for key in [
        "beltUiScreens",
        "lifeUiScreens",
        "uiSelections",
        "playerUiLifeBars",
        "textures",
    ] {
        assert!(saved.contains_key(key), "{key}");
    }

    let (reopened, session) = reopen(&project);
    assert_eq!(reopened.ui_screens, app.ui_screens);
    let scene = engine_scene(project_type, &reopened.project_state, true);
    save(&reopened, &scene, &project, &session);
    let second = files(&project);

    assert_eq!(
        first.keys().collect::<Vec<_>>(),
        second.keys().collect::<Vec<_>>()
    );
    for (path, bytes) in &first {
        assert_eq!(
            String::from_utf8_lossy(bytes),
            String::from_utf8_lossy(&second[path]),
            "{} cambió sin que nadie lo editara",
            path.display()
        );
    }
    let _ = fs::remove_dir_all(&session);
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn a_3d_project_survives_reopen_and_save_byte_for_byte() {
    round_trip("3D");
}

#[test]
fn a_2d_project_survives_reopen_and_save_byte_for_byte() {
    round_trip("2D");
}
