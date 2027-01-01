use serde_json::{Map, Value, json};

use crate::editor::project_state::ProjectState;

use super::entity::map_engine_entity;
use super::models::{
    attach_model_ids, attach_model_ids_to_scene, build_resources_models, merge_library_assets,
    merged_models, rewrite_imported_paths,
};
use super::template;

pub struct ManifestInput<'a> {
    pub engine_scene: &'a Value,
    pub state: &'a ProjectState,
    pub project_type: &'a str,
    pub game_style: &'a str,
}

/// Construye el manifiesto completo listo para empaquetar.
pub fn build_manifest(input: &ManifestInput<'_>) -> Value {
    let state = input.state;
    let engine_scene = input.engine_scene;
    let active_scene_id = state.active_scene_id.unwrap_or(1);
    let active_scene_name = state
        .scenes
        .iter()
        .find(|scene| scene_id(scene) == Some(active_scene_id))
        .and_then(|scene| scene.get("name").and_then(Value::as_str))
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("Scene-{active_scene_id:02}"));

    let active_scene = engine_scene_to_saved_scene(
        engine_scene,
        active_scene_id,
        &active_scene_name,
        state,
        input.project_type == "3D",
    );

    let mut scenes = if state.scenes.is_empty() {
        vec![active_scene]
    } else {
        state
            .scenes
            .iter()
            .map(|tab| {
                if scene_id(tab) == Some(active_scene_id) {
                    return merge_scene(tab, Some(&active_scene));
                }
                let captured = other_scene(engine_scene, scene_id(tab))
                    .filter(|scene| supersedes_tab(scene, tab))
                    .map(|raw| map_captured_scene(raw, state, input.project_type == "3D"));
                merge_scene(tab, captured.as_ref())
            })
            .collect()
    };

    let template = template::content(engine_scene);
    template::strip_scenes(&mut scenes, &template);

    let merged_models = merged_models(&state.models, engine_scene);

    for scene in &mut scenes {
        attach_model_ids_to_scene(scene, &merged_models);
    }

    let merged_fonts = merge_library_assets(&state.fonts, engine_scene.get("fonts"));
    let merged_hud_images = merge_library_assets(&state.hud_images, engine_scene.get("hud_images"));
    let merged_sounds = merge_library_assets(&state.sounds, engine_scene.get("sounds"));
    let mut merged_backgrounds =
        merge_library_assets(&state.backgrounds, engine_scene.get("backgrounds"));

    let mut blueprints = state.blueprints.clone();
    if input.project_type == "3D" {
        attach_model_ids(&mut blueprints, &merged_models);
        rewrite_imported_paths(&mut blueprints);
    }

    for scene in &mut scenes {
        if let Some(entities) = scene.get_mut("entities").and_then(Value::as_array_mut) {
            attach_model_ids(entities, &merged_models);
            rewrite_imported_paths(entities);
        }
        if let Some(player) = scene.get_mut("player")
            && player.is_object()
        {
            let mut one = vec![std::mem::take(player)];
            attach_model_ids(&mut one, &merged_models);
            rewrite_imported_paths(&mut one);
            *player = one.pop().unwrap_or(Value::Null);
        }
    }

    for scene in &mut scenes {
        sort_engine_maps(scene);
    }

    let is_3d = input.project_type == "3D";
    let mut resources_models = if is_3d {
        build_resources_models(engine_scene.get("models"), &merged_models, &scenes, state)
    } else {
        Vec::new()
    };

    template::strip_libraries(
        &mut scenes,
        &blueprints,
        &template,
        &mut merged_backgrounds,
        &mut resources_models,
    );
    let tooltips = template::tooltips(&state.interaction_tooltips, &scenes, &blueprints);

    let mut root = Map::new();
    root.insert("type".into(), json!(input.project_type));
    root.insert("gameStyle".into(), json!(input.game_style));
    root.insert("scenes".into(), Value::Array(scenes));
    root.insert("activeSceneId".into(), json!(active_scene_id));
    if is_3d {
        root.insert(
            "resources".into(),
            json!({ "models": Value::Array(resources_models) }),
        );
    }
    if !state.items.is_empty() {
        root.insert("items".into(), Value::Array(state.items.clone()));
    }
    root.insert("sounds".into(), Value::Array(merged_sounds));
    root.insert("fonts".into(), Value::Array(merged_fonts));
    if !state.textures.is_empty() {
        root.insert("textures".into(), Value::Array(state.textures.clone()));
    }
    if !merged_hud_images.is_empty() {
        root.insert("hudImages".into(), Value::Array(merged_hud_images));
    }
    root.insert("backgrounds".into(), Value::Array(merged_backgrounds));
    root.insert("blueprints".into(), Value::Array(blueprints));
    // Sección del plugin worldgen (persistencia F8): se pasa tal cual del
    // snapshot del engine; sin mundo generado no aparece.
    if let Some(world_gen_3d) = engine_scene.get("world_gen_3d") {
        root.insert("worldGen3d".into(), world_gen_3d.clone());
    }
    if state.worldgen_biome_textures.iter().any(Option::is_some) {
        root.insert(
            "worldGenBiomeTextures".into(),
            json!(state.worldgen_biome_textures),
        );
    }
    if let Some(scatter) = &state.worldgen_biome_scatter {
        root.insert(
            "worldGenBiomeScatter".into(),
            crate::editor::project_state::worldgen_biome_scatter_to_json(scatter),
        );
    }
    if let Some(footsteps) = &state.worldgen_biome_footsteps {
        root.insert("worldGenBiomeFootsteps".into(), json!(footsteps));
    }
    if let Some(texture) = &state.worldgen_mud_texture {
        root.insert("worldGenMudTexture".into(), json!(texture));
    }
    if let Some(sound) = &state.worldgen_mud_footstep {
        root.insert("worldGenMudFootstep".into(), json!(sound));
    }
    root.insert("footstepSettings".into(), json!(state.footsteps));
    root.insert("i18n".into(), json!(state.i18n));
    root.insert(
        "playerUiScreens".into(),
        Value::Array(state.player_ui_screens.clone()),
    );
    root.insert(
        "menuUiScreens".into(),
        Value::Array(state.menu_ui_screens.clone()),
    );
    for (key, list) in [
        ("beltUiScreens", &state.belt_ui_screens),
        ("lifeUiScreens", &state.life_ui_screens),
        ("uiSelections", &state.ui_selections),
    ] {
        root.insert(key.into(), Value::Array(list.clone()));
    }
    root.insert("interactionTooltips".into(), Value::Array(tooltips));
    let piece_animations = if !state.piece_animations.is_empty() {
        state.piece_animations.clone()
    } else {
        engine_scene
            .get("piece_animations")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    if !piece_animations.is_empty() {
        root.insert("pieceAnimations".into(), Value::Array(piece_animations));
    }

    copy_engine_list(
        &mut root,
        engine_scene,
        "player_ui_text_boxes",
        "playerUiTextBoxes",
    );
    copy_engine_list(
        &mut root,
        engine_scene,
        "player_ui_buttons",
        "playerUiButtons",
    );
    copy_engine_list(
        &mut root,
        engine_scene,
        "player_ui_images",
        "playerUiImages",
    );
    copy_engine_list(
        &mut root,
        engine_scene,
        "player_ui_objects",
        "playerUiObjects",
    );
    copy_engine_list(
        &mut root,
        engine_scene,
        "player_ui_text_inputs",
        "playerUiTextInputs",
    );
    copy_engine_list(
        &mut root,
        engine_scene,
        "player_ui_ranges",
        "playerUiRanges",
    );
    copy_engine_list(
        &mut root,
        engine_scene,
        "player_ui_selects",
        "playerUiSelects",
    );
    copy_engine_list(
        &mut root,
        engine_scene,
        "player_ui_radios",
        "playerUiRadios",
    );
    copy_engine_list(
        &mut root,
        engine_scene,
        "player_ui_life_bars",
        "playerUiLifeBars",
    );

    if let Some(life) = engine_scene
        .get("player_life")
        .filter(|value| value.is_object())
    {
        root.insert("playerLife".into(), life.clone());
    }

    Value::Object(root)
}

