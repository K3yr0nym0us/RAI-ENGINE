use super::backend::protocol::{
    ChatSession, chronological_all, chronological_assistant, finish_error, history_from_messages,
    idle_result, latest_idle, message_has_pending_tools, message_text, parse_child_session_ids,
    parse_permissions, session_info_valid, turn_finished,
};
use super::*;
use crate::editor::app::EditorApp;
use crate::editor::cli::{Cli, Locale};
use serde_json::json;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

fn chat_session() -> ChatSession {
    ChatSession {
        id: "ses_1".to_string(),
        agent: "rai-assistant".to_string(),
        model: "opencode/model".to_string(),
    }
}

fn drain(state: &mut AssistantState) {
    for _ in 0..200 {
        state.poll();
        if !state.status.is_busy() {
            break;
        }
    }
}

fn test_app() -> EditorApp {
    EditorApp::new(Cli::default())
}

#[test]
fn reply_tags_are_split_from_the_visible_text() {
    let (text, commands) =
        parse_reply("Open the panel.\nOPEN_ACCORDION:scenes\nHIGHLIGHT:accordion-scenes");

    assert_eq!(text, "Open the panel.");
    assert_eq!(
        commands,
        vec![CommandKind::OpenPanel {
            key: "scenes".to_string()
        }]
    );
}

#[test]
fn tags_are_found_anywhere_and_aliases_are_normalized() {
    let (text, commands) =
        parse_reply("Abre OPEN_ACCORDION=tools y también OPEN_ACCORDION:accordion-controls");

    assert_eq!(
        commands,
        vec![
            CommandKind::OpenPanel {
                key: "herramientas".to_string()
            },
            CommandKind::OpenPanel {
                key: "controles".to_string()
            }
        ]
    );
    assert!(!text.contains("OPEN_ACCORDION"));
}

#[test]
fn thinking_blocks_are_never_displayed_or_executed() {
    let (text, commands) = parse_reply("<thinking>OPEN_ACCORDION:scenes</thinking>The answer.");
    assert_eq!(text, "The answer.");
    assert!(commands.is_empty());

    let (text, commands) = parse_reply("<redacted_thinking>secret</redacted_thinking>Hi");
    assert_eq!(text, "Hi");
    assert!(commands.is_empty());
}

#[test]
fn unknown_tags_never_become_commands() {
    let (text, commands) = parse_reply("Hello\nOPEN_ACCORDION:shell");

    assert_eq!(text, "Hello");
    assert!(commands.is_empty());
}

#[test]
fn stub_streams_a_reply_until_finished() {
    let mut state = AssistantState {
        input: "hello".to_string(),
        ..AssistantState::default()
    };

    state.send(Locale::parse("en"));
    assert_eq!(state.status, ChatStatus::Loading);

    drain(&mut state);
    assert_eq!(state.status, ChatStatus::Idle);
    assert_eq!(state.messages.len(), 2);
    assert_eq!(state.messages[0].role, Role::User);
    assert_eq!(state.messages[1].role, Role::Assistant);
    assert!(!state.messages[1].text.is_empty());
    assert!(!state.messages[1].streaming);
}

#[test]
fn separate_assistant_messages_get_separate_bubbles() {
    let mut state = AssistantState::default();
    state.apply_events(vec![
        AssistantEvent::MessageDelta {
            message_id: "msg_1".to_string(),
            text: "Voy a revisar la casa.".to_string(),
        },
        AssistantEvent::MessageDelta {
            message_id: "msg_1".to_string(),
            text: "\n\nPrimero miro las entidades.".to_string(),
        },
        AssistantEvent::MessageDelta {
            message_id: "msg_2".to_string(),
            text: "La lista muestra ventanas.".to_string(),
        },
        AssistantEvent::Finished(Ok(())),
    ]);

    assert_eq!(state.messages.len(), 2);
    assert_eq!(
        state.messages[0].text,
        "Voy a revisar la casa.\n\nPrimero miro las entidades."
    );
    assert_eq!(state.messages[1].text, "La lista muestra ventanas.");
    assert!(state.messages.iter().all(|message| !message.streaming));
}

