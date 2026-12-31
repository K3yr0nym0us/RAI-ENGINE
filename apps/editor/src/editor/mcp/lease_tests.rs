use serde_json::{Value, json};

use super::{apply_lease_action, release_all_agent};
use crate::editor::mcp::coordination::{Coordination, GlobalResource};

fn action(coord: &mut Coordination, args: Value, now_ms: u64) -> Result<Value, String> {
    apply_lease_action(coord, &json!({}), &args, 1, now_ms)
}

fn tool(coord: &mut Coordination, value: Value, now_ms: u64) -> Result<Value, String> {
    let args = value.get("args").cloned().unwrap_or_else(|| json!({}));
    apply_lease_action(coord, &value, &args, 1, now_ms)
}

fn assert_has_example(error: &str) {
    assert!(
        error.contains(r#"{"action":"lease""#),
        "missing JSON example: {error}"
    );
}

#[test]
fn lease_action_acquires_renews_releases_and_expires() {
    let mut coord = Coordination::with_ttl(1_000).unwrap();
    assert!(action(&mut coord, json!({"entities": [5]}), 0).is_err());

    let acquired = action(
        &mut coord,
        json!({"agent_id": "alice", "entities": [5, 6]}),
        0,
    )
    .unwrap();
    assert_eq!(acquired["op"], "acquire");
    assert_eq!(acquired["entity_ids"], json!([5, 6]));
    let error = action(&mut coord, json!({"agent_id": "bob", "entities": [5]}), 10).unwrap_err();
    assert!(error.contains("'alice'"));
    assert!(
        action(
            &mut coord,
            json!({"agent_id": "alice", "op": "renew", "entities": [5]}),
            100,
        )
        .is_ok()
    );
    let released = action(
        &mut coord,
        json!({"agent_id": "alice", "op": "release", "entities": [5, 6]}),
        100,
    )
    .unwrap();
    assert_eq!(released["released"], 2);

    let area = action(
        &mut coord,
        json!({"agent_id": "alice", "area": [0.0, 0.0, 10.0, 10.0]}),
        0,
    )
    .unwrap();
    assert_eq!(area["lease_id"], 1);
    let conflict = action(
        &mut coord,
        json!({"agent_id": "bob", "area": [5.0, 5.0, 6.0, 6.0]}),
        999,
    )
    .unwrap_err();
    assert!(conflict.contains("'alice'"));
    assert!(
        action(
            &mut coord,
            json!({"agent_id": "alice", "op": "renew", "lease_id": 1}),
            500,
        )
        .is_ok()
    );
    assert!(
        action(
            &mut coord,
            json!({"agent_id": "bob", "area": [5.0, 5.0, 6.0, 6.0]}),
            1_400,
        )
        .is_err()
    );
    let released = action(
        &mut coord,
        json!({"agent_id": "alice", "op": "release", "lease_id": 1}),
        500,
    )
    .unwrap();
    assert_eq!(released["released"], json!(true));
    let released_again = action(
        &mut coord,
        json!({"agent_id": "alice", "op": "release", "lease_id": 1}),
        500,
    )
    .unwrap();
    assert_eq!(released_again["released"], json!(false));
    // Expired leases free the area for another agent.
    let bob_area = action(
        &mut coord,
        json!({"agent_id": "bob", "area": [0.0, 0.0, 10.0, 10.0]}),
        2_000,
    )
    .unwrap();
    assert_eq!(bob_area["lease_id"], 2);
    assert!(
        action(
            &mut coord,
            json!({"agent_id": "alice", "area": [0.0, 0.0, 10.0, 10.0]}),
            2_999,
        )
        .is_err()
    );
    assert!(
        action(
            &mut coord,
            json!({"agent_id": "alice", "area": [0.0, 0.0, 10.0, 10.0]}),
            3_000,
        )
        .is_ok()
    );

    let resource = action(
        &mut coord,
        json!({"agent_id": "alice", "resource": "play_mode"}),
        4_000,
    )
    .unwrap();
    assert_eq!(resource["resource"], "play_mode");
    let conflict = action(
        &mut coord,
        json!({"agent_id": "bob", "resource": "play_mode"}),
        4_010,
    )
    .unwrap_err();
    assert!(conflict.contains("'alice'"));
    assert!(
        action(
            &mut coord,
            json!({"agent_id": "bob", "op": "renew", "resource": "play_mode"}),
            4_010,
        )
        .is_err()
    );
    let released = action(
        &mut coord,
        json!({"agent_id": "alice", "op": "release", "resource": "play_mode"}),
        4_010,
    )
    .unwrap();
    assert_eq!(released["released"], json!(true));
    assert!(
        action(
            &mut coord,
            json!({"agent_id": "bob", "resource": "play_mode"}),
            4_010,
        )
        .is_ok()
    );

    assert!(
        action(
            &mut coord,
            json!({"agent_id": "alice", "op": "bogus", "resource": "play_mode"}),
            10,
        )
        .is_err()
    );
    assert!(
        action(
            &mut coord,
            json!({"agent_id": "alice", "resource": "nope"}),
            10,
        )
        .is_err()
    );
    assert!(
        action(
            &mut coord,
            json!({"agent_id": "alice", "entities": [], "resource": "play_mode"}),
            10,
        )
        .is_err()
    );
    assert!(
        action(
            &mut coord,
            json!({"agent_id": "alice", "area": [0.0, 0.0, 1.0]}),
            10,
        )
        .is_err()
    );
    assert!(
        action(
            &mut coord,
            json!({"agent_id": "alice", "scene_id": 2, "entities": [1]}),
            10,
        )
        .is_err()
    );
}

#[test]
fn lease_reads_identity_from_editor_action_and_rejects_conflicts() {
    let mut coord = Coordination::with_ttl(1_000).unwrap();
    let acquired = tool(
        &mut coord,
        json!({
            "action": "lease",
            "agent_id": "walls",
            "scene_id": 1,
            "args": {"area": [0, 0, 10, 10]}
        }),
        0,
    )
    .unwrap();
    assert_eq!(acquired["lease_id"], 1);
    let released = tool(
        &mut coord,
        json!({"action": "lease", "agent_id": "walls", "args": {"op": "release"}}),
        10,
    )
    .unwrap();
    assert_eq!(released["released"], 1);

    assert!(
        tool(
            &mut coord,
            json!({
                "action": "lease",
                "agent_id": "walls",
                "args": {"agent_id": "walls", "entities": [3]}
            }),
            20,
        )
        .is_ok()
    );
    let conflict = tool(
        &mut coord,
        json!({
            "action": "lease",
            "agent_id": "walls",
            "args": {"agent_id": "floors", "entities": [4]}
        }),
        20,
    )
    .unwrap_err();
    assert!(conflict.contains("agent_id conflicts"));
    assert_has_example(&conflict);

    let scene_conflict = tool(
        &mut coord,
        json!({
            "action": "lease",
            "agent_id": "walls",
            "scene_id": 2,
            "args": {"scene_id": 1, "entities": [4]}
        }),
        20,
    )
    .unwrap_err();
    assert!(scene_conflict.contains("scene_id conflicts"));
    assert_has_example(&scene_conflict);

    let wrong_scene = tool(
        &mut coord,
        json!({
            "action": "lease",
            "agent_id": "walls",
            "scene_id": 2,
            "args": {"entities": [4]}
        }),
        20,
    )
    .unwrap_err();
    assert!(wrong_scene.contains("active scene_id is 1"));
    assert_has_example(&wrong_scene);
}

#[test]
fn lease_release_without_target_releases_only_own_leases() {
    let mut coord = Coordination::with_ttl(1_000).unwrap();
    action(&mut coord, json!({"agent_id": "alice", "entities": [5]}), 0).unwrap();
    action(
        &mut coord,
        json!({"agent_id": "alice", "area": [0, 0, 1, 1]}),
        0,
    )
    .unwrap();
    action(
        &mut coord,
        json!({"agent_id": "alice", "resource": "play_mode"}),
        0,
    )
    .unwrap();
    action(&mut coord, json!({"agent_id": "bob", "entities": [7]}), 0).unwrap();
    action(
        &mut coord,
        json!({"agent_id": "bob", "area": [5, 5, 6, 6]}),
        0,
    )
    .unwrap();
    action(
        &mut coord,
        json!({"agent_id": "bob", "resource": "agent_camera"}),
        0,
    )
    .unwrap();

    let released = tool(
        &mut coord,
        json!({"action": "lease", "agent_id": "alice", "args": {"op": "release"}}),
        10,
    )
    .unwrap();
    assert_eq!(released["released"], 3);
    assert_eq!(released["by_kind"]["entities"], 1);
    assert_eq!(released["by_kind"]["areas"], 1);
    assert_eq!(released["by_kind"]["resources"], 1);
    assert!(coord.entity_lease_holder(1, 5, 10).is_none());
    assert!(coord.entity_lease_holder(1, 7, 10).is_some());
    assert!(
        coord
            .resource_holder(GlobalResource::PlayMode, 10)
            .is_none()
    );
    assert!(
        coord
            .resource_holder(GlobalResource::AgentCamera, 10)
            .is_some()
    );
    // Bob's area lease still blocks alice.
    let error = action(
        &mut coord,
        json!({"agent_id": "alice", "area": [5, 5, 6, 6]}),
        10,
    )
    .unwrap_err();
    assert!(error.contains("'bob'"));
    // Alice's area lease is gone, so bob can take it.
    assert!(
        action(
            &mut coord,
            json!({"agent_id": "bob", "area": [0, 0, 1, 1]}),
            10,
        )
        .is_ok()
    );

    let bob_released = tool(
        &mut coord,
        json!({"action": "lease", "agent_id": "bob", "args": {"op": "release"}}),
        20,
    )
    .unwrap();
    assert_eq!(bob_released["released"], 4);
}

#[test]
fn lease_area_release_and_numeric_string_lease_id_work() {
    let mut coord = Coordination::with_ttl(1_000).unwrap();
    action(
        &mut coord,
        json!({"agent_id": "alice", "area": [0, 0, 10, 10]}),
        0,
    )
    .unwrap();
    action(
        &mut coord,
        json!({"agent_id": "alice", "area": [20, 20, 30, 30]}),
        0,
    )
    .unwrap();
    action(
        &mut coord,
        json!({"agent_id": "bob", "area": [40, 40, 50, 50]}),
        0,
    )
    .unwrap();

    let released = action(
        &mut coord,
        json!({
            "agent_id": "alice",
            "op": "release",
            "area": [0, 0, 10, 10]
        }),
        10,
    )
    .unwrap();
    assert_eq!(released["released"], 1);
    // The other matching lease is still held by alice.
    let conflict = action(
        &mut coord,
        json!({"agent_id": "bob", "area": [20, 20, 30, 30]}),
        10,
    )
    .unwrap_err();
    assert!(conflict.contains("'alice'"));
    // Releasing an area held only by bob releases nothing for alice.
    let none = action(
        &mut coord,
        json!({
            "agent_id": "alice",
            "op": "release",
            "area": [40, 40, 50, 50]
        }),
        10,
    )
    .unwrap();
    assert_eq!(none["released"], 0);

    let acquired = action(
        &mut coord,
        json!({"agent_id": "alice", "area": [60, 60, 70, 70]}),
        10,
    )
    .unwrap();
    let id = acquired["lease_id"].as_u64().unwrap();
    let released = action(
        &mut coord,
        json!({
            "agent_id": "alice",
            "op": "release",
            "lease_id": id.to_string()
        }),
        20,
    )
    .unwrap();
    assert_eq!(released["released"], json!(true));
}

#[test]
fn lease_renew_without_target_and_by_area_keep_working() {
    let mut coord = Coordination::with_ttl(1_000).unwrap();
    action(&mut coord, json!({"agent_id": "alice", "entities": [5]}), 0).unwrap();
    action(
        &mut coord,
        json!({"agent_id": "alice", "area": [0, 0, 10, 10]}),
        0,
    )
    .unwrap();
    action(
        &mut coord,
        json!({"agent_id": "alice", "resource": "play_mode"}),
        0,
    )
    .unwrap();
    let renewed = tool(
        &mut coord,
        json!({"action": "lease", "agent_id": "alice", "args": {"op": "renew"}}),
        900,
    )
    .unwrap();
    assert_eq!(renewed["renewed"], 3);
    assert_eq!(renewed["ttl_ms"], 1_000);
    let conflict = action(
        &mut coord,
        json!({"agent_id": "bob", "area": [0, 0, 10, 10]}),
        1_500,
    )
    .unwrap_err();
    assert!(conflict.contains("'alice'"));
    assert!(
        tool(
            &mut coord,
            json!({
                "action": "lease",
                "agent_id": "alice",
                "args": {"op": "renew", "area": [0, 0, 10, 10]}
            }),
            1_500,
        )
        .is_ok()
    );
    assert!(
        action(
            &mut coord,
            json!({"agent_id": "bob", "area": [0, 0, 10, 10]}),
            2_499,
        )
        .is_err()
    );
    assert!(
        action(
            &mut coord,
            json!({"agent_id": "bob", "area": [0, 0, 10, 10]}),
            2_500,
        )
        .is_ok()
    );
}

#[test]
fn lease_errors_say_what_to_send_with_json_example() {
    let mut coord = Coordination::with_ttl(1_000).unwrap();
    let cases = [
        json!({"entities": [5]}),
        json!({"agent_id": "alice"}),
        json!({"agent_id": "alice", "entities": [5], "resource": "play_mode"}),
        json!({"agent_id": "alice", "area": [0, 0, 1]}),
        json!({"agent_id": "alice", "entities": []}),
        json!({"agent_id": "alice", "resource": "nope"}),
        json!({"agent_id": "alice", "op": "release", "lease_id": "abc"}),
        json!({"agent_id": "alice", "op": "bogus"}),
    ];
    for case in cases {
        let error = action(&mut coord, case, 0).unwrap_err();
        assert_has_example(&error);
    }

    action(&mut coord, json!({"agent_id": "alice", "entities": [5]}), 0).unwrap();
    let conflict = action(&mut coord, json!({"agent_id": "bob", "entities": [5]}), 10).unwrap_err();
    assert!(conflict.contains("'alice'"));
    assert_has_example(&conflict);
}

#[test]
fn release_all_agent_only_matches_release_without_targets() {
    let simple = json!({"agent_id": "bob"});
    let release = json!({"op": "release"});
    assert_eq!(
        release_all_agent(&simple, &release).map(|agent| agent.as_str().to_string()),
        Some("bob".to_string())
    );
    assert!(release_all_agent(&simple, &json!({"op": "acquire"})).is_none());
    assert!(release_all_agent(&simple, &json!({"op": "release", "entities": [1]})).is_none());
    let resource = json!({"op": "release", "resource": "play_mode"});
    assert!(release_all_agent(&simple, &resource).is_none());
    let inner = json!({"action": "lease", "args": {"agent_id": "carol", "op": "release"}});
    let inner_args = inner.get("args").expect("args");
    assert_eq!(
        release_all_agent(&inner, inner_args).map(|agent| agent.as_str().to_string()),
        Some("carol".to_string())
    );
}
