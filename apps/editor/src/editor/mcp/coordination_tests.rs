use serde_json::json;

use super::{
    AgentId, Area, CoordError, Coordination, GlobalResource, LeaseId, WriteIntent,
    apply_lease_action, command_effect, editor_action_effect, parse_agent_id_arg,
    parse_expected_versions_arg, parse_scene_id_arg,
};

fn agent(raw: &str) -> AgentId {
    AgentId::parse(raw).unwrap()
}

fn expect_entity_conflict(error: CoordError) -> (u64, u64, AgentId, u64) {
    match error {
        CoordError::EntityLeaseConflict {
            scene_id,
            entity_id,
            holder,
            remaining_ms,
        } => (scene_id, entity_id, holder, remaining_ms),
        other => panic!("expected entity lease conflict, got {other:?}"),
    }
}

fn expect_area_conflict(error: CoordError) -> (u64, AgentId, Area, Area, u64) {
    match error {
        CoordError::AreaLeaseConflict {
            scene_id,
            holder,
            requested,
            existing,
            remaining_ms,
        } => (scene_id, holder, requested, existing, remaining_ms),
        other => panic!("expected area lease conflict, got {other:?}"),
    }
}

fn expect_stale(error: CoordError) -> (u64, u64, u64, u64) {
    match error {
        CoordError::StaleVersion {
            scene_id,
            entity_id,
            expected,
            actual,
        } => (scene_id, entity_id, expected, actual),
        other => panic!("expected stale version error, got {other:?}"),
    }
}

#[test]
fn agent_ids_are_trimmed_and_validated() {
    let alice = agent("  alice  ");
    assert_eq!(alice.as_str(), "alice");
    assert_eq!(alice.to_string(), "alice");

    assert!(matches!(
        AgentId::parse("   ").unwrap_err(),
        CoordError::InvalidAgentId(_)
    ));
    assert!(matches!(
        AgentId::parse("bad\nname").unwrap_err(),
        CoordError::InvalidAgentId(_)
    ));
    let long = "a".repeat(super::MAX_AGENT_ID_CHARS + 1);
    let error = AgentId::parse(&long).unwrap_err();
    assert!(error.to_string().contains("too long"));
    assert!(AgentId::parse(&"a".repeat(super::MAX_AGENT_ID_CHARS)).is_ok());
}

#[test]
fn entity_lease_blocks_other_agents_and_reports_holder() {
    let mut coord = Coordination::with_ttl(1_000).unwrap();
    let alice = agent("alice");
    let bob = agent("bob");
    coord.acquire_entities(&alice, 1, &[5, 6, 5], 0).unwrap();

    let intent = WriteIntent::new(1).with_entities([5]);
    let error = coord.check_write(&bob, &intent, 10).unwrap_err();
    let (scene_id, entity_id, holder, remaining) = expect_entity_conflict(error);
    assert_eq!((scene_id, entity_id, remaining), (1, 5, 990));
    assert_eq!(holder, alice);
    let message = coord
        .check_write(&bob, &intent, 10)
        .unwrap_err()
        .to_string();
    assert!(message.contains("entity 5"));
    assert!(message.contains("scene 1"));
    assert!(message.contains("'alice'"));

    // The holder can write and re-acquire; its own lease never blocks it.
    assert!(coord.check_write(&alice, &intent, 10).is_ok());
    coord.acquire_entities(&alice, 1, &[5], 10).unwrap();
    assert!(coord.acquire_entities(&bob, 1, &[7], 10).is_ok());
    // Entity ids are scoped per scene.
    assert!(
        coord
            .check_write(&bob, &WriteIntent::new(2).with_entities([5]), 10)
            .is_ok()
    );
    assert_eq!(coord.entity_lease_holder(1, 5, 10), Some(&alice));
}

#[test]
fn entity_leases_expire_and_can_be_renewed() {
    let mut coord = Coordination::with_ttl(1_000).unwrap();
    let alice = agent("alice");
    let bob = agent("bob");
    coord.acquire_entities(&alice, 1, &[5], 0).unwrap();

    let bob_intent = WriteIntent::new(1).with_entities([5]);
    let error = coord.check_write(&bob, &bob_intent, 999).unwrap_err();
    assert_eq!(expect_entity_conflict(error).3, 1);

    coord.renew_entities(&alice, 1, &[5], 900).unwrap();
    let error = coord.check_write(&bob, &bob_intent, 1_500).unwrap_err();
    assert_eq!(expect_entity_conflict(error).3, 400);
    // At the exact expiry instant the lease no longer blocks.
    assert!(coord.check_write(&bob, &bob_intent, 1_900).is_ok());
    coord.acquire_entities(&bob, 1, &[5], 1_900).unwrap();
    assert_eq!(coord.entity_lease_holder(1, 5, 1_900), Some(&bob));

    // Renewing a lease nobody holds, or one held by someone else, fails clearly.
    let missing = coord.renew_entities(&alice, 1, &[99], 1_900).unwrap_err();
    assert_eq!(
        missing,
        CoordError::EntityNotHeld {
            scene_id: 1,
            entity_id: 99,
            agent: alice.clone(),
        }
    );
    let error = coord.renew_entities(&alice, 1, &[5], 1_900).unwrap_err();
    assert_eq!(expect_entity_conflict(error).2, bob);

    // Release only affects the caller's leases and reports another holder.
    let error = coord.release_entities(&alice, 1, &[5], 1_900).unwrap_err();
    assert_eq!(expect_entity_conflict(error).2, bob);
    assert_eq!(coord.release_entities(&bob, 1, &[5], 1_900).unwrap(), 1);
    assert_eq!(coord.release_entities(&bob, 1, &[5], 1_900).unwrap(), 0);
}

