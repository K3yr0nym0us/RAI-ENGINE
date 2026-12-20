use serde_json::Value;

/// `true` si una entidad del snapshot/manifiesto es contenido DEMO de la
/// plantilla 3D. Usa el mismo criterio que el motor en «Limpiar escena».
pub(super) fn is_demo_manifest_entity(entity: &Value) -> bool {
    let path = entity
        .get("model")
        .and_then(Value::as_str)
        .or_else(|| entity.get("path").and_then(Value::as_str))
        .unwrap_or_default();
    rai_engine_3d::is_demo_entity_path(path) || is_interaction_demo_raptor_entity(entity, path)
}

/// El raptor de la fila demo de interacción tiene el marcador `[InteractDemo]`
/// en el motor, pero su snapshot serializa `model` como la ruta visual del
/// GLB (el modelo bundled), así que el criterio por marcador no lo reconoce y
/// colaría en el `.save` para reaparecer al reabrir. La identidad demo se
/// conserva en el nombre sembrado («InteractDemo · …») y en el tooltip
/// `demo_anim`; un raptor del usuario con el mismo mesh bundled no lleva
/// ninguna de las dos y se persiste con normalidad.
fn is_interaction_demo_raptor_entity(entity: &Value, model_path: &str) -> bool {
    let model_id = entity
        .get("model_id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let uses_demo_raptor_mesh = model_id
        == rai_engine_3d::assets::raptor_bake::DEMO_RAPTOR_MODEL_ID
        || super::models::model_basename(model_path)
            .eq_ignore_ascii_case(rai_engine_3d::assets::raptor_bake::DEMO_RAPTOR_GLB);
    if !uses_demo_raptor_mesh {
        return false;
    }
    let name = entity
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let demo_name = name.starts_with("InteractDemo");
    let demo_tooltip = entity
        .get("interactable")
        .and_then(|interactable| {
            interactable
                .get("tooltip_id")
                .or_else(|| interactable.get("tooltipId"))
        })
        .and_then(Value::as_str)
        .is_some_and(|tooltip| tooltip == "demo_anim");
    demo_name || demo_tooltip
}

/// `true` si un emisor serializado pertenece a la fila demo de partículas.
fn is_demo_manifest_emitter(emitter: &Value) -> bool {
    let id = emitter.get("id").and_then(Value::as_u64).unwrap_or(0);
    let material = emitter
        .get("material")
        .and_then(Value::as_str)
        .unwrap_or("");
    let position = emitter.get("position").and_then(Value::as_array);
    let at = |i: usize| {
        position
            .and_then(|p| p.get(i))
            .and_then(Value::as_f64)
            .unwrap_or(0.0) as f32
    };
    rai_engine_3d::particles::is_demo_showcase_wire(material, [at(0), at(1), at(2)], id)
}

/// Blindaje de guardado: el contenido DEMO nunca se escribe en un `.save`,
/// aunque esté presente en la escena del motor (p. ej. guardar la demo sin
/// haber pulsado «Limpiar escena»). Aplica a la escena activa y a las pestañas.
pub(super) fn strip_demo_from_scenes(scenes: &mut [Value]) -> usize {
    let mut removed = 0usize;
    for scene in scenes {
        if let Some(entities) = scene.get_mut("entities").and_then(Value::as_array_mut) {
            let before = entities.len();
            entities.retain(|entity| !is_demo_manifest_entity(entity));
            removed += before - entities.len();
        }
        if let Some(particles) = scene
            .get_mut("world")
            .and_then(|world| world.get_mut("particles"))
            && let Some(emitters) = particles.get_mut("emitters").and_then(Value::as_array_mut)
        {
            let before = emitters.len();
            emitters.retain(|emitter| !is_demo_manifest_emitter(emitter));
            removed += before - emitters.len();
        }
    }
    removed
}
