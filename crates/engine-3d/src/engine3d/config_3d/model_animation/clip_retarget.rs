use super::*;

/// Apply `clip` (authored on `source_asset`) onto the target rig's locals
/// with bind-pose compensation, and report whether the retarget ran.
///
/// Space justification: a joint local here is the parent-space matrix
/// (`global = parent_global * local`, see `compute_joint_globals`), and
/// `apply_clip_to_locals` replaces its TRS with the clip's absolute TRS.
/// Copying that TRS verbatim breaks whenever the two rigs bind a bone with
/// different rotations, so rotations transfer as a **world-space delta**
/// instead: per mapped bone, from the full scene chains
/// ([`asset_joint_globals_with_locals`] on bind and animated locals),
///
/// `delta_rot = anim_source_world_rot * bind_source_world_rot^-1`
/// `aligned_delta = A * delta_rot * A^-1`
/// `target_world_rot = aligned_delta * bind_target_world_rot`
///
/// `A` maps the source bind frame (up/forward axes from the bind skeleton)
/// onto the target bind frame, so a target armature/rig rotated PI or ±90°
/// receives the delta in its own frame. The same `A` rotates the Hips
/// translation delta (and mirrored L/R rigs reflect its lateral component).
/// Bind pose and animated globals are evaluated in the SAME space by
/// [`retarget_asset_globals`]: scene/glTF hierarchy locals for normal rigs
/// (node-rest is the animation reference pose, even when the skin IBM lives
/// in another axis/frame) and the IBM formula for `bind_pose_from_ibm` rigs
/// whose hierarchy is collapsed. The height ratio projects Head/feet onto
/// the bind `up` axis (not fixed world Y). A cached `RetargetPlan` per asset
/// pair holds maps, bind rotations, hierarchy, mirror flag, alignment and
/// relative height ratio.
///
/// Decomposing keeps the target's bind translation/scale (bone length/offset
/// and proportions) for every bone except `Hips`, whose animated translation
/// is re-based on the target bind and scaled by the relative bind-height
/// ratio. `REQUIRED_FOR_RETARGET` only demands core bones: `Spine` (Chest
/// covers torso), `Foot*`, `Spine1`, fingers and other optional bones absent
/// on a side stay in the target bind pose.
///
/// Fallback: if either rig lacks a required humanoid bone, a resolved joint
/// falls outside the local arrays, or the gate rejects the pair, this behaves
/// exactly like the legacy path (`apply_clip_to_locals` on the target locals)
/// and returns `false`.
///
/// Wiring note: the live GPU path (`write_joint_matrices_all_parts`) and
/// [`asset_joint_globals_with_clip_selected`] route through
/// `apply_clip_to_locals_selected`, which calls this function only when
/// the effective selection carries a source asset (the editor's
/// `set_retarget_source` populates the binding, restricted to the sent
/// clip — see `ModelAnimationBinding::retarget_clip`). Sockets and bone
/// picking go through
/// [`State::asset_joint_globals_with_clip_for_entity`]
/// (`entity_sockets::bone_world_transform`,
/// `socket_bone_pick::entity_skeleton_globals`) and inherit this selection
/// when a source is populated. Optional bones the target lacks stay in
/// target bind pose (no fused virtual joints are created).
///
/// Root motion (phase 3b): when a retarget is active the clip is taken
/// from the *source* asset by name ([`effective_clip`], used by
/// `update_skinned_animations`, `write_joint_matrices_all_parts` and
/// [`State::asset_joint_globals_with_clip_for_entity`]) and the
/// locomotion root is resolved in source space
/// (`root_joint_index(source, source_clip)`), then mapped onto the target
/// rig through `HumanoidMap` (source `Hips` -> target `Hips` by
/// construction): the planar lock pins that target joint in the target
/// locals and the root delta is measured on the retargeted target pose at
/// that joint. Without a homonymous source clip or without a retargetable
/// map pair, selection falls back to the exact legacy path (target clip,
/// `source = None`, no mixing). If the source
/// root joint has no canonical-bone counterpart on the target (e.g. a
/// non-humanoid armature/root joint, which `HumanoidMap` cannot map),
/// the root lock/delta fall back to the pre-3b target behaviour as a
/// pair: lock and delta both use `root_joint_index(target, target_clip)`
/// and the target clip, while the pose itself stays retargeted.
pub fn apply_clip_to_locals_retargeted(
    source_asset: &ModelAsset,
    clip: &AnimationClip,
    target_asset: &ModelAsset,
    time_s: f32,
    target_locals: &mut [Mat4],
) -> bool {
    apply_clip_to_locals_retargeted_with_options(
        source_asset,
        clip,
        target_asset,
        time_s,
        target_locals,
        false,
    )
}

