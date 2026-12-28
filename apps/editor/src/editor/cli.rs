//! Parseo de los argumentos con los que el launcher lanza el editor.

use std::path::{Path, PathBuf};

use crate::editor::context::{ProjectContext, ProjectType};
use rai_engine_core::project_folder;

pub use rai_engine_ui::i18n::Locale;

/// Persists the locale for the launcher and the next editor session.
pub fn save_locale(locale: Locale) {
    // Tests drive the same handlers and must not touch the user's preferences.
    if cfg!(test) {
        return;
    }
    if let Err(error) = rai_engine_core::preferences::save_locale(locale.as_str()) {
        log::warn!("[editor] no se pudo guardar el idioma: {error}");
    }
}

/// Configuración de arranque del editor egui.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cli {
    pub context: ProjectContext,
    pub project_dir: Option<String>,
    pub extract_dir: Option<String>,
    pub locale: Locale,
    /// Launched by the native launcher: closing asks for confirmation first.
    pub confirm_exit: bool,
    /// Carpeta temporal creada por Rust al abrir un proyecto; se borra al salir.
    pub temp_extract_dir: Option<PathBuf>,
}

impl Default for Cli {
    fn default() -> Self {
        Self {
            context: ProjectContext::new(ProjectType::ThreeD, None),
            project_dir: None,
            extract_dir: None,
            locale: Locale::default(),
            confirm_exit: false,
            temp_extract_dir: None,
        }
    }
}

impl Cli {
    /// Parsea `args` (incluyendo el nombre del ejecutable en la posición 0).
    ///
    /// Es tolerante: las banderas desconocidas se ignoran y una bandera sin
    /// valor conserva el valor por defecto.
    #[cfg(test)]
    pub fn parse_from<I, S>(args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        Self::parse_from_with_default(args, Locale::default())
    }

    /// Like [`Self::parse_from`], but `default_locale` applies when `--locale`
    /// is absent. Used to start from the persisted user preference.
    pub fn parse_from_with_default<I, S>(args: I, default_locale: Locale) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let args: Vec<String> = args
            .into_iter()
            .map(|value| value.as_ref().to_string())
            .collect();

        let mut project_type = ProjectType::ThreeD;
        let mut game_style: Option<String> = None;
        let mut project_dir: Option<String> = None;
        let mut extract_dir: Option<String> = None;
        let mut locale = default_locale;
        let mut confirm_exit = false;

        let mut index = 1;
        while index < args.len() {
            let flag = args[index].as_str();
            let value = args
                .get(index + 1)
                .map(String::as_str)
                .filter(|value| !value.starts_with("--"));

            match flag {
                "--project-type" => {
                    if let Some(value) = value {
                        project_type = ProjectType::parse(value).unwrap_or(project_type);
                        index += 1;
                    }
                }
                "--game-style" => {
                    if let Some(value) = value {
                        let trimmed = value.trim();
                        game_style = (!trimmed.is_empty()).then(|| trimmed.to_string());
                        index += 1;
                    }
                }
                "--project" => {
                    if let Some(value) = value {
                        let trimmed = value.trim();
                        project_dir = (!trimmed.is_empty()).then(|| trimmed.to_string());
                        index += 1;
                    }
                }
                "--extract-dir" => {
                    if let Some(value) = value {
                        let trimmed = value.trim();
                        extract_dir = (!trimmed.is_empty()).then(|| trimmed.to_string());
                        index += 1;
                    }
                }
                "--locale" => {
                    if let Some(value) = value {
                        locale = Locale::parse(value);
                        index += 1;
                    }
                }
                "--confirm-exit" => confirm_exit = true,
                _ => {}
            }

            index += 1;
        }

