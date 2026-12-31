//! Fake OpenCode HTTP server and shared helpers for assistant tests.

use super::backend::protocol::ChatSession;
use super::tests_fake::*;
use super::*;

use crate::editor::plugin_runtime;
use crate::editor::plugin_runtime::ProjectScope;

#[test]
fn background_answer_arrives_without_a_new_prompt_and_status_follows_server() {
    let server = FakeServer::start();
    let _reset = EndpointReset::install(&server);
    let mut state = opencode_state();
    send_prompt(&mut state, "first");
    assert!(wait_until(
        || server.state().user_texts("ses_1") == ["first"]
    ));
    {
        let mut fake = server.state();
        fake.push_assistant("ses_1", "msg_a1", "early answer");
    }
    assert!(poll_until(&mut state, |state| {
        state
            .messages
            .iter()
            .any(|m| m.text.contains("early answer"))
    }));
    assert!(poll_until(&mut state, |state| {
        matches!(state.status, ChatStatus::Streaming | ChatStatus::Loading)
    }));

    state.cancel();
    assert!(wait_until(|| server
        .state()
        .interrupted
        .contains(&"ses_1".to_string())));
    assert!(poll_until(&mut state, |state| state.status == ChatStatus::Idle));
    let before = state.messages.len();

    // Subagent report wakes the main session while the UI is idle.
    {
        let mut fake = server.state();
        fake.push_user(
            "ses_1",
            "msg_bg_user",
            "<background-result kind=\"subagent\">done</background-result>",
        );
        fake.push_assistant("ses_1", "msg_bg", "late background answer");
        fake.active.insert("ses_1".to_string());
    }
    assert!(poll_until(&mut state, |state| {
        state
            .messages
            .iter()
            .any(|m| m.text.contains("late background answer"))
    }));
    assert!(state.messages.len() > before);
    assert!(poll_until(&mut state, |state| state.status.is_busy()));
    {
        let mut fake = server.state();
        fake.active.remove("ses_1");
        fake.push_idle("ses_1", "succeeded");
    }
    assert!(poll_until(&mut state, |state| state.status == ChatStatus::Idle));
    assert_eq!(
        state.opencode.current_session().map(|session| session.id),
        Some("ses_1".to_string())
    );
}

#[test]
fn stop_interrupts_only_main_and_keeps_working_subagent_permissions() {
    let server = FakeServer::start();
    let _reset = EndpointReset::install(&server);
    let mut state = opencode_state();
    send_prompt(&mut state, "build");
    assert!(wait_until(
        || server.state().user_texts("ses_1") == ["build"]
    ));
    {
        let mut fake = server.state();
        let child = fake.create_session(Some("ses_1"));
        fake.active.insert(child);
        fake.add_permission("ses_1", "per_main", "rai_engine_screenshot");
    }
    assert!(poll_until(&mut state, |state| {
        state
            .permission_requests
            .iter()
            .any(|request| request.request_id == "per_main")
    }));
    assert!(wait_until(|| !server.state().children.is_empty()));
    let child = server
        .state()
        .children
        .get("ses_1")
        .and_then(|children| children.first())
        .cloned()
        .expect("child session");
    {
        let mut fake = server.state();
        fake.add_permission(&child, "per_child", "rai_engine_agent_camera");
    }
    assert!(poll_until(&mut state, |state| {
        state
            .permission_requests
            .iter()
            .any(|request| request.request_id == "per_child")
    }));

    state.cancel();
    assert!(wait_until(|| server
        .state()
        .interrupted
        .contains(&"ses_1".to_string())));
    let fake = server.state();
    assert!(!fake.interrupted.contains(&child));
    assert!(fake.active.contains(&child));
    drop(fake);
    assert!(poll_until(&mut state, |state| {
        state.permission_requests.len() == 1
            && state.permission_requests[0].request_id == "per_child"
    }));
    assert!(state.permission_error.is_none());

    // Replying to the subagent card targets the child session and removes it
    // after the server reports the request resolved.
    plugin_runtime::reply_permission(&child, "per_child", "once").expect("reply ok");
    assert!(poll_until(&mut state, |state| state
        .permission_requests
        .is_empty()));
    assert!(state.permission_error.is_none());
    let replied = server.state().replied.clone();
    assert!(replied.contains(&(child.clone(), "per_child".to_string(), "once".to_string())));
    assert!(replied.contains(&(
        "ses_1".to_string(),
        "per_main".to_string(),
        "reject".to_string()
    )));
}

