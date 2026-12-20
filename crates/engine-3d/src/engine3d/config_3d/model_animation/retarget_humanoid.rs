use super::*;

/// Left/right counterpart of a humanoid bone (center bones are unchanged).
pub(super) fn mirror_humanoid_bone(bone: HumanoidBone) -> HumanoidBone {
    use HumanoidBone::*;
    match bone {
        ShoulderL => ShoulderR,
        ShoulderR => ShoulderL,
        UpperArmL => UpperArmR,
        UpperArmR => UpperArmL,
        LowerArmL => LowerArmR,
        LowerArmR => LowerArmL,
        HandL => HandR,
        HandR => HandL,
        UpperLegL => UpperLegR,
        UpperLegR => UpperLegL,
        LowerLegL => LowerLegR,
        LowerLegR => LowerLegL,
        FootL => FootR,
        FootR => FootL,
        ToesL => ToesR,
        ToesR => ToesL,
        Thumb1L => Thumb1R,
        Thumb2L => Thumb2R,
        Thumb3L => Thumb3R,
        Index1L => Index1R,
        Index2L => Index2R,
        Index3L => Index3R,
        Middle1L => Middle1R,
        Middle2L => Middle2R,
        Middle3L => Middle3R,
        Ring1L => Ring1R,
        Ring2L => Ring2R,
        Ring3L => Ring3R,
        Pinky1L => Pinky1R,
        Pinky2L => Pinky2R,
        Pinky3L => Pinky3R,
        Thumb1R => Thumb1L,
        Thumb2R => Thumb2L,
        Thumb3R => Thumb3L,
        Index1R => Index1L,
        Index2R => Index2L,
        Index3R => Index3L,
        Middle1R => Middle1L,
        Middle2R => Middle2L,
        Middle3R => Middle3L,
        Ring1R => Ring1L,
        Ring2R => Ring2L,
        Ring3R => Ring3L,
        Pinky1R => Pinky1L,
        Pinky2R => Pinky2L,
        Pinky3R => Pinky3L,
        Hips | Spine | Spine1 | Chest | Neck | Head => bone,
    }
}

/// Whether the asset's retarget bind pose comes from its inverse bind
/// matrices (`bind_pose_from_ibm` with a populated unified IBM table) rather
/// than from node-rest hierarchy locals.
pub(super) fn retarget_uses_ibm_bind(asset: &ModelAsset, joint_count: usize) -> bool {
    asset.bind_pose_from_ibm
        && !asset.inverse_bind.is_empty()
        && asset.inverse_bind.len() >= joint_count
        && (joint_count == 0
            || model_asset::mat4_from_ibm_inverse(&asset.inverse_bind[0]).is_some())
}

/// Canonical bind-pose joint globals for retargeting.
///
/// The pose is evaluated with the *same* formula the renderer uses for
/// animated locals ([`retarget_asset_globals`]) at `locals = bind_local`:
/// - `bind_pose_from_ibm` rigs evaluate `inv(IBM) * local * inv(bind_local)`,
///   so bind globals are `inv(IBM)` (the skin bind pose encoded in the
///   inverse bind matrices).
/// - Every other rig evaluates the scene/glTF hierarchy, so bind globals are
///   the node-rest hierarchy globals (`compute_gltf_joint_worlds` /
///   `compute_joint_globals`).
///
/// Mixing `inv(IBM)` with hierarchy animation globals produces a non-null
/// static delta on every frame (FBX/Sketchfab rigs keep node-rest in a posed
/// stance while their IBM lives in a different mesh/axis frame). Keeping bind
/// and animation in one space makes an animation equal to the rest pose yield
/// an exact identity delta on every mapped bone.
pub(super) fn retarget_bind_globals(asset: &ModelAsset, joint_count: usize) -> Vec<Mat4> {
    let n = joint_count
        .min(asset.bind_local.len())
        .min(asset.joint_parents.len().min(MAX_JOINTS));
    if retarget_uses_ibm_bind(asset, n) {
        gltf_bind_globals_from_ibm(
            &asset.inverse_bind,
            &asset.bind_local[..n],
            &asset.bind_local[..n],
        )
    } else {
        retarget_asset_globals(asset, &asset.bind_local[..n])
    }
}

