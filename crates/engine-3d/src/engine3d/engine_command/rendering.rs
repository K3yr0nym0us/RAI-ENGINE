//! Renderer quality and camera commands.

use serde::Deserialize;

pub(super) const COMMANDS: &[&str] = &[
    "set_graphics_texture_tier",
    "set_reflection_tier",
    "set_reflection_mode",
    "set_rt_tier",
    "set_reflection_probes",
    "spawn_reflection_probe",
    "set_reflection_debug_view",
    "set_ssr_debug_mode",
    "set_shadow_tier",
    "set_msaa_tier",
    "set_ssaa_tier",
    "set_world_radius",
    "set_taa",
    "set_model_lod",
    "set_camera_fov",
    "set_play_editor_frustum_distance",
];

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum RenderingCommand {
    SetGraphicsTextureTier {
        tier: String,
    },
    SetReflectionTier {
        tier: String,
    },
    /// Sistema activo: off | ssr | rt (mutuamente excluyentes).
    SetReflectionMode {
        mode: String,
    },
    /// Tier de RTX con sus parámetros reales.
    SetRtTier {
        tier: String,
    },
    SetReflectionProbes {
        enabled: bool,
    },
    SpawnReflectionProbe {
        #[serde(default)]
        position: Option<[f32; 3]>,
    },
    SetReflectionDebugView {
        view: String,
    },
    SetSsrDebugMode {
        enabled: bool,
    },
    SetShadowTier {
        tier: String,
    },
    SetMsaaTier {
        tier: String,
    },
    SetSsaaTier {
        tier: String,
    },
    SetWorldRadius {
        radius: f32,
    },
    SetTaa {
        enabled: bool,
        #[serde(default)]
        blend: Option<f32>,
        #[serde(default)]
        jitter_scale: Option<f32>,
    },
    SetModelLod {
        enabled: bool,
        #[serde(default)]
        lod1_distance_m: Option<f32>,
        #[serde(default)]
        lod2_distance_m: Option<f32>,
    },
    SetCameraFov {
        fov_y: f32,
    },
    #[serde(rename = "set_play_editor_frustum_distance")]
    SetPlayEditorFrustumDistance {
        distance: f32,
    },
}
