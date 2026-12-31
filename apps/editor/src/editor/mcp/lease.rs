//! `editor_action` with `action: "lease"`: acquire, renew or release entity,
//! area and global-resource leases.

use serde_json::{Value, json};

use super::coordination::{AgentId, Area, Coordination, GlobalResource, LeaseId};

const ACQUIRE_AREA: &str = r#"{"action":"lease","agent_id":"walls","args":{"area":[0,0,10,10]}}"#;
const ACQUIRE_ENTITIES: &str = r#"{"action":"lease","agent_id":"walls","args":{"entities":[1,2]}}"#;
const ACQUIRE_RESOURCE: &str =
    r#"{"action":"lease","agent_id":"walls","args":{"resource":"play_mode"}}"#;
const RELEASE_ALL: &str = r#"{"action":"lease","agent_id":"walls","args":{"op":"release"}}"#;

fn fail(message: impl AsRef<str>, example: &str) -> String {
    format!("{}; send e.g. {example}", message.as_ref())
}

fn parse_agent_value(value: &Value, example: &str) -> Result<AgentId, String> {
    let raw = value
        .as_str()
        .ok_or_else(|| fail("agent_id must be a non-empty string", example))?;
    AgentId::parse(raw).map_err(|error| fail(error.to_string(), example))
}

fn resolve_agent_id(tool_args: &Value, args: &Value, example: &str) -> Result<AgentId, String> {
    let top = tool_args.get("agent_id").filter(|value| !value.is_null());
    let inner = args.get("agent_id").filter(|value| !value.is_null());
    match (top, inner) {
        (None, None) => Err(fail(
            "lease requires agent_id at the top level of editor_action or in args",
            example,
        )),
        (Some(value), None) | (None, Some(value)) => parse_agent_value(value, example),
        (Some(top), Some(inner)) => {
            let top_agent = parse_agent_value(top, example)?;
            let inner_agent = parse_agent_value(inner, example)?;
            if top_agent != inner_agent {
                return Err(fail(
                    format!(
                        "agent_id conflicts: editor_action has '{top_agent}' but args has '{inner_agent}'; send it once at the top level"
                    ),
                    example,
                ));
            }
            Ok(top_agent)
        }
    }
}

fn parse_scene_value(value: &Value, example: &str) -> Result<u64, String> {
    value
        .as_u64()
        .ok_or_else(|| fail("scene_id must be a non-negative integer", example))
}

fn resolve_scene_id(
    tool_args: &Value,
    args: &Value,
    active_scene_id: u64,
    example: &str,
) -> Result<u64, String> {
    let top = tool_args.get("scene_id").filter(|value| !value.is_null());
    let inner = args.get("scene_id").filter(|value| !value.is_null());
    let scene_id = match (top, inner) {
        (Some(top), Some(inner)) => {
            let top = parse_scene_value(top, example)?;
            let inner = parse_scene_value(inner, example)?;
            if top != inner {
                return Err(fail(
                    format!(
                        "scene_id conflicts: editor_action has {top} but args has {inner}; send it once at the top level"
                    ),
                    example,
                ));
            }
            top
        }
        (Some(value), None) | (None, Some(value)) => parse_scene_value(value, example)?,
        (None, None) => active_scene_id,
    };
    if scene_id != active_scene_id {
        return Err(fail(
            format!(
                "scene_id {scene_id} is not the active scene (active scene_id is {active_scene_id}); omit scene_id to use the active scene"
            ),
            example,
        ));
    }
    Ok(scene_id)
}

fn parse_op(args: &Value) -> Result<&str, String> {
    match args.get("op") {
        None | Some(Value::Null) => Ok("acquire"),
        Some(Value::String(raw)) if matches!(raw.as_str(), "acquire" | "renew" | "release") => {
            Ok(raw.as_str())
        }
        Some(Value::String(raw)) => Err(fail(
            format!("lease op '{raw}' is not valid; use acquire or release"),
            RELEASE_ALL,
        )),
        Some(_) => Err(fail(
            "lease op must be a string: acquire or release",
            RELEASE_ALL,
        )),
    }
}

