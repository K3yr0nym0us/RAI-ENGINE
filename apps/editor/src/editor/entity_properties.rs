//! Estado de la ventana nativa de propiedades de entidad.
//!
//! Espejo de `EntityPropertiesState` del renderer: el editor nativo ya tiene la
//! entidad seleccionada y los metadatos del proyecto, así que construye el estado
//! aquí mismo (sin snapshot IPC) y envía los mismos comandos al motor.

use crate::editor::worldgen::DEFAULT_BLEND_HEIGHT;
use serde_json::Value;

use crate::editor::assets::AssetEntry;
use crate::editor::ui::sidebar_right::particles::EmitterRow;

/// Pestaña activa del inspector.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum PropTab {
    #[default]
    Transform,
    Shape,
    Particles,
    Physics,
    Animations,
    Scripting,
    Bones,
    Projectile,
    Tooltips,
    Npc,
}

/// Acción pendiente de una confirmación mostrada dentro de la ventana.
#[derive(Debug, Clone)]
pub(crate) enum ConfirmAction {
    RemoveEntity(u64),
    RemoveMultiple(Vec<u64>),
    /// A particle emitter or liquid source: its id is not an entity id.
    RemoveEmitter {
        id: u64,
        liquid_source: bool,
        mass_water: bool,
    },
    DeleteAnimation(usize),
    DeleteScript(String),
    RemoveRetargetClip {
        entity_id: u64,
        clip_id: String,
        source_model_id: String,
    },
    RemoveAllRetarget,
}

/// Entidad pendiente de convertir en blueprint desde su ventana nativa de
/// confirmación. El inspector se cierra mientras la confirmación está abierta,
/// así que se guardan el id y el nombre.
#[derive(Debug, Clone)]
pub(crate) struct ConvertBlueprintDraft {
    pub entity_ids: Vec<u64>,
    pub entity_names: Vec<String>,
    /// Opened from the inspector: closing/cancelling returns to it.
    pub from_inspector: bool,
}

/// Entidad personaje destino elegible para recibir una animación enviada
/// desde otra entidad personaje (picker de `animation_send_modal`).
#[derive(Debug, Clone)]
pub(crate) struct AnimationSendTarget {
    pub entity_id: u64,
    pub entity_name: String,
    pub model_name: String,
    pub model_id: Option<String>,
}

/// Fase del envío de animación entre personajes: elegir destino →
/// confirmar → esperar el resultado del motor → error si el gate falla.
#[derive(Debug, Clone)]
pub(crate) enum AnimationSendPhase {
    PickTarget,
    Confirm { target: AnimationSendTarget },
    AwaitingResult { target: AnimationSendTarget },
    Error { reason_code: String },
}

/// Borrador del envío de un clip a otro personaje. Sustituye al inspector
/// mientras está abierto (como `ConvertBlueprintDraft`) y lo reabre al
/// cerrar. `source_model_id` es la clave durable enviada al motor
/// (`set_retarget_source`): sobrevive a borrar la entidad origen.
#[derive(Debug, Clone)]
pub(crate) struct AnimationSendDraft {
    pub source_entity_id: u64,
    pub source_model_id: String,
    /// Stable id of the clip to transfer.
    pub clip_id: String,
    /// Display-only clip name.
    pub clip_name: String,
    pub clip_root_motion: bool,
    pub phase: AnimationSendPhase,
}

/// Entrada del selector de modelos (Reemplazar modelo).
#[derive(Debug, Clone)]
pub(crate) struct ModelChoice {
    pub label: String,
    pub model_id: String,
    pub state: String,
}

#[derive(Debug, Clone)]
pub(crate) struct ModelPicker {
    pub choices: Vec<ModelChoice>,
    pub selected: Option<String>,
    /// Datos para reconstruir la lista cada frame desde la biblioteca viva del
    /// motor (que se actualiza con `model_asset_loaded`).
    pub active_scene_id: u64,
    pub intent: String,
    /// Ruta/meta del modelo asignado, para reconstruir el picker cada frame.
    pub current: String,
    /// Nombre del modelo asignado, que se muestra arriba del select.
    pub current_label: String,
}

#[derive(Debug, Clone)]
pub(crate) struct ConfirmDialog {
    pub title: String,
    pub message: String,
    pub confirm_label: String,
    pub action: ConfirmAction,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct PropAnimation {
    /// Stable animation id; renaming keeps it.
    pub id: String,
    /// Display-only name.
    pub name: String,
    pub loop_: bool,
    pub embedded_in_model: bool,
    pub frame_count: usize,
    /// El clip mueve al personaje según el hueso raíz (root motion).
    pub root_motion: bool,
    /// Source model reference when the clip was received by retarget.
    pub retarget_source_model_id: Option<String>,
    /// Friendly library name of the retarget source (if still present).
    pub retarget_source_name: Option<String>,
    /// The retarget source model is not available in the live library.
    pub retarget_source_missing: bool,
    /// Saved retarget row kept optimistically until the engine resolves it.
    pub retarget_pending: bool,
}

impl PropAnimation {
    /// A received retarget clip belongs to the source-only transfer and must
    /// not be re-sent as if it were an own clip of this entity.
    pub(crate) fn is_retargeted(&self) -> bool {
        self.retarget_source_model_id.is_some()
    }

