//! Estado de proyecto que el editor necesita para guardar.
//!
//! El editor es la fuente de verdad: al abrir un proyecto lee su `manifest.json`
//! extraído y construye este estado en Rust.

use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::{collections::BTreeMap, path::Path};

use rai_engine_core::i18n::I18nConfig;
use serde_json::{Value, json};

/// Datos del proyecto que no viven en el motor (escenas inactivas, blueprints,
/// metadatos de entidad, pantallas UI e internacionalización).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProjectState {
    pub project_type: Option<String>,
    pub game_style: Option<String>,
    pub i18n: I18nConfig,
    pub scenes: Vec<Value>,
    pub active_scene_id: Option<u64>,
    pub blueprints: Vec<Value>,
    pub entity_meta: BTreeMap<String, Value>,
    pub sounds: Vec<Value>,
    /// Textures the user loaded into the library (`textures`).
    pub textures: Vec<Value>,
    /// Project items: stable id + display name (`items`).
    pub items: Vec<Value>,
    pub fonts: Vec<Value>,
    pub hud_images: Vec<Value>,
    pub models: Vec<Value>,
    pub backgrounds: Vec<Value>,
    pub player_ui_screens: Vec<Value>,
    pub menu_ui_screens: Vec<Value>,
    pub belt_ui_screens: Vec<Value>,
    pub life_ui_screens: Vec<Value>,
    pub ui_selections: Vec<Value>,
    /// Tooltips de interacción creados en el SidebarLeft (`interactionTooltips`).
    pub interaction_tooltips: Vec<Value>,
    /// 3D piece animation clips (`pieceAnimations`): doors, lids, drawers...
    pub piece_animations: Vec<Value>,
    /// Overrides de textura por bioma del WorldGen (rutas locales, por indice de bioma).
    /// `None` = usar textura por defecto del plugin.
    pub worldgen_biome_textures: [Option<String>; 4],
    /// Configuración de scatter por bioma (modelos del plugin + reglas).
    /// `None` = no configurado en manifest (usar defaults).
    pub worldgen_biome_scatter: Option<[Vec<WorldgenScatterEntryConfig>; 4]>,
    /// Per-biome footstep sounds in `BIOME_IDS` order; `None` = defaults.
    pub worldgen_biome_footsteps: Option<[String; 4]>,
    /// Own photo of the mud surface; `None` = library texture.
    pub worldgen_mud_texture: Option<String>,
    /// Footstep sound of the mud surface; `None`/empty = default footstep.
    pub worldgen_mud_footstep: Option<String>,
    /// Adjustable terrain footstep mix and detection.
    pub footsteps: rai_engine_core::footsteps::FootstepSettings,
}

/// Copy-on-write project state shared with an in-flight save. Cloning it only
/// clones an `Arc`; editing the editor copy while a save holds the snapshot
/// detaches once, off the save event.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SharedProjectState(Arc<ProjectState>);

impl SharedProjectState {
    pub fn new(state: ProjectState) -> Self {
        Self(Arc::new(state))
    }

    /// Shares the current snapshot without copying the project state.
    pub fn share_arc(&self) -> Arc<ProjectState> {
        Arc::clone(&self.0)
    }

    /// Owned copy of the current project state.
    pub fn clone_state(&self) -> ProjectState {
        (*self.0).clone()
    }
}

impl From<ProjectState> for SharedProjectState {
    fn from(state: ProjectState) -> Self {
        Self::new(state)
    }
}

impl Deref for SharedProjectState {
    type Target = ProjectState;

    fn deref(&self) -> &ProjectState {
        &self.0
    }
}

impl DerefMut for SharedProjectState {
    fn deref_mut(&mut self) -> &mut ProjectState {
        Arc::make_mut(&mut self.0)
    }
}

/// Snapshot mirror of the project-state part of `save_snapshot_ready`, cloned
/// on the engine event thread so the main thread only moves the values.
#[derive(Debug, Default)]
pub struct SaveSnapshotMirror {
    pub active: SceneSnapshotMirror,
    pub other_scenes: Vec<CapturedSceneMirror>,
}

#[derive(Debug, Default)]
pub struct SceneSnapshotMirror {
    pub entities: Option<Vec<Value>>,
    pub player: Option<Value>,
}

#[derive(Debug)]
pub struct CapturedSceneMirror {
    pub id: Option<u64>,
    pub untouched: bool,
    pub entities: Option<Value>,
    pub player: Option<Value>,
}