#[test]
fn stale_permission_disappears_without_stuck_error() {
    let server = FakeServer::start();
    let _reset = EndpointReset::install(&server);
    let mut state = opencode_state();
    send_prompt(&mut state, "camera");
    assert!(wait_until(
        || server.state().user_texts("ses_1") == ["camera"]
    ));
    server
        .state()
        .add_permission("ses_1", "per_gone", "rai_engine_agent_camera");
    assert!(poll_until(&mut state, |state| {
        state.permission_requests.len() == 1
    }));
    state.finish_permission_reply("per_gone", Some("Permission reply failed".to_string()));
    assert!(state.permission_error.is_some());

    // The server dropped the request meanwhile: the card and its error clear.
    server.state().remove_permission("ses_1", "per_gone");
    assert!(poll_until(&mut state, |state| {
        state.permission_requests.is_empty() && state.permission_error.is_none()
    }));
    assert!(state.permission_error_request.is_none());

    // A reply for a vanished request is treated as resolved, not an error.
    assert!(plugin_runtime::reply_permission("ses_1", "per_missing", "once").is_ok());
}

#[test]
fn pending_messages_track_server_receipt_and_cancel_without_losing_order() {
    let server = FakeServer::start();
    let _reset = EndpointReset::install(&server);
    let mut state = opencode_state();
    send_prompt(&mut state, "one");
    assert!(wait_until(|| server.state().user_texts("ses_1") == ["one"]));
    assert!(poll_until(&mut state, |state| {
        state
            .messages
            .iter()
            .any(|m| m.text == "one" && m.delivery == MessageDelivery::Received)
    }));

    send_prompt(&mut state, "two");
    send_prompt(&mut state, "three");
    send_prompt(&mut state, "four");
    assert!(wait_until(|| server.state().inbox_texts("ses_1").len() == 3));
    assert_eq!(
        server
            .state()
            .prompt_texts
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["one", "two", "three", "four"]
    );
    let pending: Vec<&str> = state
        .messages
        .iter()
        .filter(|m| m.delivery == MessageDelivery::Pending)
        .map(|m| m.text.as_str())
        .collect();
    assert_eq!(pending, ["two", "three", "four"]);
    let three_local = state
        .messages
        .iter()
        .find(|m| m.text == "three")
        .and_then(|m| m.local_id)
        .expect("local id");

    // Deliver "two": only that bubble becomes Received.
    assert!(server.state().deliver("ses_1", "msg_in_2"));
    assert!(poll_until(&mut state, |state| {
        state
            .messages
            .iter()
            .any(|m| m.text == "two" && m.delivery == MessageDelivery::Received)
    }));
    assert!(
        state
            .messages
            .iter()
            .any(|m| m.text == "three" && m.delivery == MessageDelivery::Pending)
    );

    // Cancel "three" while still in the server inbox.
    state.cancel_pending_message(three_local);
    assert!(poll_until(&mut state, |state| {
        !state.messages.iter().any(|m| m.text == "three")
    }));
    assert!(wait_until(|| server
        .state()
        .cancelled_inbox
        .contains(&"msg_in_3".to_string())));
    assert!(
        !server
            .state()
            .inbox_texts("ses_1")
            .iter()
            .any(|t| t == "three")
    );
    assert!(
        !server
            .state()
            .user_texts("ses_1")
            .iter()
            .any(|t| t == "three")
    );

    // Already received messages cannot be cancelled anymore.
    let one_local = state
        .messages
        .iter()
        .find(|m| m.text == "one")
        .and_then(|m| m.local_id)
        .expect("one local id");
    state.cancel_pending_message(one_local);
    assert!(server.state().deliver("ses_1", "msg_in_4"));
    assert!(poll_until(&mut state, |state| {
        state
            .messages
            .iter()
            .any(|m| m.text == "four" && m.delivery == MessageDelivery::Received)
    }));
    assert!(state.messages.iter().any(|m| m.text == "one"));
    assert_eq!(server.state().user_texts("ses_1"), ["one", "two", "four"]);
}

