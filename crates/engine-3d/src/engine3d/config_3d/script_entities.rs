//! What gameplay scripts do to entities: rotate, carry, hide and retune them.
//! When play stops, `play_session` keeps where entities are and what carries
//! them (attach and detach reach the saved project); visibility, projectile
//! tuning and view tilts are put back.

use std::collections::{HashMap, HashSet};

use glam::{EulerRot, Quat, Vec3};

use super::entity_attachments::{AttachmentAnchor, EntityAttachmentLocal};
use super::projectiles::ProjectileConfig;
use crate::engine3d::ecs::{EntityId, Hidden, Transform};
use crate::engine3d::engine::State;

/// Script angles (radians) to a rotation: yaw around +Y, then pitch around the
/// turned X axis, then roll around the resulting Z axis.
pub fn script_rotation(yaw: f32, pitch: f32, roll: f32) -> Quat {
    use std::f32::consts::TAU;
    Quat::from_euler(
        EulerRot::YXZ,
        yaw.rem_euclid(TAU),
        pitch.rem_euclid(TAU),
        roll.rem_euclid(TAU),
    )
    .normalize()
}

/// `fp_look_yaw` of a view direction: zero faces -Z, positive turns left.
pub fn look_yaw(forward: Vec3) -> f32 {
    (-forward.x).atan2(-forward.z)
}

/// Rotation that takes what a carrier facing `carrier_forward` holds to the
/// view: turns it by the angle between both and raises it by `pitch` radians.
pub fn view_tilt(view_forward: Vec3, carrier_forward: Option<Vec3>, pitch: f32) -> Quat {
    let view_yaw = look_yaw(view_forward);
    let turn = carrier_forward.map_or(0.0, |forward| view_yaw - look_yaw(forward));
    let right = Quat::from_rotation_y(view_yaw) * Vec3::X;
    let limit = std::f32::consts::FRAC_PI_2;
    Quat::from_axis_angle(right, pitch.clamp(-limit, limit)) * Quat::from_rotation_y(turn)
}

/// Whether anchoring `child` to `parent` would close a loop.
pub fn attachment_would_cycle(
    attachments: &HashMap<EntityId, EntityAttachmentLocal>,
    child: EntityId,
    parent: EntityId,
) -> bool {
    let mut current = parent;
    let mut visited = HashSet::new();
    loop {
        if current == child {
            return true;
        }
        if !visited.insert(current) {
            return false;
        }
        current = match attachments.get(&current).map(|a| &a.anchor) {
            Some(AttachmentAnchor::Entity(id)) => *id,
            Some(AttachmentAnchor::Socket { host_entity_id, .. }) => *host_entity_id,
            None => return false,
        };
    }
}

/// `engine.set_projectile`: only the given settings change.
pub fn retune_projectile(
    mut config: ProjectileConfig,
    speed: Option<f32>,
    lifetime_s: Option<f32>,
) -> ProjectileConfig {
    config.speed = speed.unwrap_or(config.speed);
    config.lifetime_s = lifetime_s.unwrap_or(config.lifetime_s);
    config.clamped()
}

impl State {
    /// Script mistakes usually repeat every frame: each one is logged once.
    fn warn_script_once(&mut self, message: String) {
        if self.script_warnings.insert(message.clone()) {
            log::warn!("[script] {message}");
        }
    }

    fn script_target_exists(&mut self, function: &str, id: EntityId) -> bool {
        let exists = self.world.get::<Transform>(id).is_some();
        if !exists {
            self.warn_script_once(format!("{function}: la entidad {id} no existe"));
        }
        exists
    }

    pub(crate) fn script_set_rotation(&mut self, id: EntityId, yaw: f32, pitch: f32, roll: f32) {
        if !self.preview_playing || !self.script_target_exists("set_rotation", id) {
            return;
        }
        if self.play_character_entity == Some(id) {
            self.warn_script_once("set_rotation: al jugador lo orienta la cámara".to_string());
            return;
        }
        let rotation = script_rotation(yaw, pitch, roll);
        if self.entity_attachments.contains_key(&id) {
            self.script_rotations.insert(id, rotation);
        }
        if let Some(t) = self.world.get_mut::<Transform>(id) {
            t.rotation = rotation;
        }
        self.sync_entity_physics_collider(id);
        self.sync_attached_children_of(id);
    }

