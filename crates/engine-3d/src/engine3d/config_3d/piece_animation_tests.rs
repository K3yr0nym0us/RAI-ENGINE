use super::*;
use glam::{Quat, Vec3};

fn approx(a: f32, b: f32) {
    assert!((a - b).abs() < 1e-4, "{a} != {b}");
}

fn approx_vec(a: [f32; 3], b: [f32; 3]) {
    approx(a[0], b[0]);
    approx(a[1], b[1]);
    approx(a[2], b[2]);
}

#[test]
fn sample_track_interpolates_linear_and_holds_edges() {
    let track = PieceTrack {
        entity_id: 1,
        pivot: [0.0; 3],
        rest_position: [0.0; 3],
        rest_rotation: [0.0, 0.0, 0.0, 1.0],
        rest_scale: [1.0; 3],
        keyframes: vec![
            PieceKeyframe {
                time: 0.0,
                position: [0.0, 0.0, 0.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0, 1.0, 1.0],
                interpolation: PieceInterpolation::Linear,
            },
            PieceKeyframe {
                time: 1.0,
                position: [2.0, 0.0, 0.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0, 1.0, 1.0],
                interpolation: PieceInterpolation::Linear,
            },
        ],
    };
    approx_vec(
        sample_track(&track, -1.0).position.to_array(),
        [0.0, 0.0, 0.0],
    );
    approx_vec(
        sample_track(&track, 0.5).position.to_array(),
        [1.0, 0.0, 0.0],
    );
    approx_vec(
        sample_track(&track, 2.0).position.to_array(),
        [2.0, 0.0, 0.0],
    );
}

#[test]
fn sample_track_ease_changes_midpoint() {
    let linear = PieceTrack {
        entity_id: 1,
        pivot: [0.0; 3],
        rest_position: [0.0; 3],
        rest_rotation: [0.0, 0.0, 0.0, 1.0],
        rest_scale: [1.0; 3],
        keyframes: vec![
            PieceKeyframe {
                time: 0.0,
                position: [0.0, 0.0, 0.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0, 1.0, 1.0],
                interpolation: PieceInterpolation::Linear,
            },
            PieceKeyframe {
                time: 1.0,
                position: [1.0, 0.0, 0.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0, 1.0, 1.0],
                interpolation: PieceInterpolation::Linear,
            },
        ],
    };
    let mut eased = linear.clone();
    eased.keyframes[0].interpolation = PieceInterpolation::Ease;
    let linear_mid = sample_track(&linear, 0.25).position.x;
    let eased_mid = sample_track(&eased, 0.25).position.x;
    approx(linear_mid, 0.25);
    assert!(
        eased_mid < linear_mid,
        "ease should start slower: {eased_mid} < {linear_mid}"
    );
    approx_vec(
        sample_track(&eased, 0.0).position.to_array(),
        [0.0, 0.0, 0.0],
    );
    approx_vec(
        sample_track(&eased, 1.0).position.to_array(),
        [1.0, 0.0, 0.0],
    );
}

#[test]
fn pivot_rotation_moves_around_hinge() {
    let rest = Transform {
        position: Vec3::new(1.0, 0.0, 0.0),
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };
    let delta = PieceDelta {
        position: Vec3::ZERO,
        rotation: Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
        scale: Vec3::ONE,
    };
    // Hinge at local left edge: rotating 90° around Z should lift the body.
    let posed = apply_piece_delta(&rest, Vec3::new(-0.5, 0.0, 0.0), &delta);
    approx_vec(posed.position.to_array(), [0.5, 0.5, 0.0]);
    approx_vec(posed.scale.to_array(), [1.0, 1.0, 1.0]);
}