fn copy_engine_list(
    root: &mut Map<String, Value>,
    engine_scene: &Value,
    engine_key: &str,
    manifest_key: &str,
) {
    if let Some(list) = engine_scene.get(engine_key).and_then(Value::as_array)
        && !list.is_empty()
    {
        root.insert(manifest_key.into(), Value::Array(list.clone()));
    }
}

/// The engine keeps sprites and animations in hash maps, whose order changes on
/// every run; a fixed order keeps an unchanged project byte for byte.
fn sort_engine_maps(scene: &mut Value) {
    fn sort_by(list: Option<&mut Value>, key: &str) {
        if let Some(list) = list.and_then(Value::as_array_mut) {
            list.sort_by(|a, b| {
                a.get(key)
                    .and_then(Value::as_str)
                    .cmp(&b.get(key).and_then(Value::as_str))
            });
        }
    }
    sort_by(scene.get_mut("sprites"), "path");
    if let Some(entities) = scene.get_mut("entities").and_then(Value::as_array_mut) {
        for entity in entities {
            sort_by(entity.get_mut("animations"), "name");
        }
    }
    sort_by(
        scene
            .get_mut("player")
            .and_then(|player| player.get_mut("animations")),
        "name",
    );
}

pub(super) fn scene_id(scene: &Value) -> Option<u64> {
    scene.get("id").and_then(Value::as_u64)
}

fn other_scene(engine_scene: &Value, id: Option<u64>) -> Option<&Value> {
    engine_scene
        .get("other_scenes")?
        .as_array()?
        .iter()
        .find(|scene| scene_id(scene) == id)
}

/// An untouched scene does not replace a tab loaded from the manifest (the only
/// tabs carrying `world`), which may hold keys the engine does not know.
pub fn supersedes_tab(captured: &Value, tab: &Value) -> bool {
    captured.get("untouched").and_then(Value::as_bool) != Some(true) || tab.get("world").is_none()
}