/// Animated joint globals in the same space as [`retarget_bind_globals`]:
/// IBM-formula globals for `bind_pose_from_ibm` rigs, scene hierarchy globals
/// otherwise (exactly what `asset_joint_globals_with_locals` feeds the skinning
/// palette).
pub(super) fn retarget_asset_globals(asset: &ModelAsset, locals: &[Mat4]) -> Vec<Mat4> {
    let n = locals
        .len()
        .min(asset.bind_local.len())
        .min(asset.joint_parents.len().min(MAX_JOINTS));
    if n == 0 {
        return Vec::new();
    }
    if retarget_uses_ibm_bind(asset, n) {
        gltf_bind_globals_from_ibm(&asset.inverse_bind, &asset.bind_local, &locals[..n])
    } else {
        asset_joint_globals_with_locals(asset, &locals[..n])
    }
}

pub(super) fn bind_global_rotation(global: Mat4) -> Quat {
    let (scale, rotation, _) = global.to_scale_rotation_translation();
    if scale.x.abs() < 1e-7
        || scale.y.abs() < 1e-7
        || scale.z.abs() < 1e-7
        || !rotation.is_finite()
        || rotation.length_squared() < 1e-8
    {
        Quat::IDENTITY
    } else {
        rotation.normalize()
    }
}

pub(super) fn bind_global_position(global: Mat4) -> Vec3 {
    let p = global.transform_point3(Vec3::ZERO);
    if p.is_finite() { p } else { Vec3::ZERO }
}

/// Bind-pose up axis (Hips -> Head), validated: finite, non-degenerate.
pub(super) fn bind_up_axis(bind_pos: &dyn Fn(HumanoidBone) -> Option<Vec3>) -> Option<Vec3> {
    let head = bind_pos(HumanoidBone::Head)?;
    let hips = bind_pos(HumanoidBone::Hips)?;
    let up = head - hips;
    if up.is_finite() && up.length_squared() > 1e-8 {
        Some(up.normalize())
    } else {
        None
    }
}

/// Bind-pose up/forward axes in world space. Forward prefers the toes
/// (`Toes - Foot`), then the asset's XZ facing metadata, then a lateral/up
/// derived direction. The returned frame is orthonormalized; `None` when the
/// skeleton has no usable up or forward axis (then alignment falls back to
/// identity and the height ratio uses +Y).
pub(super) fn bind_frame_axes(
    asset: &ModelAsset,
    _map: &HumanoidMap,
    bind_pos: &dyn Fn(HumanoidBone) -> Option<Vec3>,
) -> Option<(Vec3, Vec3)> {
    let up = bind_up_axis(bind_pos)?;

    let mut forward = Vec3::ZERO;
    if let (Some(toes_l), Some(foot_l), Some(toes_r), Some(foot_r)) = (
        bind_pos(HumanoidBone::ToesL),
        bind_pos(HumanoidBone::FootL),
        bind_pos(HumanoidBone::ToesR),
        bind_pos(HumanoidBone::FootR),
    ) {
        forward = (toes_l - foot_l) + (toes_r - foot_r);
    }
    if forward.is_finite() && forward.length_squared() <= 1e-8 {
        let meta = asset.facing_forward_xz;
        if meta.is_finite() && meta.length_squared() > 1e-8 {
            forward = Vec3::new(meta.x, 0.0, meta.y);
        }
    }
    if !forward.is_finite() || forward.length_squared() <= 1e-8 {
        // Derived fallback: lateral (arm or leg span) crossed with up.
        let lateral = match (
            bind_pos(HumanoidBone::UpperArmL),
            bind_pos(HumanoidBone::UpperArmR),
        ) {
            (Some(l), Some(r)) if (l - r).length_squared() > 1e-8 => Some(l - r),
            _ => match (
                bind_pos(HumanoidBone::UpperLegL),
                bind_pos(HumanoidBone::UpperLegR),
            ) {
                (Some(l), Some(r)) if (l - r).length_squared() > 1e-8 => Some(l - r),
                _ => None,
            },
        };
        if let Some(lateral) = lateral {
            forward = lateral.cross(up);
        }
    }
    if !forward.is_finite() {
        return None;
    }
    let forward = forward - up * up.dot(forward);
    if forward.length_squared() <= 1e-8 {
        return None;
    }
    Some((up, forward.normalize()))
}

