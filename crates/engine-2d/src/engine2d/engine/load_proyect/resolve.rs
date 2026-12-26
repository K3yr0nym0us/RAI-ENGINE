use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::engine2d::ipc::{
    SavePlayerUiButtonSnapshot, SavePlayerUiImageSnapshot, SavePlayerUiObjectSnapshot,
    SavePlayerUiRadioGroupSnapshot, SavePlayerUiSelectSnapshot, SavePlayerUiTextBoxSnapshot,
    SavePlayerUiTextInputSnapshot,
};

use super::manifest::{
    ENTITY_MARKERS, NamedPath, ProjectSaveData, SCRIPT_FILE_PREFIX, SavedAnimation,
    SavedAnimationFrame, SavedBlueprint, SavedControlBindings, SavedEntity, SavedScene,
    SavedScript,
};

/// Nombre del manifiesto de build junto al ejecutable (formato en
/// `docs/yaml/build/Game_Build.yaml`).
const BUILD_MANIFEST_ENTRY: &str = "build.json";
/// Única versión de formato de build que este binario sabe abrir.
const BUILD_FORMAT_VERSION: u64 = 1;
/// Subcarpeta del payload cuando el manifiesto no la declara.
const BUILD_PAYLOAD_DEFAULT: &str = "game";

/// Si `candidate` es la raíz de un build (o el propio `build.json`), devuelve
/// la carpeta del payload ya validada; si no, `None` y la ruta sigue tal cual.
pub(super) fn resolve_build_payload_dir(
    candidate: &Path,
    expected_engine: &str,
) -> Option<PathBuf> {
    let build_root = if candidate.is_file() {
        if candidate.file_name()?.to_str()? != BUILD_MANIFEST_ENTRY {
            return None;
        }
        candidate.parent()?.to_path_buf()
    } else {
        candidate.to_path_buf()
    };
    let manifest_path = build_root.join(BUILD_MANIFEST_ENTRY);
    if !manifest_path.is_file() {
        return None;
    }
    let reject = |reason: &str| {
        log::warn!(
            "[build] manifiesto de build ignorado en {}: {reason}",
            manifest_path.display()
        );
        None
    };
    let raw = match fs::read(&manifest_path) {
        Ok(raw) => raw,
        Err(_) => return reject("no se pudo leer"),
    };
    let document: serde_json::Value = match serde_json::from_slice(&raw) {
        Ok(document) => document,
        Err(_) => return reject("no es JSON válido"),
    };
    if document
        .get("formatVersion")
        .and_then(serde_json::Value::as_u64)
        != Some(BUILD_FORMAT_VERSION)
    {
        return reject("formatVersion no soportada");
    }
    if document.get("engine").and_then(serde_json::Value::as_str) != Some(expected_engine) {
        return reject("el motor del build no coincide con este binario");
    }
    let payload = document
        .get("payload")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(BUILD_PAYLOAD_DEFAULT);
    if !is_safe_build_payload(payload) {
        return reject("payload no es una ruta relativa segura");
    }
    let payload_dir = build_root.join(payload);
    if payload_dir.join("manifest.json").is_file() {
        Some(payload_dir)
    } else {
        reject("falta manifest.json en el payload")
    }
}

/// El payload declarado debe quedarse dentro de la raíz de build: nada de
/// rutas absolutas, prefijos de unidad ni componentes `..`.
fn is_safe_build_payload(payload: &str) -> bool {
    !payload.trim().is_empty()
        && Path::new(payload)
            .components()
            .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

/// Raíz de proyecto efectiva: desenvuelve el build si lo hay; si no, la ruta
/// tal cual (directorio extraído suelto, como hasta ahora).
pub(super) fn resolve_project_root(path: &str, expected_engine: &str) -> PathBuf {
    let candidate = PathBuf::from(path);
    resolve_build_payload_dir(&candidate, expected_engine).unwrap_or(candidate)
}

/// Raíz de build buscada al arrancar: `RAI_BUILD_DIR` (lo fija `--build-dir`)
/// o la carpeta del ejecutable. Solo devuelve raíz si el payload valida.
pub(super) fn built_game_root(expected_engine: &str) -> Option<PathBuf> {
    let candidate = match rai_engine_core::startup_config::build_dir() {
        Some(value) => value,
        None => std::env::current_exe().ok()?.parent()?.to_path_buf(),
    };
    resolve_build_payload_dir(&candidate, expected_engine)?;
    let root = if candidate.is_file() {
        candidate.parent()?.to_path_buf()
    } else {
        candidate
    };
    Some(root)
}

pub(in crate::engine2d::engine) fn load_project_from_extract_dir(
    extract_path: &str,
) -> Result<ProjectSaveData, String> {
    let extract_dir = Path::new(extract_path);
    if extract_dir.is_file() {
        return Err(
            "se esperaba directorio extraído, no archivo .save (Electron ya descomprimió)"
                .to_string(),
        );
    }
    if !extract_dir.is_dir() {
        return Err("directorio de proyecto no encontrado".to_string());
    }

    let manifest_path = extract_dir.join("manifest.json");
    if !manifest_path.is_file() {
        return Err("manifest.json no encontrado en directorio extraído".to_string());
    }

    let raw = fs::read(&manifest_path).map_err(|e| e.to_string())?;
    let manifest: serde_json::Value = rai_engine_core::save_format::decode_value(&raw)?;
    parse_project_manifest(manifest)
}

/// Rejects a manifest this engine would not be able to open.
pub fn validate_manifest(manifest: &serde_json::Value) -> Result<(), String> {
    parse_project_manifest(manifest.clone()).map(|_| ())
}

fn parse_project_manifest(manifest: serde_json::Value) -> Result<ProjectSaveData, String> {
    crate::i18n::validate_project_manifest(&manifest)?;
    let project: ProjectSaveData = serde_json::from_value(manifest).map_err(|e| e.to_string())?;
    if project.r#type.is_empty() || project.gameStyle.is_empty() {
        return Err("manifest.json inválido (falta type o gameStyle)".to_string());
    }

    Ok(project)
}

