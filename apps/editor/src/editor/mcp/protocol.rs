use std::time::Duration;

use base64::Engine as _;
use serde_json::{Value, json};

use super::UiResult;
use super::caps;
use super::catalog;
use super::events::EventLog;

const PROTOCOL_VERSIONS: &[&str] = &["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];
const LATEST_PROTOCOL: &str = "2025-11-25";
const MAX_SCREENSHOT_BYTES: u64 = 8 * 1024 * 1024;

pub(crate) fn handle_rpc_with_log<F>(
    message: &Value,
    call_ui: &mut F,
    log: &EventLog,
) -> Option<Value>
where
    F: FnMut(&str, &Value) -> Result<UiResult, String>,
{
    match message {
        Value::Array(items) => {
            let mut responses = Vec::new();
            for item in items {
                if let Some(response) = handle_single(item, call_ui, log) {
                    responses.push(response);
                }
            }
            if responses.is_empty() {
                None
            } else {
                Some(Value::Array(responses))
            }
        }
        _ => handle_single(message, call_ui, log),
    }
}

fn handle_single<F>(message: &Value, call_ui: &mut F, log: &EventLog) -> Option<Value>
where
    F: FnMut(&str, &Value) -> Result<UiResult, String>,
{
    let obj = match message.as_object() {
        Some(obj) => obj,
        None => {
            return Some(jsonrpc_error(Value::Null, -32600, "Invalid Request"));
        }
    };

    let jsonrpc_ok = obj.get("jsonrpc").and_then(Value::as_str) == Some("2.0");
    let method = obj.get("method").and_then(Value::as_str);
    let has_id = obj.contains_key("id");
    let id = obj.get("id").cloned().unwrap_or(Value::Null);

    if !jsonrpc_ok || method.is_none() {
        if !has_id {
            return None;
        }
        return Some(jsonrpc_error(id, -32600, "Invalid Request"));
    }
    let method = method.unwrap_or_default();

    // Notifications (no id): supported ones return None, unknown notifications also None.
    if !has_id {
        return None;
    }

    let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));

    let result = match method {
        "initialize" => Ok(handle_initialize(&params)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": catalog::tools() })),
        "tools/call" => handle_tools_call(&params, call_ui, log),
        "notifications/initialized" | "notifications/cancelled" | "notifications/progress" => {
            return None;
        }
        _ => Err(JsonRpcError {
            code: -32601,
            message: format!("Method not found: {method}"),
            data: None,
        }),
    };

    match result {
        Ok(value) => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": value,
        })),
        Err(err) => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": err.code,
                "message": err.message,
                "data": err.data.unwrap_or(Value::Null),
            }
        })),
    }
}

struct JsonRpcError {
    code: i64,
    message: String,
    data: Option<Value>,
}

fn handle_initialize(params: &Value) -> Value {
    let requested = params.get("protocolVersion").and_then(Value::as_str);
    let protocol_version = requested
        .filter(|v| PROTOCOL_VERSIONS.contains(v))
        .unwrap_or(LATEST_PROTOCOL);
    json!({
        "protocolVersion": protocol_version,
        "capabilities": {
            "tools": { "listChanged": false }
        },
        "serverInfo": {
            "name": "rai-engine",
            "version": env!("CARGO_PKG_VERSION")
        },
        "instructions": "Controls the running RAI-ENGINE editor. Inspect with state (only the sections you need), get_entity for one known id and compact/filtered list_entities; check fields with describe_command; batch commands; scripts that must persist go through load_script or editor_action, never eval_rhai. Never dump the whole project or read external files."
    })
}