pub(super) fn axes_rotation(up: Vec3, forward: Vec3) -> Quat {
    let lateral = up.cross(forward);
    if !lateral.is_finite() || lateral.length_squared() <= 1e-8 {
        return Quat::IDENTITY;
    }
    Quat::from_mat3(&glam::Mat3::from_cols(lateral.normalize(), up, forward)).normalize()
}

/// Direction from the right-side arm/leg toward the left-side one in bind
/// space (the rig's semantic left axis). `None` when neither pair exists.
pub(super) fn humanoid_lateral_axis(
    bind_pos: &dyn Fn(HumanoidBone) -> Option<Vec3>,
) -> Option<Vec3> {
    let v = match (
        bind_pos(HumanoidBone::UpperArmL),
        bind_pos(HumanoidBone::UpperArmR),
    ) {
        (Some(l), Some(r)) if (l - r).length_squared() > 1e-8 => l - r,
        _ => match (
            bind_pos(HumanoidBone::UpperLegL),
            bind_pos(HumanoidBone::UpperLegR),
        ) {
            (Some(l), Some(r)) if (l - r).length_squared() > 1e-8 => l - r,
            _ => return None,
        },
    };
    v.is_finite().then(|| v.normalize())
}

/// True when the two humanoid bind skeletons are mirrored left↔right
/// (opposite lateral handedness across the same up/forward axes). Some
/// source/target rigs disagree on which X side is "Left" for a +Z-facing
/// character; applying identical world-space limb deltas to a mirrored rest
/// skeleton rotates lateral motion in the wrong direction (arms crossing the
/// body, legs folding inward), so the caller cross-maps L/R bones instead.
pub(super) fn retarget_skeleton_mirrored(
    source_asset: &ModelAsset,
    source_map: &HumanoidMap,
    source_bind_pos: &impl Fn(HumanoidBone) -> Option<Vec3>,
    target_asset: &ModelAsset,
    target_map: &HumanoidMap,
    target_bind_pos: &impl Fn(HumanoidBone) -> Option<Vec3>,
) -> bool {
    let up = |bind_pos: &dyn Fn(HumanoidBone) -> Option<Vec3>| -> Option<Vec3> {
        bind_up_axis(bind_pos)
    };
    let forward = |asset: &ModelAsset,
                   map: &HumanoidMap,
                   bind_pos: &dyn Fn(HumanoidBone) -> Option<Vec3>|
     -> Option<Vec3> {
        let out = bind_frame_axes(asset, map, bind_pos)?;
        Some(out.1)
    };
    let source_pos = |bone: HumanoidBone| source_bind_pos(bone);
    let target_pos = |bone: HumanoidBone| target_bind_pos(bone);
    let (Some(lat_s), Some(up_s), Some(fwd_s)) = (
        humanoid_lateral_axis(&source_pos),
        up(&source_pos),
        forward(source_asset, source_map, &source_pos),
    ) else {
        return false;
    };
    let (Some(lat_t), Some(up_t), Some(fwd_t)) = (
        humanoid_lateral_axis(&target_pos),
        up(&target_pos),
        forward(target_asset, target_map, &target_pos),
    ) else {
        return false;
    };
    let eps = 1e-8;
    let triple_s = up_s.cross(fwd_s).dot(lat_s);
    let triple_t = up_t.cross(fwd_t).dot(lat_t);
    if triple_s.abs() > eps && triple_t.abs() > eps {
        triple_s * triple_t < 0.0
    } else {
        lat_s.dot(lat_t) < 0.0 && up_s.dot(up_t) > 0.0 && fwd_s.dot(fwd_t) > 0.0
    }
}

