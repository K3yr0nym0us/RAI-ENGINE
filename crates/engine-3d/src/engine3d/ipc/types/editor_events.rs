use rai_engine_core::i18n::TextValue;
use serde::{Deserialize, Serialize};

use super::world_snapshots::{
    RetargetClipSource, SaveAnimationSnapshot, SaveScriptSnapshot, SaveUiScreenSnapshot,
};

// ---------------------------------------------------------------------------
// Eventos que el motor envía al editor (sink in-process) o a stdout sin sink
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, Clone)]
pub struct EditorSceneListItem {
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub dirty: bool,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiTextBoxListItem {
    pub id: u32,
    #[serde(default)]
    pub font_path: String,
    pub font_name: String,
    pub text: TextValue,
    pub text_color: [f32; 4],
    pub font_size: f32,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiButtonListItem {
    pub id: u32,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub script_rhai: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub text: TextValue,
    #[serde(default)]
    pub shape_type: String,
    #[serde(default)]
    pub round: f32,
    #[serde(default)]
    pub background_color: [f32; 4],
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub texture_path: Option<String>,
    #[serde(default)]
    pub transparency_background: f32,
    #[serde(default)]
    pub text_color: [f32; 4],
    #[serde(default)]
    pub transparency_text: f32,
    #[serde(default)]
    pub font_path: String,
    pub font_name: String,
    #[serde(default)]
    pub border_color: [f32; 4],
    #[serde(default)]
    pub border_weight: f32,
    /// Fondo en hover (`None` = sin estado); serializado siempre.
    pub hover_background_color: Option<[f32; 4]>,
    /// Fondo al activar.
    pub pressed_background_color: Option<[f32; 4]>,
    /// Texto en hover.
    pub hover_text_color: Option<[f32; 4]>,
    /// Texto al activar.
    pub pressed_text_color: Option<[f32; 4]>,
    #[serde(default)]
    pub hover_sound: String,
    #[serde(default)]
    pub select_sound: String,
    /// Tamaño de fuente (px a 1080p); siempre presente.
    pub font_size: f32,
    /// Padding horizontal (px de referencia) por lado.
    pub padding_x: f32,
    /// Padding vertical (px de referencia) por lado.
    pub padding_y: f32,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiTextInputListItem {
    pub id: u32,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub text: TextValue,
    #[serde(default)]
    pub placeholder: String,
    #[serde(default)]
    pub max_length: u32,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub font_path: String,
    pub font_name: String,
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiRangeListItem {
    pub id: u32,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub value: f32,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiLifeBarListItem {
    pub id: u32,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub script_rhai: String,
    pub show_text: bool,
    pub background_color: [f32; 4],
    pub transparency_background: f32,
    pub fill_color: [f32; 4],
    pub transparency_fill: f32,
    pub text_color: [f32; 4],
    pub transparency_text: f32,
    pub border_color: [f32; 4],
    pub border_weight: f32,
    pub round: f32,
    #[serde(default)]
    pub font_path: String,
    pub font_name: String,
    pub font_size: f32,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiSelectListItem {
    pub id: u32,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub options: Vec<String>,
    pub selected: usize,
    #[serde(default)]
    pub font_path: String,
    pub font_name: String,
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiRadioGroupListItem {
    pub id: u32,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub options: Vec<String>,
    pub selected: usize,
    #[serde(default)]
    pub font_path: String,
    pub font_name: String,
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiImageListItem {
    pub id: u32,
    pub image_name: String,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiObjectListItem {
    pub id: u32,
    pub vertex_count: u32,
    pub fill_color: [f32; 4],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub texture_path: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub texture_name: String,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct HudImageInfo {
    pub id: String,
    pub path: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
}

/// Información básica de un sprite almacenado en el motor.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SpriteInfo {
    pub id: String,
    pub path: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
}

/// Parte/grupo de un pack de modelos (variante registrada con su `model_id`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelPackPartInfo {
    pub name: String,
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
}

/// Entrada en `State::model_store` (biblioteca Resources / precarga).
#[derive(Debug, Clone, Default)]
pub struct ModelStoreEntry {
    pub name: String,
    pub category: Option<String>,
    pub model_id: Option<String>,
    pub raiasset_path: Option<String>,
    /// El modelo es un pack (manifiesto o modelo estático con varios grupos).
    pub is_pack: bool,
    /// Partes/grupos del pack (variantes registradas como modelos propios).
    pub pack_parts: Vec<ModelPackPartInfo>,
    /// `Some(pack_model_id)` si esta fila es una parte/variante de un pack.
    pub pack_model_id: Option<String>,
}

fn default_shape_color() -> [f32; 4] {
    [0.82, 0.82, 0.82, 1.0]
}

fn default_repeat() -> [f32; 2] {
    [1.0, 1.0]
}

/// Compact box shape data carried by `entity_list`.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct EntityListBoxShape {
    pub shape: String,
    pub width: f32,
    pub height: f32,
    pub depth: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<String>,
    #[serde(default = "default_shape_color")]
    pub color: [f32; 4],
    #[serde(default = "default_repeat")]
    pub texture_repeat: [f32; 2],
    pub collision: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge_radii: Option<[f32; 12]>,
}

/// One material of a merged entity (`index` is stable across reads).
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct EntityMaterial {
    pub index: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<String>,
    pub color: [f32; 4],
    pub texture_repeat: [f32; 2],
}

/// Source material copied by `set_entity_material`.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct EntityMaterialSource {
    pub id: u32,
    #[serde(default)]
    pub material_index: Option<u32>,
}

/// Item de la lista de entidades de la escena activa (`entity_list`).
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct EntityListItem {
    pub id: u32,
    pub name: String,
    pub category: Option<String>,
    pub kind: Option<String>,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub model_path: Option<String>,
    pub blueprint_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_shape: Option<EntityListBoxShape>,
    pub merged: bool,
    /// Deduplicated, capped materials of a merged entity.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub materials: Vec<EntityMaterial>,
    /// Total deduplicated materials before the cap.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub material_count: u32,
    pub has_script: bool,
    pub physics_enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physics_type: Option<String>,
    #[serde(default)]
    pub interactable: bool,
}

fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

/// Información básica de un modelo 3D en el almacén de recursos.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ModelInfo {
    pub path: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// Escena dueña del recurso (recursos por escena); `None` = biblioteca global.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene_id: Option<u32>,
    /// `true` si el modelo es global o pertenece a la escena activa. Los selectores
    /// del editor solo ofrecen modelos disponibles en la escena actual.
    pub available_in_scene: bool,
    /// `true` si el modelo es un pack (manifiesto o modelo con varios grupos).
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_pack: bool,
    /// Partes/grupos del pack, cada una con su `model_id` de variante.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pack_parts: Vec<ModelPackPartInfo>,
    /// `Some(pack_model_id)` cuando esta fila es una parte de un pack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_model_id: Option<String>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Pieza de un modelo detectada para dividirlo en variantes independientes.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ModelSplitPart {
    /// Índice de la primitiva en el orden de horneado (`editor_parts`).
    pub index: u32,
    /// Nombre visible (nodo o malla).
    pub name: String,
    /// Nombre del nodo glTF que la contiene.
    pub node: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    pub triangles: u64,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

/// Grupo solicitado al importar un modelo dividido en variantes.
#[derive(Debug, Clone, Deserialize)]
pub struct ModelImportGroup {
    pub name: String,
    #[serde(default)]
    pub category: Option<String>,
    /// Índices de pieza devueltos por `model_split_analysis`.
    pub parts: Vec<u32>,
}

/// Categorías válidas de biblioteca (`ModelCategory` en el renderer).
pub fn normalize_model_library_category(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    match s {
        "character" | "environment" | "object" | "weapon" | "projectile" | "animal"
        | "creature" => Some(s.to_string()),
        _ => None,
    }
}

/// Manifest de blueprint activa en construcción rápida (`docs/yaml/gameplay/Blueprints_Model_3D.yaml`).
fn default_part_rotation() -> [f32; 4] {
    [0.0, 0.0, 0.0, 1.0]
}

fn default_part_scale() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}

/// One entity of a group blueprint: visual, physics, logic and its transform
/// relative to the group root.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlueprintPartMeta {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub local_position: [f32; 3],
    #[serde(default = "default_part_rotation")]
    pub local_rotation: [f32; 4],
    #[serde(default = "default_part_scale")]
    pub local_scale: [f32; 3],
    #[serde(default)]
    pub box_shape: Option<crate::engine3d::ipc::BoxShapeSnapshot>,
    #[serde(default)]
    pub merged_mesh: Option<crate::engine3d::merge::SharedMergedMesh>,
    #[serde(default)]
    pub colision: Option<bool>,
    #[serde(default)]
    pub physics_enabled: Option<bool>,
    #[serde(default)]
    pub physics_type: Option<String>,
    #[serde(default)]
    pub scripts: Option<Vec<SaveScriptSnapshot>>,
    #[serde(default)]
    pub animations: Option<Vec<SaveAnimationSnapshot>>,
    #[serde(default)]
    pub default_animation: Option<String>,
    #[serde(default)]
    pub root_motion_animations: Option<Vec<String>>,
    #[serde(default)]
    pub retarget_clips: Vec<RetargetClipSource>,
    #[serde(default)]
    pub control_bindings: Option<rai_engine_core::ipc::ControlBindingsData>,
    #[serde(default)]
    pub interactable: Option<crate::engine3d::ecs::Interactable>,
    #[serde(default)]
    pub ground_blend: Option<f32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BlueprintPlacementMeta {
    /// Figure blueprints.
    #[serde(default)]
    pub box_shape: Option<crate::engine3d::ipc::BoxShapeSnapshot>,
    /// Merged entity blueprints. Untrusted: validated before use.
    #[serde(default)]
    pub merged_mesh: Option<crate::engine3d::merge::SharedMergedMesh>,
    /// Group blueprint parts. Empty for single-entity blueprints.
    #[serde(default)]
    pub parts: Vec<BlueprintPartMeta>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub colision: Option<bool>,
    #[serde(default)]
    pub physics_type: Option<String>,
    #[serde(default)]
    pub physics_enabled: Option<bool>,
    #[serde(default)]
    pub rotation: Option<[f32; 4]>,
    #[serde(default)]
    pub scale: Option<[f32; 3]>,
    #[serde(default)]
    pub blueprint_id: Option<String>,
    /// Nombre de plantilla (p. ej. `Environment_04`); no es el nombre de la instancia.
    #[serde(default)]
    pub template_name: Option<String>,
    #[serde(default)]
    pub scripts: Option<Vec<SaveScriptSnapshot>>,
    #[serde(default)]
    pub animations: Option<Vec<SaveAnimationSnapshot>>,
    /// Clip que debe quedar activo por defecto en la instancia (clips 3D
    /// incrustados en el modelo).
    #[serde(default)]
    pub default_animation: Option<String>,
    /// Clips 3D con root motion activado en la entidad original.
    #[serde(default)]
    pub root_motion_animations: Option<Vec<String>>,
    /// Retarget humanoid heredado de la plantilla: mismo contrato que el
    /// snapshot de entidad (`retarget_*`), aplicado a la instancia al colocar.
    #[serde(default)]
    pub retarget_clips: Vec<RetargetClipSource>,
    /// Ground blend of the blueprint instances (0 = off).
    #[serde(default)]
    pub ground_blend: Option<f32>,
}

/// Blueprint registered in the engine (`register_blueprint`), listed to the
/// editor with the same field names its project blueprints use.
#[derive(Debug, Serialize, Clone)]
pub struct EngineBlueprintEntry {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colision: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub physics_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub physics_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<[f32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation: Option<[f32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scripts: Option<Vec<SaveScriptSnapshot>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animations: Option<Vec<SaveAnimationSnapshot>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ground_blend: Option<f32>,
    /// Generated by the world generator (scatter blueprint).
    pub worldgen: bool,
}

fn merge_optional_field<T: Clone>(dst: &mut Option<T>, src: &Option<T>) {
    if dst.is_none() {
        *dst = src.clone();
    }
}

/// Completa categoría/física/scripts desde el registro del motor o la biblioteca de modelos.
pub fn enrich_blueprint_placement_meta(
    blueprint_registry: &std::collections::HashMap<String, BlueprintPlacementMeta>,
    model_store: &std::collections::HashMap<String, ModelStoreEntry>,
    model_path_key: &dyn Fn(&str) -> String,
    meta: &mut BlueprintPlacementMeta,
    preview_path: &str,
) {
    if let Some(id) = meta.blueprint_id.as_deref()
        && let Some(reg) = blueprint_registry.get(id)
    {
        let weak = meta
            .category
            .as_deref()
            .map(|c| c.trim().is_empty() || c == "object")
            .unwrap_or(true);
        if weak && let Some(cat) = reg.category.clone() {
            meta.category = Some(cat);
        }
        merge_optional_field(&mut meta.box_shape, &reg.box_shape);
        merge_optional_field(&mut meta.merged_mesh, &reg.merged_mesh);
        merge_optional_field(&mut meta.colision, &reg.colision);
        merge_optional_field(&mut meta.physics_type, &reg.physics_type);
        merge_optional_field(&mut meta.physics_enabled, &reg.physics_enabled);
        merge_optional_field(&mut meta.scale, &reg.scale);
        merge_optional_field(&mut meta.scripts, &reg.scripts);
        merge_optional_field(&mut meta.animations, &reg.animations);
        if meta.retarget_clips.is_empty() {
            meta.retarget_clips = reg.retarget_clips.clone();
        }
        if meta
            .template_name
            .as_deref()
            .map(|n| n.trim().is_empty() || n == "Blueprint")
            .unwrap_or(true)
        {
            merge_optional_field(&mut meta.template_name, &reg.template_name);
        }
    }

    let weak_cat = meta
        .category
        .as_deref()
        .map(|c| c.trim().is_empty() || c == "object")
        .unwrap_or(true);
    if weak_cat {
        let key = model_path_key(preview_path);
        if let Some(entry) = model_store.get(&key)
            && let Some(cat) = normalize_model_library_category(entry.category.as_deref())
        {
            meta.category = Some(cat);
        }
    }
}

/// Categoría para colocar instancias (nombrado incremental + físicas).
pub fn normalize_placement_entity_category(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    match s {
        "environment" | "object" | "character" | "weapon" | "projectile" | "animal"
        | "creature" => Some(s.to_string()),
        "player" => Some("character".to_string()),
        "sun" => Some("sun".to_string()),
        "ground" => Some("ground".to_string()),
        _ => normalize_model_library_category(raw),
    }
}

/// Información básica de un sonido almacenado en el motor.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SoundInfo {
    pub id: String,
    pub path: String,
    pub name: String,
}

/// Información básica de una fuente almacenada en el motor.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct FontInfo {
    pub id: String,
    pub path: String,
    pub name: String,
}

/// Información básica de un fondo almacenado en el motor.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct BackgroundInfo {
    pub id: String,
    pub path: String,
    pub name: String,
}

#[derive(Debug, Default, Serialize, Clone)]
pub struct ImportSceneSprite {
    pub path: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
}

#[allow(non_snake_case)]
#[derive(Debug, Serialize, Clone)]
pub struct ProjectLoaded3dSceneTab {
    pub id: u32,
    pub name: String,
}

/// Mundo en `project_loaded_3d`.
#[allow(non_snake_case)]
#[derive(Debug, Serialize, Clone)]
pub struct ProjectLoaded3dWorld {
    pub worldWidth: f32,
    pub worldHeight: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worldDepth: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worldRadius: Option<f32>,
    /// Centro XZ de la huella (mundo rectangular) por defecto 0.
    #[serde(default)]
    pub worldCenterX: f32,
    #[serde(default)]
    pub worldCenterZ: f32,
    pub gridVisible: bool,
    pub gridCellSize: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gravity: Option<f32>,
    pub targetFps: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lightAmbient: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lightIntensity: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadowDarkness: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sunCycleEnabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sunHidden: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sunRiseCardinal: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sunCycleDay: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sunCycleNight: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sunCyclePhase: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graphicsTextureTier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reflectionTier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reflectionMode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rtTier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reflectionProbes: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadowTier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub msaaTier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssaaTier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taaEnabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taaBlend: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taaJitterScale: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lodEnabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lod1Distance: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lod2Distance: Option<f32>,
}

/// Evento `project_loaded_3d` (fuera de `EngineEvent` para no heredar snake_case del enum).
#[allow(non_snake_case)]
#[derive(Debug, Serialize)]
pub struct ProjectLoaded3dEvent {
    pub event: &'static str,
    pub activeSceneId: u32,
    pub sceneName: String,
    pub entityCount: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scenes: Vec<ProjectLoaded3dSceneTab>,
    pub activeLanguage: String,
    pub formattingLocale: String,
    pub models: Vec<ImportSceneSprite>,
    pub sounds: Vec<ImportSceneSprite>,
    pub fonts: Vec<ImportSceneSprite>,
    pub backgrounds: Vec<ImportSceneSprite>,
    #[serde(default, skip_serializing_if = "Vec::is_empty", rename = "hudImages")]
    pub hud_images: Vec<ImportSceneSprite>,
    pub blueprints: serde_json::Value,
    pub world: ProjectLoaded3dWorld,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_camera: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub playerUiScreens: Vec<SaveUiScreenSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub menuUiScreens: Vec<SaveUiScreenSnapshot>,
}
