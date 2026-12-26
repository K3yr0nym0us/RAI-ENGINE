use super::super::*;

/// Entidad seleccionada en el viewport 3D (la mantiene el motor).
#[derive(Debug, Clone, PartialEq)]
pub struct SelectedEntity {
    pub id: u64,
    pub name: String,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub physics_enabled: bool,
    pub physics_type: String,
    /// Categoría real de la entidad en el motor (la usa la conversión a
    /// blueprint para respetar su pestaña original).
    pub entity_category: Option<String>,
    /// Tipo de entidad en el motor (`character`, `scenario`, `model`, …).
    pub entity_kind: Option<String>,
    /// Ruta del modelo de la entidad (la conversión a blueprint la necesita
    /// cuando todavía no hay meta guardado).
    pub model_path: Option<String>,
    /// Blueprint del que nace la entidad (instancias de construcción rápida).
    pub blueprint_id: Option<String>,
    /// Tooltip con nombre asignado a la entidad (para el select de propiedades).
    pub tooltip_id: Option<String>,
    /// Si la entidad está marcada como interactuable en el motor.
    pub interactable_enabled: bool,
    /// Definición de la figura (solo entidades de la herramienta Figuras).
    pub box_shape: Option<Value>,
    /// Comportamiento de NPC que guarda el motor.
    pub npc_ai: Option<Value>,
    pub is_npc: bool,
}

