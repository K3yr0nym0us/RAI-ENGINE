//! Entity bones and socket commands.

use serde::Deserialize;

use super::defaults::*;

pub(super) const COMMANDS: &[&str] = &[
    "list_entity_bones",
    "list_entity_sockets",
    "upsert_entity_socket",
    "remove_entity_socket",
    "attach_to_socket",
    "detach_from_socket",
    "set_socket_bone_pick_mode",
    "set_bone_physics_editor_entity",
    "set_bone_physics_pick_mode",
    "set_bone_physics",
    "remove_bone_physics",
    "list_entity_bone_physics",
];

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum SocketsCommand {
    ListEntityBones {
        entity_id: u32,
    },
    ListEntitySockets {
        entity_id: u32,
    },
    UpsertEntitySocket {
        entity_id: u32,
        /// Stable id of the socket; absent creates a new one.
        #[serde(default)]
        id: Option<String>,
        /// Display label.
        #[serde(default)]
        name: String,
        bone_name: String,
        #[serde(default)]
        local_position: [f32; 3],
        #[serde(default = "default_unit_quat")]
        local_rotation: [f32; 4],
    },
    RemoveEntitySocket {
        entity_id: u32,
        socket_id: String,
    },
    AttachToSocket {
        child_ids: Vec<u32>,
        host_id: u32,
        socket_id: String,
    },
    DetachFromSocket {
        child_id: u32,
    },
    SetSocketBonePickMode {
        entity_id: u32,
        active: bool,
    },
    SetBonePhysicsEditorEntity {
        entity_id: u32,
        active: bool,
    },
    SetBonePhysicsPickMode {
        entity_id: u32,
        active: bool,
    },
    SetBonePhysics {
        entity_id: u32,
        bone_name: String,
        mode: String,
    },
    RemoveBonePhysics {
        entity_id: u32,
        bone_name: String,
    },
    ListEntityBonePhysics {
        entity_id: u32,
    },
}