/// Relative humanoid bind height projected onto the bind `up` axis:
/// `(Head - min(FootL, FootR)) · up` with a Hips fallback when feet are
/// absent. Works for Y-up, Z-up and tilted bind frames; relative to the
/// skeleton itself so displaced model origins cancel out.
pub(super) fn humanoid_bind_height(
    up: Vec3,
    bind_pos: &dyn Fn(HumanoidBone) -> Option<Vec3>,
) -> Option<f32> {
    if !up.is_finite() || up.length_squared() < 1e-8 {
        return None;
    }
    let up = up.normalize();
    let head = bind_pos(HumanoidBone::Head)?;
    let foot_min = [bind_pos(HumanoidBone::FootL), bind_pos(HumanoidBone::FootR)]
        .into_iter()
        .flatten()
        .map(|p| p.dot(up))
        .fold(f32::INFINITY, f32::min);
    let base = if foot_min.is_finite() {
        foot_min
    } else {
        bind_pos(HumanoidBone::Hips)?.dot(up)
    };
    let height = head.dot(up) - base;
    if height.is_finite() && height.abs() > 1e-4 {
        Some(height.abs())
    } else {
        None
    }
}

/// Shared retarget gate: both maps must resolve every required bone, the
/// source bind array must cover every source joint, and every resolved bone
/// must fall inside its rig's local arrays (`target_locals_len` on the target
/// side). `bind_pose_from_ibm` rigs are supported: their bind pose is read
/// from the inverse bind matrices. Extracted from
/// [`apply_clip_to_locals_retargeted`] so clip selection
/// ([`effective_clip`]) runs under exactly the same validity conditions as
/// the retarget application itself.
pub(super) fn retarget_gate(
    source_map: &HumanoidMap,
    target_map: &HumanoidMap,
    source_asset: &ModelAsset,
    target_asset: &ModelAsset,
    target_locals_len: usize,
) -> bool {
    retarget_gate_reason(
        source_map,
        target_map,
        source_asset,
        target_asset,
        target_locals_len,
    )
    .is_none()
}

/// Returns the stable incompatibility code when the retarget gate fails.
pub(super) fn retarget_gate_reason(
    source_map: &HumanoidMap,
    target_map: &HumanoidMap,
    source_asset: &ModelAsset,
    target_asset: &ModelAsset,
    target_locals_len: usize,
) -> Option<String> {
    if !source_map.is_retargetable() {
        return Some("source_not_retargetable".to_string());
    }
    if !target_map.is_retargetable() {
        return Some("target_not_retargetable".to_string());
    }
    let source_count = source_asset.joint_parents.len().min(MAX_JOINTS);
    if source_asset.bind_local.len() < source_count {
        return Some("source_bind_out_of_bounds".to_string());
    }
    if source_asset.bind_pose_from_ibm
        && !source_asset.inverse_bind.is_empty()
        && source_asset.inverse_bind.len() < source_count
    {
        return Some("source_ibm_out_of_bounds".to_string());
    }
    let target_asset_count = target_asset.joint_parents.len().min(MAX_JOINTS);
    if target_asset.bind_pose_from_ibm
        && !target_asset.inverse_bind.is_empty()
        && target_asset.inverse_bind.len() < target_asset_count
    {
        return Some("target_ibm_out_of_bounds".to_string());
    }
    for bone in HumanoidBone::ALL {
        if let (Some(source_joint), Some(target_joint)) =
            (source_map.get(bone), target_map.get(bone))
        {
            if source_joint >= source_count || source_joint >= source_asset.bind_local.len() {
                return Some("source_joint_out_of_bounds".to_string());
            }
            if target_joint >= target_locals_len || target_joint >= target_asset.bind_local.len() {
                return Some("target_joint_out_of_bounds".to_string());
            }
        }
    }
    None
}
