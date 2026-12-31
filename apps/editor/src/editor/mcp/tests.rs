use serde_json::json;

use super::catalog;
use super::events::EventLog;
use super::protocol::handle_rpc_with_log;
use super::state::{parse_sections, snapshot};
use super::validate::validate_engine_command;
use crate::editor::app::EditorApp;
use crate::editor::cli::Cli;

#[test]
fn catalog_tools_have_unique_names() {
    let tools = catalog::tools();
    let mut names = std::collections::BTreeSet::new();
    for tool in tools {
        let name = tool["name"].as_str().unwrap().to_string();
        assert!(tool["inputSchema"].is_object());
        assert!(names.insert(name));
    }
}

#[test]
fn validate_accepts_and_rejects_commands() {
    assert!(validate_engine_command(true, &json!({"cmd":"export_save_snapshot"})).is_ok());
    assert!(validate_engine_command(false, &json!({"cmd":"export_save_snapshot"})).is_ok());
    assert!(validate_engine_command(true, &json!({"cmd":"missing"})).is_err());
    assert!(validate_engine_command(true, &json!("nope")).is_err());
}

#[test]
fn event_log_snapshot_and_wait() {
    let log = EventLog::new();
    log.record(json!({"event":"a","value":1}));
    log.record(json!({"event":"b","value":2}));
    let snap = log.snapshot(0, 10, Some("b"));
    let events = snap["events"].as_array().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["event"], "b");
    assert_eq!(events[0]["mcpSeq"], 2);

    let outcome = log.wait_for("b", None, 1, std::time::Duration::from_millis(10));
    assert!(!outcome.timed_out);
    assert_eq!(outcome.matched.unwrap()["value"], 2);

    let timeout = log.wait_for("never", None, 0, std::time::Duration::from_millis(10));
    assert!(timeout.timed_out);
}

#[test]
fn event_log_snapshot_returns_most_recent_window_in_order() {
    let log = EventLog::new();
    for i in 1..=5 {
        log.record(json!({"event":"tick","i":i}));
    }
    let snap = log.snapshot(0, 3, None);
    let events = snap["events"].as_array().unwrap();
    assert_eq!(events.len(), 3);
    assert_eq!(events[0]["i"], 3);
    assert_eq!(events[1]["i"], 4);
    assert_eq!(events[2]["i"], 5);
    assert_eq!(events[0]["mcpSeq"], 3);
    assert_eq!(snap["latestSeq"], 5);
    assert_eq!(snap["truncated"], true);
    assert_eq!(snap["hint"], crate::editor::mcp::caps::TRUNCATED_HINT);

    let filtered = log.snapshot(2, 10, Some("tick"));
    let filtered_events = filtered["events"].as_array().unwrap();
    assert_eq!(filtered_events.len(), 3);
    assert_eq!(filtered_events[0]["mcpSeq"], 3);
    assert_eq!(filtered_events[2]["mcpSeq"], 5);
}

#[test]
fn protocol_initialize_and_tools_call() {
    let log = EventLog::new();
    log.record(json!({"event":"save_snapshot_ready"}));
    let mut call_ui = |_tool: &str, _args: &serde_json::Value| -> Result<super::UiResult, String> {
        Ok(super::UiResult {
            value: json!({"accepted":1}),
            baseline_seq: 0,
        })
    };

    let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}});
    let resp = handle_rpc_with_log(&init, &mut call_ui, &log).unwrap();
    assert_eq!(resp["result"]["protocolVersion"], "2025-11-25");

    let list = json!({"jsonrpc":"2.0","id":2,"method":"tools/list"});
    let resp = handle_rpc_with_log(&list, &mut call_ui, &log).unwrap();
    assert!(resp["result"]["tools"].as_array().unwrap().len() >= 5);

    let call = json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"engine_events","arguments":{"limit":10}}});
    let resp = handle_rpc_with_log(&call, &mut call_ui, &log).unwrap();
    assert_eq!(resp["result"]["isError"], false);
    assert!(
        resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("save_snapshot_ready")
    );

    let notif = json!({"jsonrpc":"2.0","method":"notifications/initialized","params":{}});
    assert!(handle_rpc_with_log(&notif, &mut call_ui, &log).is_none());
}

#[test]
fn state_snapshot_defaults() {
    let app = EditorApp::new(Cli::default());
    let value = snapshot(&app, false, None);
    assert!(value.get("editor").is_some());
    assert!(value.get("world").is_none());
    assert!(value.get("scenes").is_none());
    let subset = snapshot(&app, false, Some(&["world".to_string()]));
    assert!(subset.get("world").is_some());
    assert!(subset.get("editor").is_none());
    let parsed = parse_sections(Some(&json!(["editor", "world"]))).unwrap();
    assert_eq!(parsed.len(), 2);
}