    /// The entity keeps following its socket, turned up or down with the view.
    pub(crate) fn script_set_attach_tilt(&mut self, id: EntityId, pitch: f32) {
        if !self.preview_playing
            || !pitch.is_finite()
            || !self.script_target_exists("set_attach_tilt", id)
        {
            return;
        }
        // The player body may not face exactly where the camera looks.
        let held_by_player = self.entity_attachments.get(&id).is_some_and(|attachment| {
            matches!(
                attachment.anchor,
                AttachmentAnchor::Socket { host_entity_id, .. }
                    if Some(host_entity_id) == self.play_character_entity
            )
        });
        let carrier_forward = self
            .play_character_entity
            .filter(|_| held_by_player)
            .and_then(|player| self.world.get::<Transform>(player))
            .map(|body| {
                let forward = self.play_character_mesh_forward_xz;
                body.rotation * Vec3::new(forward.x, 0.0, forward.y)
            });
        let tilt = view_tilt(self.camera.view_forward(), carrier_forward, pitch);
        self.script_tilts.insert(id, tilt);
    }

    pub(crate) fn script_attach(&mut self, id: EntityId, parent: EntityId, socket: &str) {
        if !self.preview_playing
            || !self.script_target_exists("attach", id)
            || !self.script_target_exists("attach", parent)
        {
            return;
        }
        if self.play_character_entity == Some(id)
            || self.is_entity_merge_forbidden(id)
            || attachment_would_cycle(&self.entity_attachments, id, parent)
        {
            self.warn_script_once(format!("attach: {id} no se puede enganchar a {parent}"));
            return;
        }
        let anchor = if socket.is_empty() {
            AttachmentAnchor::Entity(parent)
        } else if let Some(found) = self.anchor_socket(parent, socket) {
            AttachmentAnchor::Socket {
                host_entity_id: parent,
                socket_id: found.id,
            }
        } else {
            self.warn_script_once(format!(
                "attach: la entidad {parent} no tiene el socket '{socket}'"
            ));
            return;
        };
        // Scripts call this every frame while something is held.
        if self
            .entity_attachments
            .get(&id)
            .is_some_and(|current| current.anchor == anchor)
        {
            return;
        }
        let Some(scale) = self.world.get::<Transform>(id).map(|t| t.scale) else {
            return;
        };
        self.script_rotations.remove(&id);
        self.script_tilts.remove(&id);
        self.entity_attachments.insert(
            id,
            EntityAttachmentLocal {
                anchor,
                local_position: Vec3::ZERO,
                local_rotation: Quat::IDENTITY,
                child_world_scale: scale,
            },
        );
        self.script_attached.insert(id);
        if socket.is_empty() {
            self.sync_attached_children_of(parent);
        } else {
            self.sync_socket_attached_children();
        }
    }

    /// The entity stays where it was let go.
    pub(crate) fn script_detach(&mut self, id: EntityId) {
        if !self.preview_playing || !self.script_target_exists("detach", id) {
            return;
        }
        self.detach_entity_attachment(id);
        self.script_rotations.remove(&id);
        self.script_tilts.remove(&id);
        self.script_attached.remove(&id);
    }

    /// Only drawing and interaction change: physics stays as it is.
    pub(crate) fn script_set_visible(&mut self, id: EntityId, visible: bool) {
        if !self.preview_playing || !self.script_target_exists("set_visible", id) {
            return;
        }
        if visible {
            self.world.remove::<Hidden>(id);
        } else {
            self.world.insert(id, Hidden);
        }
    }

    pub(crate) fn script_set_projectile(
        &mut self,
        id: EntityId,
        speed: Option<f32>,
        lifetime_s: Option<f32>,
    ) {
        if !self.preview_playing || !self.script_target_exists("set_projectile", id) {
            return;
        }
        // No editor event: the authored values must not change.
        let config = retune_projectile(self.projectile_config_for(id), speed, lifetime_s);
        self.entity_projectile_config.insert(id, config);
    }

    /// Entity anchors follow their parent only when it moves through the engine,
    /// so script attachments are refreshed every frame. Sockets follow at render.
    pub(crate) fn sync_script_attachments(&mut self) {
        let parents: HashSet<EntityId> = self
            .script_attached
            .iter()
            .filter_map(|id| self.entity_attachments.get(id)?.parent_id())
            .collect();
        for parent in parents {
            self.sync_attached_children_of(parent);
        }
    }

    pub(crate) fn forget_script_entity_state(&mut self) {
        self.script_rotations.clear();
        self.script_tilts.clear();
        self.script_attached.clear();
        self.script_warnings.clear();
    }
}

#[cfg(test)]
#[path = "script_entities/tests.rs"]
mod tests;
