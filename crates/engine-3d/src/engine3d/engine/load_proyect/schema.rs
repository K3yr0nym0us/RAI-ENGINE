use rai_engine_core::i18n::I18nConfig;

use super::*;

#[allow(non_snake_case)]
#[derive(Debug, Deserialize, Clone)]
pub struct ProjectSaveData {
    #[serde(default)]
    pub r#type: String,
    pub gameStyle: String,
    #[serde(default)]
    pub activeSceneId: Option<u32>,
    #[serde(default)]
    pub world: Option<SavedWorldConfig>,
    #[serde(default)]
    #[allow(dead_code)]
    pub backgroundPath: Option<String>,
    #[serde(default)]
    pub entities: Vec<SavedEntity3D>,
    #[serde(default)]
    pub player: Option<SavedEntity3D>,
    #[serde(default)]
    pub config_camera: Option<SavedConfigCamera>,
    #[serde(default)]
    #[allow(dead_code)]
    pub config_editor_camera: Option<SavedConfigEditorCamera>,
    #[serde(default)]
    #[allow(dead_code)]
    pub sprites: Vec<NamedPath>,
    #[serde(default)]
    pub sounds: Vec<NamedPath>,
    #[serde(default)]
    pub fonts: Vec<NamedPath>,
    #[serde(default)]
    pub backgrounds: Vec<NamedPath>,
    #[serde(default)]
    pub scenes: Vec<SavedScene>,
    #[serde(default)]
    pub blueprints: Vec<SavedBlueprint>,
    #[serde(default, rename = "worldGen3d")]
    pub worldGen3d: Option<serde_json::Value>,
    #[serde(default)]
    pub i18n: I18nConfig,
    #[serde(default)]
    pub playerUiScreens: Vec<crate::engine3d::ipc::SaveUiScreenSnapshot>,
    #[serde(default)]
    pub menuUiScreens: Vec<crate::engine3d::ipc::SaveUiScreenSnapshot>,
    #[serde(default, rename = "playerUiTextBoxes")]
    pub player_ui_text_boxes: Vec<crate::engine3d::ipc::SavePlayerUiTextBoxSnapshot>,
    #[serde(default, rename = "playerUiButtons")]
    pub player_ui_buttons: Vec<crate::engine3d::ipc::SavePlayerUiButtonSnapshot>,
    #[serde(default, rename = "playerUiImages")]
    pub player_ui_images: Vec<crate::engine3d::ipc::SavePlayerUiImageSnapshot>,
    #[serde(default, rename = "playerUiObjects")]
    pub player_ui_objects: Vec<crate::engine3d::ipc::SavePlayerUiObjectSnapshot>,
    #[serde(default, rename = "playerUiTextInputs")]
    pub player_ui_text_inputs: Vec<crate::engine3d::ipc::SavePlayerUiTextInputSnapshot>,
    #[serde(default, rename = "playerUiRanges")]
    pub player_ui_ranges: Vec<crate::engine3d::ipc::SavePlayerUiRangeSnapshot>,
    #[serde(default, rename = "playerUiSelects")]
    pub player_ui_selects: Vec<crate::engine3d::ipc::SavePlayerUiSelectSnapshot>,
    #[serde(default, rename = "playerUiRadios")]
    pub player_ui_radios: Vec<crate::engine3d::ipc::SavePlayerUiRadioGroupSnapshot>,
    #[serde(default, rename = "playerUiLifeBars")]
    pub player_ui_life_bars: Vec<crate::engine3d::ipc::SavePlayerUiLifeBarSnapshot>,
    #[serde(default, rename = "uiSelections")]
    pub ui_selections: Vec<rai_engine_core::player_ui::scope::UiSceneSelection>,
    #[serde(default)]
    pub beltUiScreens: Vec<crate::engine3d::ipc::SaveUiScreenSnapshot>,
    #[serde(default)]
    pub lifeUiScreens: Vec<crate::engine3d::ipc::SaveUiScreenSnapshot>,
    #[serde(default, rename = "playerLife")]
    pub player_life: Option<rai_engine_core::player_ui::PlayerLifeSnapshot>,
    #[serde(default, rename = "hudImages")]
    pub hud_images: Vec<NamedPath>,
    #[serde(default)]
    pub resources: Option<SavedResources>,
}