fn parse_entities(value: &Value) -> Result<Vec<u64>, String> {
    let items = value
        .as_array()
        .ok_or_else(|| "entities must be an array of entity ids".to_string())?;
    let mut ids = Vec::with_capacity(items.len());
    for item in items {
        let id = item
            .as_u64()
            .ok_or_else(|| "entities must contain non-negative integer ids".to_string())?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    if ids.is_empty() {
        return Err("entities must not be empty".into());
    }
    Ok(ids)
}

fn parse_area_arg(value: &Value) -> Result<Area, String> {
    let array = value
        .as_array()
        .ok_or_else(|| "area must be [x0, z0, x1, z1]".to_string())?;
    if array.len() != 4 {
        return Err("area must be [x0, z0, x1, z1]".into());
    }
    let mut values = [0.0_f64; 4];
    for (slot, item) in values.iter_mut().zip(array) {
        *slot = item
            .as_f64()
            .filter(|number| number.is_finite())
            .ok_or_else(|| "area must contain 4 finite numbers".to_string())?;
    }
    Area::from_bounds(values[0], values[1], values[2], values[3]).map_err(|error| error.to_string())
}

fn parse_lease_id(value: &Value) -> Result<LeaseId, String> {
    let raw = value
        .as_u64()
        .or_else(|| {
            value
                .as_str()
                .and_then(|raw| raw.trim().parse::<u64>().ok())
        })
        .ok_or_else(|| "lease_id must be a non-negative integer (numeric string ok)".to_string())?;
    Ok(LeaseId::from_u64(raw))
}

/// Agent identity released by a release-all lease action, if this action is one.
pub(crate) fn release_all_agent(tool_args: &Value, action_args: &Value) -> Option<AgentId> {
    if parse_op(action_args).ok()? != "release" {
        return None;
    }
    let has_target = ["entities", "area", "resource", "lease_id"]
        .iter()
        .any(|key| action_args.get(*key).is_some_and(|value| !value.is_null()));
    if has_target {
        return None;
    }
    resolve_agent_id(tool_args, action_args, RELEASE_ALL).ok()
}

/// Applies one `lease` action. `tool_args` is the top-level `editor_action`
/// object and `action_args` its `args`; identity fields are accepted in either
/// but conflicting values are rejected.
pub(crate) fn apply_lease_action(
    coordination: &mut Coordination,
    tool_args: &Value,
    action_args: &Value,
    active_scene_id: u64,
    now_ms: u64,
) -> Result<Value, String> {
    let op = parse_op(action_args)?;
    let example = if op == "release" {
        RELEASE_ALL
    } else {
        ACQUIRE_AREA
    };
    let agent = resolve_agent_id(tool_args, action_args, example)?;
    let scene_id = resolve_scene_id(tool_args, action_args, active_scene_id, example)?;
    coordination.prune_expired(now_ms);

    let entities = action_args.get("entities").filter(|value| !value.is_null());
    let area = action_args.get("area").filter(|value| !value.is_null());
    let resource = action_args.get("resource").filter(|value| !value.is_null());
    let lease_id = action_args.get("lease_id").filter(|value| !value.is_null());
    let targets = [entities, area, resource, lease_id]
        .into_iter()
        .filter(|target| target.is_some())
        .count();
    if targets > 1 {
        return Err(fail(
            "lease takes only one of entities, area/lease_id or resource",
            ACQUIRE_AREA,
        ));
    }

    if targets == 0 {
        return match op {
            "acquire" => Err(fail(
                "lease acquire requires entities, area or resource",
                ACQUIRE_AREA,
            )),
            "release" => {
                let released = coordination.release_holder_leases(&agent, now_ms);
                Ok(json!({
                    "ok": true,
                    "op": op,
                    "released": released.total(),
                    "by_kind": {
                        "entities": released.entities,
                        "areas": released.areas,
                        "resources": released.resources,
                    },
                }))
            }
            _ => {
                let renewed = coordination.renew_holder_leases(&agent, now_ms);
                Ok(json!({
                    "ok": true,
                    "op": op,
                    "renewed": renewed,
                    "ttl_ms": coordination.default_ttl_ms(),
                }))
            }
        };
    }

    if let Some(entities) = entities {
        let ids = parse_entities(entities).map_err(|error| fail(error, ACQUIRE_ENTITIES))?;
        match op {
            "acquire" => coordination
                .acquire_entities(&agent, scene_id, &ids, now_ms)
                .map_err(|error| fail(error.to_string(), ACQUIRE_ENTITIES))?,
            "renew" => coordination
                .renew_entities(&agent, scene_id, &ids, now_ms)
                .map_err(|error| fail(error.to_string(), ACQUIRE_ENTITIES))?,
            _ => {
                let released = coordination
                    .release_entities(&agent, scene_id, &ids, now_ms)
                    .map_err(|error| fail(error.to_string(), RELEASE_ALL))?;
                return Ok(json!({ "ok": true, "op": op, "released": released }));
            }
        }
        return Ok(json!({
            "ok": true,
            "op": op,
            "scene_id": scene_id,
            "ttl_ms": coordination.default_ttl_ms(),
            "entity_ids": ids,
        }));
    }

    if area.is_some() || lease_id.is_some() {
        if op == "acquire" {
            let area_value = area.ok_or_else(|| {
                fail(
                    "lease acquire of an area requires area [x0, z0, x1, z1]",
                    ACQUIRE_AREA,
                )
            })?;
            let area = parse_area_arg(area_value).map_err(|error| fail(error, ACQUIRE_AREA))?;
            let lease = coordination
                .acquire_area(&agent, scene_id, area, now_ms)
                .map_err(|error| fail(error.to_string(), ACQUIRE_AREA))?;
            return Ok(json!({
                "ok": true,
                "op": op,
                "scene_id": scene_id,
                "ttl_ms": coordination.default_ttl_ms(),
                "lease_id": lease.as_u64(),
            }));
        }
        if let Some(lease_id) = lease_id {
            let lease = parse_lease_id(lease_id).map_err(|error| fail(error, RELEASE_ALL))?;
            if op == "renew" {
                coordination
                    .renew_area(&agent, lease, now_ms)
                    .map_err(|error| fail(error.to_string(), ACQUIRE_AREA))?;
                return Ok(json!({ "ok": true, "op": op, "lease_id": lease.as_u64() }));
            }
            let released = coordination
                .release_area(&agent, lease, now_ms)
                .map_err(|error| fail(error.to_string(), RELEASE_ALL))?;
            return Ok(json!({ "ok": true, "op": op, "released": released }));
        }
        let area_value = area.ok_or_else(|| fail("area is required", ACQUIRE_AREA))?;
        let area = parse_area_arg(area_value).map_err(|error| {
            fail(
                error,
                if op == "release" {
                    RELEASE_ALL
                } else {
                    ACQUIRE_AREA
                },
            )
        })?;
        if op == "renew" {
            let renewed = coordination.renew_own_areas(&agent, scene_id, area, now_ms);
            if renewed == 0 {
                return Err(fail(
                    format!(
                        "agent '{agent}' has no area lease matching x[{}..{}] z[{}..{}] in scene {scene_id}; leases renew automatically on holder writes",
                        area.min_x(),
                        area.max_x(),
                        area.min_z(),
                        area.max_z()
                    ),
                    ACQUIRE_AREA,
                ));
            }
            return Ok(json!({
                "ok": true,
                "op": op,
                "renewed": renewed,
                "ttl_ms": coordination.default_ttl_ms(),
            }));
        }
        let released = coordination.release_own_areas(&agent, scene_id, area, now_ms);
        return Ok(json!({ "ok": true, "op": op, "released": released }));
    }

    let Some(resource) = resource else {
        return Err(fail(
            "lease acquire requires entities, area or resource",
            ACQUIRE_AREA,
        ));
    };
    let raw = resource
        .as_str()
        .ok_or_else(|| fail("resource must be a string", ACQUIRE_RESOURCE))?;
    let resource =
        GlobalResource::parse(raw).map_err(|error| fail(error.to_string(), ACQUIRE_RESOURCE))?;
    match op {
        "acquire" => coordination
            .acquire_resource(&agent, resource, now_ms)
            .map_err(|error| fail(error.to_string(), ACQUIRE_RESOURCE))?,
        "renew" => coordination
            .renew_resource(&agent, resource, now_ms)
            .map_err(|error| fail(error.to_string(), ACQUIRE_RESOURCE))?,
        _ => {
            let released = coordination
                .release_resource(&agent, resource, now_ms)
                .map_err(|error| fail(error.to_string(), RELEASE_ALL))?;
            return Ok(json!({
                "ok": true,
                "op": op,
                "resource": resource.as_str(),
                "released": released,
            }));
        }
    }
    Ok(json!({
        "ok": true,
        "op": op,
        "ttl_ms": coordination.default_ttl_ms(),
        "resource": resource.as_str(),
    }))
}

#[cfg(test)]
#[path = "lease_tests.rs"]
mod tests;