#[test]
fn entity_lease_acquisition_and_release_are_atomic() {
    let mut coord = Coordination::with_ttl(1_000).unwrap();
    let alice = agent("alice");
    let bob = agent("bob");
    coord.acquire_entities(&alice, 1, &[1], 0).unwrap();

    let error = coord.acquire_entities(&bob, 1, &[1, 2], 10).unwrap_err();
    assert_eq!(expect_entity_conflict(error).1, 1);
    assert!(coord.entity_lease_holder(1, 2, 10).is_none());
    coord.acquire_entities(&bob, 1, &[2], 10).unwrap();

    let error = coord.release_entities(&bob, 1, &[1, 2], 20).unwrap_err();
    assert_eq!(expect_entity_conflict(error).1, 1);
    assert_eq!(coord.entity_lease_holder(1, 2, 20), Some(&bob));
}

#[test]
fn area_leases_block_overlaps_with_other_holders() {
    let mut coord = Coordination::with_ttl(1_000).unwrap();
    let alice = agent("alice");
    let bob = agent("bob");
    let ten = Area::from_bounds(0.0, 0.0, 10.0, 10.0).unwrap();
    let first = coord.acquire_area(&alice, 1, ten, 0).unwrap();
    assert_eq!(first, LeaseId(1));

    let disjoint = Area::from_bounds(11.0, 0.0, 20.0, 10.0).unwrap();
    let second = coord.acquire_area(&bob, 1, disjoint, 0).unwrap();
    assert_eq!(second, LeaseId(2));

    // Closed rectangles: touching edges and points inside conflict.
    let touching = Area::from_bounds(10.0, 0.0, 15.0, 10.0).unwrap();
    let error = coord.acquire_area(&bob, 1, touching, 10).unwrap_err();
    let (scene_id, holder, requested, existing, remaining) = expect_area_conflict(error);
    assert_eq!((scene_id, remaining), (1, 990));
    assert_eq!(holder, alice);
    assert_eq!(requested, touching);
    assert_eq!(existing, ten);
    let inside = Area::point(5.0, 5.0).unwrap();
    let error = coord.acquire_area(&bob, 1, inside, 10).unwrap_err();
    assert!(error.to_string().contains("'alice'"));

    // Same holder may hold overlapping areas; scene ids isolate the rectangles.
    let scene_two = coord.acquire_area(&bob, 2, ten, 0).unwrap();
    assert_eq!(scene_two, LeaseId(3));
    let own = Area::from_center(5.0, 5.0, 1.0, 1.0).unwrap();
    let third = coord.acquire_area(&alice, 1, own, 10).unwrap();
    assert_eq!(third, LeaseId(4));

    // check_write enforces area leases per scene and never blocks the holder.
    let error = coord
        .check_write(&bob, &WriteIntent::new(1).with_area(inside), 10)
        .unwrap_err();
    let (_, holder, _, _, _) = expect_area_conflict(error);
    assert_eq!(holder, alice);
    let error = coord
        .check_write(&alice, &WriteIntent::new(2).with_area(inside), 10)
        .unwrap_err();
    let (_, holder, _, _, _) = expect_area_conflict(error);
    assert_eq!(holder, bob);
    assert!(
        coord
            .check_write(&bob, &WriteIntent::new(2).with_area(inside), 10)
            .is_ok()
    );

    // Only the holder can renew or release an area lease.
    assert_eq!(
        coord.renew_area(&bob, first, 100).unwrap_err(),
        CoordError::LeaseNotHolder {
            lease_id: first,
            holder: alice.clone(),
        }
    );
    assert_eq!(
        coord.release_area(&bob, first, 100).unwrap_err(),
        CoordError::LeaseNotHolder {
            lease_id: first,
            holder: alice.clone(),
        }
    );
    coord.renew_area(&alice, first, 100).unwrap();
    assert!(coord.release_area(&alice, first, 100).unwrap());
    assert!(!coord.release_area(&alice, first, 100).unwrap());
    assert!(coord.release_area(&alice, third, 100).unwrap());
    coord.acquire_area(&bob, 1, ten, 100).unwrap();

    assert_eq!(
        coord.renew_area(&bob, LeaseId(999), 100).unwrap_err(),
        CoordError::LeaseNotFound {
            lease_id: LeaseId(999)
        }
    );
    assert!(coord.release_area(&bob, second, 100).unwrap());
}

