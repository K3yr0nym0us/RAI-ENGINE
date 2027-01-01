use super::*;

#[test]
fn deserialize_spawn_plane_area_command() {
    let json = r#"{"cmd":"spawn_plane_area","kind":"trigger","position":[1.0,2.0,3.0],"size":[4.0,5.0],"yaw_degrees":90.0,"rotation":[0.0,1.0,0.0,0.0],"name":"Exit"}"#;
    let cmd: EngineCommand = serde_json::from_str(json).expect("spawn_plane_area IPC");
    match cmd {
        EngineCommand::Only3d(EngineCommand3dOnly::Build(BuildCommand::SpawnPlaneArea {
            kind,
            position,
            size,
            yaw_degrees,
            rotation,
            name,
            ..
        })) => {
            assert_eq!(kind, "trigger");
            assert_eq!(position, [1.0, 2.0, 3.0]);
            assert_eq!(size, [4.0, 5.0]);
            assert_eq!(yaw_degrees, 90.0);
            assert_eq!(rotation, Some([0.0, 1.0, 0.0, 0.0]));
            assert_eq!(name.as_deref(), Some("Exit"));
        }
        other => panic!("expected Only3d SpawnPlaneArea, got {other:?}"),
    }
}

#[test]
fn spawn_editor_box_accepts_full_configuration_and_minimal_defaults() {
    let full = r#"{"cmd":"spawn_editor_box","name":"Crate","position":[1.0,2.0,3.0],"rotation":[0.0,0.70710677,0.0,0.70710677],"scale":[2.0,1.0,3.0],"shape":"stairs","color":[1.0,0.0,0.0,0.4],"texture_path":"library:metal","texture_repeat":[2.0,3.0],"steps":8,"collision":false,"physics_enabled":true,"physics_type":"dynamic","edge_radii":[0.01,0.01,0.01,0.01,0.01,0.01,0.01,0.01,0.01,0.01,0.01,0.01],"interactable":{"enabled":true,"key":"F","once":true,"max_distance":5.0,"tooltip_id":"tip_1","tooltip_distance":7.0,"trigger":"hold","action":"animation","action_name":"open","highlight":true,"highlight_color":[1,2,3]}}"#;
    let cmd: EngineCommand = serde_json::from_str(full).expect("spawn_editor_box full IPC");
    match cmd {
        EngineCommand::Only3d(EngineCommand3dOnly::Build(BuildCommand::SpawnEditorBox {
            name,
            position,
            rotation,
            scale,
            shape,
            color,
            texture_path,
            texture_repeat,
            steps,
            collision,
            physics_enabled,
            physics_type,
            interactable,
            edge_radii,
        })) => {
            assert_eq!(name, "Crate");
            assert_eq!(position, [1.0, 2.0, 3.0]);
            assert_eq!(rotation, Some([0.0, 0.70710677, 0.0, 0.70710677]));
            assert_eq!(scale, [2.0, 1.0, 3.0]);
            assert_eq!(shape.as_deref(), Some("stairs"));
            assert_eq!(color, Some([1.0, 0.0, 0.0, 0.4]));
            assert_eq!(texture_path.as_deref(), Some("library:metal"));
            assert_eq!(texture_repeat, Some([2.0, 3.0]));
            assert_eq!(steps, Some(8));
            assert_eq!(collision, Some(false));
            assert_eq!(physics_enabled, Some(true));
            assert_eq!(physics_type.as_deref(), Some("dynamic"));
            let interactable = interactable.expect("interactable");
            assert_eq!(interactable.key.as_deref(), Some("F"));
            assert_eq!(interactable.once, Some(true));
            assert_eq!(interactable.max_distance, Some(5.0));
            assert_eq!(interactable.tooltip_id.as_deref(), Some("tip_1"));
            assert_eq!(interactable.tooltip_distance, Some(7.0));
            assert_eq!(interactable.trigger.as_deref(), Some("hold"));
            assert_eq!(interactable.action.as_deref(), Some("animation"));
            assert_eq!(interactable.action_name.as_deref(), Some("open"));
            assert_eq!(interactable.highlight, Some(true));
            assert_eq!(interactable.highlight_color, Some([1, 2, 3]));
            assert_eq!(edge_radii, Some([0.01; 12]));
        }
        other => panic!("expected Only3d SpawnEditorBox, got {other:?}"),
    }

    let minimal: EngineCommand =
        serde_json::from_str(r#"{"cmd":"spawn_editor_box"}"#).expect("minimal box");
    match minimal {
        EngineCommand::Only3d(EngineCommand3dOnly::Build(BuildCommand::SpawnEditorBox {
            name,
            position,
            scale,
            shape,
            rotation,
            physics_enabled,
            interactable,
            ..
        })) => {
            assert!(name.is_empty());
            assert_eq!(position, [0.0; 3]);
            assert_eq!(scale, [1.0; 3]);
            assert_eq!(shape, None);
            assert_eq!(rotation, None);
            assert_eq!(physics_enabled, None);
            assert_eq!(interactable, None);
        }
        other => panic!("expected Only3d SpawnEditorBox, got {other:?}"),
    }
}

#[test]
fn set_edge_radius_accepts_presets_and_edge_names() {
    let preset: EngineCommand = serde_json::from_str(
        r#"{"cmd":"set_edge_radius","id":7,"edges":"vertical","radius":0.04}"#,
    )
    .expect("preset");
    match preset {
        EngineCommand::Only3d(EngineCommand3dOnly::Build(BuildCommand::SetEdgeRadius {
            id,
            edges: EdgeRadiusTargets::Preset(name),
            radius,
        })) => {
            assert_eq!(id, 7);
            assert_eq!(name, "vertical");
            assert!((radius - 0.04).abs() < 1e-6);
        }
        other => panic!("expected SetEdgeRadius preset, got {other:?}"),
    }
    let names: EngineCommand = serde_json::from_str(
        r#"{"cmd":"set_edge_radius","id":7,"edges":["top_front","bottom_left"],"radius":0.0}"#,
    )
    .expect("edge names");
    match names {
        EngineCommand::Only3d(EngineCommand3dOnly::Build(BuildCommand::SetEdgeRadius {
            id,
            edges: EdgeRadiusTargets::Names(list),
            radius,
        })) => {
            assert_eq!(id, 7);
            assert_eq!(list, vec!["top_front", "bottom_left"]);
            assert_eq!(radius, 0.0);
        }
        other => panic!("expected SetEdgeRadius names, got {other:?}"),
    }
}

#[test]
fn other_spawn_commands_accept_optional_final_configuration() {
    let model = r#"{"cmd":"spawn_cached_model","model_id":"model_box","name":"Crate","position":[1.0,0.0,2.0],"scale":[2.0,2.0,2.0],"physics_enabled":true,"physics_type":"dynamic","collision":false,"interactable":{"enabled":true}}"#;
    let cmd: EngineCommand = serde_json::from_str(model).expect("spawn_cached_model IPC");
    match cmd {
        EngineCommand::Only3d(EngineCommand3dOnly::Models(ModelsCommand::SpawnCachedModel {
            model_id,
            position,
            scale,
            physics_enabled,
            physics_type,
            collision,
            interactable,
            ..
        })) => {
            assert_eq!(model_id, "model_box");
            assert_eq!(position, [1.0, 0.0, 2.0]);
            assert_eq!(scale, [2.0, 2.0, 2.0]);
            assert_eq!(physics_enabled, Some(true));
            assert_eq!(physics_type.as_deref(), Some("dynamic"));
            assert_eq!(collision, Some(false));
            assert_eq!(interactable.and_then(|cfg| cfg.enabled), Some(true));
        }
        other => panic!("expected Only3d SpawnCachedModel, got {other:?}"),
    }

    let plan = r#"{"cmd":"spawn_plane_area","kind":"wall","interactable":{"key":"G"}}"#;
    let cmd: EngineCommand = serde_json::from_str(plan).expect("spawn_plane_area IPC");
    match cmd {
        EngineCommand::Only3d(EngineCommand3dOnly::Build(BuildCommand::SpawnPlaneArea {
            kind,
            position,
            size,
            interactable,
            ..
        })) => {
            assert_eq!(kind, "wall");
            assert_eq!(position, [0.0; 3]);
            assert_eq!(size, [4.0, 3.0]);
            assert_eq!(interactable.and_then(|cfg| cfg.key).as_deref(), Some("G"));
        }
        other => panic!("expected Only3d SpawnPlaneArea, got {other:?}"),
    }

    let blueprint = r#"{"cmd":"spawn_blueprint_instance","blueprint":{"blueprint_id":"bp_1","model":"model_box"},"name":"House","collision":false,"physics_enabled":true,"physics_type":"static","interactable":{"tooltip_id":"tip_1"}}"#;
    let cmd: EngineCommand = serde_json::from_str(blueprint).expect("spawn_blueprint_instance IPC");
    match cmd {
        EngineCommand::Only3d(EngineCommand3dOnly::Build(
            BuildCommand::SpawnBlueprintInstance {
                position,
                name,
                collision,
                physics_enabled,
                physics_type,
                interactable,
                ..
            },
        )) => {
            assert_eq!(position, [0.0; 3]);
            assert_eq!(name.as_deref(), Some("House"));
            assert_eq!(collision, Some(false));
            assert_eq!(physics_enabled, Some(true));
            assert_eq!(physics_type.as_deref(), Some("static"));
            assert_eq!(
                interactable.and_then(|cfg| cfg.tooltip_id).as_deref(),
                Some("tip_1")
            );
        }
        other => panic!("expected Only3d SpawnBlueprintInstance, got {other:?}"),
    }
}

#[test]
fn deserialize_set_reflection_tier_command() {
    let json = r#"{"cmd":"set_reflection_tier","tier":"medium"}"#;
    let cmd: EngineCommand = serde_json::from_str(json).expect("set_reflection_tier IPC");
    match cmd {
        EngineCommand::Only3d(EngineCommand3dOnly::Rendering(
            RenderingCommand::SetReflectionTier { tier },
        )) => {
            assert_eq!(tier, "medium");
        }
        other => panic!("expected Only3d SetReflectionTier, got {other:?}"),
    }
}

#[test]
fn deserialize_set_taa_command() {
    let json = r#"{"cmd":"set_taa","enabled":true}"#;
    let cmd: EngineCommand = serde_json::from_str(json).expect("set_taa IPC");
    match cmd {
        EngineCommand::Only3d(EngineCommand3dOnly::Rendering(RenderingCommand::SetTaa {
            enabled,
            ..
        })) => {
            assert!(enabled);
        }
        other => panic!("expected Only3d SetTaa, got {other:?}"),
    }
}

#[test]
fn deserialize_set_taa_command_with_params() {
    let json = r#"{"cmd":"set_taa","enabled":true,"blend":0.7,"jitter_scale":0.8}"#;
    let cmd: EngineCommand = serde_json::from_str(json).expect("set_taa IPC with params");
    match cmd {
        EngineCommand::Only3d(EngineCommand3dOnly::Rendering(RenderingCommand::SetTaa {
            enabled,
            blend,
            jitter_scale,
        })) => {
            assert!(enabled);
            assert_eq!(blend, Some(0.7));
            assert_eq!(jitter_scale, Some(0.8));
        }
        other => panic!("expected Only3d SetTaa, got {other:?}"),
    }
}

#[test]
fn deserialize_set_model_lod_command() {
    let json =
        r#"{"cmd":"set_model_lod","enabled":true,"lod1_distance_m":35.0,"lod2_distance_m":90.0}"#;
    let cmd: EngineCommand = serde_json::from_str(json).expect("set_model_lod IPC");
    match cmd {
        EngineCommand::Only3d(EngineCommand3dOnly::Rendering(RenderingCommand::SetModelLod {
            enabled,
            lod1_distance_m,
            lod2_distance_m,
        })) => {
            assert!(enabled);
            assert_eq!(lod1_distance_m, Some(35.0));
            assert_eq!(lod2_distance_m, Some(90.0));
        }
        other => panic!("expected Only3d SetModelLod, got {other:?}"),
    }
}

#[test]
fn deserialize_set_retarget_source_command() {
    let json = r#"{"cmd":"set_retarget_source","target_id":7,"source_model_id":"model_hero","clip_id":"wave","clip_root_motion":true}"#;
    let cmd: EngineCommand = serde_json::from_str(json).expect("set_retarget_source IPC");
    match cmd {
        EngineCommand::Only3d(EngineCommand3dOnly::Animation(
            AnimationCommand::SetRetargetSource {
                target_id,
                source_model_id,
                clip_id,
                clip_root_motion,
            },
        )) => {
            assert_eq!(target_id, 7);
            assert_eq!(source_model_id, "model_hero");
            assert_eq!(clip_id, "wave");
            assert_eq!(clip_root_motion, Some(true));
        }
        other => panic!("expected Only3d SetRetargetSource, got {other:?}"),
    }
}

#[test]
fn deserialize_remove_retarget_source_command() {
    let json = r#"{"cmd":"remove_retarget_source","target_id":7,"clip_id":"wave"}"#;
    let cmd: EngineCommand = serde_json::from_str(json).expect("remove_retarget_source IPC");
    match cmd {
        EngineCommand::Only3d(EngineCommand3dOnly::Animation(
            AnimationCommand::RemoveRetargetSource {
                target_id,
                source_model_id,
                clip_id,
            },
        )) => {
            assert_eq!(target_id, 7);
            assert_eq!(source_model_id, None);
            assert_eq!(clip_id.as_deref(), Some("wave"));
        }
        other => panic!("expected Only3d RemoveRetargetSource, got {other:?}"),
    }

    let all_json =
        r#"{"cmd":"remove_retarget_source","target_id":9,"source_model_id":"hero","clip_id":null}"#;
    let all_cmd: EngineCommand = serde_json::from_str(all_json).expect("remove all retarget IPC");
    match all_cmd {
        EngineCommand::Only3d(EngineCommand3dOnly::Animation(
            AnimationCommand::RemoveRetargetSource {
                target_id,
                source_model_id,
                clip_id,
            },
        )) => {
            assert_eq!(target_id, 9);
            assert_eq!(source_model_id.as_deref(), Some("hero"));
            assert_eq!(clip_id, None);
        }
        other => panic!("expected Only3d RemoveRetargetSource, got {other:?}"),
    }
}

#[test]
fn deserialize_spawn_reflection_probe_command() {
    let json = r#"{"cmd":"spawn_reflection_probe"}"#;
    let cmd: EngineCommand = serde_json::from_str(json).expect("spawn_reflection_probe IPC");
    match cmd {
        EngineCommand::Only3d(EngineCommand3dOnly::Rendering(
            RenderingCommand::SpawnReflectionProbe { position },
        )) => {
            assert_eq!(position, None);
        }
        other => panic!("expected Only3d SpawnReflectionProbe, got {other:?}"),
    }
}

#[test]
fn deserialize_set_reflection_debug_view_command() {
    let json = r#"{"cmd":"set_reflection_debug_view","view":"ssr_debug"}"#;
    let cmd: EngineCommand = serde_json::from_str(json).expect("set_reflection_debug_view IPC");
    match cmd {
        EngineCommand::Only3d(EngineCommand3dOnly::Rendering(
            RenderingCommand::SetReflectionDebugView { view },
        )) => {
            assert_eq!(view, "ssr_debug");
        }
        other => panic!("expected Only3d SetReflectionDebugView, got {other:?}"),
    }
}

#[test]
fn deserialize_list_entities_command() {
    let json = r#"{"cmd":"list_entities"}"#;
    let cmd: EngineCommand = serde_json::from_str(json).expect("list_entities IPC");
    match cmd {
        EngineCommand::Only3d(EngineCommand3dOnly::Scene(SceneCommand::ListEntities)) => {}
        other => panic!("expected Only3d ListEntities, got {other:?}"),
    }
}

#[test]
fn deserialize_capture_viewport_command() {
    let json = r#"{"cmd":"capture_viewport","path":"C:\\tmp\\shot.png"}"#;
    let cmd: EngineCommand = serde_json::from_str(json).expect("capture_viewport IPC");
    match cmd {
        EngineCommand::Only3d(EngineCommand3dOnly::Scene(SceneCommand::CaptureViewport {
            path,
            include_ui,
        })) => {
            assert!(!include_ui);
            assert_eq!(path, "C:\\tmp\\shot.png");
        }
        other => panic!("expected Only3d CaptureViewport, got {other:?}"),
    }
}

#[test]
fn deserialize_export_glb_command() {
    let json = r#"{"cmd":"export_glb","ids":[1,2],"path":"C:\\tmp\\model.glb"}"#;
    let cmd: EngineCommand = serde_json::from_str(json).expect("export_glb IPC");
    match cmd {
        EngineCommand::Only3d(EngineCommand3dOnly::Scene(SceneCommand::ExportGlb {
            ids,
            path,
            max_texture_side,
            fused,
        })) => {
            assert_eq!(ids, vec![1, 2]);
            assert_eq!(path, "C:\\tmp\\model.glb");
            assert_eq!(max_texture_side, None);
            assert!(!fused);
        }
        other => panic!("expected Only3d ExportGlb, got {other:?}"),
    }

    let json =
        r#"{"cmd":"export_glb","ids":[3],"path":"C:\\tmp\\model.glb","max_texture_side":2048}"#;
    let cmd: EngineCommand = serde_json::from_str(json).expect("export_glb IPC side");
    match cmd {
        EngineCommand::Only3d(EngineCommand3dOnly::Scene(SceneCommand::ExportGlb {
            ids,
            max_texture_side,
            fused,
            ..
        })) => {
            assert_eq!(ids, vec![3]);
            assert_eq!(max_texture_side, Some(2048));
            assert!(!fused);
        }
        other => panic!("expected Only3d ExportGlb, got {other:?}"),
    }

    let json = r#"{"cmd":"export_glb","ids":[1,2],"path":"C:\\tmp\\model.glb","fused":true}"#;
    let cmd: EngineCommand = serde_json::from_str(json).expect("export_glb fused IPC");
    match cmd {
        EngineCommand::Only3d(EngineCommand3dOnly::Scene(SceneCommand::ExportGlb {
            fused,
            ..
        })) => assert!(fused),
        other => panic!("expected Only3d ExportGlb, got {other:?}"),
    }
}

#[test]
fn deserialize_list_blueprints_command() {
    let cmd: EngineCommand =
        serde_json::from_str(r#"{"cmd":"list_blueprints"}"#).expect("list_blueprints IPC");
    assert!(matches!(
        cmd,
        EngineCommand::Only3d(EngineCommand3dOnly::Build(BuildCommand::ListBlueprints))
    ));
}

#[test]
fn deserialize_update_blueprint_command() {
    let json = r#"{
        "cmd":"update_blueprint",
        "blueprint_id":"worldgen:biome:forest:fir_tree_01:0",
        "name":"Pine",
        "category":"environment",
        "colision":true,
        "physics_enabled":true,
        "physics_type":"static",
        "scale":[1.0,2.0,1.0],
        "rotation":[0.0,0.0,0.0,1.0],
        "ground_blend":0.4
    }"#;
    let cmd: EngineCommand = serde_json::from_str(json).expect("update_blueprint IPC");
    match cmd {
        EngineCommand::Only3d(EngineCommand3dOnly::Build(BuildCommand::UpdateBlueprint {
            blueprint_id,
            name,
            category,
            colision,
            physics_enabled,
            physics_type,
            scale,
            rotation,
            scripts,
            ground_blend,
        })) => {
            assert_eq!(blueprint_id, "worldgen:biome:forest:fir_tree_01:0");
            assert_eq!(name.as_deref(), Some("Pine"));
            assert_eq!(category.as_deref(), Some("environment"));
            assert_eq!(colision, Some(true));
            assert_eq!(physics_enabled, Some(true));
            assert_eq!(physics_type.as_deref(), Some("static"));
            assert_eq!(scale, Some([1.0, 2.0, 1.0]));
            assert_eq!(rotation, Some([0.0, 0.0, 0.0, 1.0]));
            assert!(scripts.is_none());
            assert_eq!(ground_blend, Some(0.4));
        }
        other => panic!("expected Only3d UpdateBlueprint, got {other:?}"),
    }
}

#[test]
fn deserializes_representative_command_of_each_domain_group() {
    let cases = [
        (r#"{"cmd":"get_models_list"}"#, "models"),
        (r#"{"cmd":"list_blueprints"}"#, "build"),
        (r#"{"cmd":"world_gen_stop"}"#, "world_gen"),
        (r#"{"cmd":"list_entities"}"#, "scene"),
        (
            r#"{"cmd":"set_entity_npc","id":1,"is_npc":true}"#,
            "entities",
        ),
        (
            r#"{"cmd":"remove_retarget_source","target_id":7}"#,
            "animation",
        ),
        (r#"{"cmd":"list_entity_bones","entity_id":3}"#, "sockets"),
        (
            r#"{"cmd":"set_reflection_tier","tier":"medium"}"#,
            "rendering",
        ),
        (r#"{"cmd":"list_particle_emitters"}"#, "particles"),
        (r#"{"cmd":"reset_sculpt","id":5}"#, "terrain"),
    ];
    for (json, group) in cases {
        let cmd: EngineCommand3dOnly =
            serde_json::from_str(json).unwrap_or_else(|err| panic!("{group}: {err}"));
        let actual = match cmd {
            EngineCommand3dOnly::Models(_) => "models",
            EngineCommand3dOnly::Build(_) => "build",
            EngineCommand3dOnly::WorldGen(_) => "world_gen",
            EngineCommand3dOnly::Scene(_) => "scene",
            EngineCommand3dOnly::Entities(_) => "entities",
            EngineCommand3dOnly::Animation(_) => "animation",
            EngineCommand3dOnly::Sockets(_) => "sockets",
            EngineCommand3dOnly::Rendering(_) => "rendering",
            EngineCommand3dOnly::Particles(_) => "particles",
            EngineCommand3dOnly::Terrain(_) => "terrain",
        };
        assert_eq!(actual, group, "{json}");
    }
    let err = serde_json::from_str::<EngineCommand3dOnly>(r#"{"cmd":"not_a_command"}"#)
        .unwrap_err()
        .to_string();
    assert!(err.contains("unknown variant"), "{err}");
}