#[derive(Debug, Deserialize, Clone, Serialize)]
pub struct SavedResources {
    #[serde(default)]
    pub models: Vec<SavedResourceModel>,
}

#[derive(Debug, Deserialize, Clone, Serialize)]
pub struct SavedResourceModel {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub model_type: String,
    pub asset: String,
    pub importer_version: u16,
    /// Escena dueña del recurso (`scene-{id}/assets/…`); `None` = biblioteca
    /// global (`imported/models/…`). Ver `docs/yaml/persistence/Save_Proyect_Model.yaml`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_id: Option<u32>,
    /// `true` si el usuario globalizó el modelo desde Recursos: se guarda sin
    /// `scene_id` aunque solo lo use una escena (override del enrutado automático).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub global: Option<bool>,
}

#[allow(non_snake_case)]
#[derive(Debug, Deserialize, Clone, Serialize)]
pub struct SavedWorldConfig {
    pub worldWidth: f32,
    pub worldHeight: f32,
    #[serde(default)]
    pub worldDepth: Option<f32>,
    #[serde(default)]
    pub worldRadius: Option<f32>,
    #[serde(default)]
    pub worldCenterX: f32,
    #[serde(default)]
    pub worldCenterZ: f32,
    #[serde(default)]
    pub gridVisible: bool,
    pub gridCellSize: f32,
    #[serde(default)]
    pub gravity: Option<f32>,
    pub targetFps: f64,
    #[serde(default)]
    pub lightAmbient: Option<f32>,
    #[serde(default)]
    pub lightIntensity: Option<f32>,
    #[serde(default)]
    pub shadowDarkness: Option<f32>,
    #[serde(default)]
    pub sunCycleEnabled: Option<bool>,
    #[serde(default)]
    pub sunHidden: Option<bool>,
    #[serde(default)]
    pub sunRiseCardinal: Option<String>,
    #[serde(default)]
    pub sunCycleDay: Option<f32>,
    #[serde(default)]
    pub sunCycleNight: Option<f32>,
    #[serde(default)]
    pub sunCyclePhase: Option<f32>,
    #[serde(default)]
    pub graphicsTextureTier: Option<String>,
    #[serde(default)]
    pub textureDetailDistance: Option<f32>,
    #[serde(default)]
    pub reflectionTier: Option<String>,
    #[serde(default)]
    pub reflectionMode: Option<String>,
    #[serde(default)]
    pub rtTier: Option<String>,
    #[serde(default)]
    pub reflectionRaytracing: Option<bool>,
    #[serde(default)]
    pub reflectionProbes: Option<bool>,
    #[serde(default)]
    pub shadowTier: Option<String>,
    #[serde(default)]
    pub msaaTier: Option<String>,
    #[serde(default)]
    pub ssaaTier: Option<String>,
    #[serde(default)]
    pub taaEnabled: Option<bool>,
    #[serde(default)]
    pub taaBlend: Option<f32>,
    #[serde(default)]
    pub taaJitterScale: Option<f32>,
    #[serde(default)]
    pub lodEnabled: Option<bool>,
    #[serde(default)]
    pub lod1Distance: Option<f32>,
    #[serde(default)]
    pub lod2Distance: Option<f32>,
    /// Partículas GPU-driven (F5): se copia verbatim del manifiesto y se restaura por
    /// `restore_particles_from_value` al cargar la escena.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub particles: Option<serde_json::Value>,
}

#[derive(Debug, Default, Deserialize, Clone, Serialize)]
pub struct NamedPath {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub asset: Option<String>,
}

#[allow(non_snake_case)]
#[derive(Debug, Deserialize, Clone, Serialize)]
pub struct SavedConfigCamera {
    #[serde(default)]
    pub camera_eye_position: Option<[f32; 3]>,
    #[serde(default)]
    pub fps_camera_yaw: Option<f32>,
    #[serde(default)]
    pub fps_camera_pitch: Option<f32>,
    #[serde(default)]
    pub yaw: Option<f32>,
    #[serde(default)]
    pub pitch: Option<f32>,
    #[serde(default)]
    pub fov_y: Option<f32>,
    #[serde(default)]
    pub frustum_distance: Option<f32>,
    #[serde(default)]
    pub camera_clip_radius: Option<f32>,
    #[serde(default)]
    pub camera_follow_mode: Option<String>,
    /// Filtros de cámara persistidos junto a la config de cámara.
    #[serde(default)]
    pub camera_filters: rai_engine_core::camera_filters::CameraFilters,
}