#[test]
fn area_leases_expire_by_timeout() {
    let mut coord = Coordination::with_ttl(1_000).unwrap();
    let alice = agent("alice");
    let bob = agent("bob");
    let area = Area::from_bounds(0.0, 0.0, 4.0, 4.0).unwrap();
    let lease = coord.acquire_area(&alice, 1, area, 0).unwrap();

    let intent = WriteIntent::new(1).with_area(Area::point(2.0, 2.0).unwrap());
    assert!(coord.check_write(&bob, &intent, 999).is_err());
    assert!(coord.check_write(&bob, &intent, 1_000).is_ok());
    assert!(coord.acquire_area(&bob, 1, area, 1_000).is_ok());
    assert_eq!(
        coord.renew_area(&alice, lease, 1_000).unwrap_err(),
        CoordError::LeaseNotFound { lease_id: lease }
    );
}

#[test]
fn area_constructors_validate_and_normalize() {
    let reversed = Area::from_bounds(10.0, 20.0, 0.0, 5.0).unwrap();
    assert_eq!(
        (
            reversed.min_x(),
            reversed.max_x(),
            reversed.min_z(),
            reversed.max_z()
        ),
        (0.0, 10.0, 5.0, 20.0)
    );
    let point = Area::point(3.0, 12.0).unwrap();
    assert_eq!(
        (point.min_x(), point.max_x(), point.min_z(), point.max_z()),
        (3.0, 3.0, 12.0, 12.0)
    );
    assert!(reversed.intersects(&point));
    let outside = Area::point(30.0, 30.0).unwrap();
    assert!(!reversed.intersects(&outside));

    assert!(matches!(
        Area::from_bounds(f64::NAN, 0.0, 1.0, 1.0).unwrap_err(),
        CoordError::InvalidArea(_)
    ));
    assert!(matches!(
        Area::from_bounds(0.0, 0.0, f64::INFINITY, 1.0).unwrap_err(),
        CoordError::InvalidArea(_)
    ));
    assert!(matches!(
        Area::from_center(0.0, 0.0, -1.0, 1.0).unwrap_err(),
        CoordError::InvalidArea(_)
    ));
    assert!(matches!(
        Coordination::with_ttl(0).unwrap_err(),
        CoordError::InvalidTtl(0)
    ));
    assert_eq!(
        Coordination::new().default_ttl_ms(),
        super::DEFAULT_LEASE_TTL_MS
    );
}

#[test]
fn global_resources_are_exclusive_renewable_and_time_limited() {
    let mut coord = Coordination::with_ttl(1_000).unwrap();
    let alice = agent("alice");
    let bob = agent("bob");
    for resource in GlobalResource::ALL {
        let parsed = GlobalResource::parse(resource.as_str()).unwrap();
        assert_eq!(parsed, resource);
        assert_eq!(resource.to_string(), resource.as_str());
    }
    let error = GlobalResource::parse("nope").unwrap_err();
    assert!(error.to_string().contains("play_mode"));
    assert!(error.to_string().contains("agent_camera"));

    coord
        .acquire_resource(&alice, GlobalResource::PlayMode, 0)
        .unwrap();
    let error = coord
        .acquire_resource(&bob, GlobalResource::PlayMode, 10)
        .unwrap_err();
    assert_eq!(
        error,
        CoordError::ResourceLeaseConflict {
            resource: GlobalResource::PlayMode,
            holder: alice.clone(),
            remaining_ms: 990,
        }
    );
    assert!(error.to_string().contains("'play_mode'"));
    assert!(error.to_string().contains("'alice'"));
    assert_eq!(
        coord
            .check_resource(&bob, GlobalResource::PlayMode, 10)
            .unwrap_err(),
        CoordError::ResourceLeaseConflict {
            resource: GlobalResource::PlayMode,
            holder: alice.clone(),
            remaining_ms: 990,
        }
    );
    assert!(
        coord
            .check_resource(&alice, GlobalResource::PlayMode, 10)
            .is_ok()
    );
    assert!(
        coord
            .check_resource(&bob, GlobalResource::ActiveScene, 10)
            .is_ok()
    );
    assert_eq!(
        coord.resource_holder(GlobalResource::PlayMode, 10),
        Some(&alice)
    );

    // Re-acquiring by the same holder refreshes the timeout.
    coord
        .acquire_resource(&alice, GlobalResource::PlayMode, 500)
        .unwrap();
    assert!(
        coord
            .check_resource(&bob, GlobalResource::PlayMode, 1_499)
            .is_err()
    );
    assert!(
        coord
            .check_resource(&bob, GlobalResource::PlayMode, 1_500)
            .is_ok()
    );

    // Another agent cannot release or renew it; the holder can release.
    assert!(matches!(
        coord
            .release_resource(&bob, GlobalResource::PlayMode, 600)
            .unwrap_err(),
        CoordError::ResourceLeaseConflict { .. }
    ));
    assert!(matches!(
        coord
            .renew_resource(&bob, GlobalResource::PlayMode, 600)
            .unwrap_err(),
        CoordError::ResourceLeaseConflict { .. }
    ));
    assert!(
        coord
            .release_resource(&alice, GlobalResource::PlayMode, 600)
            .unwrap()
    );
    assert!(
        !coord
            .release_resource(&alice, GlobalResource::PlayMode, 600)
            .unwrap()
    );
    assert_eq!(
        coord
            .renew_resource(&bob, GlobalResource::ActiveScene, 600)
            .unwrap_err(),
        CoordError::ResourceNotHeld {
            resource: GlobalResource::ActiveScene,
            agent: bob.clone(),
        }
    );
    coord
        .acquire_resource(&bob, GlobalResource::PlayMode, 600)
        .unwrap();
    assert_eq!(coord.resource_holder(GlobalResource::PlayMode, 1_600), None);
}

