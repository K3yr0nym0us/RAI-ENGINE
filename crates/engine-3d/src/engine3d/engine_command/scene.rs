//! Editor scene, world and export commands.

use serde::Deserialize;

pub(super) const COMMANDS: &[&str] = &[
    "clear_scene_content",
    "set_world_bounds",
    "set_directional_light",
    "set_sun_hidden",
    "create_editor_scene",
    "switch_editor_scene",
    "delete_editor_scene",
    "notify_project_saved",
    "clear_editor_undo_redo",
    "reset_played_scene",
    "fuse_entities",
    "copy_entities",
    "paste_entities",
    "delete_entities",
    "select_entity",
    "list_entities",
    "capture_viewport",
    "export_glb",
];

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum SceneCommand {
    /// «Limpiar escena»: elimina el contenido por defecto conservando jugador y cámaras.
    ClearSceneContent,
    /// Caras del mundo (m): norte (-Z), sur (+Z), este (+X), oeste (-X).
    SetWorldBounds {
        north: f32,
        south: f32,
        east: f32,
        west: f32,
        #[serde(default)]
        height: Option<f32>,
    },
    SetDirectionalLight {
        #[serde(default)]
        ambient: Option<f32>,
        #[serde(default)]
        intensity: Option<f32>,
        #[serde(default)]
        shadow_darkness: Option<f32>,
        /// Ciclo día/noche activado.
        #[serde(default)]
        sun_cycle_enabled: Option<bool>,
        /// Cardinal de salida del sol: east / north / west / south.
        #[serde(default)]
        sun_rise_cardinal: Option<String>,
        /// Duración del día en unidades UI (1000 = 1 hora).
        #[serde(default)]
        sun_cycle_day: Option<f32>,
        /// Duración de la noche en unidades UI (1000 = 1 hora).
        #[serde(default)]
        sun_cycle_night: Option<f32>,
        /// Fase manual del ciclo [0,1).
        #[serde(default)]
        sun_cycle_phase: Option<f32>,
    },
    /// Hides or restores the sun (undoable).
    SetSunHidden {
        hidden: bool,
    },
    CreateEditorScene {
        name: String,
    },
    SwitchEditorScene {
        scene_id: u32,
        /// Leaves the active scene without keeping its unsaved changes.
        #[serde(default)]
        discard_changes: bool,
    },
    DeleteEditorScene {
        scene_id: u32,
    },
    NotifyProjectSaved {
        extract_dir: String,
    },
    ClearEditorUndoRedo,
    /// Puts the edited scene back as it was before playing.
    ResetPlayedScene,
    /// Boolean union of figures or merged entities into one entity, removing
    /// hidden faces (one undo step).
    FuseEntities {
        ids: Vec<u32>,
    },
    CopyEntities {
        ids: Vec<u32>,
    },
    /// `screen` is the target pixel of the viewport; without it the copies
    /// are offset from the originals.
    PasteEntities {
        #[serde(default)]
        screen: Option<[f32; 2]>,
    },
    /// Removes several entities as one undo step.
    DeleteEntities {
        ids: Vec<u32>,
    },
    /// Selects one entity as a viewport click would (answers `entity_selected`).
    SelectEntity {
        id: u32,
    },
    /// Lista entidades de la escena activa (respuesta: `entity_list`).
    ListEntities,
    /// Captura el último viewport 3D renderizado a PNG (respuesta: `viewport_captured`).
    CaptureViewport {
        path: String,
        /// Include the game HUD and menus.
        #[serde(default)]
        include_ui: bool,
    },
    /// Exports figures and merged/sculpted meshes to one `.glb` file
    /// (answer: `glb_exported`, with warnings for skipped entities).
    ExportGlb {
        ids: Vec<u32>,
        path: String,
        /// Longest texture side in pixels: 512, 1024 (default), 2048 or 4096.
        #[serde(default)]
        max_texture_side: Option<u32>,
        /// Boolean-union the selection in memory before exporting so the file
        /// matches "fuse then export" while the scene stays untouched. Requires
        /// two or more fusible figures/merged entities; non-fusible pieces fail
        /// explicitly.
        #[serde(default)]
        fused: bool,
    },
}
