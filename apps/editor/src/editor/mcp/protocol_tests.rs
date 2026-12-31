use super::*;
use crate::editor::mcp::caps;
use crate::editor::mcp::events::EventLog;

fn call_ok(_tool: &str, _args: &Value) -> Result<UiResult, String> {
    Ok(UiResult {
        value: json!({"ok":true}),
        baseline_seq: 0,
    })
}

#[test]
fn initialize_negotiates_version() {
    let log = EventLog::new();
    let mut call = call_ok;
    let req = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}});
    let resp = handle_rpc_with_log(&req, &mut call, &log).unwrap();
    assert_eq!(resp["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(resp["result"]["serverInfo"]["name"], "rai-engine");
}

#[test]
fn tools_list_has_tools() {
    let log = EventLog::new();
    let mut call = call_ok;
    let req = json!({"jsonrpc":"2.0","id":2,"method":"tools/list"});
    let resp = handle_rpc_with_log(&req, &mut call, &log).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == "state"));
    assert!(tools.iter().any(|t| t["name"] == "logs"));
    assert!(tools.iter().any(|t| t["name"] == "describe_command"));
    assert!(tools.iter().any(|t| t["name"] == "list_entities"));
    assert!(tools.iter().any(|t| t["name"] == "list_particle_emitters"));
    assert!(tools.iter().any(|t| t["name"] == "get_entity"));
    assert!(tools.iter().any(|t| t["name"] == "screenshot"));
    assert!(tools.iter().any(|t| t["name"] == "agent_camera"));
    assert!(tools.iter().any(|t| t["name"] == "list_asset_files"));
}

#[test]
fn unknown_method_errors() {
    let log = EventLog::new();
    let mut call = call_ok;
    let req = json!({"jsonrpc":"2.0","id":3,"method":"nope"});
    let resp = handle_rpc_with_log(&req, &mut call, &log).unwrap();
    assert_eq!(resp["error"]["code"], -32601);
}

#[test]
fn notification_returns_none() {
    let log = EventLog::new();
    let mut call = call_ok;
    let req = json!({"jsonrpc":"2.0","method":"notifications/initialized","params":{}});
    assert!(handle_rpc_with_log(&req, &mut call, &log).is_none());
}

#[test]
fn batch_skips_notifications() {
    let log = EventLog::new();
    let mut call = call_ok;
    let req = json!([
        {"jsonrpc":"2.0","method":"notifications/initialized","params":{}},
        {"jsonrpc":"2.0","id":1,"method":"ping"}
    ]);
    let resp = handle_rpc_with_log(&req, &mut call, &log).unwrap();
    let arr = resp.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["id"], 1);
}

#[test]
fn entity_list_filters_projects_and_reports_truncation() {
    let mut event = json!({"event":"entity_list","entities":[
        {"id":1,"name":"Red Door","category":"object","kind":"model","model_path":"model_door","position":[1.0,2.0,3.0],"rotation":[0.0,0.0,0.0,1.0],"scale":[1.0,1.0,1.0],"has_script":true,"physics_enabled":false},
        {"id":2,"name":"Floor","category":"environment","kind":"scenario","position":[0.0,0.0,0.0],"rotation":[0.0,0.0,0.0,1.0],"scale":[1.0,1.0,1.0],"has_script":false,"physics_enabled":true}
    ]});
    shape_entity_list(&mut event, &json!({"name":"door"})).unwrap();
    assert_eq!(event["entities"].as_array().unwrap().len(), 1);
    assert_eq!(event["entities"][0]["name"], "Red Door");
    assert!(event["entities"][0].get("has_script").is_none());
    assert!(event["entities"][0].get("rotation").is_none());
    assert_eq!(event["total"], 2);
    assert_eq!(event["matched"], 1);
    assert_eq!(event["offset"], 0);
    assert!(event["next_offset"].is_null());
    assert_eq!(event["truncated"], false);

    let mut event = json!({"entities":[
        {"id":1,"name":"A","kind":"model"},
        {"id":2,"name":"B","kind":"model"}
    ]});
    shape_entity_list(&mut event, &json!({"limit":1})).unwrap();
    assert_eq!(event["entities"].as_array().unwrap().len(), 1);
    assert_eq!(event["matched"], 2);
    assert_eq!(event["next_offset"], 1);
    assert_eq!(event["truncated"], true);
    assert_eq!(event["byte_capped"], false);
    assert_eq!(event["counts"]["byKind"]["model"], 2);
    assert_eq!(event["hint"], crate::editor::mcp::caps::TRUNCATED_HINT);
}

