//! Guardado del proyecto en Rust: ensamblado del manifiesto y escritura de la
//! carpeta del proyecto (o del payload de un build).

mod fingerprint;
pub mod manifest;
pub mod pack;
pub use fingerprint::{document_fingerprint, manifest_fingerprint};
#[cfg(test)]
mod round_trip_tests;

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::editor::project_state::{ProjectState, is_saveable};

/// Dónde se escribe un guardado.
#[derive(Debug, Clone, Copy)]
pub enum SaveTarget<'a> {
    /// Carpeta del proyecto.
    Project(&'a Path),
    /// Directorio temporal que consume el cook de un build.
    BuildPayload(&'a Path),
}

/// Recuento de lo guardado por tipo, para el resumen de la consola.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SaveCounts {
    pub scenes: usize,
    pub entities: usize,
    pub scripts: usize,
    pub textures: usize,
    pub models: usize,
    pub sounds: usize,
    pub fonts: usize,
    pub images: usize,
    pub backgrounds: usize,
    pub blueprints: usize,
}

impl SaveCounts {
    /// Cuenta lo que contiene el manifiesto ya empaquetado. Los recuentos son
    /// de entradas lógicas (una textura, un modelo, un sonido...), no de tiers.
    pub fn from_document(document: &Value) -> Self {
        let mut counts = Self::default();
        if let Some(scenes) = document.get("scenes").and_then(Value::as_array) {
            counts.scenes = scenes.len();
            for scene in scenes {
                counts.entities += scene
                    .get("entities")
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len);
                if scene.get("player").is_some_and(Value::is_object) {
                    counts.entities += 1;
                }
            }
        }
        count_scripts(document, &mut counts.scripts);
        counts.textures = array_len(document, "textures");
        counts.models = document
            .pointer("/resources/models")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        counts.sounds = array_len(document, "sounds");
        counts.fonts = array_len(document, "fonts");
        counts.images = array_len(document, "hudImages");
        counts.backgrounds = array_len(document, "backgrounds");
        counts.blueprints = array_len(document, "blueprints");
        counts
    }
}

fn array_len(document: &Value, key: &str) -> usize {
    document
        .get(key)
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
}

fn count_scripts(value: &Value, count: &mut usize) {
    match value {
        Value::Object(map) => {
            let script_owner =
                map.contains_key("name") || map.contains_key("path") || map.contains_key("id");
            for (key, child) in map {
                if key == "i18n" || key == "visualGraph" {
                    continue;
                }
                if matches!(
                    key.as_str(),
                    "sceneScriptRhai" | "visualScriptRhai" | "script_rhai" | "scriptRhai"
                ) {
                    if child.as_str().is_some_and(|text| !text.trim().is_empty()) {
                        *count += 1;
                    }
                    continue;
                }
                if key == "source"
                    && child.as_str().is_some_and(|text| !text.trim().is_empty())
                    && script_owner
                {
                    *count += 1;
                    continue;
                }
                count_scripts(child, count);
            }
        }
        Value::Array(items) => {
            for item in items {
                count_scripts(item, count);
            }
        }
        _ => {}
    }
}

/// Resultado de un guardado correcto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveSuccess {
    pub project_dir: PathBuf,
    pub files: usize,
    pub bytes: u64,
    pub counts: SaveCounts,
    /// Fingerprint of the logical manifest before packing rewrote paths.
    pub fingerprint: u64,
}

