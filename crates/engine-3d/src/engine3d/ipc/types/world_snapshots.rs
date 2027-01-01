use serde::{Deserialize, Serialize};

use super::super::ControlBindingsData;
use super::player_ui_snapshots::{
    SavePlayerUiButtonSnapshot, SavePlayerUiImageSnapshot, SavePlayerUiLifeBarSnapshot,
    SavePlayerUiObjectSnapshot, SavePlayerUiRadioGroupSnapshot, SavePlayerUiRangeSnapshot,
    SavePlayerUiSelectSnapshot, SavePlayerUiTextBoxSnapshot, SavePlayerUiTextInputSnapshot,
};

/// Modo de seguimiento del ojo FPS respecto al jugador en editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayCameraFollowMode {
    /// Reposiciona el ojo hacia la cabeza + offset y recorta con raycast si hay obstáculos.
    FollowCharacter,
    /// Traslada el ojo con el mismo delta que los pies del jugador.
    #[default]
    MoveWithCharacter,
}

/// Vista seleccionable de la cámara de juego (play / build / preview UI).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayCameraView {
    #[default]
    FirstPerson,
    OverShoulder,
    ThirdPerson,
    TopDown,
    Isometric,
    SideScroller,
    Front,
    HighAngle,
    FixedTracking,
}

impl<'de> Deserialize<'de> for PlayCameraView {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Ok(Self::from_wire(raw.as_str()))
    }
}

impl PlayCameraView {
    #[must_use]
    pub fn from_wire(value: &str) -> Self {
        match value {
            "over_shoulder" => Self::OverShoulder,
            "third_person" => Self::ThirdPerson,
            "top_down" => Self::TopDown,
            "isometric" => Self::Isometric,
            "side_scroller" => Self::SideScroller,
            "front" => Self::Front,
            "high_angle" => Self::HighAngle,
            "fixed_tracking" => Self::FixedTracking,
            // Missing or unknown value = first_person.
            _ => Self::FirstPerson,
        }
    }

    #[must_use]
    pub const fn as_wire(self) -> &'static str {
        match self {
            Self::FirstPerson => "first_person",
            Self::OverShoulder => "over_shoulder",
            Self::ThirdPerson => "third_person",
            Self::TopDown => "top_down",
            Self::Isometric => "isometric",
            Self::SideScroller => "side_scroller",
            Self::Front => "front",
            Self::HighAngle => "high_angle",
            Self::FixedTracking => "fixed_tracking",
        }
    }

    /// The saved first-person eye/yaw/pitch are the active camera.
    #[must_use]
    pub const fn is_first_person(self) -> bool {
        matches!(self, Self::FirstPerson)
    }

    /// Mouse controls yaw/pitch as the FPS camera does.
    #[must_use]
    pub const fn uses_mouse_look(self) -> bool {
        matches!(
            self,
            Self::FirstPerson | Self::OverShoulder | Self::ThirdPerson
        )
    }

    /// Fixed-angle camera: mouse look ignored, screen-relative WASD.
    #[must_use]
    pub const fn is_fixed_angle(self) -> bool {
        !self.uses_mouse_look()
    }

    /// The camera follows the character's head position.
    #[must_use]
    pub const fn follows_head(self) -> bool {
        !matches!(self, Self::FirstPerson | Self::FixedTracking)
    }
}

// ---------------------------------------------------------------------------
// Tipos y eventos exclusivos del motor 3D (comandos comunes -> core/src/ipc)
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveWorldSnapshot {
    pub world_radius: f32,
    pub world_width: f32,
    pub world_height: f32,
    pub world_depth: f32,
    /// Centro XZ de la huella (mundo rectangular descentrado al crecer una cara).
    #[serde(default)]
    pub world_center_x: f32,
    #[serde(default)]
    pub world_center_z: f32,
    pub grid_visible: bool,
    pub grid_cell_size: f32,
    pub gravity: f32,
    pub target_fps: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light_ambient: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light_intensity: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_darkness: Option<f32>,
    /// Ciclo día/noche y posición del sol, para restaurar el manifiesto completo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sun_cycle_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sun_hidden: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sun_rise_cardinal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sun_cycle_day: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sun_cycle_night: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sun_cycle_phase: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graphics_texture_tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reflection_tier: Option<String>,
    /// Sistema activo (off/ssr/rt). `None` = off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reflection_mode: Option<String>,
    /// Tier de RTX. `None` = sin cambios.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rt_tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reflection_probes: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub msaa_tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssaa_tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taa_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taa_blend: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taa_jitter_scale: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_lod_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_lod1_distance_m: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_lod2_distance_m: Option<f32>,
    /// Partículas GPU-driven (F5): clima + emisores de escena. `None` = sin sección
    /// Partículas GPU-driven (F5): clima + emisores de escena. `None` = sin sección;
    /// los campos internos van en snake_case tal cual los emite el
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub particles: Option<SaveParticlesSnapshot>,
}

