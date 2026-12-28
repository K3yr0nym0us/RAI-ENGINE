use serde_json::{Value, json};

/// Contexto del grafo, equivalente a `VisualGraphContext`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GraphContext {
    Scene,
    Entity,
}

impl GraphContext {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Scene => "scene",
            Self::Entity => "entity",
        }
    }
}

/// Los 15 tipos de nodo del MVP, con su identificador serializado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NodeKind {
    SceneBegin,
    Tick,
    EntityStart,
    EntityUpdate,
    Sequence,
    If,
    ForRepeat,
    ForEachEntity,
    Log,
    PlayAnimation,
    SetScale,
    MoveTo,
    Translate,
    SetReflectionTier,
    SetCameraFilter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NodeCategory {
    Event,
    Flow,
    Action,
}

impl NodeKind {
    pub(crate) const ALL: [Self; 15] = [
        Self::SceneBegin,
        Self::Tick,
        Self::EntityStart,
        Self::EntityUpdate,
        Self::Sequence,
        Self::If,
        Self::ForRepeat,
        Self::ForEachEntity,
        Self::Log,
        Self::PlayAnimation,
        Self::SetScale,
        Self::MoveTo,
        Self::Translate,
        Self::SetReflectionTier,
        Self::SetCameraFilter,
    ];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::SceneBegin => "event.scene_begin",
            Self::Tick => "event.tick",
            Self::EntityStart => "event.entity_start",
            Self::EntityUpdate => "event.entity_update",
            Self::Sequence => "flow.sequence",
            Self::If => "flow.if",
            Self::ForRepeat => "flow.for_repeat",
            Self::ForEachEntity => "flow.for_each_entity",
            Self::Log => "action.log",
            Self::PlayAnimation => "action.play_animation",
            Self::SetScale => "action.set_scale",
            Self::MoveTo => "action.move_to",
            Self::Translate => "action.translate",
            Self::SetReflectionTier => "action.set_reflection_tier",
            Self::SetCameraFilter => "action.set_camera_filter",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == value)
    }

    /// Etiqueta bilingüe.
    pub(crate) fn label(self, locale: crate::editor::cli::Locale) -> &'static str {
        let en = match self {
            Self::SceneBegin => "Scene start",
            Self::Tick => "Each frame",
            Self::EntityStart => "On start",
            Self::EntityUpdate => "Each frame",
            Self::Sequence => "Sequence",
            Self::If => "Branch (if)",
            Self::ForRepeat => "Repeat N times",
            Self::ForEachEntity => "For each entity",
            Self::Log => "Print",
            Self::PlayAnimation => "Play animation",
            Self::SetScale => "Set scale",
            Self::MoveTo => "Teleport to",
            Self::Translate => "Translate",
            Self::SetReflectionTier => "Set reflection tier",
            Self::SetCameraFilter => "Set camera filter",
        };
        crate::editor::i18n::tr(locale, en)
    }

    pub(crate) fn category(self) -> NodeCategory {
        match self {
            Self::SceneBegin | Self::Tick | Self::EntityStart | Self::EntityUpdate => {
                NodeCategory::Event
            }
            Self::Sequence | Self::If | Self::ForRepeat | Self::ForEachEntity => NodeCategory::Flow,
            _ => NodeCategory::Action,
        }
    }

    pub(crate) fn available_in(self, context: GraphContext) -> bool {
        match self {
            Self::SceneBegin
            | Self::Tick
            | Self::ForEachEntity
            | Self::SetReflectionTier
            | Self::SetCameraFilter => context == GraphContext::Scene,
            Self::EntityStart
            | Self::EntityUpdate
            | Self::SetScale
            | Self::MoveTo
            | Self::Translate => context == GraphContext::Entity,
            _ => true,
        }
    }

    pub(crate) fn is_event(self) -> bool {
        self.category() == NodeCategory::Event
    }

    /// Datos con los que se crea el nodo (`defaultData`).
    pub(crate) fn default_data(self) -> NodeData {
        let mut data = NodeData::default();
        match self {
            Self::If => data.expression = "true".into(),
            Self::ForRepeat => data.count = 3,
            Self::Log => data.message = "Hello from logic".into(),
            Self::PlayAnimation => {
                data.entity_id = 0;
                data.animation_id.clear();
            }
            Self::SetScale => {
                data.scale_x = "1.0".into();
                data.scale_y = "1.0".into();
            }
            Self::MoveTo => {
                data.x = "entity.x".into();
                data.y = "entity.y".into();
            }
            Self::Translate => {
                data.dx = "0.0".into();
                data.dy = "0.0".into();
            }
            Self::SetReflectionTier => data.tier = "off".into(),
            Self::SetCameraFilter => {
                data.filter_name = "pixelated".into();
                data.filter_enabled = true;
            }
            _ => {}
        }
        data
    }
}

