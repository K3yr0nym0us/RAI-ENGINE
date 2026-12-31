use super::process::{
    ReapDecision, RegistryEntry, cmd_has_service_port, parse_registry, plan_reap, reap_decision,
    registry_to_json,
};
use super::server::{
    go_credential_id, login_url_from_response, model_is_free, opencode_credential_id,
    parse_model_options,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

// Sanitized fixture replicating the REAL /api/model entry shape:
// `cost` is an object {input,output,cache}, not an array.
fn catalog_entry(id: &str, provider: &str, cost: Value) -> Value {
    json!({
        "id": id,
        "name": id,
        "providerID": provider,
        "type": "chat",
        "enabled": true,
        "capabilities": { "tools": true },
        "cost": cost,
    })
}

#[test]
fn free_detection_accepts_object_and_array_cost_shapes() {
    let object_free = catalog_entry(
        "free-one",
        "opencode",
        json!({ "input": 0, "output": 0, "cache": { "read": 0, "write": 0 } }),
    );
    let array_free = catalog_entry("free-two", "opencode", json!([{ "input": 0 }]));
    let object_paid = catalog_entry(
        "paid-one",
        "opencode-go",
        json!({ "input": 2, "output": 4, "cache": { "read": 0, "write": 0 } }),
    );
    let no_cost = {
        let mut entry = catalog_entry("unknown", "opencode", json!(null));
        entry.as_object_mut().expect("object").remove("cost");
        entry
    };

    assert!(model_is_free(&object_free));
    assert!(model_is_free(&array_free));
    assert!(!model_is_free(&object_paid));
    assert!(!model_is_free(&no_cost));

    // Paid by output (or any later array entry) is never free, even
    // with input == 0.
    let paid_by_output = catalog_entry(
        "paid-output",
        "opencode",
        json!({ "input": 0, "output": 2, "cache": { "read": 0, "write": 0 } }),
    );
    assert!(!model_is_free(&paid_by_output));
    let paid_array_tail = catalog_entry(
        "paid-array",
        "opencode",
        json!([{ "input": 0, "output": 0 }, { "input": 0, "output": 3 }]),
    );
    assert!(!model_is_free(&paid_array_tail));
}

#[test]
fn parse_model_options_filters_and_sorts_free_first() {
    let mut disabled = catalog_entry(
        "off",
        "opencode",
        json!({ "input": 0, "output": 0, "cache": { "read": 0, "write": 0 } }),
    );
    disabled["enabled"] = json!(false);
    let mut other_type = catalog_entry(
        "embed",
        "opencode",
        json!({ "input": 0, "output": 0, "cache": { "read": 0, "write": 0 } }),
    );
    other_type["type"] = json!("embedding");
    let models = vec![
        catalog_entry(
            "paid-one",
            "opencode-go",
            json!({ "input": 2, "output": 4, "cache": { "read": 0, "write": 0 } }),
        ),
        catalog_entry(
            "free-one",
            "opencode",
            json!({ "input": 0, "output": 0, "cache": { "read": 0, "write": 0 } }),
        ),
        catalog_entry("foreign", "anthropic", json!({ "input": 0, "output": 0 })),
        disabled,
        other_type,
    ];

    let options = parse_model_options(&models);

    assert_eq!(options.len(), 2);
    assert_eq!(options[0]["ref"], "opencode/free-one");
    assert_eq!(options[0]["free"], true);
    assert_eq!(options[1]["ref"], "opencode-go/paid-one");
    assert_eq!(options[1]["free"], false);
}

#[test]
fn go_credential_id_prefers_active_and_tolerates_malformed() {
    // Sanitized Credential.Entry shape (id/integrationID/active).
    let connected = json!({
        "data": [
            { "id": "cred-other", "integrationID": "opencode", "label": "x", "active": true, "value": {} },
            { "id": "cred-go-1", "integrationID": "opencode-go", "label": "Go", "active": true, "value": {} },
        ]
    });
    assert_eq!(
        go_credential_id(&connected, true).as_deref(),
        Some("cred-go-1")
    );
    assert_eq!(
        go_credential_id(&connected, false).as_deref(),
        Some("cred-go-1")
    );

    // Inactive-only: not connected (active_only), but disconnect
    // lookup still finds it.
    let inactive_only = json!({
        "data": [
            { "id": "cred-go-old", "integrationID": "opencode-go", "active": false },
        ]
    });
    assert_eq!(go_credential_id(&inactive_only, true), None);
    assert_eq!(
        go_credential_id(&inactive_only, false).as_deref(),
        Some("cred-go-old")
    );

    // Not connected: empty list, other integrations only, malformed.
    assert_eq!(go_credential_id(&json!({ "data": [] }), false), None);
    assert_eq!(
        go_credential_id(
            &json!({ "data": [{ "id": "c1", "integrationID": "opencode", "active": true }] }),
            false
        ),
        None
    );
    assert_eq!(
        go_credential_id(
            &json!({ "data": [{ "integrationID": "opencode-go" }, { "id": 7 }, "junk"] }),
            false
        ),
        None
    );
    assert_eq!(go_credential_id(&json!({}), false), None);

    // Path-unsafe ids (leading dot, dotdot, slashes) never qualify.
    for bad_id in ["..", ".hidden", "../escape", "a/b"] {
        let payload = json!({
            "data": [{ "id": bad_id, "integrationID": "opencode-go", "active": true }]
        });
        assert_eq!(go_credential_id(&payload, false), None, "id {bad_id}");
    }
}

#[test]
fn permission_reply_rejects_unsafe_ids_and_decisions() {
    assert!(super::server::reply_permission("..", "per_1", "once").is_err());
    assert!(super::server::reply_permission("ses_1", "a/b", "once").is_err());
    assert!(super::server::reply_permission("ses_1", "per_1", "maybe").is_err());
}

#[test]
fn opencode_credential_id_detects_active_account_credential() {
    let connected = json!({
        "data": [
            { "id": "cred-go-1", "integrationID": "opencode-go", "active": true },
            { "id": "cred-account", "integrationID": "opencode", "active": true },
        ]
    });
    assert_eq!(
        opencode_credential_id(&connected, true).as_deref(),
        Some("cred-account")
    );
    // Inactive account credential: not connected, but lookup can still find it.
    let inactive = json!({
        "data": [{ "id": "cred-account", "integrationID": "opencode", "active": false }]
    });
    assert_eq!(opencode_credential_id(&inactive, true), None);
    assert_eq!(
        opencode_credential_id(&inactive, false).as_deref(),
        Some("cred-account")
    );
    // Only Go credential or malformed payloads: not connected.
    assert_eq!(
        opencode_credential_id(
            &json!({ "data": [{ "id": "cred-go", "integrationID": "opencode-go", "active": true }] }),
            true
        ),
        None
    );
    assert_eq!(opencode_credential_id(&json!({}), true), None);
}

#[test]
fn login_url_extracts_attempt_url_and_rejects_unsafe_payloads() {
    let response = json!({
        "location": {},
        "data": {
            "attemptID": "attempt-1",
            "url": "https://opencode.ai/console/device",
            "instructions": "Open this URL and enter the code",
            "mode": "auto",
            "time": { "created": 0, "expires": 0 },
        },
    });
    assert_eq!(
        login_url_from_response(&response).as_deref(),
        Some("https://opencode.ai/console/device")
    );
    // Non-http(s) and missing-url payloads never reach the opener.
    assert_eq!(
        login_url_from_response(&json!({ "data": { "url": "javascript:alert(1)" } })),
        None
    );
    assert_eq!(
        login_url_from_response(&json!({ "data": { "attemptID": "x" } })),
        None
    );
    assert_eq!(login_url_from_response(&json!({})), None);
}

fn registry_entry(pid: u32, exe: &str, port: u16) -> RegistryEntry {
    RegistryEntry {
        pid,
        exe: exe.to_string(),
        port,
    }
}

#[test]
fn registry_roundtrip_preserves_entries() {
    let entries = vec![
        registry_entry(4242, r"C:\rai\target-debug\debug\opencode.exe", 4096),
        registry_entry(777, "/opt/rai/opencode", 0),
    ];
    assert_eq!(parse_registry(&registry_to_json(&entries)), entries);
}

#[test]
fn registry_parse_tolerates_corrupt_and_malformed_entries() {
    assert!(parse_registry("not json").is_empty());
    assert!(parse_registry("{}").is_empty());
    assert!(parse_registry("[]").is_empty());
    let text = r#"[
        {"pid": 10, "exe": "C:\\rai\\opencode.exe", "port": 4096},
        {"pid": 0, "exe": "C:\\rai\\opencode.exe"},
        {"exe": "C:\\rai\\opencode.exe"},
        {"pid": "bad", "exe": "C:\\rai\\opencode.exe"},
        {"pid": 20, "exe": ""}
    ]"#;
    let parsed = parse_registry(text);
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].pid, 10);
    assert_eq!(parsed[0].port, 4096);
}

