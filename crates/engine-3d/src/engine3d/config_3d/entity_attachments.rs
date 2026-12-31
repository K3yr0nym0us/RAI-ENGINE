//! Vínculo padre–hijo entre entidades (accesorios, armas, etc.).
//! Offset de posición y rotación en espacio local del ancla; la escala del hijo no se hereda.

use std::collections::HashSet;

use glam::{Quat, Vec3};

use crate::engine3d::ecs::{EntityId, Transform};
use crate::engine3d::engine::State;
use crate::engine3d::ipc::{EngineEvent, send_event};

/// Ancla de un attachment: entidad raíz o socket en hueso.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachmentAnchor {
    Entity(EntityId),
    Socket {
        host_entity_id: EntityId,
        socket_id: String,
    },
}

impl AttachmentAnchor {
    pub fn entity_parent_id(&self) -> Option<EntityId> {
        match self {
            Self::Entity(id) => Some(*id),
            Self::Socket { .. } => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct EntityAttachmentLocal {
    pub anchor: AttachmentAnchor,
    pub local_position: Vec3,
    pub local_rotation: Quat,
    /// Escala mundial del hijo (independiente del padre; evita deformar accesorios).
    pub child_world_scale: Vec3,
}

impl EntityAttachmentLocal {
    pub fn parent_id(&self) -> Option<EntityId> {
        self.anchor.entity_parent_id()
    }
}

pub fn compute_local_attachment(parent: &Transform, child: &Transform) -> (Vec3, Quat, Vec3) {
    let parent_inv = parent.rotation.inverse();
    let local_position = parent_inv * (child.position - parent.position);
    let local_rotation = (parent_inv * child.rotation).normalize();
    (local_position, local_rotation, child.scale)
}

pub fn world_transform_from_attachment(
    parent: &Transform,
    local_position: Vec3,
    local_rotation: Quat,
    child_world_scale: Vec3,
) -> Transform {
    Transform {
        position: parent.position + parent.rotation * local_position,
        rotation: (parent.rotation * local_rotation).normalize(),
        scale: child_world_scale,
    }
}

impl State {
    pub fn is_entity_merge_forbidden(&self, id: EntityId) -> bool {
        self.ground_entity_id() == Some(id)
            || self.sun_entity == Some(id)
            || self.editor_camera_entity == Some(id)
            || self.background_entity == Some(id)
            || self.collider_entities.contains(&id)
            || self.execution_area_entities.contains(&id)
    }

    pub fn detach_entity_attachment(&mut self, child_id: EntityId) {
        self.entity_attachments.remove(&child_id);
    }

    pub fn detach_children_of(&mut self, parent_id: EntityId) {
        self.entity_attachments
            .retain(|_, attachment| attachment.parent_id() != Some(parent_id));
    }

    pub fn clear_entity_attachments_for_removed(&mut self, id: EntityId) {
        self.entity_attachments.remove(&id);
        self.script_rotations.remove(&id);
        self.script_attached.remove(&id);
        self.entity_attachments
            .retain(|_, attachment| attachment.parent_id() != Some(id));
        self.clear_entity_sockets_for_removed(id);
    }

    pub fn recapture_entity_attachment(&mut self, child_id: EntityId) {
        let Some(attachment) = self.entity_attachments.get(&child_id).cloned() else {
            return;
        };
        match &attachment.anchor {
            AttachmentAnchor::Entity(parent_id) => {
                let Some(parent_t) = self.world.get::<Transform>(*parent_id).cloned() else {
                    return;
                };
                let Some(child_t) = self.world.get::<Transform>(child_id).cloned() else {
                    return;
                };
                let (local_position, local_rotation, child_world_scale) =
                    compute_local_attachment(&parent_t, &child_t);
                if let Some(attachment) = self.entity_attachments.get_mut(&child_id) {
                    attachment.local_position = local_position;
                    attachment.local_rotation = local_rotation;
                    attachment.child_world_scale = child_world_scale;
                }
            }
            AttachmentAnchor::Socket { .. } => {
                self.recapture_socket_attachment(child_id);
            }
        }
    }

    pub fn sync_attached_children_of(&mut self, parent_id: EntityId) {
        let children: Vec<EntityId> = self
            .entity_attachments
            .iter()
            .filter(|(_, attachment)| attachment.parent_id() == Some(parent_id))
            .map(|(id, _)| *id)
            .collect();
        if children.is_empty() {
            return;
        }

        let Some(parent_t) = self.world.get::<Transform>(parent_id).cloned() else {
            return;
        };

        for child_id in children {
            let Some(attachment) = self.entity_attachments.get(&child_id).cloned() else {
                continue;
            };
            let mut world_t = world_transform_from_attachment(
                &parent_t,
                attachment.local_position,
                attachment.local_rotation,
                attachment.child_world_scale,
            );
            if let Some(&rotation) = self.script_rotations.get(&child_id) {
                world_t.rotation = rotation;
            }
            if let Some(t) = self.world.get_mut::<Transform>(child_id) {
                *t = world_t;
            }
            self.sync_box_shape_with_transform(child_id);
            self.sync_entity_physics_pose(child_id);
        }
    }

    /// Tras mover entidades (gizmo o panel): sincroniza hijos o recaptura offset local.
    pub fn handle_entity_attachment_after_transform(&mut self, changed_ids: &[EntityId]) {
        if changed_ids.is_empty() {
            return;
        }
        let changed: HashSet<EntityId> = changed_ids.iter().copied().collect();

        for &id in changed_ids {
            if self.entity_attachments.contains_key(&id) {
                let parent_moved = match &self.entity_attachments[&id].anchor {
                    AttachmentAnchor::Entity(parent_id) => changed.contains(parent_id),
                    AttachmentAnchor::Socket { host_entity_id, .. } => {
                        changed.contains(host_entity_id)
                    }
                };
                if !parent_moved {
                    self.recapture_entity_attachment(id);
                }
            }
        }

        for &id in changed_ids {
            let has_entity_children = self
                .entity_attachments
                .values()
                .any(|attachment| attachment.parent_id() == Some(id));
            if !has_entity_children {
                continue;
            }
            let any_child_selected =
                self.entity_attachments
                    .iter()
                    .any(|(child_id, attachment)| {
                        attachment.parent_id() == Some(id) && changed.contains(child_id)
                    });
            if !any_child_selected {
                self.sync_attached_children_of(id);
            }
        }
    }

    pub fn restore_entity_attachments_from_saved(&mut self, saved: &[SavedEntityAttachment]) {
        self.entity_attachments.clear();
        for entry in saved {
            if self.world.get::<Transform>(entry.entity_id).is_none() {
                log::warn!(
                    "[Fusión] omitiendo vínculo guardado {} (entidad ausente)",
                    entry.entity_id
                );
                continue;
            }
            let anchor = if let (Some(host_id), Some(socket_id)) = (
                entry.attach_socket_host_id,
                entry.attach_socket_id.as_deref(),
            ) {
                if self.world.get::<Transform>(host_id).is_none() {
                    log::warn!(
                        "[Sockets] omitiendo vínculo {} → socket {} en host {} (host ausente)",
                        entry.entity_id,
                        socket_id,
                        host_id
                    );
                    continue;
                }
                AttachmentAnchor::Socket {
                    host_entity_id: host_id,
                    socket_id: socket_id.to_string(),
                }
            } else if let Some(parent_id) = entry.parent_id {
                if self.world.get::<Transform>(parent_id).is_none() {
                    log::warn!(
                        "[Fusión] omitiendo vínculo guardado {} → {} (padre ausente)",
                        entry.entity_id,
                        parent_id
                    );
                    continue;
                }
                AttachmentAnchor::Entity(parent_id)
            } else {
                continue;
            };

            self.entity_attachments.insert(
                entry.entity_id,
                EntityAttachmentLocal {
                    anchor,
                    local_position: Vec3::from_array(entry.local_position),
                    local_rotation: Quat::from_array(entry.local_rotation),
                    child_world_scale: Vec3::from_array(entry.child_world_scale),
                },
            );
        }

        let count = self.entity_attachments.len();
        if count == 0 {
            return;
        }

        let entity_parent_ids: HashSet<EntityId> = self
            .entity_attachments
            .values()
            .filter_map(|a| a.parent_id())
            .collect();
        for parent_id in entity_parent_ids {
            self.sync_attached_children_of(parent_id);
        }
        self.sync_socket_attached_children();
        log::info!("[Fusión] {count} vínculo(s) restaurados desde manifest");
        send_event(&EngineEvent::EntitiesAttachmentsRestored { count });
    }
}

#[derive(Clone, Debug)]
pub struct SavedEntityAttachment {
    pub entity_id: EntityId,
    pub parent_id: Option<EntityId>,
    pub attach_socket_host_id: Option<EntityId>,
    pub attach_socket_id: Option<String>,
    pub local_position: [f32; 3],
    pub local_rotation: [f32; 4],
    pub child_world_scale: [f32; 3],
}