/// A non-active scene arrives already in manifest shape; only the editor-side
/// entity metadata is missing.
fn map_captured_scene(scene: &Value, state: &ProjectState, is_3d: bool) -> Value {
    let mut scene = scene.clone();
    if let Some(object) = scene.as_object_mut() {
        object.remove("untouched");
    }
    if let Some(entities) = scene.get_mut("entities").and_then(Value::as_array_mut) {
        for entity in entities {
            *entity = map_engine_entity(entity, state, is_3d);
        }
    }
    if let Some(player) = scene.get_mut("player")
        && player.is_object()
    {
        *player = map_engine_entity(player, state, is_3d);
    }
    scene
}

/// Sustituye el contenido de la pesta�a por el capturado en el motor (si lo
/// hay) conservando id/nombre y dejando `models` vac�o (los modelos viven en
/// `resources.models`).
fn merge_scene(tab: &Value, content: Option<&Value>) -> Value {
    let mut merged = tab.clone();
    let Some(target) = merged.as_object_mut() else {
        return merged;
    };
    if let Some(source) = content.and_then(Value::as_object) {
        for (key, value) in source {
            if key != "id" && key != "name" {
                target.insert(key.clone(), value.clone());
            }
        }
    }
    target.insert("models".into(), json!([]));
    merged
}
fn engine_scene_to_saved_scene(
    scene: &Value,
    id: u64,
    name: &str,
    state: &ProjectState,
    is_3d: bool,
) -> Value {
    let entities: Vec<Value> = scene
        .get("entities")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .map(|raw| map_engine_entity(raw, state, is_3d))
                .collect()
        })
        .unwrap_or_default();

    let player = scene
        .get("player")
        .filter(|value| value.is_object())
        .map(|raw| map_engine_entity(raw, state, is_3d))
        .unwrap_or(Value::Null);

    let camera2d = scene
        .get("camera2d")
        .filter(|value| value.is_object())
        .map(|camera| {
            json!({
                "x": camera.get("x").cloned().unwrap_or(json!(0.0)),
                "y": camera.get("y").cloned().unwrap_or(json!(0.0)),
                "halfH": camera.get("half_h").cloned().unwrap_or(json!(0.0)),
            })
        })
        .unwrap_or(Value::Null);

    json!({
        "id": id,
        "name": name,
        "world": build_world(scene.get("world")),
        "backgroundPath": scene.get("background_path").cloned().unwrap_or(Value::Null),
        "entities": entities,
        "player": player,
        "config_camera": scene.get("config_camera").cloned().unwrap_or(Value::Null),
        "config_editor_camera": scene.get("config_editor_camera").cloned().unwrap_or(Value::Null),
        "camera2d": camera2d,
        "sprites": scene.get("sprites").cloned().unwrap_or(json!([])),
        "models": [],
    })
}

fn build_world(world: Option<&Value>) -> Value {
    let Some(world) = world else {
        return json!({});
    };
    let mut out = Map::new();
    let fields = [
        ("worldWidth", "world_width"),
        ("worldHeight", "world_height"),
        ("worldDepth", "world_depth"),
        ("worldRadius", "world_radius"),
        ("worldCenterX", "world_center_x"),
        ("worldCenterZ", "world_center_z"),
        ("gridVisible", "grid_visible"),
        ("gridCellSize", "grid_cell_size"),
        ("gravity", "gravity"),
        ("targetFps", "target_fps"),
        ("lightAmbient", "light_ambient"),
        ("lightIntensity", "light_intensity"),
        ("shadowDarkness", "shadow_darkness"),
        ("sunHidden", "sun_hidden"),
        ("sunCycleEnabled", "sun_cycle_enabled"),
        ("sunRiseCardinal", "sun_rise_cardinal"),
        ("sunCycleDay", "sun_cycle_day"),
        ("sunCycleNight", "sun_cycle_night"),
        ("sunCyclePhase", "sun_cycle_phase"),
        ("graphicsTextureTier", "graphics_texture_tier"),
        ("reflectionTier", "reflection_tier"),
        ("reflectionMode", "reflection_mode"),
        ("rtTier", "rt_tier"),
        ("reflectionProbes", "reflection_probes"),
        ("shadowTier", "shadow_tier"),
        ("msaaTier", "msaa_tier"),
        ("ssaaTier", "ssaa_tier"),
        ("taaEnabled", "taa_enabled"),
        ("taaBlend", "taa_blend"),
        ("taaJitterScale", "taa_jitter_scale"),
        ("lodEnabled", "model_lod_enabled"),
        ("lod1Distance", "model_lod1_distance_m"),
        ("lod2Distance", "model_lod2_distance_m"),
    ];
    for (target, source) in fields {
        if let Some(value) = world.get(source).filter(|value| !value.is_null()) {
            out.insert(target.into(), value.clone());
        }
    }
    // Partículas (F5): la sección entera viaja verbatim (clima + emisores con sus
    // campos snake_case); la restauración la deserializa tal cual.
    if let Some(particles) = world.get("particles").filter(|value| value.is_object()) {
        out.insert("particles".into(), particles.clone());
    }
    Value::Object(out)
}
