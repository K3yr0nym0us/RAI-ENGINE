use std::path::PathBuf;
use std::time::Instant;

use crate::engine2d::ipc::{
    ProjectLoaded2dCamera2d, ProjectLoaded2dEvent, ProjectLoaded2dSceneTab, ProjectLoaded2dWorld,
    send_load_progress, send_project_load_2d_complete_event, send_project_loaded_2d_event,
};

use super::State;

mod import;
pub(super) mod manifest;
mod resolve;
pub(super) mod scene_store;

use self::import::{
    apply_loaded_proyect_2d, log_load_step, pick_active_save_view, send_project_loaded_2d,
};
pub(in crate::engine2d::engine) fn load_project_from_extract_dir(
    path: &str,
) -> Result<manifest::ProjectSaveData, String> {
    resolve::load_project_from_extract_dir(path)
}
pub use self::resolve::validate_manifest;
use self::resolve::{built_game_root, resolve_loaded_paths, resolve_project_root};

impl State {
    /// Carga proyecto 2D desde la carpeta ya extraída por el editor (manifest + assets).
    pub fn load_proyect_from_dir(&mut self, extract_path: &str) {
        self.template_content = Default::default();
        let path = if extract_path.trim().is_empty() {
            rai_engine_core::startup_config::extract_dir().unwrap_or_default()
        } else {
            extract_path.to_string()
        };
        // Build de juego: si la raíz trae `build.json`, el payload vive en la
        // subcarpeta declarada (ver docs/yaml/build/Game_Build.yaml).
        let path = resolve_project_root(&path, "2D")
            .to_string_lossy()
            .into_owned();

        match load_project_from_extract_dir(&path) {
            Ok(mut project) => {
                if project.r#type != "2D" {
                    log::warn!("tipo '{}' ignorado en binario 2D", project.r#type);
                    return;
                }
                let extract_dir = PathBuf::from(&path);
                resolve_loaded_paths(&mut project, &extract_dir);
                let load_started_at = Instant::now();
                let mut step_started = Instant::now();
                let open_msg = match pick_active_save_view(&project) {
                    Ok(v) => format!(
                        "Abriendo escena «{}» ({} entidades)…",
                        v.sceneName,
                        v.entities.len()
                    ),
                    Err(_) => "Abriendo proyecto 2D…".to_string(),
                };
                send_load_progress(&open_msg, None, None);
                match apply_loaded_proyect_2d(
                    self,
                    &project,
                    &extract_dir,
                    load_started_at,
                    &mut step_started,
                ) {
                    Ok(view) => {
                        send_project_loaded_2d(self, &project, &view);
                        self.editor_scenes_init_from_project(&project, &path, &view);
                        send_project_load_2d_complete_event();
                        let done_msg = format!(
                            "Carga terminada — escena «{}» ({} entidades)",
                            view.sceneName,
                            view.entities.len()
                        );
                        log_load_step(load_started_at, &mut step_started, &done_msg);
                    }
                    Err(err) => log::error!("error al aplicar proyecto: {err}"),
                }
            }
            Err(err) => log::error!("error al abrir '{path}': {err}"),
        }
    }

    /// Arranque de build de juego (binario standalone): carga el payload del
    /// `build.json` junto al ejecutable (o en `RAI_BUILD_DIR`) siguiendo la
    /// misma secuencia que `SetScene`. Devuelve `false` sin tocar nada si no
    /// hay build; en el editor in-process no actúa porque allí el proyecto
    /// llega por `RAI_PROJECT_EXTRACT_DIR` y lo carga el host del editor.
    pub fn try_load_built_game(&mut self) -> bool {
        if rai_engine_core::startup_config::extract_dir()
            .is_some_and(|value| !value.trim().is_empty())
        {
            return false;
        }
        let Some(root) = built_game_root("2D") else {
            return false;
        };
        // Imported assets and scripts are looked up under this directory.
        let payload = resolve_project_root(&root.to_string_lossy(), "2D");
        rai_engine_core::startup_config::set_extract_dir(Some(
            payload.to_string_lossy().into_owned(),
        ));
        self.setup_2d_platformer();
        self.game_menu.attach_store(&root);
        self.load_proyect_from_dir(&root.to_string_lossy());
        true
    }
}

