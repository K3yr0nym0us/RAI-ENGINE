//! Guardado del proyecto en Rust: ensamblado del manifiesto y escritura de la
//! carpeta del proyecto (o del payload de un build).

pub mod manifest;
pub mod pack;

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

/// Resultado de un guardado correcto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveSuccess {
    pub project_dir: PathBuf,
    pub files: usize,
    pub bytes: u64,
}

impl SaveSuccess {
    pub fn name(&self) -> String {
        self.project_dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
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
        SaveTarget::BuildPayload(dir) => (
            dir,
            pack::pack_into_directory(&mut document, extract_dir, dir)?,
        ),
    };

    Ok(SaveSuccess {
        project_dir: project_dir.to_path_buf(),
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
}