#[test]
fn entity_list_defaults_to_a_small_page_and_caps_limit() {
    let entities: Vec<Value> = (0..(caps::DEFAULT_PAGE_LIMIT + 15))
        .map(|id| json!({"id": id, "name": format!("E{id}"), "kind": "model"}))
        .collect();
    let mut event = json!({"entities": entities});
    shape_entity_list(&mut event, &json!({})).unwrap();
    assert_eq!(
        event["entities"].as_array().unwrap().len(),
        caps::DEFAULT_PAGE_LIMIT
    );
    assert_eq!(event["matched"], json!(caps::DEFAULT_PAGE_LIMIT + 15));
    assert_eq!(event["next_offset"], json!(caps::DEFAULT_PAGE_LIMIT));
    assert_eq!(event["hint"], caps::TRUNCATED_HINT);

    let entities: Vec<Value> = (0..(caps::MAX_PAGE_LIMIT + 10))
        .map(|id| json!({"id": id, "name": format!("E{id}"), "kind": "model"}))
        .collect();
    let mut event = json!({"entities": entities});
    shape_entity_list(&mut event, &json!({"limit": 9999, "fields": ["id"]})).unwrap();
    assert_eq!(
        event["entities"].as_array().unwrap().len(),
        caps::MAX_PAGE_LIMIT
    );
    assert_eq!(event["next_offset"], json!(caps::MAX_PAGE_LIMIT));
    assert_eq!(event["byte_capped"], false);
}

#[test]
fn entity_list_selects_fields_filters_box_and_paginates() {
    let entity = |id: u32, name: &str, x: f32| {
        json!({
            "id": id,
            "name": name,
            "kind": "model",
            "category": "object",
            "position": [x, 0.0, 0.0],
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "scale": [1.0, 1.0, 1.0],
            "box_shape": {
                "shape": "cube", "width": 2.0, "height": 3.0, "depth": 4.0,
                "texture_path": "library:stone", "collision": true,
                "color": [1.0, 0.5, 0.25, 1.0], "texture_repeat": [2.0, 3.0]
            },
            "physics_enabled": true,
            "physics_type": "static",
            "interactable": true
        })
    };
    let mut event = json!({"entities":[entity(1,"A",1.0), entity(2,"B",5.0), entity(3,"C",9.0)]});
    shape_entity_list(
        &mut event,
        &json!({
            "min": [0.0, -1.0, -1.0],
            "max": [6.0, 1.0, 1.0],
            "fields": ["id", "box_shape", "physics", "interactable"]
        }),
    )
    .unwrap();
    assert_eq!(event["matched"], 2);
    assert_eq!(event["entities"].as_array().unwrap().len(), 2);
    let first = &event["entities"][0];
    assert_eq!(first["box_shape"]["shape"], "cube");
    assert_eq!(first["box_shape"]["width"], 2.0);
    assert_eq!(first["box_shape"]["texture"], "library:stone");
    assert_eq!(first["box_shape"]["collision"], true);
    assert_eq!(first["box_shape"]["color"], json!([1.0, 0.5, 0.25, 1.0]));
    assert_eq!(first["box_shape"]["texture_repeat"], json!([2.0, 3.0]));
    assert_eq!(first["physics"]["enabled"], true);
    assert_eq!(first["physics"]["type"], "static");
    assert_eq!(first["interactable"], true);
    assert!(first.get("position").is_none());
    assert!(first.get("name").is_none());

    let mut page = json!({"entities":[entity(1,"A",1.0), entity(2,"B",5.0), entity(3,"C",9.0)]});
    shape_entity_list(
        &mut page,
        &json!({"offset":1, "limit":1, "fields":["id","name"]}),
    )
    .unwrap();
    assert_eq!(page["entities"].as_array().unwrap().len(), 1);
    assert_eq!(page["entities"][0]["id"], 2);
    assert_eq!(page["matched"], 3);
    assert_eq!(page["next_offset"], 2);
    assert_eq!(page["byte_capped"], false);

    let mut bad = json!({"entities":[]});
    assert!(shape_entity_list(&mut bad, &json!({"fields":["nope"]})).is_err());
    assert!(shape_entity_list(&mut bad, &json!({"min":[0.0,0.0]})).is_err());
}