#[test]
fn reap_decision_kills_only_when_live_image_matches_registered_exe() {
    let ours = registry_entry(100, r"C:\rai\target-debug\debug\opencode.exe", 4096);
    // Dead pid: discard, nothing to kill.
    assert_eq!(reap_decision(&ours, None), ReapDecision::Discard);
    // Alive with the exact registered image: kill.
    assert_eq!(
        reap_decision(
            &ours,
            Some(Path::new(r"C:\rai\target-debug\debug\opencode.exe"))
        ),
        ReapDecision::Kill
    );
    // Pid reused by another program: discard, never kill.
    assert_eq!(
        reap_decision(&ours, Some(Path::new(r"C:\Windows\System32\notepad.exe"))),
        ReapDecision::Discard
    );
    // A different OpenCode binary (user desktop/npm install): discard.
    assert_eq!(
        reap_decision(
            &ours,
            Some(Path::new(r"C:\Users\x\AppData\Roaming\npm\opencode.exe"))
        ),
        ReapDecision::Discard
    );
}

#[cfg(windows)]
#[test]
fn reap_decision_tolerates_windows_case_and_extended_prefix() {
    let ours = registry_entry(100, r"C:\rai\target-debug\debug\opencode.exe", 4096);
    assert_eq!(
        reap_decision(
            &ours,
            Some(Path::new(r"C:\RAI\TARGET-DEBUG\DEBUG\OPENCODE.EXE"))
        ),
        ReapDecision::Kill
    );
    assert_eq!(
        reap_decision(
            &ours,
            Some(Path::new(r"\\?\C:\rai\target-debug\debug\opencode.exe"))
        ),
        ReapDecision::Kill
    );
}