#[test]
fn text_parts_of_one_message_keep_a_blank_line_between_them() {
    let message = json!({
        "id": "m1",
        "type": "assistant",
        "content": [
            { "type": "text", "text": "First block." },
            { "type": "text", "text": "Second block." }
        ]
    });
    assert_eq!(message_text(&message), "First block.\n\nSecond block.");
}

#[test]
fn cancel_keeps_the_streamed_text() {
    let mut state = AssistantState {
        input: "hello".to_string(),
        ..AssistantState::default()
    };
    state.send(Locale::parse("en"));
    state.poll();
    let streamed = state
        .messages
        .last()
        .expect("assistant bubble")
        .text
        .clone();
    assert!(!streamed.is_empty());

    state.cancel();

    let last = state.messages.last().expect("assistant bubble");
    assert_eq!(state.status, ChatStatus::Idle);
    assert_eq!(last.text, streamed);
    assert!(!last.streaming);
}

#[test]
fn streaming_display_hides_thinking_and_tags_without_touching_the_raw_text() {
    let message = ChatMessage {
        role: Role::Assistant,
        text: "<thinking>secret</thinking>Hola OPEN_ACCORDION:scenes".to_string(),
        streaming: true,
        delivery: MessageDelivery::Received,
        local_id: None,
        server_message_id: None,
    };

    assert_eq!(message.display_text(), "Hola");
    // The raw text is kept: the final parse still extracts the command.
    assert!(message.text.contains("OPEN_ACCORDION"));
    assert_eq!(
        parse_reply(&message.text).1,
        vec![CommandKind::OpenPanel {
            key: "scenes".to_string()
        }]
    );
}

#[test]
fn typed_slash_open_is_not_intercepted() {
    // /open (and the other old typed commands) are just prompts now:
    // the stub answers offline and queues no proposal. Only /models
    // remains a user command, handled by the composer UI.
    let mut state = AssistantState {
        input: "/open scenes".to_string(),
        ..AssistantState::default()
    };

    state.send(Locale::parse("en"));
    drain(&mut state);

    assert!(state.proposals.is_empty());
    let last = state.messages.last().expect("assistant reply");
    assert!(
        last.text.contains("OpenCode server is not running.")
            || last.text.contains("Install OpenCode on your system"),
        "{}",
        last.text
    );
}

#[test]
fn backend_errors_land_in_the_error_state() {
    let mut state = AssistantState::default();

    state.apply_events(vec![AssistantEvent::Finished(Err("boom".to_string()))]);

    assert_eq!(state.status, ChatStatus::Error("boom".to_string()));
}

#[test]
fn forged_panel_keys_are_rejected() {
    let mut app = test_app();

    let result = CommandKind::OpenPanel {
        key: "shell".to_string(),
    }
    .apply(&mut app);

    assert!(result.is_err());
}

#[test]
fn history_is_capped() {
    let mut state = AssistantState::default();
    for index in 0..MAX_MESSAGES + 20 {
        state.messages.push(ChatMessage {
            role: Role::User,
            text: index.to_string(),
            streaming: false,
            delivery: MessageDelivery::Received,
            local_id: None,
            server_message_id: None,
        });
    }

    state.trim_history();

    assert_eq!(state.messages.len(), MAX_MESSAGES);
    assert_eq!(state.messages[0].text, "20");
}

#[test]
fn turn_finishes_only_with_finish_and_no_pending_tools() {
    let done = json!({
        "id": "m1",
        "type": "assistant",
        "finish": "stop",
        "content": [{ "type": "text", "text": "hola" }]
    });
    assert_eq!(message_text(&done), "hola");
    assert!(turn_finished(&done));
    assert!(finish_error(&done).is_none());

    let pending = json!({
        "id": "m2",
        "type": "assistant",
        "finish": "tool-calls",
        "content": [{
            "type": "tool",
            "name": "some_tool",
            "state": { "status": "running", "input": { "path": "docs/ai/x.md" } }
        }]
    });
    assert!(!turn_finished(&pending));
    assert!(message_has_pending_tools(&pending));

    // tool-calls with every tool completed is NOT final: more steps
    // are coming (the stuck-turn bug: ending here dropped the answer).
    let tool_calls_done = json!({
        "id": "m2b",
        "type": "assistant",
        "finish": "tool-calls",
        "content": [{
            "type": "tool",
            "name": "read",
            "state": { "status": "completed", "input": { "path": "docs/ai/x.md" } }
        }]
    });
    assert!(!turn_finished(&tool_calls_done));
    assert!(!message_has_pending_tools(&tool_calls_done));
}

