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