        Self {
            context: ProjectContext::new(project_type, game_style.as_deref()),
            project_dir,
            extract_dir,
            locale,
            confirm_exit,
            temp_extract_dir: None,
        }
    }

    /// Si el launcher entregó solo un `--project`, abre la carpeta y decide el
    /// tipo de proyecto leyendo su manifiesto.
    ///
    /// Los proyectos nuevos siguen pasando `--project-type` y no llegan aquí.
    pub fn resolve_save(&mut self) -> Result<(), String> {
        if self.extract_dir.is_some() {
            // El llamador ya extrajo el save; respetar la carpeta.
            return Ok(());
        }
        let Some(project_dir) = self.project_dir.clone() else {
            // A new project needs a directory for imported assets before its
            // first save; it is removed on exit like an extracted save.
            let dir = crate::editor::save_open::extract_dir()?;
            self.extract_dir = Some(dir.to_string_lossy().into_owned());
            self.temp_extract_dir = Some(dir);
            return Ok(());
        };
        let opened = crate::editor::save_open::open_project(std::path::Path::new(&project_dir))?;
        let game_style = opened.game_style.map(|style| style.as_str().to_string());
        self.context = ProjectContext::new(opened.project_type, game_style.as_deref());
        self.project_dir = Some(opened.root.to_string_lossy().into_owned());
        self.extract_dir = Some(opened.extract_dir.to_string_lossy().into_owned());
        self.temp_extract_dir = Some(opened.extract_dir);
        Ok(())
    }
    pub fn usage() -> &'static str {
        "rai_engine_editor [--project-type <2D|3D>] [--game-style <estilo>] \
[--project <carpeta>] [--extract-dir <ruta>] [--locale <BCP-47>] [--confirm-exit]\n\
Con solo --project, el editor abre la carpeta y decide 2D/3D desde su manifest."
    }
}

/// Comando `set_scene` que el editor dispara al motor al abrir un proyecto.
///
/// `setup_empty_3d()` deja el mundo vacío esperando este comando.
pub fn saved_scene_command(cli: &Cli) -> Option<serde_json::Value> {
    cli.project_dir.as_ref()?;
    let extract_dir = cli.extract_dir.as_deref()?;
    let scene = if cli.context.is_3d() {
        cli.context.game_style.as_str().to_string()
    } else {
        "2D".to_string()
    };
    Some(serde_json::json!({
        "cmd": "set_scene",
        "scene": scene,
        "save_path": extract_dir,
    }))
}