#[test]
fn stop_keeps_queued_messages_and_delivers_them_in_order() {
    let server = FakeServer::start();
    let _reset = EndpointReset::install(&server);
    let mut state = opencode_state();
    send_prompt(&mut state, "one");
    assert!(wait_until(|| server.state().user_texts("ses_1") == ["one"]));
    send_prompt(&mut state, "two");
    send_prompt(&mut state, "three");
    assert!(wait_until(|| server.state().inbox_texts("ses_1").len() == 2));

    state.cancel();
    assert!(wait_until(|| server
        .state()
        .interrupted
        .contains(&"ses_1".to_string())));
    // Pending item is promoted (steer) to wake the stopped session; only the
    // oldest order item is delivered.
    assert!(poll_until(&mut state, |state| {
        state
            .messages
            .iter()
            .any(|m| m.text == "two" && m.delivery == MessageDelivery::Received)
    }));
    assert!(
        state
            .messages
            .iter()
            .any(|m| m.text == "three" && m.delivery == MessageDelivery::Pending)
    );
    assert_eq!(server.state().user_texts("ses_1"), ["one", "two"]);

    // Finish "two": the next queued item is promoted in order.
    server.state().push_assistant("ses_1", "msg_a2", "done two");
    server.state().active.remove("ses_1");
    server.state().push_idle("ses_1", "succeeded");
    assert!(poll_until(&mut state, |state| {
        state
            .messages
            .iter()
            .any(|m| m.text == "three" && m.delivery == MessageDelivery::Received)
    }));
    assert_eq!(server.state().user_texts("ses_1"), ["one", "two", "three"]);
    assert!(server.state().interrupted.contains(&"ses_1".to_string()));
}

#[test]
fn cancelling_queued_message_while_busy_clears_only_that_bubble() {
    let server = FakeServer::start();
    let _reset = EndpointReset::install(&server);
    let mut state = opencode_state();
    send_prompt(&mut state, "hello");
    assert!(poll_until(&mut state, |state| {
        state
            .messages
            .iter()
            .any(|message| message.text == "hello" && message.delivery == MessageDelivery::Received)
    }));
    send_prompt(&mut state, "later");
    assert!(wait_until(
        || server.state().inbox_texts("ses_1") == ["later"]
    ));
    assert!(poll_until(&mut state, |state| {
        state
            .messages
            .iter()
            .any(|message| message.text == "later" && message.delivery == MessageDelivery::Pending)
    }));
    let later_local = state
        .messages
        .iter()
        .find(|message| message.text == "later")
        .and_then(|message| message.local_id)
        .expect("local id");
    state.cancel_pending_message(later_local);
    assert!(poll_until(&mut state, |state| {
        !state.messages.iter().any(|message| message.text == "later")
    }));
    assert!(wait_until(|| server
        .state()
        .cancelled_inbox
        .contains(&"msg_in_2".to_string())));
    assert!(server.state().inbox_texts("ses_1").is_empty());
    assert_eq!(server.state().user_texts("ses_1"), ["hello"]);
    assert!(state.messages.iter().any(|message| message.text == "hello"));
    assert!(state.status.is_busy());

    server.state().push_assistant("ses_1", "msg_a1", "done");
    server.state().active.remove("ses_1");
    server.state().push_idle("ses_1", "succeeded");
    assert!(poll_until(&mut state, |state| state.status == ChatStatus::Idle));
    assert_eq!(server.state().user_texts("ses_1"), ["hello"]);
}