pub(super) fn entity_path_marker(p: &str) -> Option<&'static str> {
    let marker = p.split(['/', '\\']).next_back().unwrap_or(p);
    ENTITY_MARKERS.iter().copied().find(|m| *m == marker)
}

fn resolve_path(p: &str, extracted_dir: &Path) -> String {
    if p.is_empty() {
        return p.to_string();
    }
    if entity_path_marker(p).is_some() {
        return entity_path_marker(p).unwrap().to_string();
    }
    if Path::new(p).is_absolute() {
        log::error!("[load] manifest path must be relative to .save extract dir: {p}");
    }
    let normalized = p.replace('/', std::path::MAIN_SEPARATOR_STR);
    extracted_dir
        .join(normalized)
        .to_string_lossy()
        .into_owned()
}

fn resolve_optional_path(p: &Option<String>, extracted_dir: &Path) -> Option<String> {
    p.as_ref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| resolve_path(s, extracted_dir))
}

fn resolve_script_source(source: &str, extracted_dir: &Path) -> String {
    if source.is_empty() {
        return String::new();
    }
    // Rhai embebido en manifest (p. ej. controles tras migración del .save).
    if !source.starts_with(SCRIPT_FILE_PREFIX) {
        return source.to_string();
    }
    let rel = &source[SCRIPT_FILE_PREFIX.len()..];
    let normalized = rel.replace('/', std::path::MAIN_SEPARATOR_STR);
    let abs = extracted_dir.join(normalized);
    if !abs.is_file() {
        log::warn!("script referenciado no encontrado en save: {rel}");
        return String::new();
    }
    fs::read_to_string(&abs).unwrap_or_default()
}

fn resolve_scripts(
    scripts: &Option<Vec<SavedScript>>,
    extracted_dir: &Path,
) -> Option<Vec<SavedScript>> {
    scripts.as_ref().map(|list| {
        list.iter()
            .map(|s| SavedScript {
                name: s.name.clone(),
                source: resolve_script_source(&s.source, extracted_dir),
            })
            .collect()
    })
}

fn resolve_control_bindings(
    bindings: &Option<SavedControlBindings>,
    extracted_dir: &Path,
) -> Option<SavedControlBindings> {
    bindings.as_ref().map(|b| SavedControlBindings {
        keyboard_mouse: b
            .keyboard_mouse
            .iter()
            .map(|(k, s)| {
                (
                    k.clone(),
                    SavedScript {
                        name: s.name.clone(),
                        source: resolve_script_source(&s.source, extracted_dir),
                    },
                )
            })
            .collect(),
        gamepad: b
            .gamepad
            .iter()
            .map(|(k, s)| {
                (
                    k.clone(),
                    SavedScript {
                        name: s.name.clone(),
                        source: resolve_script_source(&s.source, extracted_dir),
                    },
                )
            })
            .collect(),
    })
}

fn resolve_entity(entity: &SavedEntity, extracted_dir: &Path) -> SavedEntity {
    SavedEntity {
        path: resolve_path(&entity.path, extracted_dir),
        scripts: resolve_scripts(&entity.scripts, extracted_dir),
        control_bindings: resolve_control_bindings(&entity.control_bindings, extracted_dir),
        animations: entity.animations.as_ref().map(|anims| {
            anims
                .iter()
                .map(|anim| SavedAnimation {
                    audio_path: resolve_optional_path(&anim.audio_path, extracted_dir),
                    frames: anim
                        .frames
                        .iter()
                        .map(|f| SavedAnimationFrame {
                            path: resolve_path(&f.path, extracted_dir),
                            ..f.clone()
                        })
                        .collect(),
                    scripts: resolve_scripts(&anim.scripts, extracted_dir),
                    ..anim.clone()
                })
                .collect()
        }),
        ..entity.clone()
    }
}

