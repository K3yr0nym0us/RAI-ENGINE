//! Overlay de esqueleto (líneas padre→hijo) — editor sockets / selección de huesos.

use glam::{Mat4, Vec3};

use crate::engine3d::config_3d::model_asset::{MAX_JOINTS, ModelAsset};
use crate::engine3d::engine::State;
use crate::engine3d::gizmo::{self, GizmoVertex};

const COLOR_BONE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const COLOR_BONE_HOVER: [f32; 4] = [1.0, 0.85, 0.15, 1.0];
const COLOR_BONE_PHYSICS: [f32; 4] = [0.2, 0.85, 1.0, 1.0];
const COLOR_ROOT: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const BONE_CROSS_SIZE: f32 = 0.075;
const BONE_HOVER_CROSS_SIZE: f32 = 0.12;

fn push_line(verts: &mut Vec<GizmoVertex>, a: Vec3, b: Vec3, color: [f32; 4]) {
    let dir = b - a;
    let len = dir.length();
    if len < 1e-6 {
        return;
    }
    let n = dir / len;
    let perp = if n.y.abs() < 0.9 {
        n.cross(Vec3::Y).normalize()
    } else {
        n.cross(Vec3::X).normalize()
    };
    let thick = 0.008;
    for offset in [-thick, 0.0, thick] {
        let o = perp * offset;
        verts.push(GizmoVertex {
            position: (a + o).to_array(),
            color,
        });
        verts.push(GizmoVertex {
            position: (b + o).to_array(),
            color,
        });
    }
}

fn push_joint_cross(verts: &mut Vec<GizmoVertex>, p: Vec3, color: [f32; 4], size: f32) {
    push_line(verts, p + Vec3::X * size, p - Vec3::X * size, color);
    push_line(verts, p + Vec3::Y * size, p - Vec3::Y * size, color);
    push_line(verts, p + Vec3::Z * size, p - Vec3::Z * size, color);
}

fn skeleton_parent_index(
    joint_gltf_nodes: &[usize],
    scene_parents: &std::collections::HashMap<usize, usize>,
    ji: usize,
) -> Option<usize> {
    let mut cur = joint_gltf_nodes[ji];
    for _ in 0..512 {
        let parent_node = scene_parents.get(&cur)?;
        if let Some(pi) = joint_gltf_nodes.iter().position(|&n| n == *parent_node) {
            return Some(pi);
        }
        cur = *parent_node;
    }
    None
}

fn joint_positions_mesh_space(asset: &ModelAsset, globals: &[Mat4]) -> Vec<Vec3> {
    let norm = asset.mesh_normalize;
    globals
        .iter()
        .map(|g| norm.transform_point3(g.transform_point3(Vec3::ZERO)))
        .collect()
}

pub fn selected_skeleton_overlay_key(state: &State) -> u64 {
    let id = state
        .socket_bone_pick_entity
        .or(state.bone_physics_pick_entity)
        .or(state.bone_physics_editor_entity)
        .or(state.selected_entity)
        .unwrap_or(0);
    let mut hash = gizmo::overlay_hash();
    gizmo::mix_u64(&mut hash, u64::from(id));
    if id == 0 {
        return hash;
    }
    let hovered = if state.suppress_mouse_hover {
        None
    } else if state.socket_bone_pick_entity == Some(id) {
        state.socket_bone_pick_hovered_joint
    } else if state.bone_physics_pick_entity == Some(id) {
        state.bone_physics_pick_hovered_joint
    } else {
        None
    };
    gizmo::mix_u64(&mut hash, hovered.map(|j| j as u64 + 1).unwrap_or(0));
    for joint in state.bone_physics_joint_indices(id) {
        gizmo::mix_u64(&mut hash, joint as u64);
    }
    if let Some(t) = state.world.get::<crate::engine3d::ecs::Transform>(id) {
        gizmo::mix_vec3(&mut hash, t.position.to_array());
        gizmo::mix_quat(&mut hash, t.rotation.to_array());
        gizmo::mix_vec3(&mut hash, t.scale.to_array());
    }
    if let Some(clip) = state.active_model_clips.get(&id) {
        gizmo::mix_u64(&mut hash, clip.playing as u64);
        gizmo::mix_u64(&mut hash, clip.finished as u64);
        gizmo::mix_f32(&mut hash, clip.time_s);
        gizmo::mix_u64(&mut hash, fxhash_bytes(clip.clip_id.as_bytes()));
    }
    if let Some(binding) = state.model_animation_bindings.get(&id) {
        gizmo::mix_u64(&mut hash, fxhash_bytes(binding.asset_path.as_bytes()));
    }
    hash
}

