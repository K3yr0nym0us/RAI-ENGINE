//! Keeps the demo template out of the saved project: its world objects are
//! dropped even when edited. The interface, the controls, the player and the
//! world settings are not part of it.

use rai_engine_3d::assets::raptor_bake::DEMO_RAPTOR_MODEL_ID;
use rai_engine_3d::assets::weapon_demo_models::is_weapon_demo_model_id;
use rai_engine_3d::particles::is_demo_emitter_id;
use rai_engine_core::template_content::TemplateContent;
use serde_json::Value;

use super::build::scene_id;
use crate::editor::ui::sidebar_left::is_demo_tooltip;

pub(super) fn content(engine_scene: &Value) -> TemplateContent {
    engine_scene
        .get("template_content")
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default()
}

/// Removes the template's objects, emitters and background from every scene.
pub(super) fn strip_scenes(scenes: &mut [Value], template: &TemplateContent) {
    for scene in scenes {
        let owner = scene_id(scene).unwrap_or_default();
        if let Some(entities) = scene.get_mut("entities").and_then(Value::as_array_mut) {
            entities.retain(|entity| {
                entity
                    .get("id")
                    .and_then(Value::as_u64)
                    .is_none_or(|id| !template.entities.contains(&(owner, id)))
            });
        }
        if let Some(emitters) = scene
            .get_mut("world")
            .and_then(|world| world.get_mut("particles"))
            .and_then(|particles| particles.get_mut("emitters"))
            .and_then(Value::as_array_mut)
        {
            // Reserved ids: a copied emitter gets another one.
            emitters.retain(|emitter| {
                !emitter
                    .get("id")
                    .and_then(Value::as_u64)
                    .is_some_and(is_demo_emitter_id)
            });
        }
        // A reopened scene without emitters exports no list at all.
        if let Some(particles) = scene
            .get_mut("world")
            .and_then(|world| world.get_mut("particles"))
            .and_then(Value::as_object_mut)
            && particles
                .get("emitters")
                .and_then(Value::as_array)
                .is_some_and(Vec::is_empty)
        {
            particles.remove("emitters");
        }
        if let Some(background) = scene.get_mut("backgroundPath")
            && template.background.is_some()
            && background.as_str() == template.background.as_deref()
        {
            *background = Value::Null;
        }
    }
}

/// Whether a saved object or blueprint names `needle`.
fn used(scenes: &[Value], blueprints: &[Value], needle: &str) -> bool {
    fn mentions(value: &Value, needle: &str) -> bool {
        match value {
            Value::String(text) => text == needle,
            Value::Array(items) => items.iter().any(|item| mentions(item, needle)),
            Value::Object(map) => map.values().any(|item| mentions(item, needle)),
            _ => false,
        }
    }
    scenes.iter().any(|scene| {
        ["entities", "player", "backgroundPath"]
            .iter()
            .filter_map(|key| scene.get(*key))
            .any(|value| mentions(value, needle))
    }) || blueprints.iter().any(|item| mentions(item, needle))
}

fn path_of(asset: &Value) -> &str {
    asset
        .get("path")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// Library entries only the template needed stay out too; one the user's
/// content names is kept.
pub(super) fn strip_libraries(
    scenes: &mut [Value],
    blueprints: &[Value],
    template: &TemplateContent,
    backgrounds: &mut Vec<Value>,
    models: &mut Vec<Value>,
) {
    let kept: Vec<String> = template
        .sprites
        .iter()
        .filter(|path| used(scenes, blueprints, path))
        .cloned()
        .collect();
    for scene in scenes.iter_mut() {
        if let Some(sprites) = scene.get_mut("sprites").and_then(Value::as_array_mut) {
            sprites.retain(|sprite| {
                let path = path_of(sprite);
                !template.sprites.contains(path) || kept.iter().any(|item| item == path)
            });
        }
    }
    backgrounds.retain(|asset| {
        let path = path_of(asset);
        template.background.as_deref() != Some(path) || used(scenes, blueprints, path)
    });
    models.retain(|model| {
        model.get("id").and_then(Value::as_str).is_none_or(|id| {
            (id != DEMO_RAPTOR_MODEL_ID && !is_weapon_demo_model_id(id))
                || used(scenes, blueprints, id)
        })
    });
}

/// Demo tooltips are written only while the user's content shows them.
pub(super) fn tooltips(all: &[Value], scenes: &[Value], blueprints: &[Value]) -> Vec<Value> {
    all.iter()
        .filter(|tooltip| {
            !is_demo_tooltip(tooltip)
                || tooltip
                    .get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| used(scenes, blueprints, id))
        })
        .cloned()
        .collect()
}