pub(super) fn resolve_loaded_paths(project: &mut ProjectSaveData, extracted_dir: &Path) {
    let has_scenes = !project.scenes.is_empty();

    project.sounds = project
        .sounds
        .iter()
        .map(|s| NamedPath {
            name: s.name.clone(),
            path: resolve_path(&s.path, extracted_dir),
        })
        .collect();
    project.fonts = project
        .fonts
        .iter()
        .map(|f| NamedPath {
            name: f.name.clone(),
            path: resolve_path(&f.path, extracted_dir),
        })
        .collect();
    project.backgrounds = project
        .backgrounds
        .iter()
        .map(|b| NamedPath {
            name: b.name.clone(),
            path: resolve_path(&b.path, extracted_dir),
        })
        .collect();

    if !has_scenes {
        project.backgroundPath = resolve_optional_path(&project.backgroundPath, extracted_dir);
        project.sprites = project
            .sprites
            .iter()
            .map(|s| NamedPath {
                name: s.name.clone(),
                path: resolve_path(&s.path, extracted_dir),
            })
            .collect();
        project.entities = project
            .entities
            .iter()
            .map(|e| resolve_entity(e, extracted_dir))
            .collect();
        project.player = project
            .player
            .as_ref()
            .map(|e| resolve_entity(e, extracted_dir));
        project.camera2d = project.camera2d.clone();
    } else {
        project.entities.clear();
        project.backgroundPath = None;
        project.sprites.clear();
        project.world = None;
        project.player = None;
        project.camera2d = None;
    }

    project.scenes = project
        .scenes
        .iter()
        .map(|scene| SavedScene {
            backgroundPath: resolve_optional_path(&scene.backgroundPath, extracted_dir),
            sprites: scene
                .sprites
                .iter()
                .map(|s| NamedPath {
                    name: s.name.clone(),
                    path: resolve_path(&s.path, extracted_dir),
                })
                .collect(),
            entities: scene
                .entities
                .iter()
                .map(|e| resolve_entity(e, extracted_dir))
                .collect(),
            player: scene
                .player
                .as_ref()
                .map(|e| resolve_entity(e, extracted_dir)),
            ..scene.clone()
        })
        .collect();

    project.hud_images = project
        .hud_images
        .iter()
        .map(|img| NamedPath {
            name: img.name.clone(),
            path: resolve_path(&img.path, extracted_dir),
        })
        .collect();
    project.player_ui_text_boxes = project
        .player_ui_text_boxes
        .iter()
        .map(|b| SavePlayerUiTextBoxSnapshot {
            font_path: resolve_path(&b.font_path, extracted_dir),
            ..b.clone()
        })
        .collect();
    project.player_ui_buttons = project
        .player_ui_buttons
        .iter()
        .map(|b| SavePlayerUiButtonSnapshot {
            font_path: resolve_path(&b.font_path, extracted_dir),
            texture_path: resolve_optional_path(&b.texture_path, extracted_dir),
            ..b.clone()
        })
        .collect();
    project.player_ui_images = project
        .player_ui_images
        .iter()
        .map(|img| SavePlayerUiImageSnapshot {
            image_path: resolve_path(&img.image_path, extracted_dir),
            ..img.clone()
        })
        .collect();
    project.player_ui_objects = project
        .player_ui_objects
        .iter()
        .map(|obj| SavePlayerUiObjectSnapshot {
            texture_path: resolve_optional_path(&obj.texture_path, extracted_dir),
            ..obj.clone()
        })
        .collect();
    project.player_ui_text_inputs = project
        .player_ui_text_inputs
        .iter()
        .map(|b| SavePlayerUiTextInputSnapshot {
            font_path: resolve_path(&b.font_path, extracted_dir),
            ..b.clone()
        })
        .collect();
    project.player_ui_selects = project
        .player_ui_selects
        .iter()
        .map(|b| SavePlayerUiSelectSnapshot {
            font_path: resolve_path(&b.font_path, extracted_dir),
            ..b.clone()
        })
        .collect();
    project.player_ui_radios = project
        .player_ui_radios
        .iter()
        .map(|b| SavePlayerUiRadioGroupSnapshot {
            font_path: resolve_path(&b.font_path, extracted_dir),
            ..b.clone()
        })
        .collect();

    project.blueprints = project
        .blueprints
        .iter()
        .map(|bp| SavedBlueprint {
            path: resolve_path(&bp.path, extracted_dir),
            scripts: resolve_scripts(&bp.scripts, extracted_dir),
            control_bindings: resolve_control_bindings(&bp.control_bindings, extracted_dir),
            animations: bp.animations.as_ref().map(|anims| {
                anims
                    .iter()
                    .map(|anim| SavedAnimation {
                        audio_path: resolve_optional_path(&anim.audio_path, extracted_dir),
                        frames: anim
                            .frames
                            .iter()
                            .map(|f| SavedAnimationFrame {
                                path: resolve_path(&f.path, extracted_dir),
                                ..f.clone()
                            })
                            .collect(),
                        scripts: resolve_scripts(&anim.scripts, extracted_dir),
                        ..anim.clone()
                    })
                    .collect()
            }),
            ..bp.clone()
        })
        .collect();
}