#[test]
fn chronological_assistant_sorts_newest_first_wire_order() {
    // Live server shape: newest first, with idle/user interleaved.
    let messages = vec![
        json!({ "id": "m3", "type": "assistant", "time": { "created": 3000 } }),
        json!({ "id": "x1", "type": "idle", "time": { "created": 4000 } }),
        json!({ "id": "m2", "type": "assistant", "time": { "created": 2000 } }),
        json!({ "id": "u1", "type": "user", "time": { "created": 1000 } }),
        json!({ "id": "m1", "type": "assistant", "time": { "created": 1000 } }),
    ];

    let sorted = chronological_assistant(&messages);
    let ids: Vec<&str> = sorted
        .iter()
        .map(|m| m["id"].as_str().expect("id"))
        .collect();
    assert_eq!(ids, ["m1", "m2", "m3"]);
}

#[test]
fn error_finish_reports_a_failure() {
    let message = json!({ "id": "m3", "type": "assistant", "finish": "error" });

    assert!(turn_finished(&message));
    assert!(finish_error(&message).is_some());

    let detailed = json!({
        "id": "m4",
        "type": "assistant",
        "finish": "error",
        "error": { "message": "model exploded" }
    });
    assert_eq!(finish_error(&detailed).as_deref(), Some("model exploded"));
}

#[test]
fn settings_bootstrap_parses_models_and_connection() {
    let mut state = AssistantState {
        settings_busy: true,
        ..AssistantState::default()
    };

    state.apply_settings_bootstrap(&json!({
        "ok": true,
        "settings": {
            "selectedModel": "opencode-go/gpt-5",
            "goConnected": true,
            "opencodeConnected": true,
        },
        "models": [
            { "name": "Free One", "ref": "opencode/free-one", "free": true },
            { "name": "Paid One", "ref": "opencode-go/paid-one", "free": false },
        ],
    }));

    assert!(!state.settings_busy);
    assert_eq!(
        state.settings_selected_model.as_deref(),
        Some("opencode-go/gpt-5")
    );
    assert!(state.settings_go_connected);
    assert!(state.settings_opencode_connected);
    assert_eq!(state.settings_models.len(), 2);
    assert_eq!(state.settings_models[0].reference, "opencode/free-one");
    assert!(state.settings_models[0].free);
    assert!(!state.settings_models[1].free);
    assert!(state.settings_models_error.is_none());
}

#[test]
fn settings_bootstrap_failure_clears_models() {
    let mut state = AssistantState {
        settings_bootstrap_attempted: true,
        ..AssistantState::default()
    };
    state.settings_models.push(AssistantModelOption {
        name: "Stale".to_string(),
        reference: "opencode/stale".to_string(),
        free: true,
    });

    state.apply_settings_bootstrap(&json!({
        "ok": false,
        "settings": { "selectedModel": null, "goConnected": false },
        "error": "boom",
    }));

    assert!(state.settings_models.is_empty());
    assert_eq!(state.settings_models_error.as_deref(), Some("boom"));
    // Failure keeps attempted=true: no per-frame retry storm while the
    // popup stays open (close resets it; reopen retries once).
    assert!(state.settings_bootstrap_attempted);
}

#[test]
fn settings_action_finish_records_errors() {
    let mut state = AssistantState {
        settings_busy: true,
        ..AssistantState::default()
    };

    assert!(!state.finish_settings_action(&json!({ "ok": false, "error": "nope" })));
    assert!(!state.settings_busy);
    assert_eq!(state.settings_error.as_deref(), Some("nope"));

    state.settings_busy = true;
    assert!(state.finish_settings_action(&json!({ "ok": true })));
    assert!(state.settings_error.is_none());
}