#[allow(non_snake_case)]
#[derive(Debug, Deserialize, Clone, Serialize)]
pub struct SavedConfigEditorCamera {
    pub position: [f32; 3],
    #[serde(default)]
    pub rotation: Option<[f32; 4]>,
}

#[allow(non_snake_case)]
#[derive(Debug, Deserialize, Clone, Serialize)]
pub struct SavedScene {
    pub id: u32,
    #[serde(default)]
    pub name: String,
    /// Absent in saves that only mirrored the entities of a non-active scene.
    #[serde(default = "default_saved_world")]
    pub world: SavedWorldConfig,
    #[serde(default)]
    pub backgroundPath: Option<String>,
    #[serde(default)]
    pub entities: Vec<SavedEntity3D>,
    #[serde(default)]
    pub player: Option<SavedEntity3D>,
    #[serde(default)]
    pub config_camera: Option<SavedConfigCamera>,
    #[serde(default)]
    pub config_editor_camera: Option<SavedConfigEditorCamera>,
    #[serde(default)]
    pub sprites: Vec<NamedPath>,
    #[serde(default)]
    pub models: Vec<NamedPath>,
    /// Written by the editor; read when a script loads the scene.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sceneScriptRhai: Option<String>,
}

#[allow(non_snake_case)]
#[derive(Debug, Deserialize, Clone, Serialize)]
pub struct SavedEntity3D {
    pub id: u32,
    pub name: String,
    pub category: String,
    pub model: String,
    #[serde(default)]
    pub model_id: Option<String>,
    /// Fuente de retarget humanoid persistida (`model_id` o ruta normalizada).
    /// Manifest-safe: las claves de retarget son opcionales y tolerantes
    /// (`ausente` = `null`) para que un manifest sin ellas nunca quede
    /// irrecuperable; el motor las omite al serializar cuando están vacías.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retarget_source_model_id: Option<String>,
    /// Clip del último envío desde la fuente (`None` = model-wide legacy).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retarget_clip: Option<String>,
    /// Lista acumulada de clips transferidos por retarget. Tolerante a
    /// ausencia (`default`) y omitida si está vacía.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retarget_clips: Vec<RetargetClipSource>,
    /// Fuente model-wide conservada cuando convive con una lista acumulada.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retarget_model_wide_source_model_id: Option<String>,
    pub position: [f32; 3],
    #[serde(default)]
    pub rotation: Option<[f32; 4]>,
    pub scale: [f32; 3],
    #[serde(default)]
    pub physics_type: Option<String>,
    #[serde(default = "default_colision_on")]
    pub colision: bool,
    #[serde(default)]
    pub hardness: u32,
    #[serde(default)]
    pub is_npc: bool,
    #[serde(default)]
    pub npc_ai: Option<crate::engine3d::config_3d::npc_ai::NpcAiConfig>,
    #[serde(default)]
    pub animations: Option<Vec<SavedAnimation>>,
    #[serde(default)]
    pub scripts: Option<Vec<SavedScript>>,
    #[serde(default, alias = "control_bindings")]
    pub controls: Option<SavedControlBindings>,
    #[serde(default)]
    pub blueprint_id: Option<String>,
    #[serde(default)]
    pub texture_lod: Option<crate::engine3d::ipc::SaveEntityTextureLodSnapshot>,
    #[serde(default, alias = "attachParentId")]
    pub attach_parent_id: Option<u32>,
    #[serde(default, alias = "attachLocalPosition")]
    pub attach_local_position: Option<[f32; 3]>,
    #[serde(default, alias = "attachLocalRotation")]
    pub attach_local_rotation: Option<[f32; 4]>,
    #[serde(default, alias = "attachLocalScale")]
    pub attach_local_scale: Option<[f32; 3]>,
    #[serde(default, alias = "attachSocketHostId")]
    pub attach_socket_host_id: Option<u32>,
    #[serde(default, alias = "attachSocketName")]
    pub attach_socket_name: Option<String>,
    #[serde(default)]
    pub sockets: Vec<crate::engine3d::config_3d::entity_sockets::EntitySocketSnapshot>,
    #[serde(default)]
    pub bone_physics: Vec<crate::engine3d::config_3d::bone_physics::BonePhysicsSnapshot>,
    #[serde(default)]
    pub projectile: Option<crate::engine3d::config_3d::projectiles::ProjectileConfig>,
    #[serde(default)]
    pub interactable: Option<crate::engine3d::ecs::Interactable>,
    #[serde(default)]
    pub box_shape: Option<crate::engine3d::ipc::BoxShapeSnapshot>,
    #[serde(default)]
    pub merged_mesh: Option<crate::engine3d::merge::SharedMergedMesh>,
}

