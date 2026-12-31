use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::engine3d::ipc::{
    AnimScriptData, AnimationCommand, AnimationFrameData, ControlBindingsData, ControlScriptData,
    EngineCommand, EngineCommand3dOnly, EngineCommandCommon, EngineEvent, EntityRestorePhysics,
    EntityRestoreTransform, ImportSceneSprite, ProjectLoaded3dEvent, ProjectLoaded3dSceneTab,
    ProjectLoaded3dWorld, RetargetClipSource, SceneCommand, send_event, send_load_progress,
    send_project_load_3d_complete_event, send_project_loaded_3d_event,
};

use super::State;
use crate::engine3d::assets::registry::{
    relative_raiasset_manifest_path, resolve_manifest_asset_path,
};
use crate::engine3d::config_3d::static_model_cache::MODEL_GPU_PARTS_DURING_SAVE_LOAD;

const SCRIPT_FILE_PREFIX: &str = "@file:";
const DEFAULT_LIGHT_AMBIENT: f32 = 0.06;
const DEFAULT_LIGHT_INTENSITY: f32 = 1.0;
const DEFAULT_SHADOW_DARKNESS: f32 =
    crate::engine3d::config_3d::directional_light::DEFAULT_SHADOW_DARKNESS;

// ── Manifest: nombres de campo = claves JSON en `src/el manifiesto`. ─

pub mod events;
pub mod manifest;
pub mod paths;
pub mod restore;
pub mod scene;
pub mod schema;
pub mod snapshot;
mod urgency;

pub use self::events::send_project_loaded_3d_with_editor_scenes;
pub use self::manifest::load_project_from_extract_dir;
pub use self::schema::*;
pub use self::snapshot::{
    build_fp_placeholder_saved_scene, build_minimal_project_from_store,
    saved_scene_from_active_view, saved_scene_from_snapshot_payload,
};
impl State {
    /// Carga proyecto 3D desde la carpeta ya extraída por el editor (manifest + assets).
    pub fn load_proyect_from_dir(&mut self, extract_path: &str) {
        self.cancel_glb_export();
        self.cancel_merge_entities();
        self.cancel_cut_entities();
        self.template_content = Default::default();
        let path = if extract_path.trim().is_empty() {
            rai_engine_core::startup_config::extract_dir().unwrap_or_default()
        } else {
            extract_path.to_string()
        };
        // Build de juego: si la raíz trae `build.json`, el payload vive en la
        // subcarpeta declarada (ver docs/yaml/build/Game_Build.yaml).
        let path = manifest::resolve_project_root(&path, "3D")
            .to_string_lossy()
            .into_owned();
        match manifest::load_project_from_extract_dir(&path) {
            Ok(mut project) => {
                if project.r#type != "3D" {
                    log::warn!("tipo '{}' ignorado en binario 3D", project.r#type);
                    return;
                }
                let extract_dir = PathBuf::from(&path);
                manifest::log_load_manifest_summary(&project, &extract_dir);
                paths::resolve_loaded_paths(&mut project, &extract_dir);
                let extract_path = path.clone();
                match apply_loaded_proyect_3d(self, &project, &extract_dir) {
                    Ok(view) => {
                        self.editor_scenes_init_from_project(&project, &extract_path, &view);
                        self.clear_editor_undo_redo();
                        // The editor answers these events with commands that
                        // need the whole world, so they wait for it.
                        self.when_scene_ready(move |state| {
                            events::send_project_loaded_3d(
                                &project,
                                &view,
                                None,
                                state.i18n.active_language().to_string(),
                                state.i18n.formatting_locale().to_string(),
                            );
                            state.sync_active_editor_scene_committed();
                            state.emit_editor_scenes_updated("project_loaded");
                            send_project_load_3d_complete_event();
                            log::info!("[load-pack] carga del proyecto completada");
                        });
                    }
                    Err(err) => {
                        log::error!("[load-pack] error al aplicar proyecto: {err}");
                    }
                }
            }
            Err(err) => log::error!("[load-pack] error al abrir '{path}': {err}"),
        }
    }

    /// Arranque de build de juego (binario standalone): carga el payload del
    /// `build.json` junto al ejecutable (o en `RAI_BUILD_DIR`) tras preparar
    /// la escena vacía, como hace el flujo `RAI_3D_START_FROM_SAVE` del
    /// editor. Devuelve `false` sin tocar nada si no hay build; en el editor
    /// in-process no actúa porque allí manda `RAI_PROJECT_EXTRACT_DIR`.
    pub fn try_load_built_game(&mut self) -> bool {
        if rai_engine_core::startup_config::extract_dir()
            .is_some_and(|value| !value.trim().is_empty())
        {
            return false;
        }
        let Some(root) = manifest::built_game_root("3D") else {
            return false;
        };
        // Imported models and scripts are looked up under this directory.
        let payload = manifest::resolve_project_root(&root.to_string_lossy(), "3D");
        rai_engine_core::startup_config::set_extract_dir(Some(
            payload.to_string_lossy().into_owned(),
        ));
        self.setup_empty_3d();
        self.load_proyect_from_dir(&root.to_string_lossy());
        self.load_play_scene_script(self.editor_scenes.active_scene_id);
        self.game_menu.attach_store(&root);
        true
    }
}

pub fn apply_loaded_proyect_3d(
    state: &mut State,
    project: &ProjectSaveData,
    extract_dir: &Path,
) -> Result<ActiveSaveView, String> {
    state.load_i18n_config(extract_dir, Some(&project.i18n))?;
    let result = scene::apply_loaded_proyect_3d_with_scene(state, project, None);
    if result.is_ok()
        && let Some(renderer) = state.frame_renderer.as_mut()
    {
        renderer.reset_taa_history();
    }
    result
}

pub fn apply_editor_scene_switch(
    state: &mut State,
    project: &ProjectSaveData,
    scene: &SavedScene,
) -> Result<ActiveSaveView, String> {
    let result = scene::apply_loaded_proyect_3d_with_scene(state, project, Some(scene));
    if result.is_ok()
        && let Some(renderer) = state.frame_renderer.as_mut()
    {
        renderer.reset_taa_history();
    }
    result
}