    pub(crate) fn can_send(&self, is_3d: bool, source_is_character: bool) -> bool {
        is_3d && source_is_character && self.embedded_in_model && !self.is_retargeted()
    }
}

/// Nombre corto para la UI: los stacks de DCC/rigs de terceros llegan como
/// `Armature|Armature|Clip|Armature`; el usuario solo debe ver el clip.
pub(crate) fn animation_clip_display_name(name: &str) -> &str {
    let trimmed = name.trim();
    if !trimmed.contains('|') {
        return trimmed;
    }
    let parts: Vec<&str> = trimmed.split('|').filter(|part| !part.is_empty()).collect();
    if parts.len() <= 1 {
        return trimmed;
    }
    let armature = parts[0];
    parts
        .iter()
        .rev()
        .copied()
        .find(|part| !part.eq_ignore_ascii_case(armature))
        .unwrap_or(parts[parts.len() - 1])
}

#[derive(Debug, Clone, Default)]
pub(crate) struct PropScript {
    pub id: String,
    /// Display only.
    pub name: String,
    pub source: String,
}

/// Submodal nativo abierto desde propiedades de entidad.
#[derive(Debug, Clone)]
pub(crate) enum NativeNested {
    ScriptEditor {
        id: String,
        name: String,
        source: String,
    },
    Animation {
        index: Option<usize>,
        /// Stable animation id; new animations get a fresh one.
        id: String,
        name: String,
        sprite: String,
        fps: u32,
        loop_: bool,
        columns: u32,
        rows: u32,
    },
    VisualScript,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct PropEntity {
    pub id: u64,
    pub name: String,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub physics_enabled: bool,
    pub physics_type: String,
    pub animations: Vec<PropAnimation>,
}

/// Config de interacción (tooltip) leída del meta guardado.
#[derive(Debug, Clone, Default)]
pub(crate) struct PropInteractable {
    pub enabled: bool,
    pub tooltip_id: Option<String>,
}

impl PropInteractable {
    pub(crate) fn from_value(value: &Value) -> Self {
        Self {
            enabled: value
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            tooltip_id: value
                .get("tooltip_id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ProjectileCfg {
    pub speed: f32,
    pub lifetime_s: f32,
    pub affected_by_gravity: bool,
    pub gravity_scale: f32,
    pub align_to_velocity: bool,
    pub model_rotation: [f32; 4],
    pub muzzle_socket: String,
    pub max_bounces: u32,
    pub bounce_speed_loss: f32,
    pub hardness: u32,
}

impl Default for ProjectileCfg {
    fn default() -> Self {
        Self {
            speed: 20.0,
            lifetime_s: 3.0,
            affected_by_gravity: false,
            gravity_scale: 1.0,
            align_to_velocity: true,
            model_rotation: [0.0, 0.0, 0.0, 1.0],
            muzzle_socket: String::new(),
            max_bounces: 3,
            bounce_speed_loss: 0.2,
            hardness: 0,
        }
    }
}

impl ProjectileCfg {
    pub(crate) fn from_value(value: &Value) -> Self {
        let base = Self::default();
        Self {
            speed: f32_field(value, "speed", base.speed),
            lifetime_s: f32_field(value, "lifetime_s", base.lifetime_s),
            affected_by_gravity: value
                .get("affected_by_gravity")
                .and_then(Value::as_bool)
                .unwrap_or(base.affected_by_gravity),
            gravity_scale: f32_field(value, "gravity_scale", base.gravity_scale),
            align_to_velocity: value
                .get("align_to_velocity")
                .and_then(Value::as_bool)
                .unwrap_or(base.align_to_velocity),
            model_rotation: value
                .get("model_rotation")
                .and_then(Value::as_array)
                .and_then(|values| {
                    let values: Vec<f32> = values
                        .iter()
                        .filter_map(|v| v.as_f64().map(|n| n as f32))
                        .collect();
                    (values.len() == 4).then(|| [values[0], values[1], values[2], values[3]])
                })
                .unwrap_or(base.model_rotation),
            muzzle_socket: value
                .get("muzzle_socket")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(&base.muzzle_socket)
                .to_string(),
            max_bounces: value
                .get("max_bounces")
                .and_then(Value::as_u64)
                .map(|v| v as u32)
                .unwrap_or(base.max_bounces),
            bounce_speed_loss: f32_field(value, "bounce_speed_loss", base.bounce_speed_loss),
            hardness: value
                .get("hardness")
                .and_then(Value::as_u64)
                .map(|v| v as u32)
                .unwrap_or(base.hardness),
        }
    }
}

fn f32_field(value: &Value, key: &str, fallback: f32) -> f32 {
    value
        .get(key)
        .and_then(Value::as_f64)
        .map(|v| v as f32)
        .unwrap_or(fallback)
}

#[derive(Debug, Clone)]
pub(crate) struct EntityPropertiesState {
    pub open: bool,
    /// `true` cuando el editor se inició en contexto 3D.
    pub is_3d: bool,
    /// Firma de los datos de los que dependen los campos calculados; evita
    /// sobrescribir lo que el usuario está escribiendo cada frame.
    signature: String,

    pub entity: Option<PropEntity>,
    /// Emisor de partículas editado en la pestaña condicional (`Some` = visible).
    pub particle_draft: Option<EmitterRow>,
    /// `true` tras pulsar Aplicar: sincroniza la fila del sidebar con el draft.
    pub particle_applied: bool,
    pub multi_ids: Vec<u64>,
    pub multi_already_merged: bool,

    pub is_character: bool,
    pub is_environment: bool,
    pub is_player: bool,
    pub is_editor_camera: bool,
    /// Deleting the sun only hides it.
    pub is_sun: bool,
    pub is_collider: bool,
    pub is_execution_area: bool,
    pub is_from_blueprint: bool,
    pub is_projectile: bool,
    pub is_npc: bool,
    /// Blend into the terrain of a generated model, `None` when it has no option.
    pub ground_blend: Option<f32>,
    /// Height applied when the blend is turned on.
    pub ground_blend_height: f32,
    pub ground_blend_draft: String,
    pub npc_ai: rai_engine_3d::engine3d::config_3d::npc_ai::NpcAiConfig,
    /// Speed, vision range, patrol distance and damage fields.
    pub npc_drafts: [rai_engine_ui::number_draft::NumberDraft; 4],
    /// Width, height, depth, tiling U/V and steps fields of the Shape view.
    pub shape_drafts: [rai_engine_ui::number_draft::NumberDraft; 6],
    pub is_shape: bool,
    /// Procedural shape config for `[Box]` entities (editable in Shape view).
    pub box_shape: Option<rai_engine_3d::engine3d::ipc::BoxShapeSnapshot>,
    /// Per-edge rounding selection and radii for cube shapes.
    pub edge_radii: crate::editor::shape_edges::EdgeRadiiState,
    /// Textures of the user's library, offered next to the engine's.
    pub user_textures: Vec<crate::editor::user_textures::UserTexture>,
    /// Categoría 3D de la entidad (`environment`, `weapon`, `object`, …): la
    /// modal de propiedades filtra el selector de modelos con ella.
    pub entity_category: Option<String>,
    /// Ruta del modelo actual (para preseleccionarlo en el selector de reemplazo).
    pub current_model_path: Option<String>,
    /// El selector se abrió desde el inspector: al cancelar se reabre este,
    /// al confirmar el reemplazo no.
    pub reopen_after_model_picker: bool,
    pub linked_blueprint_name: Option<String>,

    pub scripts: Vec<PropScript>,
    pub playing_animation_id: Option<String>,
    pub can_have_bone_physics: bool,
    pub projectile_config: Option<ProjectileCfg>,
    pub entity_hardness: u32,
    pub interactable: Option<PropInteractable>,

    // --- Estados locales del componente (drafts) ---
    pub name_draft: String,
    pub editing_name: bool,
    pub copied_until: Option<std::time::Instant>,
    pub active_tab: PropTab,
    pub confirm: Option<ConfirmDialog>,
    pub convert_blueprint: Option<ConvertBlueprintDraft>,
    pub animation_send: Option<AnimationSendDraft>,
    pub model_picker: Option<ModelPicker>,
    pub nested: Option<NativeNested>,
    pub hardness_draft: String,

    pub speed_draft: String,
    pub lifetime_draft: String,
    pub affected_by_gravity_draft: bool,
    pub gravity_draft: String,
    pub align_draft: bool,
    pub model_rotation_draft: [String; 3],
    pub model_rotation_focus_deg: [f32; 3],
    pub muzzle_draft: String,
    pub max_bounces_draft: String,
    pub bounce_loss_draft: String,
    pub projectile_hardness_draft: String,

    pub interaction_enabled_draft: bool,
    pub interaction_tooltip_id_draft: Option<String>,
    /// Id del tooltip creado desde la vista Tooltips pendiente de asignar a
    /// esta entidad en cuanto su ventana nativa se cierre con la definición
    /// ya en el proyecto.
    pub tooltip_create_pending: Option<String>,
    /// Definición cuya confirmación de borrado (overlay) está abierta.
    pub tooltip_delete_pending: Option<String>,
    /// Altura real del contenido para que la modal se ajuste (se rellena en la UI).
    pub content_height: f32,
    /// Ancho real del contenido (pestañas sobre todo) para ajustar la ventana.
    pub content_width: f32,

    /// Posición/rotación/escala en texto, para los campos numéricos.
    pub pos_draft: [String; 3],
    pub rot_draft: [String; 4],
    pub scl_draft: [String; 3],
    pub lock_proportions: bool,
    pub rot_focus_deg: [f32; 3],
}

/// A mano (no derivado) porque la escala nace bloqueada: candado cerrado y
/// editar un eje escala los tres. El resto de campos usa su `Default`; al
/// añadir un campo hay que listarlo aquí (lo exige el compilador).
impl Default for EntityPropertiesState {
    fn default() -> Self {
        Self {
            open: Default::default(),
            is_3d: Default::default(),
            signature: Default::default(),
            entity: Default::default(),
            particle_draft: Default::default(),
            particle_applied: Default::default(),
            multi_ids: Default::default(),
            multi_already_merged: Default::default(),
            is_character: Default::default(),
            is_environment: Default::default(),
            is_player: Default::default(),
            is_editor_camera: Default::default(),
            is_sun: Default::default(),
            is_collider: Default::default(),
            is_execution_area: Default::default(),
            is_from_blueprint: Default::default(),
            is_projectile: Default::default(),
            is_npc: Default::default(),
            ground_blend: None,
            ground_blend_height: DEFAULT_BLEND_HEIGHT,
            ground_blend_draft: String::new(),
            npc_ai: Default::default(),
            npc_drafts: Default::default(),
            shape_drafts: Default::default(),
            is_shape: Default::default(),
            box_shape: Default::default(),
            edge_radii: Default::default(),
            user_textures: Vec::new(),
            entity_category: Default::default(),
            current_model_path: Default::default(),
            reopen_after_model_picker: Default::default(),
            linked_blueprint_name: Default::default(),
            scripts: Default::default(),
            playing_animation_id: Default::default(),
            can_have_bone_physics: Default::default(),
            projectile_config: Default::default(),
            entity_hardness: Default::default(),
            interactable: Default::default(),
            name_draft: Default::default(),
            editing_name: Default::default(),
            copied_until: Default::default(),
            active_tab: Default::default(),
            confirm: Default::default(),
            convert_blueprint: Default::default(),
            animation_send: Default::default(),
            model_picker: Default::default(),
            nested: Default::default(),
            hardness_draft: Default::default(),
            speed_draft: Default::default(),
            lifetime_draft: Default::default(),
            affected_by_gravity_draft: Default::default(),
            gravity_draft: Default::default(),
            align_draft: Default::default(),
            model_rotation_draft: Default::default(),
            model_rotation_focus_deg: Default::default(),
            muzzle_draft: Default::default(),
            max_bounces_draft: Default::default(),
            bounce_loss_draft: Default::default(),
            projectile_hardness_draft: Default::default(),
            interaction_enabled_draft: Default::default(),
            interaction_tooltip_id_draft: Default::default(),
            tooltip_create_pending: Default::default(),
            tooltip_delete_pending: Default::default(),
            content_height: Default::default(),
            content_width: Default::default(),
            pos_draft: Default::default(),
            rot_draft: Default::default(),
            scl_draft: Default::default(),
            lock_proportions: true,
            rot_focus_deg: Default::default(),
        }
    }
}

impl EntityPropertiesState {
    pub fn entity(&self) -> Option<&PropEntity> {
        self.entity.as_ref()
    }

    /// Reconstruye los datos derivados a partir de la selección y el estado del
    /// proyecto. Los drafts solo se reinician cuando cambia la entidad o el meta.
    pub fn refresh(&mut self, app: &crate::editor::app::EditorApp) {
        self.is_3d = app.cli.context.is_3d();
        let selected = app.selected_entity.clone();
        let meta = selected
            .as_ref()
            .and_then(|e| app.project_state.entity_meta_for(e.id))
            .cloned();
        let signature = format!(
            "{}|{:?}|{}|{:?}",
            selected.as_ref().map(|e| e.id).unwrap_or(0),
            selected.as_ref().map(|e| (
                e.name.as_str(),
                e.position,
                e.rotation,
                e.scale,
                e.physics_enabled,
                e.physics_type.as_str()
            )),
            meta.as_ref().map(|m| m.to_string()).unwrap_or_default(),
            (
                selected.as_ref().and_then(|e| e.box_shape.as_ref()),
                selected.as_ref().and_then(|e| e.npc_ai.as_ref()),
                selected.as_ref().is_some_and(|e| e.is_npc),
                selected.as_ref().and_then(|e| e.ground_blend),
            ),
        );
        if signature == self.signature {
            return;
        }
        let id_changed = self.entity.as_ref().map(|e| e.id) != selected.as_ref().map(|e| e.id);
        self.signature = signature;
        self.entity = selected.as_ref().map(|e| PropEntity {
            id: e.id,
            name: e.name.clone(),
            position: e.position,
            rotation: e.rotation,
            scale: e.scale,
            physics_enabled: e.physics_enabled,
            physics_type: e.physics_type.clone(),
            animations: meta
                .as_ref()
                .map(|meta| animations_from(meta, &app.assets.models))
                .unwrap_or_default(),
        });

        let meta = meta.unwrap_or(Value::Null);
        let kind = str_field(&meta, "kind");
        let category = str_field(&meta, "entityCategory");
        let category3d = str_field(&meta, "entity3dCategory");
        let name = self.entity.as_ref().map(|e| e.name.as_str()).unwrap_or("");
        let is_projectile = kind == "projectile"
            || category == "projectile"
            || category3d == "projectile"
            || is_projectile_name(name);

        let path = str_field(&meta, "path");
        let path_marker = path.rsplit(['/', '\\']).next().unwrap_or(path.as_str());

        self.is_character = kind == "character" || category == "character";
        self.is_environment = kind == "scenario"
            || kind == "environment"
            || category == "environment"
            || category3d == "environment";
        self.is_player = kind == "player"
            || category == "player"
            || category3d == "player"
            || path_marker == "[Player]"
            || name.eq_ignore_ascii_case("player");
        let engine_kind = selected
            .as_ref()
            .and_then(|entity| entity.entity_kind.as_deref());
        self.is_sun = engine_kind == Some("directional_light") || path_marker == "[Sun]";
        self.is_editor_camera = kind == "editor_camera"
            || engine_kind == Some("editor_camera")
            || category == "editor_camera"
            || path_marker == "[EditorCamera]";
        self.is_collider = kind == "collider";
        self.is_execution_area = kind == "execution_area";
        let blueprint_id = str_field(&meta, "blueprintId");
        self.is_from_blueprint = !blueprint_id.is_empty();
        self.linked_blueprint_name = if self.is_from_blueprint {
            app.project_state
                .blueprints
                .iter()
                .find(|bp| str_field(bp, "id") == blueprint_id)
                .map(|bp| str_field(bp, "name"))
                .filter(|n| !n.is_empty())
        } else {
            None
        };
        self.is_projectile = is_projectile;
        self.is_npc = selected.as_ref().is_some_and(|e| e.is_npc);
        self.ground_blend = selected.as_ref().and_then(|e| e.ground_blend);
        if let Some(height) = self.ground_blend.filter(|height| *height > 0.0) {
            self.ground_blend_height = height;
            self.ground_blend_draft = format!("{height:.2}");
        } else if id_changed {
            self.ground_blend_height = DEFAULT_BLEND_HEIGHT;
            self.ground_blend_draft = format!("{DEFAULT_BLEND_HEIGHT:.2}");
        }
        self.npc_ai = selected
            .as_ref()
            .and_then(|e| e.npc_ai.clone())
            .or_else(|| meta.get("npc_ai").cloned())
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        // The engine's selection event is authoritative: figures placed in this
        // session have no project meta yet.
        let edge_source = selected
            .as_ref()
            .and_then(|entity| entity.box_shape.as_ref())
            .filter(|shape| shape.get("edge_radii").is_some())
            .or_else(|| meta.get("box_shape"))
            .or_else(|| {
                selected
                    .as_ref()
                    .and_then(|entity| entity.box_shape.as_ref())
            });
        self.edge_radii.sync_from_box_shape(edge_source, id_changed);
        let shape_value = selected
            .as_ref()
            .and_then(|e| e.box_shape.clone())
            .or_else(|| meta.get("box_shape").cloned());
        self.box_shape = shape_value.and_then(|v| {
            serde_json::from_value::<rai_engine_3d::engine3d::ipc::BoxShapeSnapshot>(v).ok()
        });
        self.is_shape = self.box_shape.is_some();
        self.entity_category = if category3d.is_empty() {
            (!category.is_empty()).then(|| category.clone())
        } else {
            Some(category3d.clone())
        };
        self.current_model_path = meta
            .get("visualModelPath")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                meta.get("path")
                    .and_then(Value::as_str)
                    .filter(|s| !s.starts_with('[') && !s.is_empty())
                    .map(str::to_string)
            });
        self.projectile_config = if is_projectile {
            Some(
                meta.get("projectileConfig")
                    .filter(|v| v.is_object())
                    .map(ProjectileCfg::from_value)
                    .unwrap_or_default(),
            )
        } else {
            None
        };
        self.entity_hardness = meta
            .get("hardness")
            .and_then(Value::as_u64)
            .map(|v| v as u32)
            .or_else(|| {
                meta.get("projectileConfig")
                    .and_then(|c| c.get("hardness"))
                    .and_then(Value::as_u64)
                    .map(|v| v as u32)
            })
            .unwrap_or(0);
        self.interactable = meta
            .get("interactable")
            .filter(|v| v.is_object())
            .map(PropInteractable::from_value);
        self.scripts = meta
            .get("scripts")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .map(|s| PropScript {
                        id: str_field(s, "id"),
                        name: str_field(s, "name"),
                        source: str_field(s, "source"),
                    })
                    .collect()
            })
            .unwrap_or_default();
        // `playing_animation_name` NO se machaca aquí en cada refresh: solo
        // se siembra al cambiar de entidad (bloque inferior) y la verdad la
        // pone el evento `entity_animation_play_state` del motor. Reasignarlo
        // desde el meta en cada cambio de firma perdería el STOP al mover la
        // entidad o al reabrir la modal.
        self.can_have_bone_physics = meta
            .get("canHaveBonePhysics")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.multi_already_merged = meta
            .get("mergedEntityIds")
            .and_then(Value::as_array)
            .map(|v| !v.is_empty())
            .unwrap_or(false);

