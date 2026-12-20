use super::*;

/// Effective parent decomposition of a target rig for world→local
/// conversion: per joint, `(parent_joint, between_bind, prefix_bind,
/// depth)` such that `global(ji) = eff_parent(ji) * local(ji)` with
/// `eff_parent = globals[parent_joint] * between_bind` when a parent joint
/// exists, else `prefix_bind`. On the glTF path (non-empty
/// `joint_gltf_nodes`, where `joint_parents` is all `None`) the parent
/// joint is the nearest joint ancestor in the scene chain and
/// `between_bind`/`prefix_bind` are the products of `gltf_bind_node_local`
/// for the non-joint scene nodes in between — exactly the factors
/// `gltf_scene_global_for_joint` applies around joint locals. On the flat
/// path the parent is `joint_parents[ji]`, `between_bind` is identity and
/// a root's prefix is its `joint_prefix_world` (mirroring
/// `compute_joint_globals`).
pub(super) fn target_joint_hierarchy(
    asset: &ModelAsset,
    joint_count: usize,
) -> (Vec<Option<usize>>, Vec<Mat4>, Vec<Mat4>, Vec<usize>) {
    let mut parents = vec![None; joint_count];
    let mut between = vec![Mat4::IDENTITY; joint_count];
    let mut prefix = vec![Mat4::IDENTITY; joint_count];
    if !asset.joint_gltf_nodes.is_empty() {
        let node_to_joint: std::collections::HashMap<usize, usize> = asset
            .joint_gltf_nodes
            .iter()
            .enumerate()
            .map(|(ji, &node)| (node, ji))
            .collect();
        for ji in 0..joint_count.min(asset.joint_gltf_nodes.len()) {
            let mut chain: Vec<usize> = Vec::new();
            let mut cur = asset.joint_gltf_nodes[ji];
            let mut parent_joint = None;
            let mut guard = 0usize;
            while let Some(&parent_node) = asset.gltf_scene_parents.get(&cur) {
                guard += 1;
                if guard > 512 {
                    break;
                }
                if let Some(&pj) = node_to_joint.get(&parent_node) {
                    parent_joint = Some(pj);
                    break;
                }
                chain.push(parent_node);
                cur = parent_node;
            }
            // `chain` walks upward; the bind product applies root→down.
            let mut bind_product = Mat4::IDENTITY;
            for &node in chain.iter().rev() {
                bind_product *= asset
                    .gltf_bind_node_local
                    .get(&node)
                    .copied()
                    .unwrap_or(Mat4::IDENTITY);
            }
            parents[ji] = parent_joint;
            if parent_joint.is_some() {
                between[ji] = bind_product;
            } else {
                prefix[ji] = bind_product;
            }
        }
    } else {
        for ji in 0..joint_count {
            let parent = asset
                .joint_parents
                .get(ji)
                .copied()
                .flatten()
                .filter(|&p| p < joint_count && p != ji);
            parents[ji] = parent;
            if parent.is_none() {
                prefix[ji] = asset
                    .joint_prefix_world
                    .get(ji)
                    .copied()
                    .unwrap_or(Mat4::IDENTITY);
            }
        }
    }
    let mut depths = vec![0usize; joint_count];
    for (ji, depth_out) in depths.iter_mut().enumerate() {
        let mut depth = 0usize;
        let mut cur = ji;
        let mut guard = 0usize;
        while let Some(parent) = parents[cur] {
            guard += 1;
            if guard > joint_count + 1 {
                break;
            }
            depth += 1;
            cur = parent;
        }
        *depth_out = depth;
    }
    (parents, between, prefix, depths)
}