#[test]
fn expired_leases_never_block_and_prune_removes_all_kinds() {
    let mut coord = Coordination::with_ttl(1_000).unwrap();
    let alice = agent("alice");
    let bob = agent("bob");
    coord.acquire_entities(&alice, 1, &[5], 0).unwrap();
    coord
        .acquire_area(
            &alice,
            1,
            Area::from_bounds(0.0, 0.0, 10.0, 10.0).unwrap(),
            0,
        )
        .unwrap();
    coord
        .acquire_resource(&alice, GlobalResource::AgentCamera, 0)
        .unwrap();

    let intent = WriteIntent::new(1)
        .with_entities([5])
        .with_area(Area::point(1.0, 1.0).unwrap());
    assert!(coord.check_write(&bob, &intent, 999).is_err());
    assert!(coord.check_write(&bob, &intent, 1_000).is_ok());
    assert!(
        coord
            .check_resource(&bob, GlobalResource::AgentCamera, 1_000)
            .is_ok()
    );
    assert_eq!(coord.prune_expired(1_000), 3);
    assert!(coord.entity_lease_holder(1, 5, 1_000).is_none());
    assert!(
        coord
            .resource_holder(GlobalResource::AgentCamera, 1_000)
            .is_none()
    );
    assert_eq!(coord.prune_expired(1_000), 0);
}

#[test]
fn human_changes_bump_versions_and_never_wait_on_leases() {
    let mut coord = Coordination::with_ttl(1_000).unwrap();
    let alice = agent("alice");
    let bob = agent("bob");
    coord.acquire_entities(&alice, 1, &[5], 0).unwrap();

    assert_eq!(coord.version(1, 5), 0);
    // The human user edits the leased entity: no identity, no gate, no refusal.
    assert_eq!(coord.bump_entity(1, 5), 1);
    assert_eq!(coord.entity_lease_holder(1, 5, 0), Some(&alice));

    // The next agent write with the old expected version is refused.
    let stale = WriteIntent::new(1).with_entities([5]).expecting(5, 0);
    let error = coord.check_write(&alice, &stale, 10).unwrap_err();
    assert_eq!(expect_stale(error), (1, 5, 0, 1));
    let message = coord
        .check_write(&alice, &stale, 10)
        .unwrap_err()
        .to_string();
    assert!(message.contains("expected 0"));
    assert!(message.contains("current version is 1"));
    let fresh = WriteIntent::new(1).with_entities([5]).expecting(5, 1);
    assert!(coord.check_write(&alice, &fresh, 10).is_ok());
    // Another agent is still blocked by the lease, holder reported.
    let error = coord.check_write(&bob, &fresh, 10).unwrap_err();
    assert_eq!(expect_entity_conflict(error).2, alice);

    // Batched bumps deduplicate and return the new versions; scene ids isolate.
    assert_eq!(coord.bump_entities(1, &[5, 5, 6]), [(5, 2), (6, 1)]);
    assert!(coord.bump_entities(1, &[]).is_empty());
    assert_eq!(coord.version(1, 5), 2);
    assert_eq!(coord.version(2, 5), 0);

    // Deleting an entity bumps its version and frees its lease for recycling.
    assert_eq!(coord.remove_entity(1, 5), 3);
    assert!(coord.entity_lease_holder(1, 5, 10).is_none());
    coord.acquire_entities(&bob, 1, &[5], 10).unwrap();
}

#[test]
fn optional_agent_scene_and_expected_versions_parse() {
    assert_eq!(parse_agent_id_arg(&json!({})).unwrap(), None);
    assert_eq!(
        parse_agent_id_arg(&json!({"agent_id": null})).unwrap(),
        None
    );
    assert_eq!(
        parse_agent_id_arg(&json!({"agent_id": " alice "})).unwrap(),
        Some(agent("alice"))
    );
    assert!(parse_agent_id_arg(&json!({"agent_id": 5})).is_err());
    assert!(parse_agent_id_arg(&json!({"agent_id": " "})).is_err());

    assert_eq!(parse_scene_id_arg(&json!({}), 7).unwrap(), 7);
    assert_eq!(parse_scene_id_arg(&json!({"scene_id": 7}), 7).unwrap(), 7);
    let error = parse_scene_id_arg(&json!({"scene_id": 8}), 7).unwrap_err();
    assert!(error.contains("not the active scene"));
    assert!(error.contains("scene_id is 7"));
    assert!(parse_scene_id_arg(&json!({"scene_id": "7"}), 7).is_err());

    assert!(parse_expected_versions_arg(&json!({})).unwrap().is_empty());
    let mut expected =
        parse_expected_versions_arg(&json!({"expected_versions": {"5": 2, "10": 0}})).unwrap();
    expected.sort_unstable();
    assert_eq!(expected, [(5, 2), (10, 0)]);
    assert!(parse_expected_versions_arg(&json!({"expected_versions": {"x": 1}})).is_err());
    assert!(parse_expected_versions_arg(&json!({"expected_versions": {"5": -1}})).is_err());
    assert!(parse_expected_versions_arg(&json!({"expected_versions": {"5": "2"}})).is_err());
    assert!(parse_expected_versions_arg(&json!({"expected_versions": [1, 2]})).is_err());
}

