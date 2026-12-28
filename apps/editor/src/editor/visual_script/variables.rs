use std::collections::BTreeMap;

use serde_json::Value;

use super::model::GraphContext;

// Panel de variables.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub(crate) struct VariableItem {
    pub(crate) label: String,
    pub(crate) snippet: String,
    pub(crate) detail: String,
    /// Si se pulsa, copia este texto en el portapapeles.
    pub(crate) copy: Option<String>,
    /// `(entidad, id de animación)`: al copiar una animación se rellena el
    /// nodo Play animation seleccionado.
    pub(crate) animation: Option<(u64, String)>,
}

impl VariableItem {
    fn new(label: impl Into<String>, snippet: impl Into<String>) -> Self {
        let snippet = snippet.into();
        Self {
            label: label.into(),
            copy: Some(snippet.clone()),
            snippet,
            detail: String::new(),
            animation: None,
        }
    }

    fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }
}

#[derive(Debug, Clone)]
pub(crate) struct VariableGroup {
    pub(crate) key: String,
    pub(crate) label: String,
    pub(crate) items: Vec<VariableItem>,
    pub(crate) nested: Vec<VariableGroup>,
    pub(crate) copy_id: Option<u64>,
}

impl VariableGroup {
    fn new(key: impl Into<String>, label: impl Into<String>, items: Vec<VariableItem>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            items,
            nested: Vec::new(),
            copy_id: None,
        }
    }
}

/// Animation of an entity: scripts reference `id`, `name` is display-only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AnimationRef {
    pub(crate) id: String,
    pub(crate) name: String,
}

/// Entidad de escena ya resuelta (categoría + animaciones).
#[derive(Debug, Clone)]
pub(crate) struct SceneEntity {
    pub(crate) id: u64,
    pub(crate) name: String,
    pub(crate) category: String,
    pub(crate) blueprint_id: String,
    pub(crate) animations: Vec<AnimationRef>,
}

/// Extrae las entidades de escena del último snapshot.
pub(crate) fn scene_entities(app: &crate::editor::app::EditorApp) -> Vec<SceneEntity> {
    let mut out = Vec::new();
    // En contexto entidad no hay `scene_id`: se usan las entidades de la
    // escena activa.
    let wanted_scene = app
        .visual_script
        .scene_id
        .or(app.project_state.active_scene_id);
    for scene in &app.project_state.scenes {
        if wanted_scene.is_some_and(|id| scene.get("id").and_then(Value::as_u64) == Some(id)) {
            if let Some(entities) = scene.get("entities").and_then(Value::as_array) {
                for entity in entities {
                    out.push(entity_from_value(entity, app));
                }
            }
            if let Some(player) = scene.get("player")
                && !player.is_null()
            {
                out.push(entity_from_value(player, app));
            }
            break;
        }
    }
    // El snapshot puede no traer `entities` en escenas inactivas:
    // completar con los metadatos vivos del motor.
    if out.is_empty() {
        for (key, meta) in &app.project_state.entity_meta {
            let Ok(id) = key.parse::<u64>() else {
                continue;
            };
            out.push(entity_from_meta(id, meta));
        }
    }
    out
}