/// Desired world matrix of an accessory root. The effective connection to the
/// target skeleton wins: when the accessory has an anchor (hierarchy parent or
/// inferred socket bone) it rigidly follows that anchor's retargeted delta, so
/// a source prop channel that drops the accessory never disconnects it. Only
/// an accessory without any target anchor falls back to transferring the
/// same-named source prop's world delta.
pub(super) fn accessory_desired_global(
    plan: &RetargetPlan,
    link: &RetargetAccessoryLink,
    target_bind_global: Mat4,
    source_anim_globals: &[Mat4],
    anchor_global: Option<Mat4>,
    yaw_inverse: Quat,
    planar_shift: Vec3,
) -> Option<Mat4> {
    let (bind_scale, bind_rot, bind_pos) = target_bind_global.to_scale_rotation_translation();
    // 1. Effective target socket/anchor: the animation adapts to it.
    if let Some(anchor) = link.anchor_joint
        && let Some(anchor_pose) = anchor_global
        && let Some(anchor_bind) = plan.target_bind_globals.get(anchor).copied()
    {
        let anchor_bind_inv = anchor_bind.inverse();
        if anchor_bind_inv.is_finite() {
            let desired = anchor_pose * anchor_bind_inv * target_bind_global;
            if desired.is_finite() {
                return shifted_accessory_global(desired, planar_shift);
            }
        }
    }
    // 2. Fallback for an accessory with no mapped target anchor: transfer the
    // same-named source prop's world-space delta when it actually moves.
    if let Some(src_joint) = link.source_joint
        && src_joint < source_anim_globals.len()
        && let Some(src_bind) = plan.source_bind_globals.get(src_joint).copied()
    {
        let src_anim = source_anim_globals[src_joint];
        if src_anim.is_finite() && src_bind.is_finite() {
            let (src_bind_scale, src_bind_rot, src_bind_pos) =
                src_bind.to_scale_rotation_translation();
            let (src_anim_scale, src_anim_rot, src_anim_pos) =
                src_anim.to_scale_rotation_translation();
            if src_bind_rot.length_squared() > 1e-8
                && src_anim_rot.length_squared() > 1e-8
                && bind_rot.length_squared() > 1e-8
            {
                let delta_rot = src_anim_rot.normalize() * src_bind_rot.normalize().inverse();
                let delta_unit = delta_rot.normalize();
                let aligned = plan.alignment * delta_rot * plan.alignment.inverse();
                let desired_rot = (yaw_inverse * aligned * bind_rot).normalize();
                let mut delta_pos = src_anim_pos - src_bind_pos;
                if let Some(axis) = plan.mirror_lateral_axis {
                    delta_pos -= axis * (2.0 * delta_pos.dot(axis));
                }
                let desired_pos = bind_pos + plan.alignment * (delta_pos * plan.height_ratio);
                let mut scale = bind_scale;
                for k in 0..3 {
                    let a = src_anim_scale[k];
                    let b = src_bind_scale[k];
                    if a.is_finite() && b.is_finite() && b.abs() > 1e-8 {
                        let v = bind_scale[k] * (a / b);
                        if v.is_finite() && v.abs() > 1e-9 {
                            scale[k] = v;
                        }
                    }
                }
                let target_height = if plan.target_height.is_finite() && plan.target_height > 1e-6 {
                    plan.target_height
                } else {
                    1.0
                };
                let static_delta = delta_pos.length() <= 1e-5 * target_height
                    && delta_unit.w.abs() >= 1.0 - 1e-7
                    && (scale - bind_scale).abs().max_element() <= 1e-5;
                if !static_delta
                    && desired_rot.is_finite()
                    && desired_pos.is_finite()
                    && scale.is_finite()
                {
                    let desired =
                        Mat4::from_scale_rotation_translation(scale, desired_rot, desired_pos);
                    if desired.is_finite()
                        && let Some(shifted) = shifted_accessory_global(desired, planar_shift)
                    {
                        return Some(shifted);
                    }
                }
            }
        }
    }
    None
}

/// Planar XZ displacement of the target Hips in the unlocked retargeted pose;
/// cancelled from accessory desired globals when root motion strips it later.
pub(super) fn accessory_planar_shift(
    plan: &RetargetPlan,
    globals: &[Mat4],
    strip_root_yaw: bool,
) -> Vec3 {
    if !strip_root_yaw {
        return Vec3::ZERO;
    }
    let Some(hips) = plan.hips_target_joint else {
        return Vec3::ZERO;
    };
    let Some(global) = globals.get(hips).copied() else {
        return Vec3::ZERO;
    };
    let current = global.to_scale_rotation_translation().2;
    let bind = plan.hips_target_bind_pos;
    if current.is_finite() && bind.is_finite() {
        Vec3::new(current.x - bind.x, 0.0, current.z - bind.z)
    } else {
        Vec3::ZERO
    }
}

/// Cancels the planar root displacement that the root-motion lock removes from
/// the skeleton after retargeting, so anchored accessories stay attached to the
/// in-place body instead of drifting with the raw Hips XZ translation.
pub(super) fn shifted_accessory_global(desired: Mat4, planar_shift: Vec3) -> Option<Mat4> {
    if planar_shift.length_squared() <= 1e-16 {
        return desired.is_finite().then_some(desired);
    }
    let (scale, rot, pos) = desired.to_scale_rotation_translation();
    let shifted = Mat4::from_scale_rotation_translation(scale, rot, pos - planar_shift);
    shifted.is_finite().then_some(shifted)
}