#[derive(Debug, Deserialize, Clone, Serialize)]
pub struct SavedAnimation {
    pub name: String,
    pub fps: u32,
    pub r#loop: bool,
    #[serde(default)]
    pub is_default: Option<bool>,
    #[serde(default)]
    pub facing_right: Option<bool>,
    pub logical_w: u32,
    pub logical_h: u32,
    #[serde(default)]
    pub audio_path: Option<String>,
    pub frames: Vec<SavedAnimationFrame>,
    #[serde(default)]
    pub scripts: Option<Vec<SavedScript>>,
    #[serde(default)]
    pub is_cancelable: Option<bool>,
    #[serde(default)]
    pub root_motion: Option<bool>,
}

#[derive(Debug, Deserialize, Clone, Serialize)]
pub struct SavedAnimationFrame {
    pub path: String,
    pub pivot_x: f32,
    pub pivot_y: f32,
    #[serde(default)]
    pub src_x: Option<u32>,
    #[serde(default)]
    pub src_y: Option<u32>,
    #[serde(default)]
    pub src_w: Option<u32>,
    #[serde(default)]
    pub src_h: Option<u32>,
}

#[derive(Debug, Deserialize, Clone, Serialize)]
pub struct SavedScript {
    pub name: String,
    pub source: String,
}

#[derive(Debug, Deserialize, Clone, Serialize)]
pub struct SavedControlBindings {
    #[serde(default)]
    pub keyboard_mouse: HashMap<String, SavedScript>,
    #[serde(default)]
    pub gamepad: HashMap<String, SavedScript>,
}

/// Equivale al tipo legacy `Blueprint3D` de types.ts (shell Electron, eliminado en `c4377ed`); la fuente de verdad es este schema.
#[allow(non_snake_case)]
#[derive(Debug, Deserialize, Clone, Serialize)]
pub struct SavedBlueprint {
    pub id: String,
    pub name: String,
    pub category: String,
    pub model: String,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub physics_type: Option<String>,
    #[serde(default = "default_colision_on")]
    pub colision: bool,
    #[serde(default)]
    pub animations: Option<Vec<SavedAnimation>>,
    #[serde(default)]
    pub scripts: Option<Vec<SavedScript>>,
}

#[allow(non_snake_case)]
#[derive(Debug, Clone)]
pub struct ActiveSaveView {
    pub world: SavedWorldConfig,
    pub entities: Vec<SavedEntity3D>,
    pub player: Option<SavedEntity3D>,
    pub config_camera: Option<SavedConfigCamera>,
    pub sceneId: u32,
    pub sceneName: String,
}

#[derive(Clone)]
pub struct PendingRestore {
    pub transform: EntityRestoreTransform,
    pub name: Option<String>,
    pub physics_enabled: bool,
    pub physics_type: String,
    pub colision: bool,
    pub hardness: u32,
    pub is_npc: bool,
    pub npc_ai: Option<crate::engine3d::config_3d::npc_ai::NpcAiConfig>,
    pub animations: Option<Vec<SavedAnimation>>,
    pub scripts: Option<Vec<SavedScript>>,
    pub control_bindings: Option<ControlBindingsData>,
    pub blueprint_id: Option<String>,
    pub entity_category: Option<String>,
    pub retarget_source_model_id: Option<String>,
    pub retarget_clip: Option<String>,
    pub retarget_clips: Vec<RetargetClipSource>,
    pub retarget_model_wide_source_model_id: Option<String>,
    pub visual_model_path: Option<String>,
    pub interactable: Option<crate::engine3d::ecs::Interactable>,
    /// Id estable del manifest; debe coincidir al spawnear para restaurar fusiones.
    pub saved_entity_id: u32,
}

fn default_saved_world() -> SavedWorldConfig {
    super::snapshot::build_fp_placeholder_saved_scene(0, "").world
}

