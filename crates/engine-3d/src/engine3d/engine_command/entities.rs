//! Entity gameplay, interaction and physics commands.

use serde::Deserialize;

use crate::engine3d::ipc::PlayCameraFollowMode;

pub(super) const COMMANDS: &[&str] = &[
    "set_play_character_spawn",
    "set_play_character_view",
    "set_entity_colision",
    "load_character",
    "set_footstep_setting",
    "set_footstep_entity",
    "set_biome_footsteps",
    "set_mud_footstep",
    "set_surface_textures",
    "set_projectile_config",
    "fire_projectile",
    "set_entity_hardness",
    "set_ground_blend",
    "set_entity_npc",
    "set_npc_ai",
    "set_interactable",
    "sync_interaction_tooltips",
];

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum EntitiesCommand {
    #[serde(rename = "set_play_character_spawn")]
    SetPlayCharacterSpawn {
        position: [f32; 3],
        yaw: f32,
        pitch: f32,
    },
    #[serde(rename = "set_play_character_view")]
    SetPlayCharacterView {
        #[serde(default)]
        position: Option<[f32; 3]>,
        #[serde(default)]
        position_axis: Option<rai_engine_core::ipc::AxisValue>,
        #[serde(default)]
        yaw: Option<f32>,
        #[serde(default)]
        pitch: Option<f32>,
        #[serde(default)]
        fov_y: Option<f32>,
        #[serde(default)]
        frustum_distance: Option<f32>,
        /// Radio de exclusión del ojo en primera persona (m).
        #[serde(default)]
        camera_clip_radius: Option<f32>,
        #[serde(default)]
        camera_only: Option<bool>,
        #[serde(default)]
        camera_follow_mode: Option<PlayCameraFollowMode>,
        #[serde(default)]
        camera_view: Option<crate::engine3d::ipc::PlayCameraView>,
        #[serde(default)]
        body_rotation: Option<[f32; 4]>,
        #[serde(default)]
        body_scale: Option<[f32; 3]>,
        #[serde(default)]
        camera_eye_position: Option<[f32; 3]>,
        #[serde(default)]
        fps_camera_yaw: Option<f32>,
        #[serde(default)]
        fps_camera_pitch: Option<f32>,
        /// Filtros de cámara (pase final). Con `camera_only` viaja en el
        /// patch del acordeón Cámara; en carga completa también se aplica.
        #[serde(default)]
        camera_filters: Option<rai_engine_core::camera_filters::CameraFilters>,
    },
    SetEntityColision {
        id: u32,
        colision: bool,
    },
    LoadCharacter {
        path: String,
        #[serde(default)]
        track_undo: Option<bool>,
    },
    /// Footsteps: changes one mixing or detection setting by key.
    SetFootstepSetting {
        key: String,
        value: f32,
    },
    /// Footsteps: turns an entity's steps on/off and sets its intensity.
    SetFootstepEntity {
        id: u32,
        enabled: bool,
        intensity: f32,
    },
    /// Footsteps: sound id per biome, in `BIOME_IDS` order (empty = default).
    SetBiomeFootsteps {
        sounds: [String; 4],
    },
    /// Footsteps on the mud of rivers and lakes (empty = default).
    SetMudFootstep {
        sound: String,
    },
    /// Own photos of the snow and mud ground layers; `None` or empty keeps the
    /// library texture.
    SetSurfaceTextures {
        snow: Option<String>,
        mud: Option<String>,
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
        model_rotation: Option<[f32; 4]>,
        #[serde(default)]
        muzzle_socket: Option<String>,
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
        dir_z: f32,
    },
    SetEntityHardness {
        id: u32,
        hardness: u32,
    },
    /// Blends the lower part of a model into the terrain under it. `height` is
    /// in metres at scale 1, 0 turns it off. Give the entity `id`, or
    /// `blueprint_id` for every instance of a blueprint.
    SetGroundBlend {
        #[serde(default)]
        id: Option<u32>,
        #[serde(default)]
        blueprint_id: Option<String>,
        height: f32,
    },
    /// Marks an entity as an NPC (gameplay-agnostic role flag).
    SetEntityNpc {
        id: u32,
        is_npc: bool,
    },
    /// Play-mode behaviour of an NPC; also marks the entity as NPC.
    SetNpcAi {
        id: u32,
        config: crate::engine3d::config_3d::npc_ai::NpcAiConfig,
    },
    /// Configura el prompt/tooltip de interacción de una entidad.
    SetInteractable {
        id: u32,
        #[serde(default)]
        enabled: Option<bool>,
        #[serde(default)]
        key: Option<String>,
        #[serde(default)]
        once: Option<bool>,
        #[serde(default)]
        max_distance: Option<f32>,
        #[serde(default)]
        tooltip_id: Option<String>,
        #[serde(default)]
        tooltip_distance: Option<f32>,
        #[serde(default)]
        trigger: Option<String>,
        #[serde(default)]
        action: Option<String>,
        #[serde(default)]
        action_name: Option<String>,
        #[serde(default)]
        highlight: Option<bool>,
        #[serde(default)]
        highlight_color: Option<[u8; 3]>,
    },
    /// Registro compartido de tooltips: cada entidad resuelve el suyo por id.
    SyncInteractionTooltips {
        tooltips: Vec<serde_json::Value>,
    },
}