fn fxhash_bytes(bytes: &[u8]) -> u64 {
    let mut hash = gizmo::overlay_hash();
    for byte in bytes {
        gizmo::mix_u64(&mut hash, u64::from(*byte));
    }
    hash
}

pub fn selected_skeleton_overlay_verts(state: &State) -> Vec<GizmoVertex> {
    let id = state
        .socket_bone_pick_entity
        .or(state.bone_physics_pick_entity)
        .or(state.bone_physics_editor_entity)
        .or(state.selected_entity)
        .unwrap_or(0);
    if id == 0 {
        return Vec::new();
    }
    let hovered = if state.suppress_mouse_hover {
        None
    } else if state.socket_bone_pick_entity == Some(id) {
        state.socket_bone_pick_hovered_joint
    } else if state.bone_physics_pick_entity == Some(id) {
        state.bone_physics_pick_hovered_joint
    } else {
        None
    };
    let physics_joints = state.bone_physics_joint_indices(id);
    entity_skeleton_overlay_verts(state, id, hovered, &physics_joints)
}

fn bone_line_color(ji: usize, hovered_joint: Option<usize>, physics_joints: &[usize]) -> [f32; 4] {
    if hovered_joint == Some(ji) {
        COLOR_BONE_HOVER
    } else if physics_joints.contains(&ji) {
        COLOR_BONE_PHYSICS
    } else {
        COLOR_BONE
    }
}

fn push_skeleton_lines(
    verts: &mut Vec<GizmoVertex>,
    asset: &ModelAsset,
    globals: &[Mat4],
    entity_model: Mat4,
    hovered_joint: Option<usize>,
    physics_joints: &[usize],
) {
    let joint_positions = joint_positions_mesh_space(asset, globals);
    let joint_count = asset
        .joint_names
        .len()
        .min(joint_positions.len())
        .min(MAX_JOINTS);

    if joint_count == 0 {
        return;
    }

    if !asset.joint_gltf_nodes.is_empty() {
        let gltf_count = asset.joint_gltf_nodes.len().min(joint_count);
        let mut has_parent = vec![false; gltf_count];
        for ji in 0..gltf_count {
            let is_hover = hovered_joint == Some(ji);
            let line_color = bone_line_color(ji, hovered_joint, physics_joints);
            let Some(pi) = skeleton_parent_index(
                &asset.joint_gltf_nodes[..gltf_count],
                &asset.gltf_scene_parents,
                ji,
            ) else {
                let wp = entity_model.transform_point3(joint_positions[ji]);
                let size = if is_hover {
                    BONE_HOVER_CROSS_SIZE
                } else {
                    BONE_CROSS_SIZE
                };
                push_joint_cross(verts, wp, line_color, size);
                continue;
            };
            has_parent[ji] = true;
            let a = entity_model.transform_point3(joint_positions[pi]);
            let b = entity_model.transform_point3(joint_positions[ji]);
            push_line(verts, a, b, line_color);
            if is_hover {
                push_joint_cross(verts, b, COLOR_BONE_HOVER, BONE_HOVER_CROSS_SIZE);
            }
        }
        for ji in 0..gltf_count {
            if !has_parent[ji] {
                let is_hover = hovered_joint == Some(ji);
                let wp = entity_model.transform_point3(joint_positions[ji]);
                let size = if is_hover {
                    BONE_HOVER_CROSS_SIZE
                } else {
                    BONE_CROSS_SIZE
                };
                let color = if is_hover {
                    COLOR_BONE_HOVER
                } else {
                    COLOR_ROOT
                };
                push_joint_cross(verts, wp, color, size);
            }
        }
        return;
    }

    for ji in 0..joint_count {
        let is_hover = hovered_joint == Some(ji);
        let line_color = bone_line_color(ji, hovered_joint, physics_joints);
        let wp = entity_model.transform_point3(joint_positions[ji]);
        let size = if is_hover {
            BONE_HOVER_CROSS_SIZE
        } else {
            BONE_CROSS_SIZE
        };
        push_joint_cross(verts, wp, line_color, size);
        if let Some(pi) = asset.joint_parents.get(ji).and_then(|p| *p)
            && pi < joint_count
        {
            let a = entity_model.transform_point3(joint_positions[pi]);
            push_line(verts, a, wp, line_color);
        }
    }
}

pub fn entity_skeleton_overlay_verts(
    state: &State,
    entity_id: u32,
    hovered_joint: Option<usize>,
    physics_joints: &[usize],
) -> Vec<GizmoVertex> {
    let Some((asset, globals, entity_model)) = state.entity_skeleton_globals(entity_id) else {
        return Vec::new();
    };

    let mut verts = Vec::new();
    push_skeleton_lines(
        &mut verts,
        &asset,
        &globals,
        entity_model,
        hovered_joint,
        physics_joints,
    );

    verts
}