#[test]
fn export_sample_times_includes_ease_subdivisions() {
    let clip = PieceAnimationClip {
        id: "anim_door".to_string(),
        name: "Door".to_string(),
        duration: 1.0,
        loop_: false,
        reverse: false,
        tracks: vec![PieceTrack {
            entity_id: 7,
            pivot: [0.0; 3],
            rest_position: [0.0; 3],
            rest_rotation: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0; 3],
            keyframes: vec![
                PieceKeyframe {
                    time: 0.0,
                    position: [0.0, 0.0, 0.0],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0, 1.0, 1.0],
                    interpolation: PieceInterpolation::Ease,
                },
                PieceKeyframe {
                    time: 1.0,
                    position: [1.0, 0.0, 0.0],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0, 1.0, 1.0],
                    interpolation: PieceInterpolation::Linear,
                },
            ],
        }],
    };
    let times = export_sample_times(&clip);
    assert!(times.first().is_some_and(|t| (*t - 0.0).abs() < 1e-5));
    assert!(times.last().is_some_and(|t| (*t - 1.0).abs() < 1e-5));
    // Ease segment subdivided (more than just 0 and 1).
    assert!(
        times.len() >= 8,
        "expected subdivided times, got {:?}",
        times
    );
}

#[test]
fn clip_serde_round_trip_preserves_stable_id() {
    let mut clip = PieceAnimationClip {
        id: "anim_door".to_string(),
        name: "Door open".to_string(),
        duration: 1.25,
        loop_: true,
        reverse: false,
        tracks: vec![PieceTrack {
            entity_id: 42,
            pivot: [-0.5, 0.0, 0.0],
            rest_position: [1.0, 2.0, 3.0],
            rest_rotation: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            keyframes: vec![PieceKeyframe::default()],
        }],
    };
    sanitize_clip(&mut clip);
    let json = serde_json::to_string(&clip).expect("serialize clip");
    let mut back: PieceAnimationClip = serde_json::from_str(&json).expect("deserialize clip");
    sanitize_clip(&mut back);
    assert_eq!(back.id, "anim_door");
    assert_eq!(back.name, "Door open");
    assert!(back.loop_);
    assert_eq!(back.tracks.len(), 1);
    assert_eq!(back.tracks[0].entity_id, 42);
    approx(back.duration, 1.25);
}

#[test]
fn saved_scene_json_round_trip_keeps_piece_animations() {
    let json = serde_json::json!({
        "id": 1,
        "name":"Scene",
        "world":{"worldWidth":10,"worldHeight":10,"gridVisible":true,"gridCellSize":1,"targetFps":60},
        "entities":[],
        "player":null,
        "config_camera":null,
        "config_editor_camera":null,
        "sprites":[],
        "models":[],
        "pieceAnimations":[{"id":"anim_door","name":"Door","duration":1.0,"loop":false,"reverse":false,"tracks":[{"entity_id":7,"pivot":[-0.5,0.0,0.0],"rest_position":[0.0,0.0,0.0],"rest_rotation":[0.0,0.0,0.0,1.0],"rest_scale":[1.0,1.0,1.0],"keyframes":[{"time":0.0,"position":[0.0,0.0,0.0],"rotation":[0.0,0.0,0.0,1.0],"scale":[1.0,1.0,1.0],"interpolation":"linear"}]}]}]
    });
    let scene: crate::engine3d::engine::load_proyect::SavedScene =
        serde_json::from_value(json).expect("scene");
    assert_eq!(scene.pieceAnimations.len(), 1);
    assert_eq!(scene.pieceAnimations[0].id, "anim_door");
    let out = serde_json::to_value(&scene).expect("serialize");
    assert_eq!(out["pieceAnimations"][0]["id"], "anim_door");
    assert_eq!(out["pieceAnimations"][0]["tracks"][0]["entity_id"], 7);
}

#[test]
fn project_save_json_round_trip_keeps_piece_animations() {
    let json = serde_json::json!({
        "type":"3D",
        "gameStyle":"first-person",
        "items":[],
        "sounds":[],
        "fonts":[],
        "backgrounds":[],
        "scenes":[],
        "blueprints":[],
        "pieceAnimations":[{"id":"anim_door","name":"Door","duration":1.0,"loop":false,"reverse":false,"tracks":[]}]
    });
    let project: crate::engine3d::engine::load_proyect::ProjectSaveData =
        serde_json::from_value(json).expect("project");
    assert_eq!(project.pieceAnimations.len(), 1);
    assert_eq!(project.pieceAnimations[0].id, "anim_door");
    assert_eq!(project.pieceAnimations[0].name, "Door");
}