impl State {
    /// Proyecto del editor in-process: carga el proyecto extraído o la plantilla embebida.
    ///
    /// Reproduce la rama `set_scene("2D")` del host standalone, pero sin IPC.
    pub fn setup_editor_project(&mut self, save_path: Option<&str>, extract_dir: Option<&str>) {
        self.setup_2d_platformer();
        let has_manifest = |path: &str| std::path::Path::new(path).join("manifest.json").is_file();
        let candidate = extract_dir
            .filter(|path| has_manifest(path))
            .or_else(|| save_path.filter(|path| has_manifest(path)));
        if let Some(path) = candidate {
            self.load_proyect_from_dir(path);
            return;
        }
        self.load_demo_template();
    }

    /// World of a new project: the bundled demo, or an empty scene without it.
    pub(super) fn load_demo_template(&mut self) {
        match crate::engine2d::bundled_demo::ensure_bundled_demo_2d_extract_dir() {
            Ok(dir) => {
                self.load_proyect_from_dir(&dir.to_string_lossy());
                self.mark_template_content();
                self.seed_default_player_ui();
            }
            Err(err) => {
                log::warn!("[demo_2d] plantilla no disponible ({err}); fallback vacío");
                self.emit_default_2d_boot_loaded();
            }
        }
    }

    /// Everything the demo put in the world except the player.
    fn mark_template_content(&mut self) {
        let scene = u64::from(self.editor_scenes.active_scene_id);
        let player = self.find_player_entity();
        self.template_content.entities = self
            .world
            .query::<crate::engine2d::ecs::NameComponent>()
            .filter(|(id, _)| Some(*id) != player)
            .map(|(id, _)| (scene, u64::from(id)))
            .collect();
        self.template_content.sprites = self
            .sprite_store
            .values()
            .map(|(path, ..)| path.clone())
            .collect();
        self.template_content.background = self.background_path.clone();
    }
    /// Proyecto 2D nuevo (sin manifiesto): emite progreso y `project_loaded_2d` con Scene-01.
    /// Equivalente funcional a la plantilla 3D (`setup_default_3d_scene` + `editor_scenes_init_from_boot`).
    pub fn emit_default_2d_boot_loaded(&mut self) {
        send_load_progress("Cargando plantilla 2D…", None, None);
        send_load_progress("Plantilla 2D lista", None, None);

        let scene_name = rai_engine_core::editor_defaults::default_scene_name(1);
        let camera2d = self.camera_2d.as_ref().map(|c| ProjectLoaded2dCamera2d {
            x: c.x,
            y: c.y,
            halfH: c.half_h,
        });

        let active_language = self.i18n.active_language().to_string();
        let formatting_locale = self.i18n.formatting_locale().to_string();

        // Fallback sin plantilla empaquetada: garantizar las pantallas y
        // elementos por defecto (HUD + cinturón + inventario) en el motor.
        self.seed_default_player_ui();

        send_project_loaded_2d_event(&ProjectLoaded2dEvent {
            event: "project_loaded_2d",
            activeSceneId: 1,
            sceneName: scene_name.clone(),
            entityCount: 0,
            scenes: vec![ProjectLoaded2dSceneTab {
                id: 1,
                name: scene_name.clone(),
            }],
            activeLanguage: active_language,
            formattingLocale: formatting_locale,
            sprites: Vec::new(),
            sounds: Vec::new(),
            fonts: Vec::new(),
            backgrounds: Vec::new(),
            hudImages: Vec::new(),
            playerUiScreens:
                crate::engine2d::config_2d::player_ui::defaults::default_2d_project_ui_screens_info(
                ),
            menuUiScreens:
                crate::engine2d::config_2d::player_ui::defaults::default_2d_project_menu_screens_info(
                ),
            blueprints: serde_json::Value::Array(Vec::new()),
            world: ProjectLoaded2dWorld {
                worldWidth: self.grid_config.world_width,
                worldHeight: self.grid_config.world_height,
                worldDepth: None,
                gridVisible: self.grid_config.visible,
                gridCellSize: self.grid_config.cell_size,
                gravity: Some(self.physics_2d.gravity_magnitude()),
                targetFps: self.target_fps as f64,
            },
            backgroundPath: None,
            camera2d,
        });
        self.editor_scenes_init_from_boot(&scene_name);
        send_project_load_2d_complete_event();
    }
}

#[cfg(test)]
mod tests;