fn handle_tools_call<F>(
    params: &Value,
    call_ui: &mut F,
    log: &EventLog,
) -> Result<Value, JsonRpcError>
where
    F: FnMut(&str, &Value) -> Result<UiResult, String>,
{
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| JsonRpcError {
            code: -32602,
            message: "tools/call requires params.name".to_string(),
            data: None,
        })?;
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let args = match args {
        Value::Object(_) => args,
        _ => {
            return Ok(tool_error("tool arguments must be an object".to_string()));
        }
    };

    match name {
        "engine_events" => {
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(super::events::default_limit() as u64) as usize;
            let after_seq = args
                .get("after_seq")
                .or_else(|| args.get("since_seq"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let event_filter = args.get("event").and_then(Value::as_str);
            let value = log.page(after_seq, limit, event_filter);
            Ok(tool_ok(value, false))
        }
        "logs" => {
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(super::logs::default_limit() as u64) as usize;
            let after_seq = args
                .get("after_seq")
                .or_else(|| args.get("since_seq"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let min_level = args.get("min_level").and_then(Value::as_str);
            match super::logs::snapshot(after_seq, limit, min_level) {
                Ok(value) => Ok(tool_ok(value, false)),
                Err(err) => Ok(tool_error(err)),
            }
        }
        "engine_catalog" => {
            let category = args.get("category").and_then(Value::as_str);
            let filter = args.get("filter").and_then(Value::as_str);
            Ok(tool_ok(catalog::engine_catalog(category, filter), false))
        }
        "list_textures" => {
            let category = args.get("category").and_then(Value::as_str);
            let name = args.get("name").and_then(Value::as_str);
            Ok(tool_ok(
                super::textures::list_textures(category, name),
                false,
            ))
        }
        "list_asset_files" => {
            let dir = args.get("dir").and_then(Value::as_str).unwrap_or("");
            match super::asset_files::list_asset_files(dir) {
                Ok(value) => Ok(tool_ok(value, false)),
                Err(err) => Ok(tool_error(err)),
            }
        }
        "state"
        | "engine_command"
        | "eval_rhai"
        | "editor_action"
        | "describe_command"
        | "list_entities"
        | "get_entity"
        | "list_particle_emitters"
        | "screenshot"
        | "agent_camera" => {
            let ui = match call_ui(name, &args) {
                Ok(v) => v,
                Err(err) => return Ok(tool_error(err)),
            };
            apply_wait(name, &args, ui, log)
        }
        _ => Err(JsonRpcError {
            code: -32602,
            message: format!("Unknown tool: {name}"),
            data: None,
        }),
    }
}

fn apply_wait(
    name: &str,
    args: &Value,
    ui: UiResult,
    log: &EventLog,
) -> Result<Value, JsonRpcError> {
    // The editor thread was still busy when the reply budget elapsed: the
    // call is queued/running, so this is an accepted non-failure answer.
    if ui.value.get("stillRunning").and_then(Value::as_bool) == Some(true) {
        return Ok(tool_ok(ui.value, false));
    }
    // Agent-camera screenshots render offscreen and answer once the PNG is
    // written; the result carries the path, with no viewport_captured event to wait for.
    if name == "screenshot" && ui.value.get("immediate").and_then(Value::as_bool) == Some(true) {
        let event = ui.value.clone();
        return screenshot_result(ui.value, Some(event), false);
    }
    let (wait_for, timeout_ms, is_eval) = match name {
        "eval_rhai" => (
            Some("rhai_snippet_result".to_string()),
            args.get("timeout_ms")
                .and_then(Value::as_u64)
                .unwrap_or(5000),
            true,
        ),
        "list_entities" | "get_entity" => (
            Some("entity_list".to_string()),
            args.get("timeout_ms")
                .and_then(Value::as_u64)
                .unwrap_or(5000),
            false,
        ),
        "list_particle_emitters" => (
            Some("particle_emitter_list".to_string()),
            args.get("timeout_ms")
                .and_then(Value::as_u64)
                .unwrap_or(5000),
            false,
        ),
        "screenshot" => (
            if args.get("camera").and_then(Value::as_str) == Some("agent") {
                None
            } else {
                Some("viewport_captured".to_string())
            },
            args.get("timeout_ms")
                .and_then(Value::as_u64)
                .unwrap_or(5000),
            false,
        ),
        "engine_command" | "editor_action" => (
            args.get("wait_for")
                .and_then(Value::as_str)
                .map(str::to_string),
            args.get("timeout_ms")
                .and_then(Value::as_u64)
                .unwrap_or(5000),
            false,
        ),
        _ => (None, 0, false),
    };

    let mut value = ui.value;
    let mut is_error = false;
    if let Some(wait_for) = wait_for {
        let mut match_fields = args
            .get("match")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        if name == "screenshot"
            && let Some(path) = value.get("path").and_then(Value::as_str)
        {
            match_fields
                .entry("path".to_string())
                .or_insert_with(|| Value::String(path.to_string()));
        }
        let match_fields = if match_fields.is_empty() {
            None
        } else {
            Some(&match_fields)
        };
        let timeout = Duration::from_millis(timeout_ms.min(120_000));
        let outcome = log.wait_for(&wait_for, match_fields, ui.baseline_seq, timeout);
        let timed_out = outcome.timed_out;
        let event = outcome.matched;
        if name == "screenshot" {
            return screenshot_result(value, event, timed_out);
        }
        let mut event = event;
        if name == "list_entities"
            && let Some(found) = event.as_mut()
            && let Err(err) = shape_entity_list(found, args)
        {
            return Ok(tool_error(err));
        }
        let mut get_entity_found = true;
        if name == "get_entity"
            && let Some(found) = event.as_mut()
        {
            get_entity_found = shape_get_entity(found, args);
        }
        if name == "list_particle_emitters"
            && let Some(found) = event.as_mut()
        {
            shape_particle_emitters(found);
        }
        if name == "list_entities" || name == "get_entity" {
            let event_error = event
                .as_ref()
                .and_then(|v| v.get("error"))
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty());
            is_error = timed_out || event_error || (name == "get_entity" && !get_entity_found);
        } else if is_eval {
            let has_error = event
                .as_ref()
                .and_then(|v| v.get("error"))
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty());
            is_error = timed_out || has_error;
        } else {
            is_error = timed_out;
        }
        if let Value::Object(map) = &mut value {
            map.insert("event".into(), event.unwrap_or(Value::Null));
            map.insert("timedOut".into(), Value::Bool(timed_out));
            map.insert("waitFor".into(), Value::String(wait_for));
        } else {
            value = json!({
                "result": value,
                "event": event.unwrap_or(Value::Null),
                "timedOut": timed_out,
                "waitFor": wait_for,
            });
        }
    } else if name == "engine_command" {
        // No explicit wait: surface immediate engine "error" events emitted during dispatch.
        let errors = log.snapshot(ui.baseline_seq, 20, Some("error"));
        let errors_truncated = errors
            .get("truncated")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let error_events = errors
            .get("events")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if !error_events.is_empty() {
            is_error = true;
            if let Value::Object(map) = &mut value {
                map.insert("engineErrors".into(), Value::Array(error_events));
            } else {
                value = json!({"result": value, "engineErrors": error_events});
            }
        }
        if errors_truncated {
            caps::add_hint(&mut value);
        }
    }

    if matches!(name, "engine_command" | "editor_action" | "eval_rhai")
        && caps::cap_value(&mut value)
    {
        caps::add_hint(&mut value);
    }

    Ok(tool_ok(value, is_error))
}

fn shape_particle_emitters(event: &mut Value) {
    let total = event
        .get("emitters")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let truncated = total > caps::DEFAULT_PAGE_LIMIT;
    if let Some(list) = event.get_mut("emitters").and_then(Value::as_array_mut) {
        list.truncate(caps::DEFAULT_PAGE_LIMIT);
    }
    if let Some(object) = event.as_object_mut() {
        object.insert("total".into(), json!(total));
        if truncated {
            object.insert("truncated".into(), Value::Bool(true));
            object.insert("hint".into(), Value::String(caps::TRUNCATED_HINT.into()));
        }
    }
}

const LIST_ENTITY_FIELDS: &[&str] = &[
    "id",
    "version",
    "name",
    "kind",
    "category",
    "box_shape",
    "material",
    "position",
    "rotation",
    "scale",
    "physics",
    "interactable",
];
const DEFAULT_LIST_ENTITY_FIELDS: &[&str] =
    &["id", "version", "name", "kind", "category", "position"];

#[derive(Debug, Default)]
struct PositionBounds {
    min: Option<[f64; 3]>,
    max: Option<[f64; 3]>,
}

impl PositionBounds {
    fn parse(args: &Value) -> Result<Self, String> {
        let parse_axis = |name: &str| -> Result<Option<[f64; 3]>, String> {
            let Some(value) = args.get(name).filter(|value| !value.is_null()) else {
                return Ok(None);
            };
            let array = value
                .as_array()
                .ok_or_else(|| format!("'{name}' must be an array of 3 numbers"))?;
            if array.len() != 3 {
                return Err(format!("'{name}' must have 3 numbers"));
            }
            let mut out = [0.0_f64; 3];
            for (slot, item) in out.iter_mut().zip(array) {
                let number = item
                    .as_f64()
                    .filter(|number| number.is_finite())
                    .ok_or_else(|| format!("'{name}' must contain finite numbers"))?;
                *slot = number;
            }
            Ok(Some(out))
        };
        let min = match parse_axis("min")? {
            Some(value) => Some(value),
            None => parse_axis("position_min")?,
        };
        let max = match parse_axis("max")? {
            Some(value) => Some(value),
            None => parse_axis("position_max")?,
        };
        Ok(Self { min, max })
    }

    fn contains(&self, position: Option<&Value>) -> bool {
        if self.min.is_none() && self.max.is_none() {
            return true;
        }
        let Some(array) = position.and_then(Value::as_array) else {
            return false;
        };
        if array.len() < 3 {
            return false;
        }
        let mut pos = [0.0_f64; 3];
        for (slot, item) in pos.iter_mut().zip(array.iter().take(3)) {
            let Some(number) = item.as_f64() else {
                return false;
            };
            *slot = number;
        }
        self.min
            .is_none_or(|min| pos.iter().zip(min.iter()).all(|(p, m)| p >= m))
            && self
                .max
                .is_none_or(|max| pos.iter().zip(max.iter()).all(|(p, m)| p <= m))
    }
}

fn selected_entity_fields(args: &Value) -> Result<Vec<String>, String> {
    if let Some(fields) = args.get("fields").filter(|value| !value.is_null()) {
        let array = fields
            .as_array()
            .ok_or_else(|| "'fields' must be an array of field names".to_string())?;
        let mut out: Vec<String> = Vec::new();
        for item in array {
            let name = item
                .as_str()
                .ok_or_else(|| "'fields' must contain strings".to_string())?;
            if !LIST_ENTITY_FIELDS.contains(&name) {
                return Err(format!(
                    "unknown field '{name}' for list_entities; expected: {}",
                    LIST_ENTITY_FIELDS.join(", ")
                ));
            }
            if !out.iter().any(|existing| existing.as_str() == name) {
                out.push(name.to_string());
            }
        }
        if !out.is_empty() {
            return Ok(out);
        }
    }
    if args.get("compact").and_then(Value::as_bool) == Some(false) {
        return Ok(LIST_ENTITY_FIELDS
            .iter()
            .map(|name| (*name).to_string())
            .collect());
    }
    Ok(DEFAULT_LIST_ENTITY_FIELDS
        .iter()
        .map(|name| (*name).to_string())
        .collect())
}

fn project_box_shape(shape: &Value) -> Value {
    let mut out = serde_json::Map::new();
    if let Some(object) = shape.as_object() {
        for key in [
            "shape",
            "width",
            "height",
            "depth",
            "color",
            "texture_repeat",
            "collision",
            "edge_radii",
        ] {
            if let Some(value) = object.get(key).filter(|value| !value.is_null()) {
                out.insert(key.to_string(), value.clone());
            }
        }
        if let Some(texture) = object
            .get("texture")
            .or_else(|| object.get("texture_path"))
            .filter(|value| !value.is_null())
        {
            out.insert("texture".to_string(), texture.clone());
        }
    } else if let Some(name) = shape.as_str() {
        out.insert("shape".to_string(), Value::String(name.to_string()));
    }
    Value::Object(out)
}

fn project_entity(entity: &Value, fields: &[String]) -> Value {
    let mut out = serde_json::Map::new();
    for field in fields {
        match field.as_str() {
            "id" | "version" | "name" | "kind" | "category" | "position" | "rotation" | "scale" => {
                if let Some(value) = entity.get(field.as_str()).filter(|value| !value.is_null()) {
                    out.insert(field.clone(), value.clone());
                }
            }
            "box_shape" => {
                if let Some(shape) = entity.get("box_shape").filter(|value| !value.is_null()) {
                    out.insert("box_shape".to_string(), project_box_shape(shape));
                }
            }
            "material" => {
                out.insert(
                    "material".to_string(),
                    super::material_report::entity_material(entity),
                );
            }
            "physics" => {
                let mut physics = serde_json::Map::new();
                physics.insert(
                    "enabled".to_string(),
                    Value::Bool(
                        entity
                            .get("physics_enabled")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                    ),
                );
                if let Some(kind) = entity
                    .get("physics_type")
                    .and_then(Value::as_str)
                    .filter(|kind| !kind.is_empty())
                {
                    physics.insert("type".to_string(), Value::String(kind.to_string()));
                }
                out.insert("physics".to_string(), Value::Object(physics));
            }
            "interactable" => {
                let enabled = entity
                    .get("interactable")
                    .and_then(|value| {
                        value
                            .as_bool()
                            .or_else(|| value.get("enabled").and_then(Value::as_bool))
                    })
                    .unwrap_or(false);
                out.insert("interactable".to_string(), Value::Bool(enabled));
            }
            _ => {}
        }
    }
    Value::Object(out)
}

/// Filters, projects and paginates an `entity_list` event without touching
/// selection or emitting events. Returns `Err` for invalid filter arguments.
fn shape_entity_list(event: &mut Value, args: &Value) -> Result<(), String> {
    let bounds = PositionBounds::parse(args)?;
    let fields = selected_entity_fields(args)?;
    let filter_str = |key: &str| {
        args.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_lowercase)
    };
    let name_filter = filter_str("name");
    let category_filter = filter_str("category");
    let kind_filter = filter_str("kind");
    let blueprint_filter = filter_str("blueprint_id");
    let exact = |entity: &Value, key: &str, filter: &Option<String>| {
        filter.as_ref().is_none_or(|wanted| {
            entity
                .get(key)
                .and_then(Value::as_str)
                .is_some_and(|value| value.to_lowercase().as_str() == wanted.as_str())
        })
    };
    let offset = args
        .get("offset")
        .and_then(Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .unwrap_or(0);
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .map_or(caps::DEFAULT_PAGE_LIMIT, |value| {
            value.clamp(1, caps::MAX_PAGE_LIMIT as u64) as usize
        });
    let (total, matched, page, next_offset, byte_capped, counts) = {
        let Some(entities) = event.get_mut("entities").and_then(Value::as_array_mut) else {
            return Ok(());
        };
        let total = entities.len();
        entities.retain(|entity| {
            name_filter.as_ref().is_none_or(|wanted| {
                entity
                    .get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|name| name.to_lowercase().contains(wanted))
            }) && exact(entity, "category", &category_filter)
                && exact(entity, "kind", &kind_filter)
                && exact(entity, "blueprint_id", &blueprint_filter)
                && bounds.contains(entity.get("position"))
        });
        let matched = entities.len();
        let mut by_kind = std::collections::BTreeMap::<String, u64>::new();
        let mut by_category = std::collections::BTreeMap::<String, u64>::new();
        for entity in entities.iter() {
            let kind = entity
                .get("kind")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .unwrap_or("unknown");
            *by_kind.entry(kind.to_string()).or_default() += 1;
            let category = entity
                .get("category")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .unwrap_or("unknown");
            *by_category.entry(category.to_string()).or_default() += 1;
        }
        let counts = json!({"byKind": by_kind, "byCategory": by_category});
        let counts_len = serde_json::to_string(&counts).map_or(64, |text| text.len());
        let budget = super::events::MAX_PAGE_BYTES.saturating_sub(240 + counts_len);
        let start = offset.min(matched);
        let mut page: Vec<Value> = Vec::new();
        let mut bytes = 0usize;
        let mut index = start;
        while index < matched && page.len() < limit {
            let projected = project_entity(&entities[index], &fields);
            let size = serde_json::to_string(&projected).map_or(0, |text| text.len());
            if !page.is_empty() && bytes + size + 1 > budget {
                break;
            }
            bytes += size + 1;
            page.push(projected);
            index += 1;
        }
        let next_offset = (start + page.len() < matched).then_some(start + page.len());
        let byte_capped = next_offset.is_some() && page.len() < limit;
        (total, matched, page, next_offset, byte_capped, counts)
    };
    if let Some(object) = event.as_object_mut() {
        object.insert("entities".into(), Value::Array(page));
        object.insert("total".into(), json!(total));
        object.insert("matched".into(), json!(matched));
        object.insert("offset".into(), json!(offset));
        object.insert(
            "next_offset".into(),
            next_offset.map_or(Value::Null, |value| json!(value)),
        );
        object.insert("truncated".into(), Value::Bool(next_offset.is_some()));
        object.insert("byte_capped".into(), Value::Bool(byte_capped));
        if next_offset.is_some() {
            object.insert("hint".into(), Value::String(caps::TRUNCATED_HINT.into()));
        }
        object.insert("counts".into(), counts);
    }
    Ok(())
}

