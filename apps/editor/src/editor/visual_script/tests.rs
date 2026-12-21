use egui_snarl::{InPinId, OutPinId};

use super::*;

#[test]
fn canonical_document_roundtrip() {
    let mut doc = GraphDocument::empty(GraphContext::Scene, Some(3), None);
    let event = doc.graph.insert_node(
        egui::pos2(10.0, 20.0),
        VisualNode::new(NodeKind::SceneBegin, "n_event".into(), NodeData::default()),
    );
    let mut data = NodeKind::Log.default_data();
    data.message = "Hola".into();
    let log = doc.graph.insert_node(
        egui::pos2(200.0, 20.0),
        VisualNode::new(NodeKind::Log, "n_log".into(), data),
    );
    doc.graph.connect(
        OutPinId {
            node: event,
            output: 0,
        },
        InPinId {
            node: log,
            input: 0,
        },
    );

    let json = doc.to_json();
    assert_eq!(json["version"], 1);
    assert_eq!(json["context"], "scene");
    assert_eq!(json["sceneId"], 3);
    assert_eq!(json["nodes"][0]["id"], "n_event");
    assert_eq!(json["nodes"][0]["type"], "event.scene_begin");
    assert_eq!(json["nodes"][1]["data"]["message"], "Hola");
    assert_eq!(json["edges"][0]["sourceHandle"], "exec");
    assert_eq!(json["edges"][0]["targetHandle"], "exec_in");

    let restored = GraphDocument::from_json(Some(&json), GraphContext::Scene, Some(3), None);
    assert_eq!(restored.graph.nodes().count(), 2);
    assert_eq!(restored.graph.wires().count(), 1);
    assert!(restored.node_by_uid("n_log").is_some());
}

#[test]
fn node_catalog_matches_react() {
    let scene: Vec<&str> = NodeKind::ALL
        .into_iter()
        .filter(|kind| kind.available_in(GraphContext::Scene))
        .map(NodeKind::as_str)
        .collect();
    assert_eq!(
        scene,
        vec![
            "event.scene_begin",
            "event.tick",
            "flow.sequence",
            "flow.if",
            "flow.for_repeat",
            "flow.for_each_entity",
            "action.log",
            "action.play_animation",
            "action.set_reflection_tier",
            "action.set_camera_filter",
        ]
    );
    let entity: Vec<&str> = NodeKind::ALL
        .into_iter()
        .filter(|kind| kind.available_in(GraphContext::Entity))
        .map(NodeKind::as_str)
        .collect();
    assert_eq!(
        entity,
        vec![
            "event.entity_start",
            "event.entity_update",
            "flow.sequence",
            "flow.if",
            "flow.for_repeat",
            "action.log",
            "action.play_animation",
            "action.set_scale",
            "action.move_to",
            "action.translate",
        ]
    );
}