pub fn default_colision_on() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entity_json(extra: &str) -> String {
        format!(
            r#"{{"id":7,"name":"Hero","category":"player","model":"[Player]",
            "position":[0,0,0],"scale":[1,1,1]{extra}}}"#
        )
    }

    #[test]
    fn retarget_source_survives_saved_entity_round_trip() {
        let with_source: SavedEntity3D = serde_json::from_str(&entity_json(
            r#","retarget_source_model_id":"model_male_base_mesh","retarget_clip":"wave""#,
        ))
        .expect("entity with retarget source");
        assert_eq!(
            with_source.retarget_source_model_id.as_deref(),
            Some("model_male_base_mesh")
        );
        assert_eq!(with_source.retarget_clip.as_deref(), Some("wave"));

        // Sin retarget: claves ausentes o `null` son equivalentes (manifest-safe).
        for extra in [
            "",
            r#","retarget_source_model_id":null,"retarget_clip":null"#,
        ] {
            let without: SavedEntity3D =
                serde_json::from_str(&entity_json(extra)).expect("entity without retarget keys");
            assert_eq!(without.retarget_source_model_id, None);
            assert_eq!(without.retarget_clip, None);
            assert!(without.retarget_clips.is_empty());

            // La serialización omite las claves retarget vacías: un manifest
            // nunca arrastra basura ni se vuelve irrecoverable por ellas.
            let serialized = serde_json::to_value(&without).expect("serialize entity");
            assert!(serialized.get("retarget_source_model_id").is_none());
            assert!(serialized.get("retarget_clip").is_none());
            assert!(serialized.get("retarget_clips").is_none());
            let roundtrip: SavedEntity3D =
                serde_json::from_value(serialized).expect("deserialize serialized entity");
            assert_eq!(roundtrip.retarget_source_model_id, None);
            assert_eq!(roundtrip.retarget_clip, None);
        }

        let with_list: SavedEntity3D = serde_json::from_str(&entity_json(
            r#","retarget_source_model_id":"model_hero","retarget_clip":"jump","retarget_clips":[{"clip":"wave","source_model_id":"model_hero"},{"clip":"jump","source_model_id":"model_hero"}]"#,
        ))
        .expect("entity with accumulated retarget clips");
        assert_eq!(
            with_list.retarget_clips,
            vec![
                RetargetClipSource {
                    clip: "wave".to_string(),
                    source_model_id: "model_hero".to_string(),
                },
                RetargetClipSource {
                    clip: "jump".to_string(),
                    source_model_id: "model_hero".to_string(),
                },
            ]
        );
    }

    #[test]
    fn saved_entity_without_retarget_keys_is_tolerated() {
        // Manifest-safe: que falte cualquier clave de retarget nunca invalida
        // la entidad; las claves parciales se interpretan como retarget.
        for extra in [
            "",
            r#","retarget_source_model_id":null"#,
            r#","retarget_clip":null"#,
            r#","retarget_source_model_id":"model_male_base_mesh""#,
            r#","retarget_clip":"wave""#,
        ] {
            assert!(
                serde_json::from_str::<SavedEntity3D>(&entity_json(extra)).is_ok(),
                "payload sin claves de retarget no debe romper la carga: {extra:?}"
            );
        }
        let partial: SavedEntity3D = serde_json::from_str(&entity_json(
            r#","retarget_source_model_id":"model_male_base_mesh""#,
        ))
        .expect("partial retarget source");
        assert_eq!(
            partial.retarget_source_model_id.as_deref(),
            Some("model_male_base_mesh")
        );
        assert_eq!(partial.retarget_clip, None);
    }

    #[test]
    fn npc_flag_defaults_to_false_and_roundtrips() {
        let without: SavedEntity3D =
            serde_json::from_str(&entity_json("")).expect("entity without npc key");
        assert!(!without.is_npc);

        let with_npc: SavedEntity3D =
            serde_json::from_str(&entity_json(r#","is_npc":true"#)).expect("entity with npc");
        assert!(with_npc.is_npc);

        let serialized = serde_json::to_value(&with_npc).expect("serialize entity");
        assert_eq!(
            serialized
                .get("is_npc")
                .and_then(serde_json::Value::as_bool),
            Some(true)
        );
        let roundtrip: SavedEntity3D =
            serde_json::from_value(serialized).expect("deserialize serialized entity");
        assert!(roundtrip.is_npc);
    }
}