/// Sección de partículas del snapshot: un solo emisor de clima opcional + emisores
/// de escena con su configuración editable. Los colores NO viajan: se restauran del
/// preset del material (la UI de F5 no los edita).
#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq)]
pub struct SaveParticlesSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weather: Option<SaveWeatherSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emitters: Vec<SaveParticleEmitterSnapshot>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct SaveWeatherSnapshot {
    /// `rain | snow | fog` (MaterialKind::wire).
    pub kind: String,
    pub intensity: f32,
    /// F6-bis: multiplicador de velocidad de caída (1.0 = preset) y viento horizontal X
    /// (m/s, negativo = hacia la izquierda).
    pub fall_speed: f32,
    pub wind_x: f32,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq)]
pub struct SaveParticleEmitterSnapshot {
    /// Id del emisor; la UI usa ids altos (0x6000…) para no chocar con los del motor.
    pub id: u64,
    /// `fire | smoke | fog | rain | snow | sand | water | light | liquid_cube |
    /// mass_water`.
    pub material: String,
    /// Off keeps every setting but draws nothing and emits no light.
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub position: [f32; 3],
    #[serde(default)]
    pub radius: f32,
    #[serde(default)]
    pub rate: f32,
    #[serde(default)]
    pub max_particles: u32,
    #[serde(default)]
    pub velocity: [f32; 3],
    #[serde(default)]
    pub spread: f32,
    #[serde(default)]
    pub size: f32,
    #[serde(default)]
    pub size_variation: f32,
    #[serde(default)]
    pub life: f32,
    #[serde(default)]
    pub life_variation: f32,
    #[serde(default)]
    pub gravity: f32,
    #[serde(default)]
    pub drag: f32,
    #[serde(default)]
    pub turbulence: f32,
    #[serde(default)]
    pub cohesion: f32,
    #[serde(default)]
    pub ground_y: f32,
    #[serde(default)]
    pub spin: f32,
    #[serde(default)]
    pub wind: [f32; 2],
    #[serde(default)]
    pub billboard: u32,
    #[serde(default = "default_true")]
    pub soft: bool,
    /// Banda (m) del desvanecimiento soft-particle.
    #[serde(default)]
    pub softness: f32,
    #[serde(default)]
    pub ground_collision: bool,
    #[serde(default)]
    pub accumulate: bool,
    #[serde(default)]
    pub splash: bool,
    #[serde(default)]
    pub bounciness: f32,
    #[serde(default)]
    pub friction: f32,
    #[serde(default)]
    pub size_end: f32,
    #[serde(default)]
    pub stretch: f32,
    /// `light`/fire: intensity of the point light (also thickness of scene fog).
    #[serde(default = "default_particle_intensity")]
    pub intensity: f32,
    /// `light`/fire: reach of the point light in metres; 0 = material preset default.
    #[serde(default)]
    pub range: f32,
    /// `light`/fire: render an omnidirectional shadow map.
    #[serde(default = "default_true")]
    pub cast_shadows: bool,
    /// `fire`: emit a point light. Missing in old saves defaults to on (on
    /// restore) so existing fires light up; an explicit false disables it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light_enabled: Option<bool>,
    /// `fire`: light flicker amount (0..1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flicker: Option<f32>,
    /// Solo `liquid_cube`: número de cubos de agua.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount: Option<f32>,
    /// Solo `liquid_cube`: llenar el vaso cerrado hasta esta altura.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_level: Option<f32>,
    /// Solo `liquid_cube`: tamaño de celda del agua (m).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_size: Option<f32>,
    /// Solo `liquid_cube`: color RGB del líquido (0..1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[f32; 3]>,
    /// Solo `liquid_cube`: viscosidad (0..1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viscosity: Option<f32>,
    /// `mass_water` only: width and length (m); zero reaches the world limits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<[f32; 2]>,
}

pub(super) fn default_true() -> bool {
    true
}