#[test]
fn plan_reap_partitions_kill_and_discard() {
    let entries = vec![
        registry_entry(100, r"C:\rai\opencode.exe", 4096),
        registry_entry(200, r"C:\rai\opencode.exe", 4097),
        registry_entry(300, r"C:\rai\opencode.exe", 4098),
        registry_entry(400, r"C:\rai\opencode.exe", 4099),
    ];
    let mut live = std::collections::HashMap::new();
    live.insert(100, Some(PathBuf::from(r"C:\rai\opencode.exe")));
    live.insert(200, None);
    live.insert(300, Some(PathBuf::from(r"C:\other\app.exe")));
    // 400 absent from the snapshot: treated as dead.
    let (kill, discard) = plan_reap(&entries, &live);
    assert_eq!(kill, vec![100]);
    assert_eq!(discard, vec![200, 300, 400]);
}

#[test]
fn service_port_detection_requires_serve_service_and_exact_port() {
    use std::ffi::OsString;
    let cmd = |parts: &[&str]| -> Vec<OsString> { parts.iter().map(OsString::from).collect() };
    assert!(cmd_has_service_port(
        &cmd(&["opencode", "serve", "--service", "--port", "4096"]),
        "4096"
    ));
    assert!(!cmd_has_service_port(
        &cmd(&["opencode", "serve", "--service", "--port", "40960"]),
        "4096"
    ));
    assert!(!cmd_has_service_port(
        &cmd(&["opencode", "serve", "--port", "4096"]),
        "4096"
    ));
    assert!(!cmd_has_service_port(
        &cmd(&["opencode", "--port", "4096"]),
        "4096"
    ));
}