#[test]
fn command_effects_map_ids_area_resources_and_scene_wide() {
    let transform = command_effect(&json!({
        "cmd": "set_transform", "id": 5, "position": [1.0, 2.0, 3.0]
    }));
    assert_eq!(transform.entity_ids, [5]);
    assert_eq!(transform.area, Some(Area::point(1.0, 3.0).unwrap()));

    assert_eq!(
        command_effect(&json!({"cmd": "delete_entities", "ids": [2, 3, 2]})).entity_ids,
        [2, 3]
    );
    assert_eq!(
        command_effect(&json!({"cmd": "merge_entities", "ids": [4, 5]})).entity_ids,
        [4, 5]
    );
    assert_eq!(
        command_effect(&json!({
            "cmd": "attach_to_socket", "host_id": 1, "child_ids": [2, 3]
        }))
        .entity_ids,
        [1, 2, 3]
    );
    assert_eq!(
        command_effect(&json!({
            "cmd": "set_retarget_source", "target_id": 9
        }))
        .entity_ids,
        [9]
    );
    assert_eq!(
        command_effect(&json!({"cmd": "upsert_entity_socket", "entity_id": 7})).entity_ids,
        [7]
    );
    let preview = command_effect(&json!({"cmd": "set_preview_playing", "playing": true}));
    assert_eq!(preview.resources, [GlobalResource::PlayMode]);
    let scene = command_effect(&json!({"cmd": "switch_editor_scene", "scene_id": 2}));
    assert_eq!(scene.resources, [GlobalResource::ActiveScene]);
    let hud = command_effect(&json!({"cmd": "set_player_ui_edit_mode", "active": true}));
    assert_eq!(hud.resources, [GlobalResource::HudScreenEditing]);
    assert!(command_effect(&json!({"cmd": "undo"})).scene_wide);
    assert!(command_effect(&json!({"cmd": "clear_scene_content"})).scene_wide);

    let terraform = command_effect(&json!({
        "cmd": "terraform_ground", "center_x": 10.0, "center_z": 20.0, "size": 4.0
    }));
    assert_eq!(
        terraform.area,
        Some(Area::from_center(10.0, 20.0, 2.0, 2.0).unwrap())
    );
    let particle = command_effect(&json!({
        "cmd": "add_particle_emitter", "position": [0.0, 0.0, 0.0], "radius": 2.0
    }));
    assert_eq!(
        particle.area,
        Some(Area::from_center(0.0, 0.0, 2.0, 2.0).unwrap())
    );
    let unknown = command_effect(&json!({"cmd": "set_gravity", "gravity": 9.8}));
    assert!(unknown.entity_ids.is_empty());
    assert!(unknown.area.is_none());
    assert!(!unknown.scene_wide);

    for (cmd, area) in [
        (
            json!({"cmd": "spawn_editor_box", "position": [2.0, 0.0, -3.0]}),
            Area::point(2.0, -3.0).unwrap(),
        ),
        (
            json!({"cmd": "spawn_cached_model", "model_id": "m"}),
            Area::point(0.0, 0.0).unwrap(),
        ),
        (
            json!({"cmd": "spawn_plane_area", "kind": "wall", "position": [-1.0, 0.0, 4.0]}),
            Area::point(-1.0, 4.0).unwrap(),
        ),
        (
            json!({"cmd": "spawn_blueprint_instance", "blueprint": {}}),
            Area::point(0.0, 0.0).unwrap(),
        ),
    ] {
        assert_eq!(command_effect(&cmd).area, Some(area), "{cmd}");
    }
}

#[test]
fn editor_action_effects_map_resources_ids_and_areas() {
    for action in [
        "create_screen",
        "update_screen",
        "delete_screen",
        "duplicate_screen",
        "set_screen_scope",
        "edit_screen",
        "end_edit_screen",
    ] {
        let effect = editor_action_effect(action, &json!({}));
        assert_eq!(effect.resources, [GlobalResource::HudScreenEditing]);
    }
    assert_eq!(
        editor_action_effect("simulate_input", &json!({})).resources,
        [GlobalResource::PlayMode]
    );
    assert_eq!(
        editor_action_effect("place_blueprint", &json!({"position": [3.0, 4.0, 5.0]})).area,
        Some(Area::point(3.0, 5.0).unwrap())
    );
    assert_eq!(
        editor_action_effect("place_blueprint", &json!({})).area,
        Some(Area::point(0.0, 0.0).unwrap())
    );
    assert_eq!(
        editor_action_effect("create_blueprint", &json!({"entity_id": 4})).entity_ids,
        [4]
    );
    assert_eq!(
        editor_action_effect("create_blueprint", &json!({"entity_ids": [5, 6, 5]})).entity_ids,
        [5, 6]
    );
    assert_eq!(
        editor_action_effect("create_tooltip", &json!({"entity_id": 9})).entity_ids,
        [9]
    );
    assert!(editor_action_effect("update_blueprint", &json!({})).scene_wide);
    assert!(editor_action_effect("delete_blueprint", &json!({})).scene_wide);
    let open = editor_action_effect("open_panel", &json!({}));
    assert!(open.entity_ids.is_empty() && open.resources.is_empty());
}