#[test]
fn entity_list_material_field_reports_figures_merged_and_models() {
    let entities = [
        json!({
            "id": 1, "name": "Box", "kind": "model", "merged": false,
            "box_shape": {
                "shape": "cube", "texture": "library:brick",
                "color": [0.8, 0.6, 0.4, 1.0], "texture_repeat": [2.0, 2.0]
            }
        }),
        json!({
            "id": 2, "name": "Merged", "kind": "model", "merged": true,
            "materials": [
                {"index": 0, "texture": "library:brick", "color": [1.0, 1.0, 1.0, 1.0], "texture_repeat": [1.0, 1.0]},
                {"index": 1, "color": [0.2, 0.3, 0.4, 1.0], "texture_repeat": [1.0, 1.0]}
            ],
            "material_count": 18
        }),
        json!({"id": 3, "name": "Door", "kind": "model", "merged": false, "model_path": "model_door"}),
    ];
    let mut event = json!({"entities": entities});
    shape_entity_list(&mut event, &json!({"fields": ["id", "material"]})).unwrap();
    let list = event["entities"].as_array().unwrap();
    assert_eq!(list[0]["material"]["kind"], "figure");
    assert_eq!(list[0]["material"]["texture"], "library:brick");
    assert_eq!(list[0]["material"]["color"], json!([0.8, 0.6, 0.4, 1.0]));
    assert_eq!(list[0]["material"]["texture_repeat"], json!([2.0, 2.0]));
    assert_eq!(list[1]["material"]["kind"], "merged");
    assert_eq!(list[1]["material"]["materials"][1]["index"], 1);
    assert_eq!(list[1]["material"]["total"], 18);
    assert_eq!(list[1]["material"]["truncated"], true);
    assert_eq!(list[2]["material"]["kind"], "imported_model");
    assert_eq!(list[2]["material"]["model"], "model_door");
    assert!(list[0].get("box_shape").is_none());
}

#[test]
fn get_entity_includes_derived_material() {
    let mut event = json!({"entities": [
        {
            "id": 4, "name": "Box", "merged": false,
            "box_shape": {
                "shape": "cube", "texture": "library:stone",
                "color": [1.0, 1.0, 1.0, 1.0], "texture_repeat": [1.0, 2.0]
            }
        }
    ]});
    assert!(shape_get_entity(&mut event, &json!({"id": 4})));
    let material = &event["entity"]["material"];
    assert_eq!(material["kind"], "figure");
    assert_eq!(material["texture"], "library:stone");
    assert_eq!(material["texture_repeat"], json!([1.0, 2.0]));
}

#[test]
fn entity_list_caps_pages_by_bytes_and_continues_without_gaps() {
    let entities: Vec<Value> = (0..150)
            .map(|id| json!({"id": id, "name": format!("Entity_{id}"), "kind": "model", "category": "object", "position": [id as f32, 0.0, 0.0]}))
            .collect();
    let mut event = json!({"event": "entity_list", "entities": entities});
    shape_entity_list(&mut event, &json!({"limit": 500})).unwrap();
    let first_page = event["entities"].as_array().unwrap().len();
    assert!(first_page > 0 && first_page < 150);
    assert_eq!(event["next_offset"], first_page);
    assert_eq!(event["byte_capped"], true);
    assert_eq!(event["truncated"], true);
    assert!(
        serde_json::to_string(&event).unwrap().len() <= crate::editor::mcp::events::MAX_PAGE_BYTES
    );
    let mut seen = first_page;
    let mut cursor = event["next_offset"].as_u64();
    while let Some(next) = cursor {
        let entities: Vec<Value> = (0..150)
                .map(|id| json!({"id": id, "name": format!("Entity_{id}"), "kind": "model", "category": "object", "position": [id as f32, 0.0, 0.0]}))
                .collect();
        let mut page = json!({"event": "entity_list", "entities": entities});
        shape_entity_list(&mut page, &json!({"offset": next, "limit": 500})).unwrap();
        seen += page["entities"].as_array().unwrap().len();
        cursor = page["next_offset"].as_u64();
    }
    assert_eq!(seen, 150);
}