impl SaveSnapshotMirror {
    /// Extracts the scene/player values `apply_world_snapshot` mirrors into
    /// `ProjectState`, keeping the rest of the snapshot off the mirror.
    pub fn from_scene(scene: &Value) -> Self {
        Self {
            active: SceneSnapshotMirror {
                entities: scene.get("entities").and_then(Value::as_array).cloned(),
                player: scene
                    .get("player")
                    .filter(|player| !player.is_null())
                    .cloned(),
            },
            other_scenes: scene
                .get("other_scenes")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|captured| CapturedSceneMirror {
                    id: captured.get("id").and_then(Value::as_u64),
                    untouched: captured.get("untouched").and_then(Value::as_bool) == Some(true),
                    entities: captured
                        .get("entities")
                        .filter(|value| !value.is_null())
                        .cloned(),
                    player: captured
                        .get("player")
                        .filter(|value| !value.is_null())
                        .cloned(),
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WorldgenScatterEntryConfig {
    pub model_id: String,
    /// User edited the rules; changing the world size keeps them as stored.
    /// Older projects without the flag are treated as customized.
    pub customized: bool,
    pub max_instances: u32,
    pub density: u32,
    pub min_distance: f32,
    pub altitude_min: f32,
    pub altitude_max: f32,
    pub max_slope_deg: f32,
    pub scale_min: u32,
    pub scale_max: u32,
    pub random_rotation: bool,
    pub cluster_enabled: bool,
    pub cluster_size: u32,
    pub blend_ground: bool,
    pub blend_height: f32,
    pub collision: bool,
}

impl ProjectState {
    /// Every JSON document of the project, lists included.
    pub(crate) fn documents_mut(&mut self) -> Vec<&mut Value> {
        [
            &mut self.scenes,
            &mut self.blueprints,
            &mut self.models,
            &mut self.player_ui_screens,
            &mut self.menu_ui_screens,
            &mut self.belt_ui_screens,
            &mut self.life_ui_screens,
            &mut self.ui_selections,
            &mut self.interaction_tooltips,
            &mut self.piece_animations,
        ]
        .into_iter()
        .flatten()
        .chain(self.entity_meta.values_mut())
        .collect()
    }

    /// Construye el estado a partir del JSON de estado de editor.
    pub fn from_value(value: &Value) -> Self {
        Self {
            project_type: string_field(value, "projectType"),
            game_style: string_field(value, "gameStyle"),
            i18n: i18n_field(value),
            scenes: array_field(value, "scenes"),
            active_scene_id: value.get("activeSceneId").and_then(Value::as_u64),
            blueprints: array_field(value, "blueprints"),
            entity_meta: entity_meta_field(value),
            sounds: array_field(value, "sounds"),
            textures: array_field(value, "textures"),
            items: array_field(value, "items"),
            fonts: array_field(value, "fonts"),
            hud_images: array_field(value, "hudImages"),
            models: array_field(value, "models"),
            backgrounds: array_field(value, "backgrounds"),
            player_ui_screens: array_field(value, "playerUiScreens"),
            menu_ui_screens: array_field(value, "menuUiScreens"),
            belt_ui_screens: array_field(value, "beltUiScreens"),
            life_ui_screens: array_field(value, "lifeUiScreens"),
            ui_selections: array_field(value, "uiSelections"),
            interaction_tooltips: array_field(value, "interactionTooltips"),
            piece_animations: array_field(value, "pieceAnimations"),
            worldgen_biome_textures: worldgen_biome_textures_field(value),
            worldgen_biome_scatter: worldgen_biome_scatter_field(value),
            worldgen_biome_footsteps: worldgen_biome_footsteps_field(value),
            worldgen_mud_texture: string_field(value, "worldGenMudTexture")
                .filter(|path| !path.trim().is_empty()),
            // Empty means the default footstep, not a missing value.
            worldgen_mud_footstep: value
                .get("worldGenMudFootstep")
                .and_then(Value::as_str)
                .map(|sound| sound.trim().to_string()),
            footsteps: value
                .get("footstepSettings")
                .cloned()
                .and_then(|settings| serde_json::from_value(settings).ok())
                .unwrap_or_default(),
        }
    }

    /// Metadatos de editor de una entidad (`entityMeta[id]`).
    pub fn entity_meta_for(&self, entity_id: u64) -> Option<&Value> {
        self.entity_meta.get(&entity_id.to_string())
    }

    /// Construye el estado desde el `manifest.json` de un proyecto abierto.
    pub fn from_manifest_dir(extract_dir: &Path) -> Option<Self> {
        let raw = std::fs::read(extract_dir.join("manifest.json")).ok()?;
        let manifest: Value = rai_engine_core::save_format::decode_value(&raw).ok()?;
        let i18n: I18nConfig =
            serde_json::from_value(manifest.get("i18n").cloned().unwrap_or(Value::Null)).ok()?;
        // The whole manifest is handed over, only renaming what differs: a
        // list of keys here once dropped the ones added later, and the next
        // save erased them from disk.
        let mut document = manifest.clone();
        if let Some(object) = document.as_object_mut() {
            if let Some(kind) = object.get("type").cloned() {
                object.insert("projectType".into(), kind);
            }
            if let Some(models) = object
                .get("resources")
                .and_then(|resources| resources.get("models"))
                .cloned()
            {
                object.insert("models".into(), models);
            }
        }
        let mut state = Self::from_value(&document);
        state.i18n = i18n;
        // The engine names library files by their path inside the session, and
        // the two lists are matched by path on save and on removal.
        for asset in [
            &mut state.sounds,
            &mut state.textures,
            &mut state.fonts,
            &mut state.hud_images,
            &mut state.backgrounds,
        ]
        .into_iter()
        .flatten()
        {
            resolve_asset_path(asset, extract_dir);
        }
        state.entity_meta = entity_meta_from_manifest(&manifest);
        Some(state)
    }
}

fn resolve_asset_path(asset: &mut Value, extract_dir: &Path) {
    let Some(Value::String(path)) = asset.get_mut("path") else {
        return;
    };
    if !path.is_empty() && Path::new(path.as_str()).is_relative() {
        let local = path.replace('/', std::path::MAIN_SEPARATOR_STR);
        *path = extract_dir.join(local).to_string_lossy().into_owned();
    }
}

/// Reconstruye `entityMeta[id]` a partir de las entidades guardadas. El
/// guardado usa estos metadatos para reinyectar scripts, animaciones,
/// bindings y grafos en las entidades.
fn entity_meta_from_manifest(manifest: &Value) -> BTreeMap<String, Value> {
    let mut result = BTreeMap::new();
    let Some(scenes) = manifest.get("scenes").and_then(Value::as_array) else {
        return result;
    };
    for scene in scenes {
        let mut entities: Vec<Value> = scene
            .get("entities")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if let Some(player) = scene.get("player") {
            match player {
                Value::Array(list) => entities.extend(list.iter().cloned()),
                Value::Object(_) => entities.push(player.clone()),
                _ => {}
            }
        }
        for entity in entities {
            let Some(id) = entity.get("id").and_then(Value::as_u64) else {
                continue;
            };
            let path = entity
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let category = entity.get("category").and_then(Value::as_str).unwrap_or("");
            let marker = path.rsplit(['/', '\\']).next().unwrap_or(&path);
            let kind = match marker {
                "[Player]" => "character",
                "[EditorCamera]" | "[Sun]" | "[Ground]" | "[EditorBox]" => "scenario",
                _ if category == "player" || category == "character" => "character",
                _ if category == "environment" || category == "ground" => "scenario",
                _ => "model",
            };
            let mut meta = json!({
                "kind": kind,
                "path": path,
                "name": entity.get("name").cloned().unwrap_or(Value::Null),
                "physicsEnabled": entity.get("colision").cloned().unwrap_or(json!(false)),
                "physicsType": entity.get("physics_type").cloned().unwrap_or(json!("")),
            });
            if let Some(object) = meta.as_object_mut() {
                for (source, target) in [
                    ("animations", "animations"),
                    ("scripts", "scripts"),
                    ("controls", "controlBindings"),
                    ("blueprint_id", "blueprintId"),
                    ("blueprintPart", "blueprintPart"),
                    ("blueprintOverrides", "blueprintOverrides"),
                    ("blueprintSource", "blueprintSource"),
                    ("visualGraph", "visualGraph"),
                    ("visualScriptRhai", "visualScriptRhai"),
                    ("interactable", "interactable"),
                    ("projectile", "projectileConfig"),
                    ("retarget_clips", "retarget_clips"),
                    ("attach_socket_host_id", "attachSocketHostId"),
                    ("attach_socket_id", "attachSocketId"),
                ] {
                    if let Some(value) = entity.get(source)
                        && !value.is_null()
                    {
                        object.insert(target.to_string(), value.clone());
                    }
                }
            }
            result.insert(id.to_string(), meta);
        }
    }
    result
}

pub(crate) fn string_field(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn i18n_field(value: &Value) -> I18nConfig {
    value
        .get("i18n")
        .cloned()
        .and_then(|config| serde_json::from_value(config).ok())
        .unwrap_or_default()
}

fn array_field(value: &Value, key: &str) -> Vec<Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn entity_meta_field(value: &Value) -> BTreeMap<String, Value> {
    value
        .get("entityMeta")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(key, meta)| (key.clone(), meta.clone()))
                .collect()
        })
        .unwrap_or_default()
}

fn worldgen_biome_textures_field(value: &Value) -> [Option<String>; 4] {
    let mut out: [Option<String>; 4] = std::array::from_fn(|_| None);
    let Some(arr) = value.get("worldGenBiomeTextures").and_then(Value::as_array) else {
        return out;
    };
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = arr
            .get(i)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
    }
    out
}

fn worldgen_biome_footsteps_field(value: &Value) -> Option<[String; 4]> {
    let arr = value.get("worldGenBiomeFootsteps")?.as_array()?;
    let mut out = rai_engine_core::footsteps::default_biome_footsteps();
    for (slot, value) in out.iter_mut().zip(arr) {
        if let Some(sound) = value.as_str() {
            *slot = sound.trim().to_string();
        }
    }
    Some(out)
}

fn worldgen_biome_scatter_field(value: &Value) -> Option<[Vec<WorldgenScatterEntryConfig>; 4]> {
    if let Some(arr) = value.get("worldGenBiomeScatter").and_then(Value::as_array) {
        return Some(std::array::from_fn(|i| {
            arr.get(i)
                .and_then(Value::as_array)
                .map(|entries| {
                    entries
                        .iter()
                        .filter_map(parse_worldgen_scatter_entry)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        }));
    }

    // Compat: versión rota previa que guardaba solo 1 modelo por bioma.
    let arr = value
        .get("worldGenBiomeScatterModels")
        .and_then(Value::as_array)?;
    let mut out: [Vec<WorldgenScatterEntryConfig>; 4] = std::array::from_fn(|_| Vec::new());
    for (i, slot) in out.iter_mut().enumerate() {
        let Some(model_id) = arr
            .get(i)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let rules = crate::editor::worldgen::biome_scatter_rules(i);
        slot.push(WorldgenScatterEntryConfig {
            model_id: model_id.to_string(),
            customized: true,
            max_instances: rules.max_instances,
            density: rules.density,
            min_distance: rules.min_distance,
            altitude_min: rules.altitude_min,
            altitude_max: rules.altitude_max,
            max_slope_deg: rules.max_slope_deg,
            scale_min: rules.scale_min,
            scale_max: rules.scale_max,
            random_rotation: rules.random_rotation,
            cluster_enabled: rules.cluster_enabled,
            cluster_size: rules.cluster_size,
            blend_ground: rules.blend_ground,
            blend_height: rules.blend_height,
            collision: rules.collision,
        });
    }
    Some(out)
}

fn parse_worldgen_scatter_entry(value: &Value) -> Option<WorldgenScatterEntryConfig> {
    let model_id = value
        .get("modelId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let defaults = crate::editor::worldgen::ScatterRules::default();
    // Projects saved before the option take the default of the model.
    let (blend_ground, blend_height) = crate::editor::worldgen::model_ground_blend(&model_id);
    let u32_field = |key: &str, default: u32| {
        value
            .get(key)
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(default)
    };
    let f32_field = |key: &str, default: f32| {
        value
            .get(key)
            .and_then(Value::as_f64)
            .map(|n| n as f32)
            .unwrap_or(default)
    };
    let bool_field =
        |key: &str, default: bool| value.get(key).and_then(Value::as_bool).unwrap_or(default);
    Some(WorldgenScatterEntryConfig {
        model_id,
        customized: bool_field("customized", true),
        max_instances: u32_field("maxInstances", defaults.max_instances),
        density: u32_field("density", defaults.density).min(100),
        min_distance: f32_field("minDistance", defaults.min_distance).max(0.0),
        altitude_min: f32_field("altitudeMin", defaults.altitude_min),
        altitude_max: f32_field("altitudeMax", defaults.altitude_max),
        max_slope_deg: f32_field("maxSlopeDeg", defaults.max_slope_deg).clamp(0.0, 90.0),
        scale_min: u32_field("scaleMin", defaults.scale_min),
        scale_max: u32_field("scaleMax", defaults.scale_max),
        random_rotation: bool_field("randomRotation", defaults.random_rotation),
        cluster_enabled: bool_field("clusterEnabled", defaults.cluster_enabled),
        cluster_size: u32_field("clusterSize", defaults.cluster_size).max(1),
        blend_ground: bool_field("blendGround", blend_ground),
        blend_height: f32_field("blendHeight", blend_height).clamp(0.0, 2.0),
        collision: bool_field("collision", defaults.collision),
    })
}

pub fn worldgen_biome_scatter_to_json(entries: &[Vec<WorldgenScatterEntryConfig>; 4]) -> Value {
    Value::Array(
        entries
            .iter()
            .map(|biome_entries| {
                Value::Array(
                    biome_entries
                        .iter()
                        .map(|entry| {
                            json!({
                                "modelId": entry.model_id,
                                "customized": entry.customized,
                                "maxInstances": entry.max_instances,
                                "density": entry.density,
                                "minDistance": entry.min_distance,
                                "altitudeMin": entry.altitude_min,
                                "altitudeMax": entry.altitude_max,
                                "maxSlopeDeg": entry.max_slope_deg,
                                "scaleMin": entry.scale_min,
                                "scaleMax": entry.scale_max,
                                "randomRotation": entry.random_rotation,
                                "clusterEnabled": entry.cluster_enabled,
                                "clusterSize": entry.cluster_size,
                                "blendGround": entry.blend_ground,
                                "blendHeight": entry.blend_height,
                                "collision": entry.collision,
                            })
                        })
                        .collect(),
                )
            })
            .collect(),
    )
}

/// Estado mínimo válido para poder guardar.
pub fn is_saveable(state: &ProjectState) -> bool {
    !state.scenes.is_empty() || !state.entity_meta.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    fn manifest_dir(tag: &str, manifest: Value) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rai-ps-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let bytes = rai_engine_core::save_format::encode(&manifest).unwrap();
        std::fs::write(dir.join("manifest.json"), bytes).unwrap();
        dir
    }

    #[test]
    fn parses_project_state() {
        let value = json!({
            "projectType": "3D",
            "gameStyle": "third-person",
            "i18n": {
                "defaultLanguage": "es",
                "fallbackLanguage": "en",
                "catalogPaths": ["catalogs/ui.json"]
            },
            "activeSceneId": 2,
            "scenes": [{ "id": 1 }, { "id": 2 }],
            "blueprints": [{ "id": "bp_1" }],
            "entityMeta": { "7": { "kind": "character" } },
            "sounds": [{ "name": "a", "path": "C:/a.wav" }],
            "playerUiScreens": [{ "id": "hud_main", "name": "HUD" }]
        });

        let state = ProjectState::from_value(&value);
        assert_eq!(state.project_type.as_deref(), Some("3D"));
        assert_eq!(state.game_style.as_deref(), Some("third-person"));
        assert_eq!(state.i18n.default_language.to_string(), "es");
        assert_eq!(state.i18n.fallback_language.to_string(), "en");
        assert_eq!(
            state.i18n.catalog_paths,
            vec![PathBuf::from("catalogs/ui.json")]
        );
        assert_eq!(state.active_scene_id, Some(2));
        assert_eq!(state.scenes.len(), 2);
        assert_eq!(state.blueprints.len(), 1);
        assert_eq!(state.sounds.len(), 1);
        assert_eq!(state.player_ui_screens.len(), 1);
        assert_eq!(
            state.entity_meta_for(7).and_then(|m| m.get("kind")),
            Some(&json!("character"))
        );
    }

    #[test]
    fn derives_entity_meta_from_manifest_entities() {
        let manifest = json!({
            "type": "3D",
            "i18n": { "defaultLanguage": "es", "fallbackLanguage": "en" },
            "activeSceneId": 1,
            "scenes": [{
                "id": 1,
                "player": { "id": 7, "name": "Player", "category": "player", "model": "[Player]", "controls": { "keyboard_mouse": { "W": { "name": "walk", "source": "x=1;" } } } },
                "entities": [{
                    "id": 9, "name": "Hero", "category": "character", "model": "hero.glb",
                    "scripts": [{ "id": "scr_ai", "name": "ai", "source": "let x=1;" }],
                    "blueprint_id": "bp_1"
                }]
            }],
            "resources": { "models": [{ "name": "Hero", "path": "hero.glb" }] },
            "playerUiScreens": [{ "id": "hud", "name": "HUD" }]
        });
        let meta = entity_meta_from_manifest(&manifest);
        assert_eq!(meta["7"]["kind"], json!("character"));
        assert_eq!(meta["7"]["name"], json!("Player"));
        assert!(meta["7"]["controlBindings"]["keyboard_mouse"]["W"].is_object());
        assert_eq!(meta["9"]["blueprintId"], json!("bp_1"));
        assert_eq!(meta["9"]["scripts"][0]["name"], json!("ai"));
    }

    #[test]
    fn derives_retarget_meta_from_manifest_entities() {
        let manifest = json!({
            "type": "3D",
            "i18n": { "defaultLanguage": "es", "fallbackLanguage": "en" },
            "scenes": [{
                "id": 1,
                "entities": [{
                    "id": 9, "name": "Hero", "category": "character", "model": "hero.glb",
                    "retarget_clips": [
                        { "clip": "wave", "source_model_id": "model_male_base_mesh" },
                        { "clip": "jump", "source_model_id": "model_male_base_mesh" }
                    ]
                }]
            }]
        });
        let meta = entity_meta_from_manifest(&manifest);
        assert_eq!(
            meta["9"]["retarget_clips"].as_array().map(Vec::len),
            Some(2)
        );
    }

    #[test]
    fn loads_manifest_from_disk() {
        let dir = manifest_dir(
            "load",
            json!({
                "type": "3D", "gameStyle": "third-person",
                "i18n": {
                    "defaultLanguage": "es",
                    "fallbackLanguage": "en",
                    "catalogPaths": ["i18n/ui.json"]
                },
                "activeSceneId": 3, "scenes": [{ "id": 3, "name": "Nivel" }],
                "blueprints": [{ "id": "bp" }],
                "playerUiScreens": [{ "id": "hud", "name": "HUD" }],
                "resources": { "models": [{ "name": "Hero", "path": "hero.glb" }] }
            }),
        );
        let state = ProjectState::from_manifest_dir(&dir).expect("manifest leído");
        assert_eq!(state.project_type.as_deref(), Some("3D"));
        assert_eq!(state.i18n.default_language.to_string(), "es");
        assert_eq!(state.i18n.fallback_language.to_string(), "en");
        assert_eq!(
            state.i18n.catalog_paths,
            vec![PathBuf::from("i18n/ui.json")]
        );
        assert_eq!(state.active_scene_id, Some(3));
        assert_eq!(state.models.len(), 1);
        assert_eq!(state.player_ui_screens.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_a_manifest_without_i18n() {
        let dir = manifest_dir("missing", json!({ "type": "3D" }));
        assert!(ProjectState::from_manifest_dir(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn rejects_unknown_i18n_fields_in_manifest() {
        let dir = manifest_dir(
            "unknown-i18n",
            json!({
                "type": "3D",
                "i18n": {
                    "defaultLanguage": "en",
                    "fallbackLanguage": "en",
                    "fallbackLangauge": "en"
                }
            }),
        );
        assert!(ProjectState::from_manifest_dir(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn worldgen_scatter_collision_round_trips_and_defaults_off() {
        let source = json!({
            "worldGenBiomeScatter": [[
                { "modelId": "fir_tree_01", "collision": true },
                { "modelId": "fern_02" }
            ], [], [], []]
        });
        let state = ProjectState::from_value(&source);
        let entries = state.worldgen_biome_scatter.as_ref().expect("scatter");
        assert!(entries[0][0].collision);
        assert!(!entries[0][1].collision);

        let saved = worldgen_biome_scatter_to_json(entries);
        assert_eq!(saved[0][0]["collision"], json!(true));
        assert_eq!(saved[0][1]["collision"], json!(false));
        let reopened = ProjectState::from_value(&json!({ "worldGenBiomeScatter": saved }));
        assert_eq!(
            reopened.worldgen_biome_scatter,
            state.worldgen_biome_scatter
        );
    }

    #[test]
    fn blank_strings_are_none_and_invalid_i18n_uses_default() {
        let state = ProjectState::from_value(&json!({
            "projectType": "  ",
            "i18n": {
                "defaultLanguage": "en",
                "fallbackLanguage": "en",
                "unknownField": true
            }
        }));
        assert_eq!(state.project_type, None);
        assert_eq!(state.i18n, I18nConfig::default());
    }
}