fn entity_from_value(value: &Value, app: &crate::editor::app::EditorApp) -> SceneEntity {
    let id = value.get("id").and_then(Value::as_u64).unwrap_or(0);
    let meta = app.project_state.entity_meta_for(id);
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            meta.and_then(|m| m.get("name"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| format!("Entity {id}"));
    let category = value
        .get("category")
        .and_then(Value::as_str)
        .or_else(|| {
            meta.and_then(|m| m.get("entity3dCategory"))
                .and_then(Value::as_str)
        })
        .unwrap_or("object")
        .to_string();
    let blueprint_id = value
        .get("blueprint_id")
        .and_then(Value::as_str)
        .or_else(|| {
            meta.and_then(|m| m.get("blueprintId"))
                .and_then(Value::as_str)
        })
        .unwrap_or_default()
        .to_string();
    let animations = value
        .get("animations")
        .and_then(animation_refs)
        .or_else(|| {
            meta.and_then(|m| m.get("animations"))
                .and_then(animation_refs)
        })
        .unwrap_or_default();
    SceneEntity {
        id,
        name,
        category,
        blueprint_id,
        animations,
    }
}

fn entity_from_meta(id: u64, meta: &Value) -> SceneEntity {
    SceneEntity {
        id,
        name: meta
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Entity")
            .to_string(),
        category: meta
            .get("entity3dCategory")
            .and_then(Value::as_str)
            .unwrap_or("object")
            .to_string(),
        blueprint_id: meta
            .get("blueprintId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        animations: meta
            .get("animations")
            .and_then(animation_refs)
            .unwrap_or_default(),
    }
}

fn animation_refs(value: &Value) -> Option<Vec<AnimationRef>> {
    let list = value.as_array()?;
    let refs = list
        .iter()
        .filter_map(|animation| {
            let id = animation.get("id").and_then(Value::as_str)?;
            if id.is_empty() {
                return None;
            }
            let name = animation.get("name").and_then(Value::as_str).unwrap_or(id);
            Some(AnimationRef {
                id: id.to_string(),
                name: name.to_string(),
            })
        })
        .collect();
    Some(refs)
}

pub(crate) fn animations_for(entities: &[SceneEntity], entity_id: u64) -> &[AnimationRef] {
    entities
        .iter()
        .find(|entity| entity.id == entity_id)
        .map_or(&[], |entity| entity.animations.as_slice())
}

/// Display name of an animation; `None` when the entity has no such id.
pub(crate) fn animation_name<'a>(
    entities: &'a [SceneEntity],
    entity_id: u64,
    animation_id: &str,
) -> Option<&'a str> {
    animations_for(entities, entity_id)
        .iter()
        .find(|animation| animation.id == animation_id)
        .map(|animation| animation.name.as_str())
}

/// Nombres de los blueprints del proyecto (para agrupar el entorno).
fn blueprint_names(app: &crate::editor::app::EditorApp) -> BTreeMap<String, String> {
    app.project_state
        .blueprints
        .iter()
        .filter_map(|bp| {
            let id = bp.get("id").and_then(Value::as_str)?;
            let name = bp
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(id)
                .to_string();
            Some((id.to_string(), name))
        })
        .collect()
}