#[test]
fn engine_events_pages_and_reports_has_more_and_last_seq() {
    let log = EventLog::new();
    for i in 1..=5 {
        log.record(json!({"event": "tick", "i": i}));
    }
    log.record(json!({"event": "other"}));
    let mut call = call_ok;
    let req = json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"engine_events","arguments":{"event":"tick","limit":2,"after_seq":0}}});
    let resp = handle_rpc_with_log(&req, &mut call, &log).unwrap();
    let first: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(first["events"].as_array().unwrap().len(), 2);
    assert_eq!(first["events"][0]["mcpSeq"], 1);
    assert_eq!(first["has_more"], true);
    assert_eq!(first["last_seq"], 2);
    assert_eq!(first["hint"], caps::TRUNCATED_HINT);
    let req = json!({"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"engine_events","arguments":{"event":"tick","limit":10,"after_seq": first["last_seq"]}}});
    let resp = handle_rpc_with_log(&req, &mut call, &log).unwrap();
    let second: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let events = second["events"].as_array().unwrap();
    assert_eq!(events.len(), 3);
    assert_eq!(events[0]["mcpSeq"], 3);
    assert_eq!(events[2]["mcpSeq"], 5);
    assert_eq!(second["has_more"], false);
    assert_eq!(second["last_seq"], 5);
}

#[test]
fn engine_events_caps_by_bytes_without_dropping_tail() {
    let log = EventLog::new();
    for i in 1..=20 {
        log.record(json!({"event": "big", "i": i, "pad": "x".repeat(600)}));
    }
    let page = log.page(0, 20, Some("big"));
    let events = page["events"].as_array().unwrap();
    assert!(events.len() < 20);
    assert_eq!(page["has_more"], true);
    assert_eq!(page["byte_capped"], true);
    let last = page["last_seq"].as_u64().unwrap();
    assert_eq!(events.last().unwrap()["mcpSeq"], last);
    let next = log.page(last, 20, Some("big"));
    assert_eq!(next["events"][0]["mcpSeq"], last + 1);
}

#[test]
fn get_entity_projects_one_full_entity_and_reports_missing() {
    let mut event = json!({"event":"entity_list","entities":[
        {"id":1,"name":"Red Door","position":[1.0,2.0,3.0],"rotation":[0.0,0.0,0.0,1.0],"scale":[1.0,1.0,1.0],"has_script":true},
        {"id":2,"name":"Floor","position":[0.0,0.0,0.0],"rotation":[0.0,0.0,0.0,1.0],"scale":[1.0,1.0,1.0]}
    ]});
    assert!(shape_get_entity(&mut event, &json!({"id":1})));
    assert_eq!(event["found"], true);
    assert_eq!(event["total"], 2);
    assert_eq!(event["requestedId"], 1);
    assert_eq!(event["entity"]["name"], "Red Door");
    assert_eq!(event["entity"]["rotation"][3], 1.0);
    assert!(event.get("entities").is_none());
    assert!(event.get("error").is_none());

    let mut missing = json!({"entities":[
        {"id":1,"name":"Red Door"}
    ]});
    assert!(!shape_get_entity(&mut missing, &json!({"id":99})));
    assert_eq!(missing["found"], false);
    assert!(missing["entity"].is_null());
    assert_eq!(missing["error"], "entity 99 not found in the active scene");
}

#[test]
fn get_entity_tool_call_returns_only_the_requested_entity() {
    let log = EventLog::new();
    log.record(json!({"event":"entity_list","entities":[
            {"id":5,"name":"Crate","position":[1.0,2.0,3.0],"rotation":[0.0,0.0,0.0,1.0],"scale":[1.0,1.0,1.0]},
            {"id":6,"name":"Floor"}
        ]}));
    let mut call = |tool: &str, args: &Value| -> Result<UiResult, String> {
        assert_eq!(tool, "get_entity");
        Ok(UiResult {
            value: json!({"ok": true, "requested": "get_entity", "id": args["id"]}),
            baseline_seq: 0,
        })
    };
    let req = json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"get_entity","arguments":{"id":5}}});
    let resp = handle_rpc_with_log(&req, &mut call, &log).unwrap();
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    assert_eq!(resp["result"]["isError"], false);
    assert!(text.contains("\"name\":\"Crate\""));
    assert!(text.contains("\"rotation\":[0.0,0.0,0.0,1.0]"));
    assert!(!text.contains("Floor"));

    let req = json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"get_entity","arguments":{"id":99}}});
    let resp = handle_rpc_with_log(&req, &mut call, &log).unwrap();
    assert_eq!(resp["result"]["isError"], true);
    assert!(
        resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("not found")
    );
}

#[test]
fn still_running_ui_reply_is_a_non_error_accepted_answer() {
    let log = EventLog::new();
    let mut call = |_tool: &str, _args: &Value| -> Result<UiResult, String> {
        Ok(crate::editor::mcp::server::still_running_result(41))
    };
    let req = json!({
        "jsonrpc":"2.0","id":11,"method":"tools/call",
        "params":{"name":"engine_command","arguments":{
            "command":{"cmd":"fuse_entities","ids":[1,2]},
            "wait_for":"entities_merged",
            "timeout_ms":120000
        }}
    });
    let resp = handle_rpc_with_log(&req, &mut call, &log).unwrap();
    assert_eq!(resp["result"]["isError"], false);
    let value: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(value["accepted"], true);
    assert_eq!(value["stillRunning"], true);
    assert_eq!(value["since_seq"], 41);
    assert!(value["message"].as_str().unwrap().contains("do not resend"));
    assert!(value.get("timedOut").is_none());
}