#[test]
fn anonymous_writes_respect_other_leases_and_resources() {
    let mut coord = Coordination::with_ttl(1_000).unwrap();
    let alice = agent("alice");
    let bob = agent("bob");
    coord.acquire_entities(&alice, 1, &[5], 0).unwrap();
    coord
        .acquire_area(
            &alice,
            1,
            Area::from_bounds(0.0, 0.0, 10.0, 10.0).unwrap(),
            0,
        )
        .unwrap();
    coord
        .acquire_resource(&alice, GlobalResource::PlayMode, 0)
        .unwrap();

    let transform = [json!({"cmd": "set_transform", "id": 5})];
    for caller in [None, Some(&bob)] {
        let error = coord
            .check_commands(caller, 1, &transform, &[], &[], 10)
            .unwrap_err();
        assert!(error.contains("'alice'"));
        assert!(error.contains("entity 5"));
    }
    assert!(
        coord
            .check_commands(Some(&alice), 1, &transform, &[], &[], 10)
            .is_ok()
    );
    // Scene ids isolate entity and area leases and versions.
    assert!(
        coord
            .check_commands(None, 2, &transform, &[], &[], 10)
            .is_ok()
    );

    let spawn = [json!({
        "cmd": "spawn_editor_box", "name": "Box", "position": [5.0, 0.0, 5.0],
        "scale": [1.0, 1.0, 1.0]
    })];
    let error = coord
        .check_commands(None, 1, &spawn, &[], &[], 10)
        .unwrap_err();
    assert!(error.contains("'alice'"));
    assert!(error.contains("overlaps"));

    let play = [json!({"cmd": "set_preview_playing", "playing": true})];
    let error = coord
        .check_commands(None, 1, &play, &[], &[], 10)
        .unwrap_err();
    assert!(error.contains("'play_mode'"));
    assert!(error.contains("'alice'"));
    assert!(
        coord
            .check_commands(Some(&alice), 1, &play, &[], &[], 10)
            .is_ok()
    );

    // Versions are only checked when expected_versions is sent.
    coord.record_command(1, &transform[0], &[], 20);
    assert_eq!(coord.version(1, 5), 1);
    assert!(
        coord
            .check_commands(Some(&alice), 1, &transform, &[], &[], 30)
            .is_ok()
    );
    let error = coord
        .check_commands(Some(&alice), 1, &transform, &[(5, 0)], &[], 30)
        .unwrap_err();
    assert!(error.contains("stale expected version"));
    assert!(error.contains("expected 0"));
    assert!(error.contains("current version is 1"));
    assert!(
        coord
            .check_commands(Some(&alice), 1, &transform, &[(5, 1)], &[], 30)
            .is_ok()
    );
}

#[test]
fn record_command_bumps_versions_for_human_and_scene_wide_changes() {
    let mut coord = Coordination::with_ttl(1_000).unwrap();
    let alice = agent("alice");
    coord.acquire_entities(&alice, 1, &[1], 0).unwrap();

    // Human edit on a leased entity: no gate, version still bumps.
    let moved = json!({"cmd": "set_transform", "id": 1});
    assert_eq!(coord.record_command(1, &moved, &[1], 10), [(1, 1)]);
    assert_eq!(coord.entity_lease_holder(1, 1, 10), Some(&alice));

    let removed = json!({"cmd": "delete_entities", "ids": [1, 2]});
    assert_eq!(
        coord.record_command(1, &removed, &[1, 2], 20),
        [(1, 2), (2, 1)]
    );

    let undo = json!({"cmd": "undo"});
    assert_eq!(
        coord.record_command(1, &undo, &[1, 2, 3], 30),
        [(1, 3), (2, 2), (3, 1)]
    );

    let unrelated = json!({"cmd": "set_gravity", "gravity": 9.8});
    assert!(
        coord
            .record_command(1, &unrelated, &[1, 2, 3], 40)
            .is_empty()
    );
    assert_eq!(coord.version(1, 1), 3);
}