#[test]
fn system_opencode_resolution_prefers_path_and_falls_back_to_default_install() {
    let root = std::env::temp_dir().join(format!("rai-opencode-resolve-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let empty_dir = root.join("empty");
    let path_dir = root.join("path-bin");
    let home = root.join("home");
    let default_dir = home.join(".opencode").join("bin");
    for dir in [&empty_dir, &path_dir, &default_dir] {
        std::fs::create_dir_all(dir).expect("temp dir");
    }
    let exe_name = if cfg!(windows) {
        "opencode.exe"
    } else {
        "opencode"
    };
    let empty_path = std::env::join_paths([empty_dir.as_os_str()]).expect("empty PATH");
    assert_eq!(
        super::paths::resolve_opencode_exe(Some(empty_path.as_os_str()), Some(&home)),
        None
    );

    let home_exe = default_dir.join(exe_name);
    std::fs::write(&home_exe, b"exe").expect("default exe");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&home_exe, std::fs::Permissions::from_mode(0o755))
            .expect("chmod default exe");
    }
    assert_eq!(
        super::paths::resolve_opencode_exe(Some(empty_path.as_os_str()), Some(&home)),
        Some(home_exe)
    );

    let path_exe = path_dir.join(exe_name);
    std::fs::write(&path_exe, b"exe").expect("path exe");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&path_exe, std::fs::Permissions::from_mode(0o755))
            .expect("chmod path exe");
    }
    let path_var = std::env::join_paths([path_dir.as_os_str()]).expect("PATH");
    assert_eq!(
        super::paths::resolve_opencode_exe(Some(path_var.as_os_str()), Some(&home)),
        Some(path_exe)
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(windows)]
#[test]
fn system_opencode_resolution_follows_npm_cmd_shim() {
    let root = std::env::temp_dir().join(format!("rai-opencode-npm-shim-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let bin_dir = root.join("npm-bin");
    let target_dir = bin_dir
        .join("node_modules")
        .join("@opencode")
        .join("cli")
        .join("bin");
    std::fs::create_dir_all(&target_dir).expect("target dir");
    let target = target_dir.join("opencode.exe");
    std::fs::write(&target, b"exe").expect("target exe");
    std::fs::write(bin_dir.join("opencode.cmd"), b"@echo off\n").expect("cmd shim");
    let path_var = std::env::join_paths([bin_dir.as_os_str()]).expect("PATH");
    assert_eq!(
        super::paths::resolve_opencode_exe(Some(path_var.as_os_str()), None),
        Some(target)
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn project_scopes_are_stable_per_root_and_ephemeral_for_new_projects() {
    use super::project_scope::{ProjectScope, key_for_root, normalize_project_root};

    let root = std::env::temp_dir().join(format!("rai-scope-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("temp project root");
    let normalized = normalize_project_root(&root);
    let with_slash = normalize_project_root(&root.join(""));
    assert_eq!(normalized, with_slash);
    assert!(!normalized.contains('\\'));

    let first = ProjectScope::for_project(Some(&root));
    let second = ProjectScope::for_project(Some(&root));
    assert_eq!(first, second);
    assert!(first.durable);
    assert_eq!(first.key, key_for_root(&normalized));

    let other = ProjectScope::for_normalized_root("c:/games/other-project".to_string());
    assert_ne!(first.key, other.key);
    let ephemeral_a = ProjectScope::ephemeral();
    let ephemeral_b = ProjectScope::ephemeral();
    assert!(!ephemeral_a.durable);
    assert_ne!(ephemeral_a.key, ephemeral_b.key);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn opencode_config_emits_mcp_bridge_and_permissions() {
    let mcp_exe = Path::new("C:/tools/rai_engine_mcp.exe");
    let discovery =
        Path::new("C:/Users/test/AppData/Roaming/RAI-ENGINE/runtime/rai-engine-mcp.json");
    let value: serde_json::Value =
        serde_json::from_str(&super::paths::opencode_config(mcp_exe, discovery))
            .expect("config json");

    assert_eq!(value["default_agent"], "rai-assistant");
    assert_eq!(value["mcp"]["servers"]["rai_engine"]["type"], "local");
    assert_eq!(
        value["mcp"]["servers"]["rai_engine"]["command"][0],
        "C:/tools/rai_engine_mcp.exe"
    );
    assert_eq!(
        value["mcp"]["servers"]["rai_engine"]["environment"]["RAI_MCP_DISCOVERY"],
        "C:/Users/test/AppData/Roaming/RAI-ENGINE/runtime/rai-engine-mcp.json"
    );
    assert_eq!(value["mcp"]["servers"]["rai_engine"]["codemode"], false);
    assert_eq!(value["mcp"]["servers"]["rai_engine"]["protocol"], "legacy");

    let permissions = value["permissions"].as_array().expect("permissions array");
    assert!(permissions.iter().any(|entry| {
        entry["action"] == "rai_engine_*" && entry["resource"] == "*" && entry["effect"] == "allow"
    }));
    assert!(permissions.iter().any(|entry| {
        entry["action"] == "playwright_*" && entry["resource"] == "*" && entry["effect"] == "ask"
    }));
    for action in ["rai_engine_agent_camera", "rai_engine_screenshot"] {
        let ask = permissions
            .iter()
            .position(|entry| {
                entry["action"] == action && entry["resource"] == "*" && entry["effect"] == "ask"
            })
            .expect("camera permission must ask");
        let allow = permissions
            .iter()
            .position(|entry| {
                entry["action"] == "rai_engine_*"
                    && entry["resource"] == "*"
                    && entry["effect"] == "allow"
            })
            .expect("engine wildcard allow");
        assert!(ask > allow, "{action} ask must override rai_engine_* allow");
    }
    assert!(permissions.iter().any(|entry| {
        entry["action"] == "subagent"
            && entry["resource"] == "researcher"
            && entry["effect"] == "allow"
    }));
    assert!(permissions.iter().any(|entry| {
        entry["action"] == "subagent"
            && entry["resource"] == "builder"
            && entry["effect"] == "allow"
    }));
    assert!(permissions.iter().any(|entry| {
        entry["action"] == "read" && entry["resource"] == "docs/ai/**" && entry["effect"] == "allow"
    }));
    assert!(
        !permissions
            .iter()
            .any(|entry| entry["action"] == "rai_ui_*")
    );
    let playwright = &value["mcp"]["servers"]["playwright"];
    assert_eq!(playwright["type"], "local");
    assert_eq!(playwright["codemode"], false);
    assert_eq!(playwright["command"][0], "npx");
    assert_eq!(playwright["command"][2], "@playwright/mcp@latest");
    let researcher = &value["agents"]["researcher"];
    assert_eq!(researcher["mode"], "subagent");
    assert!(researcher["permissions"].as_array().is_some_and(|rules| {
        rules
            .iter()
            .any(|rule| rule["action"] == "playwright_*" && rule["effect"] == "ask")
            && rules
                .iter()
                .any(|rule| rule["action"] == "*" && rule["effect"] == "deny")
    }));
    let builder = &value["agents"]["builder"];
    assert_eq!(builder["mode"], "subagent");
    assert!(builder["permissions"].as_array().is_some_and(|rules| {
        rules
            .iter()
            .any(|rule| rule["action"] == "rai_engine_*" && rule["effect"] == "allow")
            && rules
                .iter()
                .any(|rule| rule["action"] == "rai_engine_agent_camera" && rule["effect"] == "ask")
            && rules
                .iter()
                .any(|rule| rule["action"] == "rai_engine_screenshot" && rule["effect"] == "ask")
    }));
    assert!(value.get("plugins").is_none());
    let serialized = value.to_string();
    assert!(!serialized.contains("rai-ui"));
}

#[test]
fn opencode_config_preserves_windows_style_paths() {
    let mcp_exe = Path::new(r"C:\Program Files\RAI-ENGINE\rai_engine_mcp.exe");
    let discovery =
        Path::new(r"C:\Users\tester\AppData\Roaming\RAI-ENGINE\runtime\rai-engine-mcp.json");
    let value: serde_json::Value =
        serde_json::from_str(&super::paths::opencode_config(mcp_exe, discovery))
            .expect("config json");
    assert_eq!(
        value["mcp"]["servers"]["rai_engine"]["command"][0],
        r"C:\Program Files\RAI-ENGINE\rai_engine_mcp.exe"
    );
    assert_eq!(
        value["mcp"]["servers"]["rai_engine"]["environment"]["RAI_MCP_DISCOVERY"],
        r"C:\Users\tester\AppData\Roaming\RAI-ENGINE\runtime\rai-engine-mcp.json"
    );
}