impl SaveSuccess {
    pub fn name(&self) -> String {
        self.project_dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Resumen breve en español para la consola: recuentos por tipo y tamaño.
    pub fn summary(&self) -> String {
        let c = self.counts;
        let mut parts = vec![
            count_label(c.scenes, "escena", "escenas"),
            count_label(c.entities, "entidad", "entidades"),
        ];
        for (amount, singular, plural) in [
            (c.scripts, "script", "scripts"),
            (c.textures, "textura", "texturas"),
            (c.models, "modelo", "modelos"),
            (c.sounds, "sonido", "sonidos"),
            (c.fonts, "fuente", "fuentes"),
            (c.images, "imagen", "imágenes"),
            (c.backgrounds, "fondo", "fondos"),
            (c.blueprints, "blueprint", "blueprints"),
        ] {
            if amount > 0 {
                parts.push(count_label(amount, singular, plural));
            }
        }
        format!(
            "{}; {} archivos, {}",
            parts.join(", "),
            self.files,
            format_size(self.bytes)
        )
    }
}

fn count_label(amount: usize, singular: &str, plural: &str) -> String {
    format!("{amount} {}", if amount == 1 { singular } else { plural })
}

fn format_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * 1024;
    if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{} KB", bytes / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Ensambla y escribe el proyecto a partir del snapshot del motor y del estado
/// del editor.
pub fn write_save(
    engine_scene: &Value,
    state: &ProjectState,
    project_type: &str,
    game_style: &str,
    target: SaveTarget<'_>,
    extract_dir: Option<&Path>,
) -> Result<SaveSuccess, String> {
    if !is_saveable(state) {
        return Err("la UI no entregó el estado del proyecto".to_string());
    }

    let mut document = manifest::build_manifest(&manifest::ManifestInput {
        engine_scene,
        state,
        project_type,
        game_style,
    });
    let fingerprint = document_fingerprint(&document);
    // A save that cannot be reopened must fail instead of replacing a good one.
    let validation = if project_type == "3D" {
        rai_engine_3d::engine::load_proyect::manifest::validate_manifest(&document)
    } else {
        rai_engine_2d::engine::load_proyect::validate_manifest(&document)
    };
    validation.map_err(|error| format!("el proyecto no se podría volver a abrir: {error}"))?;
    let (project_dir, report) = match target {
        SaveTarget::Project(dir) => (
            dir,
            pack::pack_and_write_project(&mut document, extract_dir, dir)?,
        ),
        SaveTarget::BuildPayload(dir) => {
            let mut report = pack::pack_into_directory_for_build(&mut document, extract_dir, dir)?;
            let (files, bytes) = directory_totals(dir);
            report.files = files;
            report.bytes = bytes;
            (dir, report)
        }
    };

    let counts = SaveCounts::from_document(&document);
    Ok(SaveSuccess {
        project_dir: project_dir.to_path_buf(),
        files: report.files,
        bytes: report.bytes,
        counts,
        fingerprint,
    })
}
/// Archivos y bytes de un directorio ya escrito (payload temporal de build).
fn directory_totals(dir: &Path) -> (usize, u64) {
    let mut files = 0usize;
    let mut bytes = 0u64;
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if let Ok(meta) = entry.metadata() {
                files += 1;
                bytes += meta.len();
            }
        }
    }
    (files, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rai_engine_core::i18n::I18nConfig;
    use serde_json::json;
    use std::fs;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rai-save-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn engine_scene() -> Value {
        json!({
            "world": { "world_width": 10.0, "world_height": 10.0, "world_depth": 10.0,
                       "world_radius": 5.0, "grid_visible": true, "grid_cell_size": 1.0,
                       "gravity": 9.81, "target_fps": 60 },
            "entities": [], "sprites": [], "models": [], "sounds": [], "backgrounds": []
        })
    }

    #[test]
    fn writes_manifest_and_assets() {
        let dir = temp_dir("assets");
        let assets = dir.join("src");
        fs::create_dir_all(&assets).unwrap();
        let sound = assets.join("hit.wav");
        fs::write(&sound, b"RIFF").unwrap();
        let catalog = assets.join("catalogs").join("ui.json");
        fs::create_dir_all(catalog.parent().unwrap()).unwrap();
        fs::write(
            &catalog,
            br#"{"locale":"es","namespace":"ui","entries":[]}"#,
        )
        .unwrap();

        let project_dir = dir.join("Game");
        let state = ProjectState {
            project_type: Some("2D".into()),
            game_style: Some("top-down".into()),
            i18n: I18nConfig {
                default_language: "es".parse().unwrap(),
                fallback_language: "en".parse().unwrap(),
                catalog_paths: vec![catalog.clone()],
            },
            scenes: vec![
                json!({ "id": 1, "name": "Nivel", "entities": [], "player": null, "sprites": [] }),
            ],
            active_scene_id: Some(1),
            sounds: vec![json!({ "name": "hit", "path": sound.to_string_lossy() })],
            ..ProjectState::default()
        };

        let result = write_save(
            &engine_scene(),
            &state,
            "2D",
            "top-down",
            SaveTarget::Project(&project_dir),
            Some(&dir),
        )
        .unwrap();
        assert!(result.files >= 3);
        for file in [
            "project.rai.json",
            "scenes/scene-1.json",
            "sounds/hit.wav",
            "i18n/ui.json",
        ] {
            assert!(project_dir.join(file).is_file(), "{file}");
        }
        assert!(!project_dir.join("assets/ui.json").exists());
        // The session mirrors the save: the engine rebuilds its baselines there.
        let session = ProjectState::from_manifest_dir(&dir).unwrap();
        assert_eq!(
            session.i18n.catalog_paths,
            vec![PathBuf::from("i18n/ui.json")]
        );
        assert!(dir.join("sounds/hit.wav").is_file());
        let catalog_bytes = fs::read(project_dir.join("i18n/ui.json")).unwrap();

        let opened = crate::editor::save_open::open_project(&project_dir).unwrap();
        let restored = ProjectState::from_manifest_dir(&opened.extract_dir).unwrap();
        assert_eq!(restored.i18n.default_language, state.i18n.default_language);
        assert_eq!(
            restored.i18n.fallback_language,
            state.i18n.fallback_language
        );
        assert_eq!(
            restored.i18n.catalog_paths,
            vec![PathBuf::from("i18n/ui.json")]
        );

        // Saving what was opened keeps every file byte for byte.
        let scene = fs::read(project_dir.join("scenes/scene-1.json")).unwrap();
        write_save(
            &engine_scene(),
            &restored,
            "2D",
            "top-down",
            SaveTarget::Project(&project_dir),
            Some(&opened.extract_dir),
        )
        .unwrap();
        assert_eq!(
            fs::read(project_dir.join("i18n/ui.json")).unwrap(),
            catalog_bytes
        );
        assert_eq!(
            fs::read(project_dir.join("scenes/scene-1.json")).unwrap(),
            scene
        );
        let _ = std::fs::remove_dir_all(&opened.extract_dir);

        let _ = fs::remove_dir_all(&dir);
    }
    #[test]
    fn rejects_missing_project_state() {
        let dir = temp_dir("empty");
        let project_dir = dir.join("empty");
        let error = write_save(
            &engine_scene(),
            &ProjectState::default(),
            "2D",
            "top-down",
            SaveTarget::Project(&project_dir),
            Some(&dir),
        )
        .unwrap_err();
        assert!(error.contains("estado del proyecto"));
        let _ = fs::remove_dir_all(&dir);
    }

    /// Assets imported this session only exist in the engine capture.
    #[test]
    fn imported_sounds_and_backgrounds_persist_until_removed() {
        let dir = temp_dir("library");
        let sound = dir.join("hit.wav");
        let background = dir.join("sky.png");
        fs::write(&sound, b"RIFF").unwrap();
        fs::write(&background, b"PNG").unwrap();
        let project = dir.join("Game");
        let state = ProjectState {
            scenes: vec![json!({ "id": 1, "name": "Level", "entities": [] })],
            active_scene_id: Some(1),
            ..ProjectState::default()
        };
        let save = |scene: &Value, state: &ProjectState, session: &Path| {
            write_save(
                scene,
                state,
                "2D",
                "top-down",
                SaveTarget::Project(&project),
                Some(session),
            )
            .unwrap();
        };
        let mut scene = engine_scene();
        scene["sounds"] = json!([{ "name": "hit", "path": sound.to_string_lossy() }]);
        scene["backgrounds"] = json!([{ "name": "sky", "path": background.to_string_lossy() }]);
        save(&scene, &state, &dir);
        assert!(project.join("sounds/hit.wav").is_file());
        assert!(project.join("hud-images/sky.png").is_file());

        // Reopened, the engine reports the files inside the session.
        let opened = crate::editor::save_open::open_project(&project).unwrap();
        let session = opened.extract_dir.clone();
        let mut restored = ProjectState::from_manifest_dir(&session).unwrap();
        let path = |list: &[Value]| list[0]["path"].as_str().unwrap().to_string();
        scene["sounds"] = json!([{ "name": "hit", "path": path(&restored.sounds) }]);
        scene["backgrounds"] = json!([{ "name": "sky", "path": path(&restored.backgrounds) }]);
        assert!(Path::new(&path(&restored.sounds)).starts_with(&session));
        save(&scene, &restored, &session);
        let again = ProjectState::from_manifest_dir(
            &crate::editor::save_open::open_project(&project)
                .unwrap()
                .extract_dir,
        )
        .unwrap();
        assert_eq!((again.sounds.len(), again.backgrounds.len()), (1, 1));
        assert!(!project.join("sounds/hit_1.wav").exists());

        // Removal drops them from both the state and the engine.
        restored.sounds.clear();
        restored.backgrounds.clear();
        save(&engine_scene(), &restored, &session);
        assert!(!project.join("sounds/hit.wav").exists());
        assert!(!project.join("hud-images/sky.png").exists());
    }

    #[test]
    fn summary_counts_saved_items_by_type_and_size() {
        let document = json!({
            "scenes": [
                {
                    "id": 1,
                    "entities": [{ "id": 1 }, { "id": 2 }],
                    "player": { "id": 3 },
                    "sceneScriptRhai": "let a = 1;",
                    "visualScriptRhai": "// comentario\nfn tick() {}",
                },
                {
                    "id": 2,
                    "entities": [{
                        "id": 4,
                        "scripts": [{ "id": "scr_a", "name": "a.rhai", "source": "// x" }],
                    }],
                    "player": null,
                },
            ],
            "i18n": { "defaultLanguage": "es", "source": "no cuenta" },
            "textures": [{ "path": "a" }],
            "resources": { "models": [{ "id": "m" }] },
            "sounds": [{ "path": "s1" }, { "path": "s2" }],
            "fonts": [{ "path": "f" }],
            "hudImages": [{ "path": "i" }],
            "backgrounds": [{ "path": "b" }],
            "blueprints": [{ "id": "bp" }],
        });

        let counts = SaveCounts::from_document(&document);
        assert_eq!(
            counts,
            SaveCounts {
                scenes: 2,
                entities: 4,
                scripts: 3,
                textures: 1,
                models: 1,
                sounds: 2,
                fonts: 1,
                images: 1,
                backgrounds: 1,
                blueprints: 1,
            }
        );
        let success = SaveSuccess {
            project_dir: PathBuf::from("Game"),
            files: 12,
            bytes: 1536,
            counts,
            fingerprint: 0,
        };
        assert_eq!(
            success.summary(),
            "2 escenas, 4 entidades, 3 scripts, 1 textura, 1 modelo, 2 sonidos, 1 fuente, 1 imagen, 1 fondo, 1 blueprint; 12 archivos, 1 KB"
        );
    }
}