#[test]
fn new_chat_cancels_pending_server_inbox_and_starts_a_clean_session() {
    let server = FakeServer::start();
    let _reset = EndpointReset::install(&server);
    let mut state = opencode_state();
    send_prompt(&mut state, "one");
    assert!(wait_until(|| server.state().user_texts("ses_1") == ["one"]));
    send_prompt(&mut state, "pending");
    assert!(wait_until(|| server.state().inbox_texts("ses_1").len() == 1));

    state.new_chat();
    assert!(state.messages.is_empty());
    assert!(wait_until(|| server
        .state()
        .inbox_texts("ses_1")
        .is_empty()));
    assert!(
        !server
            .state()
            .user_texts("ses_1")
            .iter()
            .any(|t| t == "pending")
    );

    send_prompt(&mut state, "fresh");
    assert!(wait_until(
        || server.state().user_texts("ses_2") == ["fresh"]
    ));
    assert!(server.state().inbox_texts("ses_1").is_empty());
    assert_eq!(server.state().user_texts("ses_1"), ["one"]);
}

fn assistant_texts(state: &AssistantState) -> Vec<String> {
    state
        .messages
        .iter()
        .filter(|message| message.role == Role::Assistant)
        .map(|message| message.text.clone())
        .collect()
}

#[test]
fn mid_word_pause_and_inactive_blip_keep_one_bubble_and_append_tail() {
    let server = FakeServer::start();
    let _reset = EndpointReset::install(&server);
    let mut state = opencode_state();
    send_prompt(&mut state, "revisa");
    assert!(wait_until(
        || server.state().user_texts("ses_1") == ["revisa"]
    ));
    {
        let mut fake = server.state();
        fake.push_assistant("ses_1", "msg_a", "Sin errores en logs. Pru");
    }
    assert!(poll_until(&mut state, |state| {
        assistant_texts(state) == ["Sin errores en logs. Pru"]
    }));

    // The active endpoint can briefly report inactive mid-stream; that must
    // not split the same server message into another bubble.
    server.state().active.remove("ses_1");
    assert!(poll_until(&mut state, |state| state.status == ChatStatus::Idle));
    {
        let mut fake = server.state();
        fake.append_assistant_text("ses_1", "msg_a", "ébalo.");
        fake.active.insert("ses_1".to_string());
    }
    assert!(poll_until(&mut state, |state| {
        assistant_texts(state) == ["Sin errores en logs. Pruébalo."]
    }));
    assert_eq!(assistant_texts(&state).len(), 1);

    {
        let mut fake = server.state();
        fake.active.remove("ses_1");
        fake.push_idle("ses_1", "succeeded");
    }
    assert!(poll_until(&mut state, |state| state.status == ChatStatus::Idle));
    assert_eq!(assistant_texts(&state), ["Sin errores en logs. Pruébalo."]);
}

#[test]
fn late_tail_after_finished_extends_the_same_bubble() {
    let server = FakeServer::start();
    let _reset = EndpointReset::install(&server);
    let mut state = opencode_state();
    send_prompt(&mut state, "revisa");
    assert!(wait_until(
        || server.state().user_texts("ses_1") == ["revisa"]
    ));
    {
        let mut fake = server.state();
        fake.push_assistant("ses_1", "msg_tail", "Respuesta comple");
        fake.push_idle("ses_1", "succeeded");
        fake.active.remove("ses_1");
    }
    assert!(poll_until(&mut state, |state| {
        assistant_texts(state) == ["Respuesta comple"] && state.status == ChatStatus::Idle
    }));

    server
        .state()
        .append_assistant_text("ses_1", "msg_tail", "ta.");
    assert!(poll_until(&mut state, |state| {
        assistant_texts(state) == ["Respuesta completa."] && state.status == ChatStatus::Idle
    }));
    assert_eq!(assistant_texts(&state).len(), 1);
}