/// Whether the project being opened holds a generated world, whose terrain is
/// rebuilt by the worldgen plugin instead of being stored.
pub fn has_saved_worldgen(cli: &Cli) -> bool {
    cli.project_dir
        .as_deref()
        .and_then(|dir| project_folder::project_root(Path::new(dir)))
        .and_then(|root| std::fs::read(root.join("project.rai.json")).ok())
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .is_some_and(|manifest| manifest.pointer("/project/worldGen3d").is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::context::GameStyle;

    #[test]
    fn detects_a_saved_generated_world() {
        let root = std::env::temp_dir().join(format!("rai-cli-worldgen-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let manifest = root.join("project.rai.json");
        let cli = Cli::parse_from(["rai_engine_editor", "--project", root.to_str().unwrap()]);

        std::fs::write(&manifest, r#"{"project":{}}"#).unwrap();
        assert!(!has_saved_worldgen(&cli));
        std::fs::write(&manifest, r#"{"project":{"worldGen3d":{}}}"#).unwrap();
        assert!(has_saved_worldgen(&cli));

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn parses_full_command_line() {
        let cli = Cli::parse_from([
            "rai_engine_editor",
            "--project-type",
            "2D",
            "--game-style",
            "side-scroller",
            "--project",
            "C:/projects/game",
            "--extract-dir",
            "C:/tmp/game",
            "--locale",
            "es",
        ]);

        assert_eq!(cli.context.project_type, ProjectType::TwoD);
        assert_eq!(cli.context.game_style, GameStyle::SideScroller);
        assert!(!cli.context.game_style_adjusted);
        assert_eq!(cli.project_dir.as_deref(), Some("C:/projects/game"));
        assert_eq!(cli.extract_dir.as_deref(), Some("C:/tmp/game"));
        assert_eq!(cli.locale, Locale::parse("es"));
    }

    #[test]
    fn uses_defaults_without_arguments() {
        let cli = Cli::parse_from(["rai_engine_editor"]);
        assert_eq!(cli, Cli::default());
    }

    #[test]
    fn uses_the_persisted_default_locale_until_the_flag_overrides_it() {
        let cli = Cli::parse_from_with_default(["rai_engine_editor"], Locale::parse("es"));
        assert_eq!(cli.locale, Locale::parse("es"));

        let cli = Cli::parse_from_with_default(
            ["rai_engine_editor", "--locale", "en"],
            Locale::parse("es"),
        );
        assert_eq!(cli.locale, Locale::parse("en"));
    }

    #[test]
    fn ignores_unknown_flags_and_missing_values() {
        let cli = Cli::parse_from([
            "rai_engine_editor",
            "--unknown",
            "value",
            "--project-type",
            "--locale",
            "es",
        ]);

        assert_eq!(cli.context.project_type, ProjectType::ThreeD);
        assert_eq!(cli.locale, Locale::parse("es"));
    }

    #[test]
    fn treats_blank_paths_as_absent() {
        let cli = Cli::parse_from([
            "rai_engine_editor",
            "--project",
            "   ",
            "--extract-dir",
            "",
            "--game-style",
            " ",
        ]);

        assert!(cli.project_dir.is_none());
        assert!(cli.extract_dir.is_none());
        assert!(!cli.context.game_style_adjusted);
    }

    #[test]
    fn normalizes_invalid_style_for_project_type() {
        let cli = Cli::parse_from([
            "rai_engine_editor",
            "--project-type",
            "2D",
            "--game-style",
            "first-person",
        ]);

        assert_eq!(cli.context.game_style, GameStyle::TopDown);
        assert!(cli.context.game_style_adjusted);
    }

    #[test]
    fn locale_is_english_by_default() {
        assert_eq!(Locale::parse("en"), Locale::default());
        assert_eq!(Locale::parse("ES"), Locale::parse("es"));
        assert_eq!(Locale::parse("fr"), Locale::default());
        assert_eq!(Locale::parse("de-AT"), Locale::parse("de"));
        assert_eq!(Locale::parse("pt"), Locale::parse("pt-BR"));
        assert_eq!(Locale::parse("zh-CN"), Locale::parse("zh-Hans"));
        assert_eq!(Locale::parse("ja"), Locale::parse("ja"));
    }

    #[test]
    fn saved_scene_mounts_3d_from_the_extract_dir() {
        let cli = Cli::parse_from([
            "rai_engine_editor",
            "--project-type",
            "3D",
            "--game-style",
            "first-person",
            "--project",
            "C:/projects/game",
            "--extract-dir",
            "C:/tmp/game",
        ]);

        let command = saved_scene_command(&cli).expect("debe montar la escena guardada");
        assert_eq!(command["cmd"], "set_scene");
        assert_eq!(command["scene"], "first-person");
        assert_eq!(command["save_path"], "C:/tmp/game");
    }

    #[test]
    fn saved_scene_mounts_2d_from_the_extract_dir() {
        let cli = Cli::parse_from([
            "rai_engine_editor",
            "--project-type",
            "2D",
            "--project",
            "C:/projects/game",
            "--extract-dir",
            "C:/tmp/game",
        ]);

        let command = saved_scene_command(&cli).expect("debe montar la escena guardada");
        assert_eq!(command["cmd"], "set_scene");
        assert_eq!(command["scene"], "2D");
    }

    #[test]
    fn a_new_project_gets_a_temporary_project_directory() {
        let mut cli = Cli::parse_from(["rai_engine_editor", "--project-type", "3D"]);

        cli.resolve_save().unwrap();

        let dir = cli.temp_extract_dir.clone().expect("removed on exit");
        assert!(dir.is_dir());
        assert_eq!(
            cli.extract_dir.as_deref(),
            Some(&*dir.to_string_lossy()),
            "the engine imports assets there"
        );
        assert!(saved_scene_command(&cli).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_external_project_directory_is_never_removed() {
        let mut cli = Cli::parse_from([
            "rai_engine_editor",
            "--extract-dir",
            "C:/tmp/external-project",
        ]);

        cli.resolve_save().unwrap();

        assert_eq!(cli.extract_dir.as_deref(), Some("C:/tmp/external-project"));
        assert!(cli.temp_extract_dir.is_none());
    }

    #[test]
    fn no_saved_scene_without_a_save_file() {
        let cli = Cli::parse_from(["rai_engine_editor", "--project-type", "3D"]);
        assert!(saved_scene_command(&cli).is_none());
    }
}