#[test]
fn idle_messages_close_runs_and_map_their_outcome() {
    let older_idle = json!({
        "id": "msg_idle_1", "type": "idle", "time": { "created": 10 },
        "outcome": "succeeded",
    });
    let newer_idle = json!({
        "id": "msg_idle_2", "type": "idle", "time": { "created": 30 },
        "outcome": "failed", "error": { "type": "x", "message": "boom" },
    });
    let assistant = json!({
        "id": "msg_a", "type": "assistant", "time": { "created": 20 },
        "finish": "stop", "content": [],
    });
    let messages = vec![newer_idle.clone(), assistant.clone(), older_idle.clone()];
    assert_eq!(
        latest_idle(&messages).and_then(|m| m["id"].as_str()),
        Some("msg_idle_2")
    );
    assert_eq!(idle_result(&newer_idle), Err("boom".to_string()));
    assert_eq!(idle_result(&older_idle), Ok(()));
    let ordered = chronological_all(&messages);
    let ids: Vec<&str> = ordered
        .iter()
        .map(|m| m["id"].as_str().expect("id"))
        .collect();
    assert_eq!(ids, ["msg_idle_1", "msg_a", "msg_idle_2"]);
}

#[test]
fn child_session_ids_parse_tolerates_malformed_entries() {
    let ids = parse_child_session_ids(&json!({
        "data": [
            { "id": "ses_child_1" },
            { "id": "ses_child_2", "parentID": "ses_parent" },
            { "id": "" },
            { "parentID": "ses_parent" },
            "junk",
        ]
    }));
    assert_eq!(ids, ["ses_child_1", "ses_child_2"]);
    assert!(parse_child_session_ids(&json!({})).is_empty());
}

#[test]
fn send_while_busy_keeps_the_composer_useful() {
    let mut state = AssistantState {
        input: "first".to_string(),
        ..AssistantState::default()
    };
    state.send(Locale::parse("en"));
    assert_eq!(state.status, ChatStatus::Loading);
    state.input = "second".to_string();
    state.send(Locale::parse("en"));
    let users: Vec<_> = state
        .messages
        .iter()
        .filter(|message| message.role == Role::User)
        .map(|message| message.text.as_str())
        .collect();
    assert_eq!(users, ["first", "second"]);
}

#[test]
fn permission_requests_parse_and_deduplicate_in_chat_events() {
    let parsed = parse_permissions(&json!({
        "data": [
            {
                "id": "per_1",
                "sessionID": "ses_1",
                "action": "playwright_browser_navigate",
                "resources": ["https://example.com/models"],
                "metadata": {},
            },
            { "id": "per_missing_session", "action": "playwright_browser_navigate" },
            "junk",
        ]
    }));
    assert_eq!(parsed.len(), 1);
    assert_eq!(
        parsed[0],
        AssistantPermission {
            session_id: "ses_1".to_string(),
            request_id: "per_1".to_string(),
            action: "playwright_browser_navigate".to_string(),
            resources: vec!["https://example.com/models".to_string()],
        }
    );

    let mut state = AssistantState::default();
    let request = parsed[0].clone();
    state.apply_events(vec![
        AssistantEvent::PermissionRequest(request.clone()),
        AssistantEvent::PermissionRequest(request),
    ]);
    assert_eq!(state.permission_requests.len(), 1);
    state.apply_events(vec![AssistantEvent::Finished(Ok(()))]);
    assert!(state.permission_requests.is_empty());
}

