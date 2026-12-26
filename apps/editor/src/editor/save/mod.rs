//! Guardado del proyecto en Rust: ensamblado del manifiesto + contenedor `.raisave`.

pub mod manifest;
pub mod pack;

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::editor::project_state::{ProjectState, is_saveable};

/// Resultado de un guardado correcto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveSuccess {
    pub save_path: PathBuf,
    pub files: usize,
    pub bytes: u64,
}

impl SaveSuccess {
    pub fn file_name(&self) -> String {
        self.save_path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("project.raisave")
            .to_string()
    }
}

/// Ensambla y escribe el `.raisave` a partir del snapshot del motor y del
/// estado que respondió la UI React.
pub fn write_save(
    engine_scene: &Value,
    state: &ProjectState,
    project_type: &str,
    game_style: &str,
    save_path: &Path,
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
    // A save that cannot be reopened must fail instead of replacing a good file.
    let validation = if project_type == "3D" {
        rai_engine_3d::engine::load_proyect::manifest::validate_manifest(&document)
    } else {
        rai_engine_2d::engine::load_proyect::validate_manifest(&document)
    };
    validation.map_err(|error| format!("el proyecto no se podr�a volver a abrir: {error}"))?;
    let report = pack::pack_and_write(&mut document, extract_dir, save_path)?;

    Ok(SaveSuccess {
        save_path: save_path.to_path_buf(),
        files: report.files,
        bytes: report.bytes,
    })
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

        let save_path = dir.join("project.raisave");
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
            &save_path,
            Some(&dir),
        )
        .unwrap();
        assert!(result.files >= 3);

        // The saved file is a `.raisave` container, not a ZIP.
        let raw_head = fs::read(&save_path).unwrap();
        assert!(rai_engine_core::save_container::has_container_magic(
            &raw_head
        ));
        let file = fs::File::open(&save_path).unwrap();
        let mut archive = rai_engine_core::save_container::ContainerReader::open(file).unwrap();
        let names: Vec<String> = archive
            .entries()
            .iter()
            .map(|entry| entry.name.clone())
            .collect();
        assert!(names.contains(&"manifest.json".to_string()));
        assert!(names.contains(&"sounds/hit.wav".to_string()));
        assert!(names.contains(&"i18n/ui.json".to_string()));
        assert!(!names.contains(&"assets/ui.json".to_string()));

        let manifest_bytes = archive.read_entry("manifest.json").unwrap();
        let manifest: Value = rai_engine_core::save_format::decode_value(&manifest_bytes).unwrap();
        assert_eq!(manifest["sounds"][0]["path"], json!("sounds/hit.wav"));
        assert!(manifest.get("version").is_none());
        assert!(manifest.get("language").is_none());
        assert_eq!(
            manifest["i18n"],
            json!({
                "defaultLanguage": "es",
                "fallbackLanguage": "en",
                "catalogPaths": ["i18n/ui.json"]
            })
        );
        let catalog_bytes = archive.read_entry("i18n/ui.json").unwrap();
        assert_eq!(
            catalog_bytes,
            br#"{"locale":"es","namespace":"ui","entries":[]}"#
        );

        let opened = crate::editor::save_open::open_save(&save_path).unwrap();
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

        let roundtrip_path = dir.join("roundtrip.raisave");
        write_save(
            &engine_scene(),
            &restored,
            "2D",
            "top-down",
            &roundtrip_path,
            Some(&opened.extract_dir),
        )
        .unwrap();
        let roundtrip_file = fs::File::open(&roundtrip_path).unwrap();
        let mut roundtrip =
            rai_engine_core::save_container::ContainerReader::open(roundtrip_file).unwrap();
        let roundtrip_catalog = roundtrip.read_entry("i18n/ui.json").unwrap();
        assert_eq!(roundtrip_catalog, catalog_bytes);
        let _ = std::fs::remove_dir_all(&opened.extract_dir);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_missing_project_state() {
        let dir = temp_dir("empty");
        let save_path = dir.join("empty.save");
        let error = write_save(
            &engine_scene(),
            &ProjectState::default(),
            "2D",
            "top-down",
            &save_path,
            Some(&dir),
        )
        .unwrap_err();
        assert!(error.contains("estado del proyecto"));
        let _ = fs::remove_dir_all(&dir);
    }
}