/// Retarget with an optional root-yaw strip used by root-motion playback:
/// the yaw of the source locomotion root is removed from the pose so the
/// entity transform carries it instead of rotating the mesh twice.
pub fn apply_clip_to_locals_retargeted_with_options(
    source_asset: &ModelAsset,
    clip: &AnimationClip,
    target_asset: &ModelAsset,
    time_s: f32,
    target_locals: &mut [Mat4],
    strip_root_yaw: bool,
) -> bool {
    let plan = cached_retarget_plan(source_asset, target_asset, target_locals.len());
    if !plan.valid || plan.target_count == 0 {
        apply_clip_to_locals(clip, time_s, target_locals);
        return false;
    }
    let source_count = plan.source_count;
    let target_count = plan.target_count;
    let mut source_locals = source_asset.bind_local[..source_count].to_vec();
    apply_clip_to_locals(clip, time_s, &mut source_locals);
    let source_anim_globals = retarget_asset_globals(source_asset, &source_locals);

    let yaw_inverse = if strip_root_yaw {
        root_yaw_strip(source_asset, clip, &source_anim_globals, &plan)
    } else {
        Quat::IDENTITY
    };

    let mut desired_world: [Option<Quat>; HumanoidBone::COUNT] = [None; HumanoidBone::COUNT];
    for link in &plan.links {
        let (_, source_anim_rot, _) =
            source_anim_globals[link.source_joint].to_scale_rotation_translation();
        if !source_anim_rot.is_finite() || source_anim_rot.length_squared() < 1e-8 {
            continue;
        }
        let source_anim_rot = source_anim_rot.normalize();
        let delta = source_anim_rot * link.source_bind_rot.inverse();
        // Align source bind frame (up/forward) onto the target bind frame:
        // `A * delta * A^-1`, so a target armature/rig rotated PI or ±90°
        // receives the delta in its own frame.
        let aligned = plan.alignment * delta * plan.alignment.inverse();
        let desired = (yaw_inverse * aligned * link.target_bind_rot).normalize();
        if desired.is_finite() {
            desired_world[link.bone.index()] = Some(desired);
        }
    }

    let hips_world_delta = match (plan.hips_source_joint, plan.hips_target_joint) {
        (Some(source_hips), Some(_)) => Some((
            plan.hips_source_bind_pos,
            source_anim_globals[source_hips].transform_point3(Vec3::ZERO),
            plan.hips_target_bind_pos,
        )),
        _ => None,
    };
    let hips_desired_world_pos = |target_bind: Vec3| -> Vec3 {
        match hips_world_delta {
            Some((source_bind, source_anim, _)) => {
                let mut delta = source_anim - source_bind;
                if let Some(axis) = plan.mirror_lateral_axis {
                    // Mirrored L/R rigs need the lateral component reflected
                    // across the sagittal plane; otherwise Hips translation
                    // runs to the wrong side while limb bones are cross-mapped.
                    delta -= axis * (2.0 * delta.dot(axis));
                }
                let desired = target_bind + plan.alignment * (delta * plan.height_ratio);
                if desired.is_finite() {
                    desired
                } else {
                    target_bind
                }
            }
            None => target_bind,
        }
    };

    if plan.target_ibm {
        let mut desired_globals = vec![Mat4::IDENTITY; target_count];
        for &ji in &plan.order {
            if plan.accessory_of_joint.get(ji).copied().flatten().is_some() {
                continue;
            }
            let bind_global = plan
                .target_bind_globals
                .get(ji)
                .copied()
                .unwrap_or(Mat4::IDENTITY);
            let mapped_bone = plan.link_of_target[ji].map(|li| plan.links[li].bone);
            let parent_motion = plan
                .parents
                .get(ji)
                .copied()
                .flatten()
                .filter(|&parent| parent != ji && parent < desired_globals.len())
                .map(|parent| {
                    let parent_pose = desired_globals[parent];
                    let parent_bind = plan
                        .target_bind_globals
                        .get(parent)
                        .copied()
                        .unwrap_or(Mat4::IDENTITY);
                    parent_pose * parent_bind.inverse()
                });
            let desired_global = if let Some(bone) = mapped_bone {
                let (bind_global_scale, bind_global_rot, bind_global_pos) =
                    bind_global.to_scale_rotation_translation();
                let mut rotation = desired_world[bone.index()].unwrap_or(bind_global_rot);
                if !rotation.is_finite() || rotation.length_squared() < 1e-8 {
                    rotation = bind_global_rot;
                }
                rotation = rotation.normalize();
                let position = if bone == HumanoidBone::Hips {
                    hips_desired_world_pos(bind_global_pos)
                } else if let Some(motion) = parent_motion {
                    let moved = motion.transform_point3(bind_global_pos);
                    if moved.is_finite() {
                        moved
                    } else {
                        bind_global_pos
                    }
                } else {
                    bind_global_pos
                };
                let desired =
                    Mat4::from_scale_rotation_translation(bind_global_scale, rotation, position);
                if desired.is_finite() {
                    desired
                } else {
                    bind_global
                }
            } else if let Some(motion) = parent_motion {
                // Un-mapped descendants inherit the full parent motion
                // (rotation + translation + scale) rigidly on IBM rigs too.
                let desired = motion * bind_global;
                if desired.is_finite() {
                    desired
                } else {
                    bind_global
                }
            } else {
                bind_global
            };
            let local = bind_global.inverse() * desired_global * target_asset.bind_local[ji];
            if local.is_finite() {
                target_locals[ji] = local;
                desired_globals[ji] = desired_global;
            } else {
                desired_globals[ji] = bind_global;
            }
        }
        let planar_shift = accessory_planar_shift(&plan, &desired_globals, strip_root_yaw);
        for &ji in &plan.order {
            let Some(accessory_index) = plan.accessory_of_joint.get(ji).copied().flatten() else {
                continue;
            };
            let link = &plan.accessories[accessory_index];
            let bind_global = plan
                .target_bind_globals
                .get(ji)
                .copied()
                .unwrap_or(Mat4::IDENTITY);
            let desired_global = if ji == link.target_joint {
                let anchor_global = link
                    .anchor_joint
                    .and_then(|anchor| desired_globals.get(anchor).copied());
                accessory_desired_global(
                    &plan,
                    link,
                    bind_global,
                    &source_anim_globals,
                    anchor_global,
                    yaw_inverse,
                    planar_shift,
                )
            } else {
                plan.parents
                    .get(ji)
                    .copied()
                    .flatten()
                    .filter(|&parent| parent != ji && parent < desired_globals.len())
                    .map(|parent| {
                        let parent_pose = desired_globals[parent];
                        let parent_bind = plan
                            .target_bind_globals
                            .get(parent)
                            .copied()
                            .unwrap_or(Mat4::IDENTITY);
                        let motion = parent_pose * parent_bind.inverse();
                        motion * bind_global
                    })
                    .filter(|desired| desired.is_finite())
            };
            if let Some(desired_global) = desired_global {
                let local = bind_global.inverse() * desired_global * target_asset.bind_local[ji];
                if local.is_finite() {
                    target_locals[ji] = local;
                    desired_globals[ji] = desired_global;
                } else {
                    desired_globals[ji] = bind_global;
                }
            } else {
                desired_globals[ji] = bind_global;
            }
        }
        return true;
    }

    let mut globals = vec![Mat4::IDENTITY; target_count];
    for &ji in &plan.order {
        if plan.accessory_of_joint.get(ji).copied().flatten().is_some() {
            continue;
        }
        let eff_parent = match plan.parents[ji] {
            Some(parent) => globals[parent] * plan.between[ji],
            None => plan.prefix[ji],
        };
        let local = match plan.link_of_target[ji] {
            Some(link_index) => {
                let link = &plan.links[link_index];
                let bone = link.bone;
                let (bind_target_scale, _, bind_target_translation) =
                    target_asset.bind_local[ji].to_scale_rotation_translation();
                // Keep the target's own bind scale and translation for every
                // bone; only Hips carries a retargeted world translation.
                let scale = bind_target_scale;
                let translation = if bone == HumanoidBone::Hips {
                    match hips_world_delta {
                        Some((_, _, target_bind)) => {
                            let desired_world_pos = hips_desired_world_pos(target_bind);
                            let local_pos =
                                eff_parent.inverse().transform_point3(desired_world_pos);
                            if local_pos.is_finite() {
                                local_pos
                            } else {
                                bind_target_translation
                            }
                        }
                        None => bind_target_translation,
                    }
                } else {
                    bind_target_translation
                };
                let (_, parent_rot, _) = eff_parent.to_scale_rotation_translation();
                let parent_rot = if parent_rot.is_finite() && parent_rot.length_squared() > 1e-8 {
                    parent_rot.normalize()
                } else {
                    Quat::IDENTITY
                };
                let rotation = match desired_world[bone.index()] {
                    Some(desired) => {
                        let local_rot = (parent_rot.inverse() * desired).normalize();
                        if local_rot.is_finite() {
                            local_rot
                        } else {
                            target_asset
                                .bind_local
                                .get(ji)
                                .map(|m| m.to_scale_rotation_translation().1)
                                .unwrap_or(Quat::IDENTITY)
                        }
                    }
                    None => target_asset
                        .bind_local
                        .get(ji)
                        .map(|m| m.to_scale_rotation_translation().1)
                        .unwrap_or(Quat::IDENTITY),
                };
                let candidate =
                    Mat4::from_scale_rotation_translation(scale, rotation.normalize(), translation);
                if candidate.is_finite() {
                    candidate
                } else {
                    target_locals[ji]
                }
            }
            None => target_locals[ji],
        };
        target_locals[ji] = local;
        globals[ji] = eff_parent * local;
    }
    let planar_shift = accessory_planar_shift(&plan, &globals, strip_root_yaw);
    for &ji in &plan.order {
        let Some(accessory_index) = plan.accessory_of_joint.get(ji).copied().flatten() else {
            continue;
        };
        let eff_parent = match plan.parents[ji] {
            Some(parent) => globals[parent] * plan.between[ji],
            None => plan.prefix[ji],
        };
        let link = &plan.accessories[accessory_index];
        let local = if ji == link.target_joint {
            let target_bind = plan
                .target_bind_globals
                .get(ji)
                .copied()
                .unwrap_or(Mat4::IDENTITY);
            let anchor_global = link
                .anchor_joint
                .and_then(|anchor| globals.get(anchor).copied());
            match accessory_desired_global(
                &plan,
                link,
                target_bind,
                &source_anim_globals,
                anchor_global,
                yaw_inverse,
                planar_shift,
            ) {
                Some(desired) => {
                    let candidate = eff_parent.inverse() * desired;
                    if candidate.is_finite() {
                        candidate
                    } else {
                        target_locals[ji]
                    }
                }
                None => target_locals[ji],
            }
        } else {
            target_locals[ji]
        };
        target_locals[ji] = local;
        globals[ji] = eff_parent * local;
    }
    true
}