fn default_particle_intensity() -> f32 {
    1.0
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveScriptSnapshot {
    pub id: String,
    pub name: String,
    pub source: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveAnimationFrameSnapshot {
    pub path: String,
    pub pivot_x: f32,
    pub pivot_y: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub src_x: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub src_y: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub src_w: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub src_h: Option<u32>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveAnimationSnapshot {
    pub id: String,
    pub name: String,
    pub fps: u32,
    pub loop_: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_default: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub facing_right: Option<bool>,
    pub logical_w: u32,
    pub logical_h: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_id: Option<String>,
    pub frames: Vec<SaveAnimationFrameSnapshot>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub scripts: Vec<SaveScriptSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_cancelable: Option<bool>,
    /// Clip embebido en modelo 3D (sin frames PNG).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedded_in_model: Option<bool>,
    /// El clip mueve al personaje según el hueso raíz (root motion).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_motion: Option<bool>,
}

#[derive(Debug, Serialize, Clone)]
pub struct ModelClipInfoEvent {
    pub id: String,
    pub name: String,
    pub duration_s: f32,
    pub fps: f32,
    /// Root motion activo para este clip en la entidad (para clips
    /// solo-en-origen importados por retarget sale del mapa de la entidad
    /// destino; en los clips propios, del mismo mapa).
    #[serde(default)]
    pub root_motion: bool,
}

/// Asignación de textura embebida por material y nivel gráfico (persistencia en el manifiesto).
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveMaterialTextureLod {
    pub material_index: u32,
    #[serde(default)]
    pub tier_image_index: std::collections::HashMap<String, u32>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveEntityTextureLodSnapshot {
    #[serde(default = "default_texture_lod_preview_tier")]
    pub preview_tier: String,
    #[serde(default)]
    pub active_material_index: u32,
    #[serde(default)]
    pub materials: Vec<SaveMaterialTextureLod>,
}

fn default_texture_lod_preview_tier() -> String {
    "low".to_string()
}

/// Un clip transferido por retarget humanoid desde otro modelo. La lista
/// `retarget_clips` acumula todos los envíos de una entidad.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetargetClipSource {
    pub clip_id: String,
    pub source_model_id: String,
}

/// Procedural shape metadata for editor/user-created primitives (persisted in the manifest).
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct BoxShapeSnapshot {
    /// "cube" | "cylinder" | "sphere" | "ramp" | "stairs" | "cone" | "pyramid" | "triangular_prism" | "hexagonal_prism" | "capsule" | "hemisphere" | "torus" | "tube" | "arch"
    pub shape: String,
    pub width: f32,
    pub height: f32,
    pub depth: f32,
    /// RGBA 0..1
    pub color: [f32; 4],
    /// Optional image texture path (project/absolute) used as skin.
    pub texture_path: Option<String>,
    /// UV repeat/tiling (x = width/depth axis, y = height axis).
    pub texture_repeat: [f32; 2],
    /// Step count for stairs shape.
    pub steps: u32,
    /// Collision enabled for this shape.
    pub collision: bool,
    /// Per-edge fillet radii for cube figures in world metres, indexed:
    /// 0 front_left, 1 front_right, 2 back_right, 3 back_left (vertical);
    /// 4 top_front, 5 top_right, 6 top_back, 7 top_left;
    /// 8 bottom_front, 9 bottom_right, 10 bottom_back, 11 bottom_left.
    /// `None` or all zero means sharp edges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge_radii: Option<[f32; 12]>,
}

impl Default for BoxShapeSnapshot {
    fn default() -> Self {
        Self {
            shape: "cube".to_string(),
            width: 1.0,
            height: 1.0,
            depth: 1.0,
            color: [0.82, 0.82, 0.82, 1.0],
            texture_path: None,
            texture_repeat: [1.0, 1.0],
            steps: 6,
            collision: true,
            edge_radii: None,
        }
    }
}

impl BoxShapeSnapshot {
    /// Whether any edge has a positive rounding radius.
    pub fn has_edge_radii(&self) -> bool {
        self.edge_radii
            .is_some_and(|radii| radii.iter().any(|radius| *radius > 0.0))
    }
}

/// Entidad 3D - docs/yaml/gameplay/Entities_Model_3D.yaml (`common`).
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveEntity3DSnapshot {
    pub id: u32,
    pub name: String,
    pub category: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    /// Retarget humanoid: clips transferidos desde otros modelos, cada uno
    /// con la clave durable de su fuente. Se omite si está vacía.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retarget_clips: Vec<RetargetClipSource>,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub physics_type: Option<String>,
    pub colision: bool,
    /// Dureza de gameplay (0 = proyectiles la ignoran).
    #[serde(default)]
    pub hardness: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animations: Option<Vec<SaveAnimationSnapshot>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scripts: Option<Vec<SaveScriptSnapshot>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blueprint_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub controls: Option<ControlBindingsData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture_lod: Option<SaveEntityTextureLodSnapshot>,
    /// Padre de fusión (entidad ancla; esta entidad es el hijo).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attach_parent_id: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attach_local_position: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attach_local_rotation: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attach_local_scale: Option<[f32; 3]>,
    /// Host del socket (esta entidad es hijo enganchado a un socket).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attach_socket_host_id: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attach_socket_id: Option<String>,
    /// Sockets definidos en esta entidad host.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sockets: Vec<crate::engine3d::config_3d::entity_sockets::EntitySocketSnapshot>,
    /// Física secundaria por hueso (jiggle).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bone_physics: Vec<crate::engine3d::config_3d::bone_physics::BonePhysicsSnapshot>,
    /// Config de disparo (solo categoría `projectile`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projectile: Option<crate::engine3d::config_3d::projectiles::ProjectileConfig>,
    /// Config de interacción (tooltip/prompt sobre la entidad en play).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interactable: Option<crate::engine3d::ecs::Interactable>,
    /// Procedural box/shape config for `[Box]` entities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_shape: Option<BoxShapeSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_mesh: Option<crate::engine3d::merge::SharedMergedMesh>,
    /// Marks this entity as an NPC (gameplay-agnostic role flag).
    #[serde(default)]
    pub is_npc: bool,
    /// Height of the blend into the terrain at scale 1; absent when off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground_blend: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub npc_ai: Option<crate::engine3d::config_3d::npc_ai::NpcAiConfig>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveConfigCameraSnapshot {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera_eye_position: Option<[f32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fps_camera_yaw: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fps_camera_pitch: Option<f32>,
    pub yaw: f32,
    pub pitch: f32,
    pub fov_y: f32,
    pub frustum_distance: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera_clip_radius: Option<f32>,
    #[serde(default)]
    pub camera_follow_mode: PlayCameraFollowMode,
    #[serde(default)]
    pub camera_view: PlayCameraView,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_fixed_position: Option<[f32; 3]>,
    /// Filtros de cámara: siempre presentes en el snapshot.
    #[serde(default)]
    pub camera_filters: rai_engine_core::camera_filters::CameraFilters,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveConfigEditorCameraSnapshot {
    pub position: [f32; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation: Option<[f32; 4]>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveCamera2dSnapshot {
    pub x: f32,
    pub y: f32,
    pub half_h: f32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveAssetRefSnapshot {
    /// Stable id of the resources that have one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    /// `true` si el usuario globalizó el modelo (deja de enrutarse por escena).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub global: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveUiScreenSnapshot {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub script_rhai: String,
    #[serde(default)]
    pub open_key: String,
    #[serde(default)]
    pub open_sound: String,
    #[serde(default)]
    pub back_sound: String,
    /// Owning scene; `None` = shown in every scene.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_id: Option<u32>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveSceneSnapshotPayload {
    pub world: SaveWorldSnapshot,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_path: Option<String>,
    pub entities: Vec<SaveEntity3DSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<SaveEntity3DSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_camera: Option<SaveConfigCameraSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_editor_camera: Option<SaveConfigEditorCameraSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera2d: Option<SaveCamera2dSnapshot>,
    pub sprites: Vec<SaveAssetRefSnapshot>,
    pub models: Vec<SaveAssetRefSnapshot>,
    pub sounds: Vec<SaveAssetRefSnapshot>,
    pub backgrounds: Vec<SaveAssetRefSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fonts: Vec<SaveAssetRefSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hud_images: Vec<SaveAssetRefSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub player_ui_text_boxes: Vec<SavePlayerUiTextBoxSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub player_ui_buttons: Vec<SavePlayerUiButtonSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub player_ui_images: Vec<SavePlayerUiImageSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub player_ui_objects: Vec<SavePlayerUiObjectSnapshot>,
    pub player_ui_text_inputs: Vec<SavePlayerUiTextInputSnapshot>,
    pub player_ui_ranges: Vec<SavePlayerUiRangeSnapshot>,
    pub player_ui_selects: Vec<SavePlayerUiSelectSnapshot>,
    pub player_ui_radios: Vec<SavePlayerUiRadioGroupSnapshot>,
    pub player_ui_life_bars: Vec<SavePlayerUiLifeBarSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player_life: Option<rai_engine_core::player_ui::PlayerLifeSnapshot>,
    /// Sección del plugin worldgen (config, reglas de scatter y colocaciones).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world_gen_3d: Option<serde_json::Value>,
    /// Scene piece animation clips (doors, lids, drawers...).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub piece_animations: Vec<crate::engine3d::config_3d::piece_animation::PieceAnimationClip>,
    /// Manifest-shaped content of the non-active editor scenes (export only).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_scenes: Vec<serde_json::Value>,
    /// Demo content the editor leaves out of the project.
    #[serde(
        default,
        skip_serializing_if = "rai_engine_core::template_content::TemplateContent::is_empty"
    )]
    pub template_content: rai_engine_core::template_content::TemplateContent,
}

/// Entity under the viewport context menu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContextMenuTarget {
    pub id: u32,
    pub name: String,
    /// `player`, `camera` or `sun` when it cannot be deleted.
    pub protection: Option<String>,
    pub can_copy: bool,
    /// Figures and merged entities can be fused.
    pub can_fuse: bool,
}