        if id_changed {
            self.name_draft = name.to_string();
            self.editing_name = false;
            self.copied_until = None;
            self.confirm = None;
            self.convert_blueprint = None;
            self.animation_send = None;
            self.model_picker = None;
            self.active_tab = if self.particle_draft.is_some() {
                PropTab::Particles
            } else {
                PropTab::Transform
            };
            self.tooltip_create_pending = None;
            self.tooltip_delete_pending = None;
            self.playing_animation_id = playing_id_from_meta(&meta);
            if let Some(entity) = selected.as_ref() {
                app.send_engine(serde_json::json!({
                    "cmd": "query_entity_animation_play_state",
                    "entity_id": entity.id,
                }));
            }
            self.hardness_draft = self.entity_hardness.to_string();
            let interaction = self.interactable.clone().unwrap_or_default();
            // El motor es la fuente de verdad: las entidades demo tienen el
            // Interactable solo en el motor, no en el entity_meta del proyecto.
            self.interaction_enabled_draft = selected
                .as_ref()
                .map(|entity| entity.interactable_enabled)
                .unwrap_or(interaction.enabled);
            self.interaction_tooltip_id_draft = selected
                .as_ref()
                .and_then(|entity| entity.tooltip_id.clone())
                .or(interaction.tooltip_id);

            if let Some(cfg) = self.projectile_config.as_ref() {
                self.speed_draft = cfg.speed.to_string();
                self.lifetime_draft = cfg.lifetime_s.to_string();
                self.affected_by_gravity_draft = cfg.affected_by_gravity;
                self.gravity_draft = cfg.gravity_scale.to_string();
                self.align_draft = cfg.align_to_velocity;
                let euler = quat_to_euler_degrees(cfg.model_rotation);
                self.model_rotation_draft = [
                    format!("{:.1}", euler[0]),
                    format!("{:.1}", euler[1]),
                    format!("{:.1}", euler[2]),
                ];
                self.model_rotation_focus_deg = euler;
                self.muzzle_draft = cfg.muzzle_socket.clone();
                self.max_bounces_draft = cfg.max_bounces.to_string();
                self.bounce_loss_draft = cfg.bounce_speed_loss.to_string();
                self.projectile_hardness_draft = cfg.hardness.to_string();
            }
            if let Some(entity) = self.entity.as_ref() {
                self.pos_draft = entity.position.map(|v| format!("{v:.2}"));
                self.scl_draft = entity.scale.map(|v| format!("{v:.3}"));
                // En 3D el renderer muestra ángulos de Euler derivados del quaternion.
                let [x, y, z, w] = entity.rotation;
                let e = quat_to_euler_degrees([x, y, z, w]);
                self.rot_draft = [
                    format!("{:.1}", e[0]),
                    format!("{:.1}", e[1]),
                    format!("{:.1}", e[2]),
                    format!("{w:.2}"),
                ];
                self.rot_focus_deg = e;
            }
        }
    }
}

fn str_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn is_projectile_name(name: &str) -> bool {
    let trimmed = name.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("projectile") {
        return false;
    }
    let rest = &lower["projectile".len()..];
    rest.is_empty() || (rest.starts_with('_') && rest[1..].chars().all(|c| c.is_ascii_digit()))
}

fn animations_from(meta: &Value, models: &[AssetEntry]) -> Vec<PropAnimation> {
    let retarget_entries = crate::editor::retarget::entries(meta);
    let mut animations: Vec<PropAnimation> = meta
        .get("animations")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .map(|a| PropAnimation {
                    id: str_field(a, "id"),
                    name: str_field(a, "name"),
                    loop_: a
                        .get("loop")
                        .or_else(|| a.get("loop_"))
                        .and_then(Value::as_bool)
                        .unwrap_or(true),
                    embedded_in_model: a
                        .get("embedded_in_model")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    frame_count: a
                        .get("frames")
                        .and_then(Value::as_array)
                        .map(|f| f.len())
                        .unwrap_or(0),
                    root_motion: a
                        .get("root_motion")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    retarget_pending: a
                        .get("retarget_pending")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    ..Default::default()
                })
                .collect()
        })
        .unwrap_or_default();
    // Keep saved retarget rows visible even if the engine has not emitted
    // them yet (loading/fallback warm-up).
    for entry in &retarget_entries {
        if !animations.iter().any(|anim| anim.id == entry.clip_id) {
            animations.push(PropAnimation {
                id: entry.clip_id.clone(),
                name: entry.name.clone(),
                loop_: true,
                embedded_in_model: true,
                retarget_pending: true,
                ..Default::default()
            });
        }
    }
    for anim in &mut animations {
        let Some(entry) = retarget_entries
            .iter()
            .find(|entry| entry.clip_id == anim.id)
        else {
            continue;
        };
        anim.retarget_source_model_id = Some(entry.source_model_id.clone());
        anim.retarget_source_name =
            crate::editor::retarget::source_display_name(models, &entry.source_model_id);
        anim.retarget_source_missing =
            crate::editor::retarget::source_is_missing(models, &entry.source_model_id);
    }
    animations
}