/// Campos editables de un nodo (espejo de `VisualScriptNodeData`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NodeData {
    pub(crate) message: String,
    pub(crate) expression: String,
    pub(crate) count: u64,
    pub(crate) entity_ids: Vec<u64>,
    pub(crate) entity_id: u64,
    pub(crate) animation_id: String,
    pub(crate) scale_x: String,
    pub(crate) scale_y: String,
    pub(crate) x: String,
    pub(crate) y: String,
    pub(crate) dx: String,
    pub(crate) dy: String,
    pub(crate) tier: String,
    /// Nombre del filtro de c├ímara (`action.set_camera_filter`).
    pub(crate) filter_name: String,
    pub(crate) filter_enabled: bool,
}

impl Default for NodeData {
    fn default() -> Self {
        Self {
            message: String::new(),
            expression: String::new(),
            count: 1,
            entity_ids: Vec::new(),
            entity_id: 0,
            animation_id: String::new(),
            scale_x: String::new(),
            scale_y: String::new(),
            x: String::new(),
            y: String::new(),
            dx: String::new(),
            dy: String::new(),
            tier: String::new(),
            filter_name: String::new(),
            filter_enabled: false,
        }
    }
}

impl NodeData {
    /// Serialización canónica: solo los campos presentes en `defaultData`.
    pub(crate) fn to_value(&self, kind: NodeKind) -> Value {
        match kind {
            NodeKind::If => json!({ "expression": self.expression }),
            NodeKind::ForRepeat => json!({ "count": self.count }),
            NodeKind::ForEachEntity => json!({
                "entityIds": self.entity_ids.iter().map(|id| json!(id)).collect::<Vec<_>>()
            }),
            NodeKind::Log => json!({ "message": self.message }),
            NodeKind::PlayAnimation => json!({
                "entityId": self.entity_id,
                "animationId": self.animation_id,
            }),
            NodeKind::SetScale => json!({ "scaleX": self.scale_x, "scaleY": self.scale_y }),
            NodeKind::MoveTo => json!({ "x": self.x, "y": self.y }),
            NodeKind::Translate => json!({ "dx": self.dx, "dy": self.dy }),
            NodeKind::SetReflectionTier => json!({ "tier": self.tier }),
            NodeKind::SetCameraFilter => json!({
                "filterName": self.filter_name,
                "filterEnabled": self.filter_enabled,
            }),
            _ => json!({}),
        }
    }

    pub(crate) fn from_value(kind: NodeKind, data: Option<&Value>) -> Self {
        let mut out = kind.default_data();
        let Some(data) = data else {
            return out;
        };
        let str_field = |key: &str| -> Option<String> {
            data.get(key).and_then(Value::as_str).map(str::to_string)
        };
        let u64_field = |key: &str| -> Option<u64> { data.get(key).and_then(Value::as_u64) };
        match kind {
            NodeKind::If => {
                if let Some(value) = str_field("expression") {
                    out.expression = value;
                }
            }
            NodeKind::ForRepeat => {
                if let Some(value) = u64_field("count") {
                    out.count = value;
                } else if let Some(value) = data.get("count").and_then(Value::as_i64) {
                    out.count = value.max(0) as u64;
                }
            }
            NodeKind::ForEachEntity => {
                if let Some(ids) = data.get("entityIds").and_then(Value::as_array) {
                    out.entity_ids = ids.iter().filter_map(Value::as_u64).collect();
                }
            }
            NodeKind::Log => {
                if let Some(value) = str_field("message") {
                    out.message = value;
                }
            }
            NodeKind::PlayAnimation => {
                if let Some(value) = u64_field("entityId") {
                    out.entity_id = value;
                }
                if let Some(value) = str_field("animationId") {
                    out.animation_id = value;
                }
            }
            NodeKind::SetScale => {
                if let Some(value) = str_field("scaleX") {
                    out.scale_x = value;
                }
                if let Some(value) = str_field("scaleY") {
                    out.scale_y = value;
                }
            }
            NodeKind::MoveTo => {
                if let Some(value) = str_field("x") {
                    out.x = value;
                }
                if let Some(value) = str_field("y") {
                    out.y = value;
                }
            }
            NodeKind::Translate => {
                if let Some(value) = str_field("dx") {
                    out.dx = value;
                }
                if let Some(value) = str_field("dy") {
                    out.dy = value;
                }
            }
            NodeKind::SetReflectionTier => {
                if let Some(value) = str_field("tier") {
                    out.tier = value;
                }
            }
            NodeKind::SetCameraFilter => {
                if let Some(value) = str_field("filterName") {
                    out.filter_name = value;
                }
                if let Some(value) = data.get("filterEnabled").and_then(Value::as_bool) {
                    out.filter_enabled = value;
                }
            }
            _ => {}
        }
        out
    }
}