#[test]
fn lease_action_acquires_renews_releases_and_expires() {
    let mut coord = Coordination::with_ttl(1_000).unwrap();
    assert!(apply_lease_action(&mut coord, &json!({"entities": [5]}), 1, 0).is_err());

    let acquired = apply_lease_action(
        &mut coord,
        &json!({"agent_id": "alice", "entities": [5, 6]}),
        1,
        0,
    )
    .unwrap();
    assert_eq!(acquired["op"], "acquire");
    assert_eq!(acquired["entity_ids"], json!([5, 6]));
    let error = apply_lease_action(
        &mut coord,
        &json!({"agent_id": "bob", "entities": [5]}),
        1,
        10,
    )
    .unwrap_err();
    assert!(error.contains("'alice'"));
    assert!(
        apply_lease_action(
            &mut coord,
            &json!({"agent_id": "alice", "op": "renew", "entities": [5]}),
            1,
            100,
        )
        .is_ok()
    );
    let released = apply_lease_action(
        &mut coord,
        &json!({"agent_id": "alice", "op": "release", "entities": [5, 6]}),
        1,
        100,
    )
    .unwrap();
    assert_eq!(released["released"], 2);

    let area = apply_lease_action(
        &mut coord,
        &json!({"agent_id": "alice", "area": [0.0, 0.0, 10.0, 10.0]}),
        1,
        0,
    )
    .unwrap();
    assert_eq!(area["lease_id"], 1);
    let conflict = apply_lease_action(
        &mut coord,
        &json!({"agent_id": "bob", "area": [5.0, 5.0, 6.0, 6.0]}),
        1,
        999,
    )
    .unwrap_err();
    assert!(conflict.contains("'alice'"));
    assert!(
        apply_lease_action(
            &mut coord,
            &json!({"agent_id": "alice", "op": "renew", "lease_id": 1}),
            1,
            500,
        )
        .is_ok()
    );
    assert!(
        apply_lease_action(
            &mut coord,
            &json!({"agent_id": "bob", "area": [5.0, 5.0, 6.0, 6.0]}),
            1,
            1_400,
        )
        .is_err()
    );
    let released = apply_lease_action(
        &mut coord,
        &json!({"agent_id": "alice", "op": "release", "lease_id": 1}),
        1,
        500,
    )
    .unwrap();
    assert_eq!(released["released"], json!(true));
    let released_again = apply_lease_action(
        &mut coord,
        &json!({"agent_id": "alice", "op": "release", "lease_id": 1}),
        1,
        500,
    )
    .unwrap();
    assert_eq!(released_again["released"], json!(false));
    // Expired leases free the area for another agent.
    let bob_area = apply_lease_action(
        &mut coord,
        &json!({"agent_id": "bob", "area": [0.0, 0.0, 10.0, 10.0]}),
        1,
        2_000,
    )
    .unwrap();
    assert_eq!(bob_area["lease_id"], 2);
    assert!(
        apply_lease_action(
            &mut coord,
            &json!({"agent_id": "alice", "area": [0.0, 0.0, 10.0, 10.0]}),
            1,
            2_999,
        )
        .is_err()
    );
    assert!(
        apply_lease_action(
            &mut coord,
            &json!({"agent_id": "alice", "area": [0.0, 0.0, 10.0, 10.0]}),
            1,
            3_000,
        )
        .is_ok()
    );

    let resource = apply_lease_action(
        &mut coord,
        &json!({"agent_id": "alice", "resource": "play_mode"}),
        1,
        4_000,
    )
    .unwrap();
    assert_eq!(resource["resource"], "play_mode");
    let conflict = apply_lease_action(
        &mut coord,
        &json!({"agent_id": "bob", "resource": "play_mode"}),
        1,
        4_010,
    )
    .unwrap_err();
    assert!(conflict.contains("'alice'"));
    assert!(
        apply_lease_action(
            &mut coord,
            &json!({"agent_id": "bob", "op": "renew", "resource": "play_mode"}),
            1,
            4_010,
        )
        .is_err()
    );
    let released = apply_lease_action(
        &mut coord,
        &json!({"agent_id": "alice", "op": "release", "resource": "play_mode"}),
        1,
        4_010,
    )
    .unwrap();
    assert_eq!(released["released"], json!(true));
    assert!(
        apply_lease_action(
            &mut coord,
            &json!({"agent_id": "bob", "resource": "play_mode"}),
            1,
            4_010,
        )
        .is_ok()
    );

    assert!(
        apply_lease_action(
            &mut coord,
            &json!({"agent_id": "alice", "op": "bogus", "resource": "play_mode"}),
            1,
            10,
        )
        .is_err()
    );
    assert!(
        apply_lease_action(
            &mut coord,
            &json!({"agent_id": "alice", "resource": "nope"}),
            1,
            10,
        )
        .is_err()
    );
    assert!(
        apply_lease_action(
            &mut coord,
            &json!({"agent_id": "alice", "entities": [], "resource": "play_mode"}),
            1,
            10,
        )
        .is_err()
    );
    assert!(
        apply_lease_action(
            &mut coord,
            &json!({"agent_id": "alice", "area": [0.0, 0.0, 1.0]}),
            1,
            10,
        )
        .is_err()
    );
    assert!(
        apply_lease_action(
            &mut coord,
            &json!({"agent_id": "alice", "scene_id": 2, "entities": [1]}),
            1,
            10,
        )
        .is_err()
    );
}

#[test]
fn entity_list_is_decorated_with_versions() {
    let mut coord = Coordination::new();
    coord.bump_entity(1, 5);
    coord.bump_entity(1, 5);
    let mut event = json!({
        "event": "entity_list",
        "entities": [{"id": 5, "name": "A"}, {"id": 6, "name": "B"}, "skip"]
    });
    coord.decorate_entity_list(&mut event, 1);
    assert_eq!(event["entities"][0]["version"], 2);
    assert_eq!(event["entities"][1]["version"], 0);
    coord.decorate_entity_list(&mut event, 2);
    assert_eq!(event["entities"][0]["version"], 0);
}