/// Construye los acordeones del panel izquierdo.
pub(crate) fn variable_groups(
    app: &crate::editor::app::EditorApp,
    locale: crate::editor::cli::Locale,
) -> Vec<VariableGroup> {
    let tr = |en: &'static str| crate::editor::i18n::tr(locale, en);
    let entities = scene_entities(app);
    let mut groups = Vec::new();

    if app.visual_script.context == GraphContext::Entity {
        let mut transform = Vec::new();
        let mut other = Vec::new();
        if let Some(id) = app.visual_script.entity_id {
            let mut item = VariableItem::new(
                format!("{} (id {id})", tr("This entity")),
                format!("entity.id == {id}"),
            )
            .with_detail(app.visual_script.entity_name.clone());
            item.label = tr("This entity").to_string();
            other.push(item);
        }
        transform.push(VariableItem::new("entity.x", "entity.x"));
        transform.push(VariableItem::new("entity.y", "entity.y"));
        other.insert(0, VariableItem::new("entity.id", "entity.id"));
        transform.push(VariableItem::new("entity.scale_x", "entity.scale_x"));
        transform.push(VariableItem::new("entity.scale_y", "entity.scale_y"));

        let animations: Vec<VariableItem> = entities
            .iter()
            .filter(|e| app.visual_script.entity_id.is_none_or(|id| id == e.id))
            .flat_map(|e| {
                e.animations.iter().map(move |animation| {
                    let mut item = VariableItem::new(animation.name.clone(), animation.id.clone());
                    item.animation = Some((e.id, animation.id.clone()));
                    item.with_detail(format!("id {}", e.id))
                })
            })
            .collect();
        if !transform.is_empty() {
            groups.push(VariableGroup::new(
                "entity-var-transform",
                tr("Transform"),
                transform,
            ));
        }
        if !animations.is_empty() {
            groups.push(VariableGroup::new(
                "entity-var-animations",
                tr("Animations"),
                animations,
            ));
        }
        if !other.is_empty() {
            groups.push(VariableGroup::new("entity-var-other", tr("Others"), other));
        }
        return groups;
    }

    // Contexto escena: lógica + entidades por categoría, con jugador aparte.
    let mut globals = Vec::new();
    if !entities.is_empty() {
        let ids: Vec<String> = entities.iter().map(|e| e.id.to_string()).collect();
        globals.push(
            VariableItem::new(tr("All entity ids (list)"), format!("[{}]", ids.join(", ")))
                .with_detail(tr("All entity ids")),
        );
    }
    globals.push(VariableItem::new(tr("Delta time (seconds)"), "dt").with_detail("dt"));
    groups.push(VariableGroup::new(
        "scene-globals",
        tr("Scene logic"),
        globals,
    ));

    let bp_names = blueprint_names(app);
    let mut base_env = Vec::new();
    let mut standalone = Vec::new();
    let mut by_blueprint: BTreeMap<String, Vec<SceneEntity>> = BTreeMap::new();
    let mut player: Option<&SceneEntity> = None;
    let mut characters = Vec::new();
    let mut objects = Vec::new();

    for entity in &entities {
        match entity.category.as_str() {
            "sun" | "ground" => base_env.push(entity),
            "environment" => {
                if entity.blueprint_id.is_empty() {
                    standalone.push(entity);
                } else {
                    by_blueprint
                        .entry(entity.blueprint_id.clone())
                        .or_default()
                        .push(entity.clone());
                }
            }
            "player" if player.is_none() => player = Some(entity),
            "character" => characters.push(entity),
            "object" => objects.push(entity),
            _ => {}
        }
    }

    let rows = |list: &[&SceneEntity]| -> Vec<VariableItem> {
        list.iter()
            .map(|e| {
                VariableItem::new(e.name.clone(), e.id.to_string())
                    .with_detail(format!("id {}", e.id))
            })
            .collect()
    };

    let mut environment = VariableGroup::new(
        "entity-environment",
        crate::editor::i18n::t_ctx(locale, "Environment", "world"),
        Vec::new(),
    );
    if !base_env.is_empty() {
        environment.nested.push(VariableGroup::new(
            "env-base",
            tr("Base environment"),
            rows(&base_env),
        ));
    }
    for (bp_id, instances) in &by_blueprint {
        let name = bp_names
            .get(bp_id)
            .cloned()
            .unwrap_or_else(|| instances[0].name.clone());
        let mut items = Vec::new();
        let mut group = VariableGroup::new(format!("env-bp-{bp_id}"), name.clone(), Vec::new());
        group.copy_id = instances.iter().min_by_key(|e| e.id).map(|e| e.id);
        for entity in instances {
            items.push(
                VariableItem::new(entity.name.clone(), entity.id.to_string())
                    .with_detail(format!("id {}", entity.id)),
            );
        }
        group.items = items;
        environment.nested.push(group);
    }
    if !standalone.is_empty() {
        environment.items.extend(rows(&standalone));
    }
    if !environment.items.is_empty() || !environment.nested.is_empty() {
        groups.push(environment);
    }

    if !characters.is_empty() {
        groups.push(VariableGroup::new(
            "entity-character",
            tr("Characters"),
            rows(&characters),
        ));
    }
    if let Some(player) = player {
        let mut group = VariableGroup::new("entity-player", tr("Player"), Vec::new());
        group.copy_id = Some(player.id);
        let animations: Vec<VariableItem> = player
            .animations
            .iter()
            .map(|animation| {
                let mut item = VariableItem::new(animation.name.clone(), animation.id.clone());
                item.animation = Some((player.id, animation.id.clone()));
                item.with_detail(format!("id {}", player.id))
            })
            .collect();
        if animations.is_empty() {
            group
                .items
                .push(VariableItem::new(tr("No animations in scene"), ""));
            group.items[0].copy = None;
        } else {
            group.nested.push(VariableGroup::new(
                "player-animations",
                tr("Animations"),
                animations,
            ));
        }
        groups.push(group);
    }
    if !objects.is_empty() {
        groups.push(VariableGroup::new(
            "entity-object",
            tr("Objects"),
            rows(&objects),
        ));
    }
    groups
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn animations_keep_the_id_and_show_the_name() {
        let refs = animation_refs(&json!([
            { "id": "anim_run", "name": "Run" },
            { "name": "without id" },
        ]))
        .expect("array");
        let entities = [SceneEntity {
            id: 4,
            name: "Hero".into(),
            category: "player".into(),
            blueprint_id: String::new(),
            animations: refs,
        }];
        assert_eq!(animations_for(&entities, 4).len(), 1);
        assert_eq!(animation_name(&entities, 4, "anim_run"), Some("Run"));
        assert_eq!(animation_name(&entities, 4, "Run"), None);
    }
}