#[test]
fn camera_approval_lasts_for_the_rest_of_the_task() {
    let mut state = AssistantState::default();
    let camera = AssistantPermission {
        session_id: "ses_1".to_string(),
        request_id: "per_1".to_string(),
        action: "rai_engine_agent_camera".to_string(),
        resources: Vec::new(),
    };
    state.apply_events(vec![AssistantEvent::PermissionRequest(camera.clone())]);
    assert_eq!(state.permission_requests.len(), 1);

    // The first approval succeeds and grants camera access for this task.
    state.finish_permission_reply("per_1", None);
    state.grant_permission_for_task(&camera.action);
    assert!(state.permission_requests.is_empty());

    // Later camera or screenshot requests are answered without a new card.
    let screenshot = AssistantPermission {
        request_id: "per_2".to_string(),
        action: "rai_engine_screenshot".to_string(),
        ..camera.clone()
    };
    state.apply_events(vec![AssistantEvent::PermissionRequest(screenshot.clone())]);
    assert!(state.permission_requests.is_empty());
    assert_eq!(state.take_auto_permission_reply(), Some(screenshot));
    state.finish_permission_reply("per_2", None);

    // Other tools still ask for permission.
    let browser = AssistantPermission {
        request_id: "per_3".to_string(),
        action: "playwright_browser_navigate".to_string(),
        ..camera.clone()
    };
    state.apply_events(vec![AssistantEvent::PermissionRequest(browser)]);
    assert_eq!(state.permission_requests.len(), 1);

    // The grant expires when the task ends.
    state.apply_events(vec![AssistantEvent::Finished(Ok(()))]);
    let next_task = AssistantPermission {
        request_id: "per_4".to_string(),
        ..camera
    };
    state.apply_events(vec![AssistantEvent::PermissionRequest(next_task)]);
    assert_eq!(state.permission_requests.len(), 1);
    assert!(state.take_auto_permission_reply().is_none());
}

#[test]
fn playwright_approval_lasts_for_the_rest_of_the_task() {
    let mut state = AssistantState::default();
    let navigate = AssistantPermission {
        session_id: "ses_1".to_string(),
        request_id: "per_1".to_string(),
        action: "playwright_browser_navigate".to_string(),
        resources: vec!["https://example.com".to_string()],
    };
    state.apply_events(vec![AssistantEvent::PermissionRequest(navigate.clone())]);
    assert_eq!(state.permission_requests.len(), 1);

    state.finish_permission_reply("per_1", None);
    state.grant_permission_for_task(&navigate.action);
    assert!(state.permission_requests.is_empty());

    let click = AssistantPermission {
        request_id: "per_2".to_string(),
        action: "playwright_browser_click".to_string(),
        resources: Vec::new(),
        ..navigate.clone()
    };
    state.apply_events(vec![AssistantEvent::PermissionRequest(click.clone())]);
    assert!(state.permission_requests.is_empty());
    assert_eq!(state.take_auto_permission_reply(), Some(click));
    state.finish_permission_reply("per_2", None);

    // Camera still has its own independent approval.
    let camera = AssistantPermission {
        request_id: "per_3".to_string(),
        action: "rai_engine_agent_camera".to_string(),
        resources: Vec::new(),
        ..navigate.clone()
    };
    state.apply_events(vec![AssistantEvent::PermissionRequest(camera)]);
    assert_eq!(state.permission_requests.len(), 1);

    // The browser grant expires when the task ends.
    state.apply_events(vec![AssistantEvent::Finished(Ok(()))]);
    let next_task = AssistantPermission {
        request_id: "per_4".to_string(),
        ..navigate
    };
    state.apply_events(vec![AssistantEvent::PermissionRequest(next_task)]);
    assert_eq!(state.permission_requests.len(), 1);
    assert!(state.take_auto_permission_reply().is_none());
}

#[test]
fn reattached_history_rebuilds_user_and_assistant_bubbles_in_order() {
    let messages = vec![
        json!({
            "id": "m3", "type": "assistant", "time": { "created": 3000 },
            "finish": "stop",
            "content": [
                { "type": "reasoning", "text": "hidden" },
                { "type": "text", "text": "<thinking>secret</thinking>Hecho.\nOPEN_ACCORDION:scenes" }
            ]
        }),
        json!({ "id": "u2", "type": "user", "time": { "created": 2500 }, "text": "hazlo" }),
        json!({
            "id": "u_bg", "type": "user", "time": { "created": 2200 },
            "text": "<background-result kind=\"subagent\">report</background-result>"
        }),
        json!({
            "id": "m2", "type": "assistant", "time": { "created": 2000 },
            "content": [{ "type": "tool", "state": { "status": "completed" } }]
        }),
        json!({
            "id": "m1", "type": "assistant", "time": { "created": 1500 },
            "finish": "stop",
            "content": [{ "type": "text", "text": "Hola." }]
        }),
        json!({ "id": "u1", "type": "user", "time": { "created": 1000 }, "text": "hola" }),
        json!({ "id": "idle", "type": "idle", "time": { "created": 4000 } }),
    ];

    let history = history_from_messages(&messages);

    let summary: Vec<(Role, &str)> = history
        .iter()
        .map(|message| (message.role, message.text.as_str()))
        .collect();
    assert_eq!(
        summary,
        [
            (Role::User, "hola"),
            (Role::Assistant, "Hola."),
            (Role::User, "hazlo"),
            (Role::Assistant, "Hecho."),
        ]
    );
    assert!(history.iter().all(|message| !message.streaming));
}

