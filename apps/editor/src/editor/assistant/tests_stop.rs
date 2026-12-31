use super::backend::WorkerInput;
use super::backend::protocol::{
    ChatSession, acquire_session, idle_is_interrupted, idle_precedes_latest_user, session_matches,
    stability_fallback_due,
};
use super::*;
use crate::editor::cli::Locale;
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[test]
fn poll_drains_the_worker_channel_and_keeps_the_background_worker_alive() {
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
    // The persistent worker stays available for later prompts/background
    // reports; only a dropped channel clears it.
    assert!(backend.events.is_some());
    drop(sender);
    assert!(backend.poll().is_empty());
    assert!(backend.events.is_none());
}

#[test]
fn send_while_active_hands_the_prompt_to_the_running_worker() {
    let (_event_sender, event_receiver) = std::sync::mpsc::channel();
    let (prompt_sender, prompt_receiver) = std::sync::mpsc::channel();
    let mut backend = OpenCodeBackend {
        events: Some(event_receiver),
        prompts: Some(prompt_sender),
        ..OpenCodeBackend::default()
    };

    assert!(backend.send(2, "second task", Locale::parse("en")).is_ok());
    assert_eq!(
        prompt_receiver.recv_timeout(std::time::Duration::from_millis(100)),
        Ok(WorkerInput::Prompt {
            local_id: 2,
            text: "second task".to_string(),
        })
    );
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
fn cancelling_keeps_the_session_and_channel_until_finished() {
    let (_sender, receiver) = std::sync::mpsc::channel();
    let mut backend = OpenCodeBackend {
        events: Some(receiver),
        session: Arc::new(Mutex::new(Some(chat_session()))),
        ..OpenCodeBackend::default()
    };

    backend.cancel();

    assert!(backend.cancel.load(Ordering::Relaxed));
    assert!(backend.cancelled);
    assert!(backend.events.is_some());
    // Stop never forgets the conversation: the next prompt continues it.
    assert_eq!(
        backend
            .session
            .lock()
            .expect("session")
            .as_ref()
            .map(|s| s.id.as_str()),
        Some("ses_1")
    );
}

#[test]
fn send_is_accepted_immediately_after_cancel_on_the_same_session() {
    let (_event_sender, event_receiver) = std::sync::mpsc::channel();
    let (prompt_sender, prompt_receiver) = std::sync::mpsc::channel();
    let mut backend = OpenCodeBackend {
        events: Some(event_receiver),
        prompts: Some(prompt_sender),
        cancelled: true,
        session: Arc::new(Mutex::new(Some(chat_session()))),
        ..OpenCodeBackend::default()
    };

    assert!(backend.send(1, "next message", Locale::parse("en")).is_ok());
    assert_eq!(
        prompt_receiver.recv_timeout(std::time::Duration::from_millis(100)),
        Ok(WorkerInput::Prompt {
            local_id: 1,
            text: "next message".to_string(),
        })
    );
    assert_eq!(
        backend
            .session
            .lock()
            .expect("session")
            .as_ref()
            .map(|s| s.id.as_str()),
        Some("ses_1")
    );
}

#[test]
fn late_events_from_the_interrupted_turn_do_not_end_the_next_turn() {
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut backend = OpenCodeBackend {
        events: Some(receiver),
        cancelled: true,
        session: Arc::new(Mutex::new(Some(chat_session()))),
        ..OpenCodeBackend::default()
    };
    sender
        .send(AssistantEvent::Delta("late".to_string()))
        .expect("late delta");
    sender
        .send(AssistantEvent::Finished(Err("Chat cancelled".to_string())))
        .expect("cancel finished");
    sender
        .send(AssistantEvent::Delta("new answer".to_string()))
        .expect("new delta");
    sender
        .send(AssistantEvent::Finished(Ok(())))
        .expect("new finished");

    let events = backend.poll();

    assert_eq!(events.len(), 2);
    assert!(matches!(&events[0], AssistantEvent::Delta(text) if text == "new answer"));
    assert!(matches!(events[1], AssistantEvent::Finished(Ok(()))));
    assert!(!backend.cancelled);
    assert!(backend.session.lock().expect("session").is_some());
}

#[test]
fn stability_timer_never_finalizes_active_or_incomplete_messages() {
    let partial = json!({
        "id": "msg_a", "type": "assistant", "time": { "created": 1 },
        "finish": "stop", "content": [{ "type": "text", "text": "Pru" }]
    });
    let completed = json!({
        "id": "msg_a", "type": "assistant",
        "time": { "created": 1, "completed": 2 },
        "finish": "stop", "content": [{ "type": "text", "text": "Pruébalo." }]
    });
    let long = std::time::Duration::from_secs(60);

    assert!(!stability_fallback_due(Some(true), Some(&completed), long));
    assert!(!stability_fallback_due(Some(false), Some(&partial), long));
    assert!(stability_fallback_due(Some(false), Some(&completed), long));
}

#[test]
fn interrupted_idle_markers_never_close_a_turn() {
    let interrupted = json!({ "id": "i1", "type": "idle", "outcome": "interrupted" });
    let succeeded = json!({ "id": "i2", "type": "idle", "outcome": "succeeded" });

    assert!(idle_is_interrupted(&interrupted));
    assert!(!idle_is_interrupted(&succeeded));
}

#[test]
fn idle_from_before_the_next_prompt_is_stale() {
    let messages = vec![
        json!({ "id": "u_old", "type": "user", "time": { "created": 100 } }),
        json!({ "id": "i_old", "type": "idle", "time": { "created": 150 } }),
        json!({ "id": "u_new", "type": "user", "time": { "created": 200 } }),
    ];
    let old_idle = &messages[1];
    let new_idle = json!({ "id": "i_new", "type": "idle", "time": { "created": 300 } });

    assert!(idle_precedes_latest_user(&messages, old_idle));
    assert!(!idle_precedes_latest_user(&messages, &new_idle));
}

#[test]
fn stop_keeps_history_and_retains_subagent_permission_cards() {
    let mut state = AssistantState {
        active: BackendKind::OpenCode,
        ..AssistantState::default()
    };
    state.opencode.session = Arc::new(Mutex::new(Some(chat_session())));
    state.messages.push(ChatMessage {
        role: Role::User,
        text: "build it".to_string(),
        streaming: false,
        delivery: MessageDelivery::Received,
        local_id: None,
        server_message_id: None,
    });
    state.messages.push(ChatMessage {
        role: Role::Assistant,
        text: "partial answer".to_string(),
        streaming: true,
        delivery: MessageDelivery::Received,
        local_id: None,
        server_message_id: None,
    });
    state.status = ChatStatus::Streaming;
    let main_request = AssistantPermission {
        session_id: "ses_1".to_string(),
        request_id: "per_main".to_string(),
        action: "rai_engine_screenshot".to_string(),
        resources: Vec::new(),
    };
    let child_request = AssistantPermission {
        session_id: "ses_child".to_string(),
        request_id: "per_child".to_string(),
        ..main_request.clone()
    };
    state.apply_events(vec![
        AssistantEvent::PermissionRequest(main_request),
        AssistantEvent::PermissionRequest(child_request.clone()),
    ]);

    state.cancel();

    assert_eq!(state.status, ChatStatus::Idle);
    assert_eq!(state.messages.len(), 2);
    assert_eq!(state.messages[1].text, "partial answer");
    assert!(!state.messages[1].streaming);
    assert_eq!(state.permission_requests, vec![child_request]);
    assert_eq!(
        state
            .opencode
            .session
            .lock()
            .expect("session")
            .as_ref()
            .map(|s| s.id.as_str()),
        Some("ses_1")
    );
}

#[test]
fn stop_then_send_continues_the_same_conversation() {
    let mut state = AssistantState {
        input: "first".to_string(),
        ..AssistantState::default()
    };
    state.send(Locale::parse("en"));
    state.poll();
    let before = state.messages.len();
    state.cancel();
    state.input = "second".to_string();
    state.send(Locale::parse("en"));

    let users: Vec<_> = state
        .messages
        .iter()
        .filter(|message| message.role == Role::User)
        .map(|message| message.text.as_str())
        .collect();
    assert_eq!(users, ["first", "second"]);
    assert_eq!(state.messages.len(), before + 1);
    assert_eq!(state.status, ChatStatus::Loading);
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
    assert!(backend.events.is_some());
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