#[test]
fn default_leases_last_ten_minutes_and_holder_writes_renew_them() {
    assert_eq!(super::DEFAULT_LEASE_TTL_MS, 600_000);
    let alice = agent("alice");
    let bob = agent("bob");

    let mut def = Coordination::new();
    def.acquire_entities(&alice, 1, &[5], 0).unwrap();
    let intent = WriteIntent::new(1).with_entities([5]);
    assert!(def.check_write(&bob, &intent, 599_999).is_err());
    assert!(def.check_write(&bob, &intent, 600_000).is_ok());

    let mut coord = Coordination::new();
    coord.acquire_entities(&alice, 1, &[5], 0).unwrap();
    coord
        .acquire_area(&alice, 1, Area::from_bounds(0.0, 0.0, 4.0, 4.0).unwrap(), 0)
        .unwrap();
    coord
        .acquire_resource(&alice, GlobalResource::PlayMode, 0)
        .unwrap();
    coord.acquire_entities(&bob, 1, &[7], 0).unwrap();

    assert_eq!(coord.renew_holder_leases(&alice, 500_000), 3);
    assert!(coord.check_write(&bob, &intent, 1_099_999).is_err());
    assert!(coord.check_write(&bob, &intent, 1_100_000).is_ok());
    let area_intent = WriteIntent::new(1).with_area(Area::point(1.0, 1.0).unwrap());
    assert!(coord.check_write(&bob, &area_intent, 1_099_999).is_err());
    assert!(coord.check_write(&bob, &area_intent, 1_100_000).is_ok());
    assert!(
        coord
            .check_resource(&bob, GlobalResource::PlayMode, 1_099_999)
            .is_err()
    );
    assert!(
        coord
            .check_resource(&bob, GlobalResource::PlayMode, 1_100_000)
            .is_ok()
    );
    // Another agent's lease was not extended by alice's renewal.
    let bob_entity = WriteIntent::new(1).with_entities([7]);
    assert!(coord.check_write(&alice, &bob_entity, 599_999).is_err());
    assert!(coord.check_write(&alice, &bob_entity, 600_000).is_ok());
}

#[test]
fn lease_errors_tell_holder_to_send_agent_id_even_when_anonymous() {
    let mut coord = Coordination::new();
    let alice = agent("alice");
    coord.acquire_entities(&alice, 1, &[5], 0).unwrap();
    coord
        .acquire_area(&alice, 1, Area::from_bounds(0.0, 0.0, 4.0, 4.0).unwrap(), 0)
        .unwrap();
    coord
        .acquire_resource(&alice, GlobalResource::AgentCamera, 0)
        .unwrap();

    let entity = coord
        .check_write_as(None, &WriteIntent::new(1).with_entities([5]), 10)
        .unwrap_err()
        .to_string();
    let hint = "if you are 'alice', send agent_id";
    assert!(entity.contains(hint));
    let area = coord
        .check_write_as(
            None,
            &WriteIntent::new(1).with_area(Area::point(1.0, 1.0).unwrap()),
            10,
        )
        .unwrap_err()
        .to_string();
    assert!(area.contains(hint));
    let resource = coord
        .check_resource_as(None, GlobalResource::AgentCamera, 10)
        .unwrap_err()
        .to_string();
    assert!(resource.contains(hint));
}

#[test]
fn check_write_combines_ids_area_and_versions_with_clear_errors() {
    let mut coord = Coordination::with_ttl(1_000).unwrap();
    let alice = agent("alice");
    let bob = agent("bob");
    coord.acquire_entities(&alice, 1, &[5], 0).unwrap();
    coord
        .acquire_area(&alice, 1, Area::from_bounds(0.0, 0.0, 4.0, 4.0).unwrap(), 0)
        .unwrap();
    coord.bump_entity(1, 5);

    // Entity lease has priority and reports the holder.
    let intent = WriteIntent::new(1)
        .with_entities([5])
        .with_area(Area::point(2.0, 2.0).unwrap())
        .expecting(5, 1);
    let error = coord.check_write(&bob, &intent, 10).unwrap_err();
    assert_eq!(expect_entity_conflict(error).2, alice);

    // Without a leased id the area conflict is reported with its holder.
    let area_intent = WriteIntent::new(1)
        .with_entities([6])
        .with_area(Area::point(2.0, 2.0).unwrap())
        .expecting(6, 0);
    let error = coord.check_write(&bob, &area_intent, 10).unwrap_err();
    assert_eq!(expect_area_conflict(error).1, alice);

    // Outside the area, stale versions still fail even for other ids.
    let stale_intent = WriteIntent::new(1)
        .with_entities([6])
        .with_area(Area::point(20.0, 20.0).unwrap())
        .expecting(5, 0);
    let error = coord.check_write(&bob, &stale_intent, 10).unwrap_err();
    assert_eq!(expect_stale(error), (1, 5, 0, 1));

    // A clean intent passes.
    let clean = WriteIntent::new(1)
        .with_entities([6])
        .with_area(Area::point(20.0, 20.0).unwrap())
        .expecting(5, 1)
        .expecting(6, 0);
    assert!(coord.check_write(&bob, &clean, 10).is_ok());
}