/// Projects an `entity_list` event to one entity, keeping its full fields.
fn shape_get_entity(event: &mut Value, args: &Value) -> bool {
    let wanted = args.get("id").and_then(Value::as_u64);
    let Some(object) = event.as_object_mut() else {
        return false;
    };
    let entities = object.get("entities").and_then(Value::as_array);
    let total = entities.map_or(0, Vec::len);
    let entity = wanted.and_then(|id| {
        entities?
            .iter()
            .find(|entity| entity.get("id").and_then(Value::as_u64) == Some(id))
            .map(|entity| {
                let material = super::material_report::entity_material(entity);
                let mut full = entity.clone();
                if let Some(object) = full.as_object_mut() {
                    object.insert("material".to_string(), material);
                }
                full
            })
    });
    let found = entity.is_some();
    object.remove("entities");
    object.insert("entity".into(), entity.unwrap_or(Value::Null));
    object.insert("found".into(), Value::Bool(found));
    object.insert("total".into(), json!(total));
    if let Some(id) = wanted {
        object.insert("requestedId".into(), json!(id));
    }
    if !found {
        let message = match wanted {
            Some(id) => format!("entity {id} not found in the active scene"),
            None => "get_entity requires an integer 'id'".to_string(),
        };
        object.insert("error".into(), Value::String(message));
    }
    found
}