#[test]
fn late_tail_after_history_reload_extends_the_same_bubble() {
    let server = FakeServer::start();
    let _reset = EndpointReset::install(&server);
    let session_id = {
        let mut fake = server.state();
        let session_id = fake.create_session(None);
        fake.push_user(&session_id, "msg_u", "pregunta");
        fake.push_assistant(&session_id, "msg_hist", "Historial. Pru");
        session_id
    };
    let mut state = opencode_state();
    let session = ChatSession {
        id: session_id,
        agent: "rai-assistant".to_string(),
        model: "opencode/fake".to_string(),
    };
    assert!(state.opencode.attach(session, ProjectScope::ephemeral()));
    assert!(poll_until(&mut state, |state| {
        assistant_texts(state) == ["Historial. Pru"]
    }));

    server
        .state()
        .append_assistant_text("ses_1", "msg_hist", "ébalo.");
    assert!(poll_until(&mut state, |state| {
        assistant_texts(state) == ["Historial. Pruébalo."]
    }));
    assert_eq!(assistant_texts(&state).len(), 1);
}

#[test]
fn idle_session_prompt_is_delivered_without_manual_delivery() {
    let server = FakeServer::start();
    let _reset = EndpointReset::install(&server);
    let mut state = opencode_state();
    send_prompt(&mut state, "hello idle");
    assert!(poll_until(&mut state, |state| {
        state.messages.iter().any(|message| {
            message.text == "hello idle" && message.delivery == MessageDelivery::Received
        })
    }));
    assert!(server.state().inbox_texts("ses_1").is_empty());
    assert_eq!(server.state().user_texts("ses_1"), ["hello idle"]);
    assert!(server.state().active.contains("ses_1"));
}

#[test]
fn reattached_idle_session_prompt_is_delivered_without_manual_delivery() {
    let server = FakeServer::start();
    let _reset = EndpointReset::install(&server);
    let session_id = server.state().create_session(None);
    let mut state = AssistantState {
        history_loaded: false,
        ..opencode_state()
    };
    let session = ChatSession {
        id: session_id,
        agent: "rai-assistant".to_string(),
        model: "opencode/fake".to_string(),
    };
    assert!(state.opencode.attach(session, ProjectScope::ephemeral()));
    assert!(poll_until(&mut state, |state| state.history_loaded));
    send_prompt(&mut state, "after reopen");
    assert!(poll_until(&mut state, |state| {
        state.messages.iter().any(|message| {
            message.text == "after reopen" && message.delivery == MessageDelivery::Received
        })
    }));
    assert!(server.state().inbox_texts("ses_1").is_empty());
    assert_eq!(server.state().user_texts("ses_1"), ["after reopen"]);
    assert!(server.state().active.contains("ses_1"));
}

#[test]
fn prompt_after_stop_is_delivered_without_manual_delivery() {
    let server = FakeServer::start();
    let _reset = EndpointReset::install(&server);
    let mut state = opencode_state();
    send_prompt(&mut state, "one");
    assert!(wait_until(|| server.state().user_texts("ses_1") == ["one"]));
    state.cancel();
    assert!(wait_until(|| server
        .state()
        .interrupted
        .contains(&"ses_1".to_string())));
    assert!(poll_until(&mut state, |state| state.status == ChatStatus::Idle));
    send_prompt(&mut state, "after stop");
    assert!(poll_until(&mut state, |state| {
        state.messages.iter().any(|message| {
            message.text == "after stop" && message.delivery == MessageDelivery::Received
        })
    }));
    assert!(server.state().inbox_texts("ses_1").is_empty());
    assert_eq!(server.state().user_texts("ses_1"), ["one", "after stop"]);
    assert!(server.state().active.contains("ses_1"));
}