/// Nodo dentro de `Snarl`. El `uid` es el id canónico del documento.
#[derive(Debug, Clone)]
pub(crate) struct VisualNode {
    pub(crate) uid: String,
    pub(crate) kind: NodeKind,
    pub(crate) data: NodeData,
}

impl VisualNode {
    pub(crate) fn new(kind: NodeKind, uid: String, data: NodeData) -> Self {
        Self { uid, kind, data }
    }
}

/// Handle l├│gico de un pin; el orden del vec determina el ├¡ndice en snarl.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pin {
    ExecIn,
    Exec,
    Then0,
    Then1,
    ThenTrue,
    ThenFalse,
    LoopBody,
}

impl Pin {
    pub(crate) fn handle(self) -> &'static str {
        match self {
            Self::ExecIn => "exec_in",
            Self::Exec => "exec",
            Self::Then0 => "then_0",
            Self::Then1 => "then_1",
            Self::ThenTrue => "then_true",
            Self::ThenFalse => "then_false",
            Self::LoopBody => "loop_body",
        }
    }

    /// Color del pin.
    pub(crate) fn color(self) -> egui::Color32 {
        use egui::Color32;
        match self {
            Self::ThenTrue => Color32::from_rgb(0x20, 0xc9, 0x97),
            Self::ThenFalse => Color32::from_rgb(0xdc, 0x35, 0x45),
            Self::LoopBody => Color32::from_rgb(0xff, 0xc1, 0x07),
            _ => Color32::from_rgb(0xad, 0xb5, 0xbd),
        }
    }

    pub(crate) fn tooltip(self, locale: crate::editor::cli::Locale) -> &'static str {
        let en = match self {
            Self::ExecIn => "Execution input",
            Self::Exec => "Execution output",
            Self::Then0 => "Then 0",
            Self::Then1 => "Then 1",
            Self::ThenTrue => "Then true",
            Self::ThenFalse => "Then false",
            Self::LoopBody => "Loop body",
        };
        crate::editor::i18n::tr(locale, en)
    }
}

/// Entradas y salidas de cada nodo, en orden.
pub(crate) fn pin_layout(kind: NodeKind) -> (Vec<Pin>, Vec<Pin>) {
    let inputs = if kind.is_event() {
        Vec::new()
    } else {
        vec![Pin::ExecIn]
    };
    let outputs = match kind {
        NodeKind::Sequence => vec![Pin::Then0, Pin::Then1, Pin::Exec],
        NodeKind::If => vec![Pin::ThenTrue, Pin::ThenFalse, Pin::Exec],
        NodeKind::ForRepeat | NodeKind::ForEachEntity => vec![Pin::LoopBody, Pin::Exec],
        _ => vec![Pin::Exec],
    };
    (inputs, outputs)
}

/// Texto del cuerpo del nodo.
pub(crate) fn node_summary(
    node: &VisualNode,
    locale: crate::editor::cli::Locale,
    entities: &[super::SceneEntity],
    owner: u64,
) -> String {
    let d = &node.data;
    let tr = |en: &'static str| crate::editor::i18n::tr(locale, en);
    match node.kind {
        NodeKind::Log => d.message.clone(),
        NodeKind::PlayAnimation => {
            let prefix = if d.entity_id > 0 {
                format!("{} ┬À ", d.entity_id)
            } else {
                String::new()
            };
            format!(
                "{}{}",
                prefix,
                if d.animation_id.is_empty() {
                    tr("Select animation").to_string()
                } else {
                    let entity_id = if d.entity_id == 0 { owner } else { d.entity_id };
                    super::animation_name(entities, entity_id, &d.animation_id)
                        .unwrap_or(&d.animation_id)
                        .to_string()
                }
            )
        }
        NodeKind::SetScale => format!("{}, {}", d.scale_x, d.scale_y),
        NodeKind::MoveTo => format!("{}, {}", d.x, d.y),
        NodeKind::Translate => format!("╬ö {}, {}", d.dx, d.dy),
        NodeKind::SetCameraFilter => format!(
            "{} ┬À {}",
            d.filter_name,
            if d.filter_enabled {
                tr("On")
            } else {
                tr("Off")
            }
        ),
        NodeKind::Sequence => tr("Then 0 ÔåÆ Then 1").to_string(),
        NodeKind::If => {
            if d.expression.is_empty() {
                "true".to_string()
            } else {
                d.expression.clone()
            }
        }
        NodeKind::ForRepeat => format!("{}: {}", tr("Count"), d.count),
        NodeKind::ForEachEntity => {
            if d.entity_ids.is_empty() {
                tr("All scene entities").to_string()
            } else {
                format!("{} {}", d.entity_ids.len(), tr("entities"))
            }
        }
        kind if kind.is_event() => tr("Event").to_string(),
        _ => String::new(),
    }
}
