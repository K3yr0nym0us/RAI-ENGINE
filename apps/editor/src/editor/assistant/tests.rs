use super::backend::{
    ChatSession, acquire_session, chronological_assistant, finish_error, message_has_pending_tools,
    message_text, session_matches, tool_command, turn_finished,
};
use super::*;
use crate::editor::app::EditorApp;
use crate::editor::cli::{Cli, Locale};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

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
    assert!(last.text.contains("not connected"));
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
        });
    }

    state.trim_history();

    assert_eq!(state.messages.len(), MAX_MESSAGES);
    assert_eq!(state.messages[0].text, "20");
}

#[test]
fn poll_drains_the_worker_channel_and_stops_after_finish() {
    let (sender, receiver) = std::sync::mpsc::channel();
    sender
        .send(AssistantEvent::Delta("hi".to_string()))
        .expect("delta");
    sender
        .send(AssistantEvent::Finished(Ok(())))
        .expect("finished");
    let mut backend = OpenCodeBackend {
        events: Some(receiver),
        ..OpenCodeBackend::default()
    };

    let events = backend.poll();

    assert_eq!(events.len(), 2);
    assert!(matches!(events[1], AssistantEvent::Finished(Ok(()))));
    assert!(backend.events.is_none());
}

fn chat_session() -> ChatSession {
    ChatSession {
        id: "ses_1".to_string(),
        agent: "rai-assistant".to_string(),
        model: "opencode/model".to_string(),
    }
}

#[test]
fn session_is_reused_only_with_the_same_agent_and_model() {
    let session = chat_session();

    assert!(session_matches(&session, "rai-assistant", "opencode/model"));
    assert!(!session_matches(&session, "other-agent", "opencode/model"));
    assert!(!session_matches(
        &session,
        "rai-assistant",
        "opencode/other"
    ));
}

#[test]
fn cancelling_discards_the_session_but_keeps_the_channel_until_finished() {
    let (_sender, receiver) = std::sync::mpsc::channel();
    let mut backend = OpenCodeBackend {
        events: Some(receiver),
        session: Arc::new(Mutex::new(Some(chat_session()))),
        ..OpenCodeBackend::default()
    };

    backend.cancel();

    assert!(backend.cancel.load(Ordering::Relaxed));
    assert!(backend.cancelled);
    // The worker may still be winding down: `send` must stay blocked.
    assert!(backend.events.is_some());
    assert!(backend.session.lock().expect("session").is_none());
}

#[test]
fn send_is_rejected_while_a_cancelled_turn_is_still_alive() {
    let (_sender, receiver) = std::sync::mpsc::channel();
    let mut backend = OpenCodeBackend {
        events: Some(receiver),
        cancelled: true,
        ..OpenCodeBackend::default()
    };

    assert!(backend.send("hola", Locale::parse("en")).is_err());
}

#[test]
fn poll_discards_events_from_a_cancelled_turn_until_finished() {
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut backend = OpenCodeBackend {
        events: Some(receiver),
        cancelled: true,
        ..OpenCodeBackend::default()
    };
    sender
        .send(AssistantEvent::Delta("late".to_string()))
        .expect("delta");

    assert!(backend.poll().is_empty());
    assert!(backend.events.is_some());

    sender
        .send(AssistantEvent::Finished(Err("Chat cancelled".to_string())))
        .expect("finished");

    assert!(backend.poll().is_empty());
    assert!(backend.events.is_none());
    assert!(!backend.cancelled);
}

#[test]
fn a_cancelled_turn_never_acquires_a_session() {
    let slot = Mutex::new(None);
    let cancel = AtomicBool::new(true);

    let result = acquire_session(
        &slot,
        &cancel,
        "rai-assistant",
        "opencode",
        "model",
        "opencode/model",
    );

    assert!(result.is_err());
    assert!(slot.lock().expect("session").is_none());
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
            "name": "rai_ui_open_accordion",
            "state": { "status": "running", "input": { "accordionKey": "scenes" } }
        }]
    });
    assert!(!turn_finished(&pending));
    assert!(message_has_pending_tools(&pending));
    assert_eq!(
        tool_command(&pending["content"][0]),
        Some(CommandKind::OpenPanel {
            key: "scenes".to_string()
        })
    );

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
        "settings": { "selectedModel": "opencode-go/gpt-5", "goConnected": true },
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