/// Yaw rotation of the source locomotion root relative to its bind pose,
/// aligned to the target frame. Returns the inverse rotation to strip from
/// every bone of the retargeted pose when root motion owns the turn.
pub(super) fn root_yaw_strip(
    source_asset: &ModelAsset,
    clip: &AnimationClip,
    source_anim_globals: &[Mat4],
    plan: &RetargetPlan,
) -> Quat {
    let Some(root) = root_joint_index(source_asset, clip) else {
        return Quat::IDENTITY;
    };
    if root >= source_anim_globals.len() || root >= plan.source_bind_globals.len() {
        return Quat::IDENTITY;
    }
    let (_, anim_rot, _) = source_anim_globals[root].to_scale_rotation_translation();
    let (_, bind_rot, _) = plan.source_bind_globals[root].to_scale_rotation_translation();
    if !anim_rot.is_finite()
        || !bind_rot.is_finite()
        || anim_rot.length_squared() < 1e-8
        || bind_rot.length_squared() < 1e-8
    {
        return Quat::IDENTITY;
    }
    let delta = anim_rot.normalize() * bind_rot.normalize().inverse();
    let aligned = plan.alignment * delta * plan.alignment.inverse();
    extract_yaw_quat(aligned).inverse()
}

/// Yaw component of a rotation around world +Y (full 3D rotations applied to
/// the entity are reduced to their upright turning component).
pub(super) fn extract_yaw_quat(rotation: Quat) -> Quat {
    if !rotation.is_finite() {
        return Quat::IDENTITY;
    }
    let rotation = rotation.normalize();
    let (axis, angle) = rotation.to_axis_angle();
    if axis.y.abs() > 0.999 {
        return Quat::from_rotation_y(if axis.y >= 0.0 { angle } else { -angle });
    }
    let forward = rotation * Vec3::Z;
    if forward.x.abs() < 1e-8 && forward.z.abs() < 1e-8 {
        return Quat::IDENTITY;
    }
    Quat::from_rotation_y(forward.x.atan2(forward.z))
}

/// Joint globals of `target_asset` playing `clip` authored on
/// `source_asset`, with bind compensation (see
/// [`apply_clip_to_locals_retargeted`]). Falls back to the exact legacy
/// behavior of [`asset_joint_globals_with_clip`] when the humanoid map is
/// incomplete on either side.
pub fn asset_joint_globals_with_clip_retargeted(
    source_asset: &ModelAsset,
    clip: Option<&AnimationClip>,
    time_s: f32,
    target_asset: &ModelAsset,
) -> Vec<Mat4> {
    let joint_count = target_asset.joint_parents.len().min(MAX_JOINTS);
    let mut locals = target_asset.bind_local[..joint_count].to_vec();
    if let Some(clip) = clip {
        apply_clip_to_locals_retargeted(source_asset, clip, target_asset, time_s, &mut locals);
    }
    asset_joint_globals_with_locals(target_asset, &locals)
}