impl SelectedEntity {
    pub(super) fn from_event(event: &Value) -> Option<Self> {
        Some(Self {
            box_shape: event.get("box_shape").filter(|v| v.is_object()).cloned(),
            npc_ai: event.get("npc_ai").filter(|v| v.is_object()).cloned(),
            is_npc: event
                .get("is_npc")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            id: event.get("id")?.as_u64()?,
            name: event
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            position: array3(event.get("position")?)?,
            rotation: array4(event.get("rotation")?)?,
            scale: array3(event.get("scale")?)?,
            physics_enabled: event
                .get("physics_enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            physics_type: event
                .get("physics_type")
                .and_then(Value::as_str)
                .unwrap_or("static")
                .to_string(),
            entity_category: event
                .get("entity_category")
                .and_then(Value::as_str)
                .map(str::to_string),
            entity_kind: event
                .get("entity_kind")
                .and_then(Value::as_str)
                .map(str::to_string),
            model_path: event
                .get("model_path")
                .and_then(Value::as_str)
                .map(str::to_string),
            blueprint_id: event
                .get("blueprint_id")
                .and_then(Value::as_str)
                .map(str::to_string),
            tooltip_id: event
                .get("tooltip_id")
                .and_then(Value::as_str)
                .map(str::to_string),
            interactable_enabled: event
                .get("interactable_enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }
}

/// Vista del jugador/cámara 3D confirmada por el motor (`play_character_view_changed`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayView {
    pub player_id: Option<u64>,
    pub eye: [f32; 3],
    pub yaw: f32,
    pub fov_y: f32,
    pub frustum_distance: f32,
    pub camera_clip_radius: f32,
    pub camera_filters: rai_engine_core::camera_filters::CameraFilters,
}

impl PlayView {
    pub(super) fn from_event(event: &Value) -> Option<Self> {
        let eye = array3(event.get("camera_eye_position")?)?;
        let player_id = event.get("player_id").and_then(Value::as_u64);
        Some(Self {
            player_id,
            eye,
            yaw: event
                .get("fps_camera_yaw")
                .and_then(Value::as_f64)
                .unwrap_or_default() as f32,
            fov_y: event
                .get("fov_y")
                .and_then(Value::as_f64)
                .unwrap_or_default() as f32,
            frustum_distance: event
                .get("frustum_distance")
                .and_then(Value::as_f64)
                .unwrap_or_default() as f32,
            camera_clip_radius: event
                .get("camera_clip_radius")
                .and_then(Value::as_f64)
                .unwrap_or(rai_engine_3d::PLAY_CHARACTER_CAMERA_CLIP_RADIUS as f64)
                as f32,
            camera_filters: event
                .get("camera_filters")
                .and_then(|value| serde_json::from_value(value.clone()).ok())
                .unwrap_or_default(),
        })
    }
}

/// Métricas de rendimiento que emite el motor (`debug_metrics`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DebugMetrics {
    pub fps: f32,
    pub frame_time_ms: f32,
    pub draw_calls: u64,
    pub physics_bodies: u64,
    pub cpu_percent: Option<f32>,
    pub gpu_percent: Option<f32>,
    /// B9 — contadores del agua celular 3D (0 sin agua activa; solo 3D).
    pub water_cells: u64,
    pub water_steps: u64,
    pub water_mesh_vertices: u64,
    pub water_mesh_indices: u64,
}

impl DebugMetrics {
    pub fn from_event(event: &Value) -> Self {
        Self {
            fps: number_field(event, "fps").unwrap_or(0.0) as f32,
            frame_time_ms: number_field(event, "frame_time_ms").unwrap_or(0.0) as f32,
            draw_calls: event.get("draw_calls").and_then(Value::as_u64).unwrap_or(0),
            physics_bodies: event
                .get("physics_bodies")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            cpu_percent: event
                .get("cpu_percent")
                .and_then(Value::as_f64)
                .map(|value| value as f32),
            gpu_percent: event
                .get("gpu_percent")
                .and_then(Value::as_f64)
                .map(|value| value as f32),
            // El agua llega por `live_frame_metrics` cada frame; el evento 1 Hz
            // no la emite, así que sin claves se queda a 0 (sin fila en el overlay).
            water_cells: event
                .get("water_cells")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            water_steps: event
                .get("water_steps")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            water_mesh_vertices: event
                .get("water_mesh_vertices")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            water_mesh_indices: event
                .get("water_mesh_indices")
                .and_then(Value::as_u64)
                .unwrap_or(0),
        }
    }
}

/// Resumen de los bindings de control del jugador (lectura).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ControlSummary {
    pub player_name: Option<String>,
    pub keyboard: Vec<String>,
    pub gamepad: Vec<String>,
}

fn array3(value: &Value) -> Option<[f32; 3]> {
    let array = value.as_array()?;
    Some([
        array.first()?.as_f64()? as f32,
        array.get(1)?.as_f64()? as f32,
        array.get(2)?.as_f64()? as f32,
    ])
}

fn array4(value: &Value) -> Option<[f32; 4]> {
    let array = value.as_array()?;
    Some([
        array.first()?.as_f64()? as f32,
        array.get(1)?.as_f64()? as f32,
        array.get(2)?.as_f64()? as f32,
        array.get(3)?.as_f64()? as f32,
    ])
}

fn number_field(event: &Value, key: &str) -> Option<f64> {
    event.get(key).and_then(Value::as_f64)
}

pub(super) fn control_summary(player: &Value, is_3d: bool) -> Option<ControlSummary> {
    let bindings = player
        .get("controls")
        .or_else(|| player.get("control_bindings"));
    let keys = |key: &str| {
        bindings
            .and_then(|bindings| bindings.get(key))
            .and_then(Value::as_object)
            .map(|map| map.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default()
    };
    // Same source of truth as the runtime: with no scripted bindings saved,
    // the 3D play controller applies its built-in hardware defaults, so the
    // accordion lists those effective keys instead of the empty saved
    // bindings. Any custom scripted binding wins wholesale. 2D has no
    // engine defaults and always lists only the saved bindings.
    let scripted =
        bindings.is_some_and(crate::editor::control_bindings::value_has_scripted_bindings);
    let keyboard = if is_3d && !scripted {
        rai_engine_core::editor_defaults::controls::DEFAULT_PLAY_CHARACTER_KEYBOARD_KEYS
            .iter()
            .map(|key| key.to_string())
            .collect()
    } else {
        keys("keyboard_mouse")
    };
    Some(ControlSummary {
        player_name: player
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_string),
        keyboard,
        gamepad: keys("gamepad"),
    })
}

/// Tipo de elemento HUD desde el `element_kind` de los eventos del motor
/// (clic derecho y cambio de selección comparten el mismo vocabulario).
pub(super) fn hud_element_kind(
    kind: Option<&str>,
) -> Option<crate::editor::hud_editor::HudElementKind> {
    match kind {
        Some("text") => Some(crate::editor::hud_editor::HudElementKind::Text),
        Some("button") => Some(crate::editor::hud_editor::HudElementKind::Button),
        Some("image") => Some(crate::editor::hud_editor::HudElementKind::Image),
        Some("object") => Some(crate::editor::hud_editor::HudElementKind::Object),
        Some("text_input") => Some(crate::editor::hud_editor::HudElementKind::TextInput),
        Some("range") => Some(crate::editor::hud_editor::HudElementKind::Range),
        Some("select") => Some(crate::editor::hud_editor::HudElementKind::Select),
        Some("radio") => Some(crate::editor::hud_editor::HudElementKind::Radio),
        Some("life_bar") => Some(crate::editor::hud_editor::HudElementKind::LifeBar),
        _ => None,
    }
}

/// Texto del hint flotante sobre el viewport mientras se coloca una entidad.
pub(super) fn placement_hint_text(locale: crate::editor::cli::Locale) -> &'static str {
    crate::editor::i18n::tr(
        locale,
        "Move the cursor over the world and click to place the entity",
    )
}

/// Pantalla HUD activa a poblar en la caché al cargar el proyecto, si
/// procede: sin play en curso y sin una edición HUD ya abierta (en ese
/// caso `begin_edit` ya pidió la lista y el probe la cerraría).
pub(super) fn hud_probe_screen_id(
    ui_screens: &crate::editor::ui_screens::UiScreenLists,
    hud_editor: &crate::editor::hud_editor::HudEditorState,
    preview_playing: bool,
) -> Option<String> {
    if preview_playing || hud_editor.engine_edit_active {
        return None;
    }
    ui_screens
        .player
        .iter()
        .find(|screen| screen.active)
        .map(|screen| screen.id.clone())
}

/// Asignación de `playing_animation_name` desde un evento de estado del
/// motor: `Some(valor)` solo si el evento es de la entidad del inspector
/// (`None` = no tocar el estado, p. ej. otra entidad).
pub(super) fn play_state_assignment(
    event_entity_id: u64,
    props_entity_id: Option<u64>,
    playing: bool,
    name: Option<&str>,
) -> Option<Option<String>> {
    if props_entity_id != Some(event_entity_id) {
        return None;
    }
    Some(if playing {
        name.filter(|n| !n.is_empty()).map(str::to_string)
    } else {
        None
    })
}