fn screenshot_result(
    mut value: Value,
    event: Option<Value>,
    timed_out: bool,
) -> Result<Value, JsonRpcError> {
    let Some(event) = event else {
        let path = value
            .get("path")
            .and_then(Value::as_str)
            .map(str::to_string);
        if let Some(path) = path {
            let _ = std::fs::remove_file(&path);
        }
        if let Value::Object(map) = &mut value {
            map.insert("event".into(), Value::Null);
            map.insert("timedOut".into(), Value::Bool(true));
            map.insert("waitFor".into(), Value::String("viewport_captured".into()));
        }
        return Ok(tool_ok(value, true));
    };

    let event_error = event
        .get("error")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let path = event
        .get("path")
        .and_then(Value::as_str)
        .or_else(|| value.get("path").and_then(Value::as_str))
        .unwrap_or_default()
        .to_string();

    if let Some(err) = event_error {
        if !path.is_empty() {
            let _ = std::fs::remove_file(&path);
        }
        return Ok(tool_error(format!("viewport capture failed: {err}")));
    }
    if path.is_empty() {
        return Ok(tool_error("viewport_captured event missing path".into()));
    }

    let meta = match std::fs::metadata(&path) {
        Ok(m) => m,
        Err(err) => {
            let _ = std::fs::remove_file(&path);
            return Ok(tool_error(format!("screenshot file not readable: {err}")));
        }
    };
    if meta.len() > MAX_SCREENSHOT_BYTES {
        let _ = std::fs::remove_file(&path);
        return Ok(tool_error(format!(
            "screenshot too large: {} bytes (max {})",
            meta.len(),
            MAX_SCREENSHOT_BYTES
        )));
    }
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(err) => {
            let _ = std::fs::remove_file(&path);
            return Ok(tool_error(format!("screenshot read failed: {err}")));
        }
    };
    let _ = std::fs::remove_file(&path);
    let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
    let width = event.get("width").and_then(Value::as_u64);
    let height = event.get("height").and_then(Value::as_u64);
    let text = serde_json::to_string(&json!({
        "ok": true,
        "path": path,
        "width": width,
        "height": height,
        "bytes": bytes.len(),
        "timedOut": timed_out,
        "event": "viewport_captured"
    }))
    .unwrap_or_else(|_| "{\"ok\":true}".to_string());

    Ok(json!({
        "content": [
            {"type":"text","text": text},
            {"type":"image","data": data, "mimeType": "image/png"}
        ],
        "isError": false
    }))
}

fn tool_ok(value: Value, is_error: bool) -> Value {
    let text = value.to_string();
    json!({
        "content": [{"type":"text","text": text}],
        "isError": is_error
    })
}

fn tool_error(message: String) -> Value {
    json!({
        "content": [{"type":"text","text": message}],
        "isError": true
    })
}

fn jsonrpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": code, "message": message}
    })
}

#[cfg(test)]
#[path = "protocol_tests.rs"]
mod tests;
