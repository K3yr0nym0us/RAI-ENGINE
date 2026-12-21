//! Ensamblaje del contrato IPC 2D: comandos comunes + extensión exclusiva.

use serde::Deserialize;

pub use rai_engine_core::ipc::EngineCommandCommon;

use crate::engine2d::ipc::ImportScenePayload;

#[derive(Debug, Deserialize)]
#[serde(untagged)]
// `Common` espeja el JSON IPC 1:1 y creció con las props de estilo HUD;
// boxearlo obligaría a reescribir todos los patrones de comandos (fuera de rebanada).
#[allow(clippy::large_enum_variant)]
pub enum EngineCommand {
    Common(EngineCommandCommon),
    Only2d(EngineCommand2dOnly),
}

/// Comandos solo en `rai_engine_2d` (rechazados en main si projectType es 3D).
#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum EngineCommand2dOnly {
    LoadScenario {
        path: String,
        #[serde(default)]
        track_undo: Option<bool>,
    },
    SetScenarioScale {
        id: u32,
        scale: f32,
    },
    LoadCharacter {
        path: String,
        #[serde(default)]
        track_undo: Option<bool>,
    },
    SetCharacterScale {
        id: u32,
        scale: f32,
    },
    ClearBackground,
    PlayAnimationFrame {
        id: u32,
        path: String,
        #[serde(default)]
        pivot_x: Option<f32>,
        #[serde(default)]
        pivot_y: Option<f32>,
        logical_w: u32,
        logical_h: u32,
        #[serde(default)]
        src_x: Option<u32>,
        #[serde(default)]
        src_y: Option<u32>,
        #[serde(default)]
        src_w: Option<u32>,
        #[serde(default)]
        src_h: Option<u32>,
    },
    RestoreAnimationFrame {
        id: u32,
    },
    SetCamera2d {
        x: f32,
        y: f32,
        half_h: f32,
    },
    LoadBackground {
        path: String,
    },
    SetPivotEditMode {
        id: u32,
        frame_path: String,
        pivot_x: f32,
        pivot_y: f32,
    },
    CancelPivotEditMode,
    SetLogicalAreaMode {
        id: u32,
        w: u32,
        h: u32,
    },
    CancelLogicalAreaMode,
    CreateColliderFromPoints {
        points: [[f32; 2]; 4],
        #[serde(default)]
        track_undo: Option<bool>,
    },
    CreateExecutionAreaFromPoints {
        points: [[f32; 2]; 4],
        #[serde(default)]
        track_undo: Option<bool>,
    },
    SetVsync {
        enabled: bool,
    },
    ImportScene(ImportScenePayload),
    LoadProjectile {
        path: String,
        #[serde(default)]
        track_undo: Option<bool>,
    },
    SetProjectileConfig {
        id: u32,
        speed: f32,
        lifetime_s: f32,
        #[serde(default)]
        affected_by_gravity: Option<bool>,
        #[serde(default)]
        gravity_scale: Option<f32>,
        #[serde(default)]
        align_to_velocity: Option<bool>,
        #[serde(default)]
        max_bounces: Option<u32>,
        #[serde(default)]
        bounce_speed_loss: Option<f32>,
        #[serde(default)]
        hardness: Option<u32>,
    },
    FireProjectile {
        template_id: u32,
        #[serde(default)]
        from_id: Option<u32>,
        dir_x: f32,
        dir_y: f32,
    },
    SetEntityHardness {
        id: u32,
        hardness: u32,
    },
    CreateEditorScene {
        name: String,
    },
    SwitchEditorScene {
        scene_id: u32,
    },
    DeleteEditorScene {
        scene_id: u32,
    },
    NotifyProjectSaved {
        extract_dir: String,
    },
    ClearEditorUndoRedo,
}