#[test]
fn engine_events_accepts_since_seq_alias() {
    let log = EventLog::new();
    for i in 1..=5 {
        log.record(json!({"event": "tick", "i": i}));
    }
    let mut call = call_ok;
    let req = json!({
        "jsonrpc":"2.0","id":12,"method":"tools/call",
        "params":{"name":"engine_events","arguments":{"event":"tick","since_seq":3,"limit":10}}
    });
    let resp = handle_rpc_with_log(&req, &mut call, &log).unwrap();
    let value: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let events = value["events"].as_array().unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0]["mcpSeq"], 4);
    assert_eq!(events[1]["mcpSeq"], 5);
}

#[test]
fn list_particle_emitters_caps_and_hints_truncation() {
    let log = EventLog::new();
    let emitters: Vec<Value> = (0..(caps::DEFAULT_PAGE_LIMIT + 5))
        .map(|id| json!({"id": id, "material": "sparks"}))
        .collect();
    log.record(json!({"event": "particle_emitter_list", "emitters": emitters}));
    let mut call = |tool: &str, _args: &Value| -> Result<UiResult, String> {
        assert_eq!(tool, "list_particle_emitters");
        Ok(UiResult {
            value: json!({"ok": true, "requested": "list_particle_emitters"}),
            baseline_seq: 0,
        })
    };
    let req = json!({"jsonrpc":"2.0","id":20,"method":"tools/call","params":{"name":"list_particle_emitters","arguments":{}}});
    let resp = handle_rpc_with_log(&req, &mut call, &log).unwrap();
    let value: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let event = &value["event"];
    assert_eq!(
        event["emitters"].as_array().unwrap().len(),
        caps::DEFAULT_PAGE_LIMIT
    );
    assert_eq!(event["total"], json!(caps::DEFAULT_PAGE_LIMIT + 5));
    assert_eq!(event["truncated"], true);
    assert_eq!(event["hint"], caps::TRUNCATED_HINT);
}

#[test]
fn engine_command_results_cap_lists_and_hint_truncation() {
    let log = EventLog::new();
    let warnings: Vec<String> = (0..(caps::MAX_RESULT_ITEMS + 10))
        .map(|i| format!("warning {i}"))
        .collect();
    log.record(json!({"event": "done", "warnings": warnings, "text": "x".repeat(4000)}));
    let mut call = |tool: &str, _args: &Value| -> Result<UiResult, String> {
        assert_eq!(tool, "engine_command");
        let versions: serde_json::Map<String, Value> = (0..(caps::MAX_RESULT_ITEMS + 10))
            .map(|id| (id.to_string(), json!(1)))
            .collect();
        Ok(UiResult {
            value: json!({
                "accepted": 1,
                "commands": [{"cmd": "ping"}],
                "createdIds": (0..(caps::MAX_RESULT_ITEMS + 10)).collect::<Vec<_>>(),
                "versions": versions,
            }),
            baseline_seq: 0,
        })
    };
    let req = json!({"jsonrpc":"2.0","id":21,"method":"tools/call","params":{"name":"engine_command","arguments":{"command":{"cmd":"ping"},"wait_for":"done"}}});
    let resp = handle_rpc_with_log(&req, &mut call, &log).unwrap();
    assert_eq!(resp["result"]["isError"], false);
    let value: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        value["createdIds"].as_array().unwrap().len(),
        caps::MAX_RESULT_ITEMS
    );
    assert_eq!(
        value["versions"].as_object().unwrap().len(),
        caps::MAX_RESULT_ITEMS
    );
    assert_eq!(
        value["event"]["warnings"].as_array().unwrap().len(),
        caps::MAX_RESULT_ITEMS
    );
    assert!(value["event"]["text"].as_str().unwrap().len() < 4000);
    assert_eq!(value["truncated"], true);
    assert_eq!(value["hint"], caps::TRUNCATED_HINT);
}

#[test]
fn engine_events_tool_reads_log() {
    let log = EventLog::new();
    log.record(json!({"event":"save_snapshot_ready","source":"engine"}));
    let mut call = call_ok;
    let req = json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"engine_events","arguments":{"limit":10}}});
    let resp = handle_rpc_with_log(&req, &mut call, &log).unwrap();
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("save_snapshot_ready"));
    assert_eq!(resp["result"]["isError"], false);
}