/// Animación en preview según el meta guardado (semilla al cambiar de
/// entidad; la respuesta del motor vía `entity_animation_play_state` manda).
/// Vacío o ausente = sin stop.
fn playing_id_from_meta(meta: &Value) -> Option<String> {
    meta.get("playingAnimationId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// YXZ -> grados, en orden [pitch (X), yaw (Y), roll (Z)] como espera el panel.
pub(crate) fn quat_to_euler_degrees(q: [f32; 4]) -> [f32; 3] {
    let (yaw, pitch, roll) = glam::Quat::from_array(q).to_euler(glam::EulerRot::YXZ);
    [pitch.to_degrees(), yaw.to_degrees(), roll.to_degrees()]
}

/// `[pitch (X), yaw (Y), roll (Z)]` en grados, el mismo orden que el panel.
pub(crate) fn euler_degrees_to_quat([pitch, yaw, roll]: [f32; 3]) -> [f32; 4] {
    glam::Quat::from_euler(
        glam::EulerRot::YXZ,
        yaw.to_radians(),
        pitch.to_radians(),
        roll.to_radians(),
    )
    .normalize()
    .to_array()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn animation_clip_display_name_keeps_the_unique_segment() {
        assert_eq!(
            animation_clip_display_name(
                "RaptorArmature|RaptorArmature|RaptorArmature|Raptor_SniffGround_Anim|RaptorArmature"
            ),
            "Raptor_SniffGround_Anim"
        );
        assert_eq!(animation_clip_display_name("Walk"), "Walk");
        assert_eq!(animation_clip_display_name("Armature|Idle"), "Idle");
    }

    #[test]
    fn projectile_name_matches_expected_pattern() {
        assert!(is_projectile_name("Projectile"));
        assert!(is_projectile_name(" projectile_12 "));
        assert!(!is_projectile_name("ProjectileX"));
        assert!(!is_projectile_name("Fireball"));
    }

    #[test]
    fn identity_quaternion_has_zero_euler() {
        let [x, y, z] = quat_to_euler_degrees([0.0, 0.0, 0.0, 1.0]);
        assert!(x.abs() < 1e-4 && y.abs() < 1e-4 && z.abs() < 1e-4);
    }

    #[test]
    fn quat_a_euler_ida_y_vuelta_respeta_yxz() {
        let yaw = 40.0_f32.to_radians();
        let pitch = (-25.0_f32).to_radians();
        let roll = 15.0_f32.to_radians();
        let q = glam::Quat::from_euler(glam::EulerRot::YXZ, yaw, pitch, roll);
        let e = quat_to_euler_degrees(q.to_array());
        for (got, want) in e.iter().zip([-25.0, 40.0, 15.0]) {
            assert!((got - want).abs() < 1e-3, "esperado {want}, obtenido {got}");
        }
    }

    #[test]
    fn los_campos_del_panel_coinciden_con_play_character() {
        let q = glam::Quat::from_euler(
            glam::EulerRot::YXZ,
            40.0_f32.to_radians(),
            (-25.0_f32).to_radians(),
            15.0_f32.to_radians(),
        );
        let (yaw, pitch, roll) = q.to_euler(glam::EulerRot::YXZ);
        assert_eq!(
            quat_to_euler_degrees(q.to_array()),
            [pitch.to_degrees(), yaw.to_degrees(), roll.to_degrees()]
        );
    }

    #[test]
    fn playing_id_from_meta_empty_or_absent_means_no_stop() {
        assert_eq!(playing_id_from_meta(&json!({})), None);
        assert_eq!(
            playing_id_from_meta(&json!({ "playingAnimationId": "" })),
            None
        );
        assert_eq!(
            playing_id_from_meta(&json!({ "playingAnimationId": "Walk" })),
            Some("Walk".to_string())
        );
        assert_eq!(
            playing_id_from_meta(&json!({ "playingAnimationId": 7 })),
            None
        );
    }

    #[test]
    fn lock_proportions_defaults_to_locked() {
        // Candado cerrado por defecto: el primer `Default` ya bloquea la
        // proporción, sin depender del sitio de construcción.
        assert!(EntityPropertiesState::default().lock_proportions);
    }

    #[test]
    fn projectile_config_uses_defaults_for_missing_fields() {
        let cfg = ProjectileCfg::from_value(&json!({ "speed": 30.0, "max_bounces": 5 }));
        assert_eq!(cfg.speed, 30.0);
        assert_eq!(cfg.max_bounces, 5);
        assert_eq!(cfg.lifetime_s, 3.0);
        assert_eq!(cfg.muzzle_socket, "");
        assert_eq!(cfg.model_rotation, [0.0, 0.0, 0.0, 1.0]);
        assert!(cfg.align_to_velocity);
    }

    #[test]
    fn projectile_model_rotation_parses_and_roundtrips_degrees() {
        let cfg = ProjectileCfg::from_value(&json!({
            "model_rotation": [0.0, 1.0, 0.0, 0.0]
        }));
        assert_eq!(cfg.model_rotation, [0.0, 1.0, 0.0, 0.0]);
        assert_eq!(quat_to_euler_degrees(cfg.model_rotation), [0.0, 180.0, 0.0]);
        for degrees in [[0.0, 0.0, 0.0], [-25.0, 40.0, 15.0], [30.0, -40.0, 20.0]] {
            let q = euler_degrees_to_quat(degrees);
            let back = quat_to_euler_degrees(q);
            assert!(
                back.iter()
                    .zip(degrees)
                    .all(|(got, want)| (got - want).abs() < 1e-3),
                "{degrees:?} -> {back:?}"
            );
        }
    }

    fn character_model(id: &str, name: &str) -> AssetEntry {
        AssetEntry {
            id: None,
            name: name.to_string(),
            path: format!("C:/models/{name}.glb"),
            model_id: Some(id.to_string()),
            asset: None,
            category: Some("character".to_string()),
            state: Some("ready".to_string()),
            scene_id: None,
        }
    }

    #[test]
    fn animations_from_keeps_saved_retarget_rows_and_marks_origin() {
        let models = vec![character_model("model_hero", "Hero")];
        let meta = json!({
            "retarget_clips": [
                { "clip_id": "Wave", "name": "Wave", "source_model_id": "model_hero" },
                { "clip_id": "Lost", "name": "Lost", "source_model_id": "model_missing" }
            ],
            "animations": [
                { "id": "Idle", "name": "Idle", "embedded_in_model": true, "frames": [] }
            ]
        });
        let animations = animations_from(&meta, &models);
        assert_eq!(animations.len(), 3);
        let idle = &animations[0];
        assert!(!idle.is_retargeted());
        let wave = animations
            .iter()
            .find(|anim| anim.name == "Wave")
            .expect("fila retargeteada");
        assert!(wave.is_retargeted());
        assert_eq!(wave.retarget_source_name.as_deref(), Some("Hero"));
        assert!(!wave.retarget_source_missing);
        assert!(wave.retarget_pending);
        let lost = animations
            .iter()
            .find(|anim| anim.name == "Lost")
            .expect("fila retarget con fuente ausente");
        assert!(lost.retarget_source_missing);
        assert_eq!(
            lost.retarget_source_model_id.as_deref(),
            Some("model_missing")
        );
    }

    #[test]
    fn retargeted_clips_are_not_offered_for_sending() {
        let own = PropAnimation {
            embedded_in_model: true,
            ..Default::default()
        };
        assert!(own.can_send(true, true));
        let received = PropAnimation {
            embedded_in_model: true,
            retarget_source_model_id: Some("model_hero".to_string()),
            ..Default::default()
        };
        assert!(received.is_retargeted());
        assert!(!received.can_send(true, true));
        assert!(!own.can_send(false, true));
        assert!(!own.can_send(true, false));
    }
}