#[test]
fn history_arriving_after_a_resume_keeps_messages_sent_meanwhile() {
    let mut state = AssistantState {
        history_loaded: false,
        history_tail_start: Some(0),
        ..AssistantState::default()
    };
    state.messages.push(ChatMessage {
        role: Role::User,
        text: "new prompt".to_string(),
        streaming: false,
        delivery: MessageDelivery::Received,
        local_id: None,
        server_message_id: None,
    });
    state.apply_events(vec![AssistantEvent::History(vec![
        ChatMessage {
            role: Role::User,
            text: "old".to_string(),
            streaming: false,
            delivery: MessageDelivery::Received,
            local_id: None,
            server_message_id: None,
        },
        ChatMessage {
            role: Role::Assistant,
            text: "old reply".to_string(),
            streaming: false,
            delivery: MessageDelivery::Received,
            local_id: None,
            server_message_id: None,
        },
    ])]);

    let texts: Vec<&str> = state
        .messages
        .iter()
        .map(|message| message.text.as_str())
        .collect();
    assert_eq!(texts, ["old", "old reply", "new prompt"]);
    assert!(state.history_loaded);
}

#[test]
fn new_chat_clears_bubbles_and_forgets_the_server_session() {
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut state = AssistantState::default();
    state.messages.push(ChatMessage {
        role: Role::User,
        text: "old".to_string(),
        streaming: false,
        delivery: MessageDelivery::Received,
        local_id: None,
        server_message_id: None,
    });
    state.opencode = OpenCodeBackend {
        events: Some(receiver),
        session: Arc::new(Mutex::new(Some(chat_session()))),
        ..OpenCodeBackend::default()
    };
    drop(sender);

    state.new_chat();

    assert!(state.messages.is_empty());
    assert_eq!(state.status, ChatStatus::Idle);
    assert!(state.opencode.session.lock().expect("session").is_none());
    assert!(state.opencode.reset.load(Ordering::Relaxed));
}

#[test]
fn attached_session_is_only_accepted_as_an_existing_root_session() {
    assert!(session_info_valid(
        &json!({ "data": { "id": "ses_1", "parentID": null } }),
        "ses_1"
    ));
    assert!(session_info_valid(
        &json!({ "data": { "id": "ses_1" } }),
        "ses_1"
    ));
    assert!(!session_info_valid(
        &json!({ "data": { "id": "ses_1", "parentID": "ses_parent" } }),
        "ses_1"
    ));
    assert!(!session_info_valid(
        &json!({ "data": { "id": "ses_2" } }),
        "ses_1"
    ));
    assert!(!session_info_valid(&json!({}), "ses_1"));
    assert!(!session_info_valid(&json!({ "data": {} }), "ses_1"));
}

#[test]
fn camera_grant_auto_answers_other_pending_camera_requests() {
    let mut state = AssistantState::default();
    let first = AssistantPermission {
        session_id: "ses_1".to_string(),
        request_id: "per_1".to_string(),
        action: "rai_engine_agent_camera".to_string(),
        resources: Vec::new(),
    };
    let second = AssistantPermission {
        request_id: "per_2".to_string(),
        action: "rai_engine_screenshot".to_string(),
        ..first.clone()
    };
    state.apply_events(vec![
        AssistantEvent::PermissionRequest(first),
        AssistantEvent::PermissionRequest(second.clone()),
    ]);

    state.finish_permission_reply("per_1", None);
    state.grant_permission_for_task("rai_engine_agent_camera");
    assert!(state.permission_requests.is_empty());
    assert_eq!(state.take_auto_permission_reply(), Some(second));
    state.finish_permission_reply("per_2", None);
    assert!(state.take_auto_permission_reply().is_none());
}
