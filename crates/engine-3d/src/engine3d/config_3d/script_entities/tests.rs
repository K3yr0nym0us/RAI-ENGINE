use std::f32::consts::{FRAC_PI_2, PI};

use super::*;
use crate::engine3d::ecs::World;

fn close(a: Vec3, b: Vec3) -> bool {
    a.distance(b) < 1e-4
}

#[test]
fn rotation_matches_the_look_angles() {
    for direction in [
        Vec3::NEG_Z,
        Vec3::NEG_X,
        Vec3::new(1.0, 0.5, 1.0).normalize(),
    ] {
        let rotation = script_rotation(look_yaw(direction), direction.y.asin(), 0.0);
        assert!(close(rotation * Vec3::NEG_Z, direction), "{direction}");
    }
}

/// The formula the demo weapons use: their barrel is the model's +X.
#[test]
fn a_model_with_its_barrel_on_x_points_where_the_player_looks() {
    let direction = Vec3::new(-1.0, 0.4, -0.3).normalize();
    let rotation = script_rotation(look_yaw(direction) + FRAC_PI_2, 0.0, direction.y.asin());
    assert!(close(rotation * Vec3::X, direction));
}

#[test]
fn huge_angles_wrap_into_a_valid_rotation() {
    let rotation = script_rotation(1.0e30, -1.0e30, 7.0 * PI);
    assert!(rotation.is_finite() && rotation.is_normalized());
}

fn anchored(anchor: AttachmentAnchor) -> EntityAttachmentLocal {
    EntityAttachmentLocal {
        anchor,
        local_position: Vec3::ZERO,
        local_rotation: Quat::IDENTITY,
        child_world_scale: Vec3::ONE,
    }
}

#[test]
fn attaching_in_a_loop_is_refused() {
    let attachments = HashMap::from([
        (2, anchored(AttachmentAnchor::Entity(1))),
        (
            3,
            anchored(AttachmentAnchor::Socket {
                host_entity_id: 2,
                socket_name: "hand".into(),
            }),
        ),
    ]);
    assert!(attachment_would_cycle(&attachments, 1, 1));
    assert!(attachment_would_cycle(&attachments, 1, 3));
    assert!(!attachment_would_cycle(&attachments, 3, 1));
    assert!(!attachment_would_cycle(&attachments, 4, 3));
}

#[test]
fn retuning_a_projectile_keeps_the_rest_and_clamps() {
    let base = ProjectileConfig::default();
    let tuned = retune_projectile(base.clone(), Some(90.0), None);
    assert_eq!(tuned.speed, 90.0);
    assert_eq!(tuned.lifetime_s, base.lifetime_s);
    assert_eq!(retune_projectile(base, None, Some(0.0)).lifetime_s, 0.05);
}

#[test]
fn hidden_survives_a_despawn_for_play_and_can_be_cleared() {
    let mut world = World::new();
    let id = world.spawn(None);
    world.insert(id, Hidden);
    let suspended = world.suspend(id).unwrap();
    world.resume(suspended);
    assert!(world.get::<Hidden>(id).is_some());
    world.remove::<Hidden>(id);
    assert!(world.get::<Hidden>(id).is_none());
}
