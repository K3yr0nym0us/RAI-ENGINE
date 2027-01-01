use super::*;

pub(super) fn sample_translation(keys: &[AnimKeyframe], t: f32) -> Option<Vec3> {
    let (a, b, alpha) = find_keyframe_pair(keys, t)?;
    let va = Vec3::from(a.translation?);
    let vb = Vec3::from(b.translation?);
    Some(va.lerp(vb, alpha))
}

pub(super) fn sample_scale(keys: &[AnimKeyframe], t: f32) -> Option<Vec3> {
    let (a, b, alpha) = find_keyframe_pair(keys, t)?;
    let va = Vec3::from(a.scale?);
    let vb = Vec3::from(b.scale?);
    Some(va.lerp(vb, alpha))
}

pub(super) fn sample_rotation(keys: &[AnimKeyframe], t: f32) -> Option<Quat> {
    let (a, b, alpha) = find_keyframe_pair(keys, t)?;
    let qa = Quat::from_array(a.rotation?);
    let qb = Quat::from_array(b.rotation?);
    Some(qa.slerp(qb, alpha))
}

pub(super) fn find_keyframe_pair(
    keys: &[AnimKeyframe],
    t: f32,
) -> Option<(&AnimKeyframe, &AnimKeyframe, f32)> {
    if keys.is_empty() {
        return None;
    }
    if keys.len() == 1 || t <= keys[0].time {
        return Some((&keys[0], &keys[0], 0.0));
    }
    let last = keys.len() - 1;
    if t >= keys[last].time {
        return Some((&keys[last], &keys[last], 0.0));
    }
    // Sorted keyframes: binary search for the segment containing `t`.
    let upper = keys.partition_point(|key| key.time <= t);
    let i = upper.saturating_sub(1).min(last);
    if i >= last {
        return Some((&keys[last], &keys[last], 0.0));
    }
    let a = &keys[i];
    let b = &keys[i + 1];
    if t == a.time || b.time <= a.time {
        return Some((a, a, 0.0));
    }
    let span = (b.time - a.time).max(1e-6);
    let alpha = ((t - a.time) / span).clamp(0.0, 1.0);
    Some((a, b, alpha))
}

pub(super) fn clip_has_translation(clip: &AnimationClip, joint: usize) -> bool {
    clip.channels
        .iter()
        .any(|ch| ch.joint_index == joint && matches!(ch.property, AnimProperty::Translation))
}

pub(super) fn clip_has_tr(clip: &AnimationClip, joint: usize) -> bool {
    clip.channels.iter().any(|ch| {
        ch.joint_index == joint
            && matches!(
                ch.property,
                AnimProperty::Translation | AnimProperty::Rotation
            )
    })
}

pub(super) fn joint_locomotion_kind(name: &str) -> u8 {
    let lower = name.to_ascii_lowercase();
    if lower.contains("hips") || lower.contains("pelvis") {
        0
    } else if lower.contains("root") {
        1
    } else {
        2
    }
}

pub(super) fn joint_scene_depth(asset: &ModelAsset, ji: usize) -> usize {
    if !asset.joint_gltf_nodes.is_empty() && ji < asset.joint_gltf_nodes.len() {
        let mut cur = asset.joint_gltf_nodes[ji];
        let mut depth = 0usize;
        let mut guard = 0usize;
        while let Some(&parent) = asset.gltf_scene_parents.get(&cur) {
            guard += 1;
            if guard > 512 || parent == cur {
                break;
            }
            cur = parent;
            depth += 1;
        }
        return depth;
    }
    let mut cur = ji;
    let mut depth = 0usize;
    let mut guard = 0usize;
    while let Some(parent) = asset.joint_parents.get(cur).copied().flatten() {
        guard += 1;
        if guard > asset.joint_parents.len().max(1) + 1 || parent == cur {
            break;
        }
        cur = parent;
        depth += 1;
    }
    depth
}

pub(super) fn is_limb_humanoid_bone(bone: HumanoidBone) -> bool {
    !matches!(
        bone,
        HumanoidBone::Hips
            | HumanoidBone::Spine
            | HumanoidBone::Spine1
            | HumanoidBone::Chest
            | HumanoidBone::Neck
            | HumanoidBone::Head
    )
}

/// Joint que gobierna el desplazamiento del clip.
///
/// Prioridad: Hips/Pelvis con traslación (aunque sea hijo de Armature), luego
/// `root`, luego otro hueso axial / ancestro de Hips. Los huesos de extremidad
/// (brazos, manos, piernas, pies, dedos) y los props/markers no humanoides
/// animados nunca se eligen como raíz aunque todos los nodos del GLB tengan
/// canales TRS. La profundidad usa la cadena real de escena glTF
/// (`gltf_scene_parents`/`joint_gltf_nodes`) cuando `joint_parents` viene vacío.
pub(super) fn root_joint_index(asset: &ModelAsset, clip: &AnimationClip) -> Option<usize> {
    let map = HumanoidMap::resolve_asset(asset);
    let hips_joint = map.get(HumanoidBone::Hips);
    let has_humanoid_hips = hips_joint.is_some();
    let bone_of = |ji: usize| -> Option<HumanoidBone> {
        HumanoidBone::ALL
            .iter()
            .copied()
            .find(|bone| map.get(*bone) == Some(ji))
    };

    let mut best: Option<(u8, u8, usize, usize)> = None;
    let joint_limit = asset
        .joint_parents
        .len()
        .min(MAX_JOINTS)
        .min(asset.joint_names.len());
    for ji in 0..joint_limit {
        let has_t = clip_has_translation(clip, ji);
        if !has_t && !clip_has_tr(clip, ji) {
            continue;
        }
        let name = asset.joint_names.get(ji).map(String::as_str).unwrap_or("");
        let kind = joint_locomotion_kind(name);
        let bone = bone_of(ji);
        let is_hips = bone == Some(HumanoidBone::Hips);
        let eligible = match bone {
            Some(HumanoidBone::Hips) => true,
            Some(b) if !is_limb_humanoid_bone(b) => true,
            Some(_) => false,
            None => {
                if !has_humanoid_hips {
                    true
                } else {
                    kind <= 1
                        || hips_joint
                            .is_some_and(|hips| hips != ji && is_joint_ancestor(asset, ji, hips))
                }
            }
        };
        if !eligible {
            continue;
        }
        // Sin traslación no puede mover al personaje: va después de cualquier T.
        let translation_rank = if has_t { 0 } else { 1 };
        let kind_rank = if is_hips { 0 } else { kind };
        let score = (
            translation_rank,
            kind_rank,
            joint_scene_depth(asset, ji),
            ji,
        );
        if best.is_none_or(|b| score < b) {
            best = Some(score);
        }
    }
    best.map(|(_, _, _, ji)| ji)
}

/// Target hierarchy globals from the current locals (no IBM shortcut), used
/// by the world-space root lock.
pub(super) fn target_hierarchy_globals(
    asset: &ModelAsset,
    locals: &[Mat4],
) -> (Vec<Option<usize>>, Vec<Mat4>, Vec<Mat4>, Vec<Mat4>) {
    let joint_count = locals.len().min(asset.joint_parents.len()).min(MAX_JOINTS);
    let (parents, between, prefix, depths) = target_joint_hierarchy(asset, joint_count);
    let mut order: Vec<usize> = (0..joint_count).collect();
    order.sort_by_key(|&ji| depths[ji]);
    let mut globals = vec![Mat4::IDENTITY; joint_count];
    for &ji in &order {
        let eff_parent = match parents[ji] {
            Some(parent) => globals[parent] * between[ji],
            None => prefix[ji],
        };
        globals[ji] = eff_parent * locals[ji];
    }
    (parents, between, prefix, globals)
}

/// Locks the joint's planar (world XZ) translation to its bind world XZ while
/// preserving its world Y (vertical bob/jump). Done in world space through
/// the target parent hierarchy so rigs under a rotated Armature/prefix
/// (e.g. an export axis rotated X-90°) keep vertical motion vertical instead of locking the
/// wrong local axes. The mesh stays in place; root motion applies the XZ
/// displacement to the entity transform.
pub(super) fn lock_root_planar_translation(locals: &mut [Mat4], asset: &ModelAsset, joint: usize) {
    let joint_count = locals.len().min(asset.joint_parents.len()).min(MAX_JOINTS);
    if joint >= local_count(locals, joint_count) {
        return;
    }
    let Some(bind_local) = asset.bind_local.get(joint).copied() else {
        return;
    };
    let target_count = joint_count.min(asset.bind_local.len());
    if joint >= target_count {
        return;
    }
    if !asset.joint_gltf_nodes.is_empty() && target_count > asset.joint_gltf_nodes.len() {
        return;
    }
    let bind_globals = retarget_bind_globals(asset, target_count);
    let Some(bind_global) = bind_globals.get(joint).copied() else {
        return;
    };
    let bind_world = bind_global_position(bind_global);
    let uses_ibm = retarget_uses_ibm_bind(asset, target_count);
    if uses_ibm {
        let current_globals = retarget_asset_globals(asset, &locals[..target_count]);
        let current_global = current_globals.get(joint).copied().unwrap_or(bind_global);
        let current_world = bind_global_position(current_global);
        let (scale, rotation, _) = current_global.to_scale_rotation_translation();
        let desired_world = Vec3::new(bind_world.x, current_world.y, bind_world.z);
        let desired_global = Mat4::from_scale_rotation_translation(scale, rotation, desired_world);
        let local = bind_global.inverse() * desired_global * bind_local;
        if local.is_finite() {
            locals[joint] = local;
        }
        return;
    }
    let (parents, between, prefix, globals) =
        target_hierarchy_globals(asset, &locals[..target_count]);
    let eff_parent = match parents[joint] {
        Some(parent) => globals[parent] * between[joint],
        None => prefix[joint],
    };
    let current_world = globals[joint].transform_point3(Vec3::ZERO);
    let desired_world = Vec3::new(bind_world.x, current_world.y, bind_world.z);
    let desired_local = eff_parent.inverse().transform_point3(desired_world);
    if !desired_local.is_finite() {
        return;
    }
    let (scale, rotation, _) = locals[joint].to_scale_rotation_translation();
    locals[joint] = Mat4::from_scale_rotation_translation(scale, rotation, desired_local);
}

pub(super) fn local_count(locals: &[Mat4], joint_count: usize) -> usize {
    locals.len().min(joint_count)
}

/// Target-rig index of the locomotion root of `source_clip`, resolved in
/// source space (`root_joint_index(source, source_clip)`) and mapped onto
/// the target rig through `HumanoidMap`: the canonical bone that owns the
/// source root joint selects the target joint (source `Hips` -> target
/// `Hips` by construction of the map, whatever index each rig gives it).
///
/// Returns `None` — no *retargeted* root motion — when the source root
/// joint is not the resolved joint of any canonical bone (e.g. a
/// non-humanoid armature/`root` joint above `Hips`, which the map cannot
/// name), or when the target rig has no joint for that bone (only
/// possible for optional bones: the retarget gate already requires every
/// required bone on both rigs), or when the mapped index falls outside
/// the target locals. Callers pair that `None` with the plain target
/// root lock/delta (see [`lock_root_planar_translation_selected`] and
/// [`root_motion_delta_selected`]).
pub(super) fn is_joint_ancestor(asset: &ModelAsset, ancestor: usize, descendant: usize) -> bool {
    if ancestor == descendant {
        return true;
    }
    // Flat `joint_parents` chain.
    let mut cur = descendant;
    let mut guard = 0usize;
    while let Some(parent) = asset.joint_parents.get(cur).copied().flatten() {
        guard += 1;
        if guard > asset.joint_parents.len().max(1) + 1 {
            break;
        }
        if parent == ancestor {
            return true;
        }
        if parent == cur {
            break;
        }
        cur = parent;
    }
    // glTF scene chain through non-joint nodes.
    let (Some(&anc_node), Some(&desc_node)) = (
        asset.joint_gltf_nodes.get(ancestor),
        asset.joint_gltf_nodes.get(descendant),
    ) else {
        return false;
    };
    let mut cur = desc_node;
    let mut guard = 0usize;
    while let Some(&parent) = asset.gltf_scene_parents.get(&cur) {
        guard += 1;
        if guard > 512 {
            break;
        }
        if parent == anc_node {
            return true;
        }
        if parent == cur {
            break;
        }
        cur = parent;
    }
    false
}

pub(super) fn mapped_target_root_joint(
    source_asset: &ModelAsset,
    source_clip: &AnimationClip,
    target_asset: &ModelAsset,
) -> Option<usize> {
    let source_root = root_joint_index(source_asset, source_clip)?;
    let target_joint_count = target_asset.joint_parents.len().min(MAX_JOINTS);
    let plan = cached_retarget_plan(source_asset, target_asset, target_joint_count);
    if !plan.valid {
        return None;
    }
    // Reuse the retarget plan mapping (handles mirrored L/R and trims
    // non-humanoid props that never own a target slot).
    if let Some(link) = plan
        .links
        .iter()
        .find(|link| link.source_joint == source_root)
    {
        let target_map = HumanoidMap::resolve_asset(target_asset);
        let target_joint = target_map.get(link.bone)?;
        return (target_joint < target_joint_count && target_joint < target_asset.bind_local.len())
            .then_some(target_joint);
    }
    // A non-canonical root/armature joint animated above Hips (e.g. `Root`
    // on some rigs) has no canonical counterpart; its motion is carried
    // through the retargeted Hips, so map it to the target Hips: the entity
    // receives the translation and the lock pins Hips instead of losing the
    // root motion entirely.
    let source_map = HumanoidMap::resolve_asset(source_asset);
    if let Some(source_hips) = source_map.get(HumanoidBone::Hips)
        && is_joint_ancestor(source_asset, source_root, source_hips)
    {
        let target_map = HumanoidMap::resolve_asset(target_asset);
        let target_joint = target_map.get(HumanoidBone::Hips)?;
        return (target_joint < target_joint_count && target_joint < target_asset.bind_local.len())
            .then_some(target_joint);
    }
    None
}

/// Planar root lock for the effective clip: on the retargeted path it pins
/// the target joint mapped from the source-space root (see
/// [`mapped_target_root_joint`]); when there is no retarget — or the
/// source root does not map — it is the exact plain lock
/// (`root_joint_index(target, target_clip)` on the target locals).
/// Lock and delta share this fallback decision so they always act on the
/// same joint/clip pair.
pub(super) fn lock_root_planar_translation_selected(
    locals: &mut [Mat4],
    target_asset: &ModelAsset,
    effective: &EffectiveClip,
) {
    if let Some(source) = effective.source
        && let Some(mapped) = mapped_target_root_joint(source, effective.clip, target_asset)
    {
        lock_root_planar_translation(locals, target_asset, mapped);
        return;
    }
    if let Some(target_clip) = effective.target_clip
        && let Some(root) = root_joint_index(target_asset, target_clip)
    {
        lock_root_planar_translation(locals, target_asset, root);
    }
}

/// Composes root deltas (`acc` then `segment`): D_total = D_segment * D_acc.
pub(super) fn compose_root_delta(
    acc: Option<(Vec3, Quat)>,
    segment: (Vec3, Quat),
) -> Option<(Vec3, Quat)> {
    let (seg_t, seg_q) = segment;
    let Some((acc_t, acc_q)) = acc else {
        return Some((seg_t, seg_q));
    };
    let translation = seg_q * acc_t + seg_t;
    let rotation = (seg_q * acc_q).normalize();
    (translation.is_finite() && rotation.is_finite()).then_some((translation, rotation))
}

/// Root-motion delta over an interval `[from_t, from_t + dt]`, summing across
/// the clip's loop wrap (including large `dt` spanning several loops). On a
/// non-loop clip the interval clamps at the clip end. Returns `None` when
/// there is no root joint/channel or the sample times are invalid.
pub(super) fn root_motion_delta_over_interval(
    source_asset: Option<&ModelAsset>,
    retarget_clip: Option<&str>,
    target_asset: &ModelAsset,
    clip_name: &str,
    from_t: f32,
    dt: f32,
    duration_s: f32,
    loop_: bool,
) -> Option<(Vec3, Quat)> {
    if dt <= 0.0 || !dt.is_finite() {
        return None;
    }
    let duration_s = duration_s.max(1e-6);
    let from = from_t.clamp(0.0, duration_s);
    let from = if loop_ && from >= duration_s - 1e-9 {
        0.0
    } else {
        from
    };
    if !loop_ {
        let to = (from + dt).min(duration_s);
        if to <= from {
            return None;
        }
        return root_motion_delta_selected_by_name(
            source_asset,
            retarget_clip,
            target_asset,
            clip_name,
            from,
            to,
        );
    }
    let mut acc: Option<(Vec3, Quat)> = None;
    let mut t = from;
    let mut remaining = dt;
    let mut guard = 0usize;
    while remaining > 1e-9 && guard < 512 {
        guard += 1;
        let step = remaining.min(duration_s - t).max(1e-9);
        let to = (t + step).min(duration_s);
        let seg = root_motion_delta_selected_by_name(
            source_asset,
            retarget_clip,
            target_asset,
            clip_name,
            t,
            to,
        )?;
        acc = compose_root_delta(acc, seg);
        remaining -= step;
        t = if to >= duration_s - 1e-9 { 0.0 } else { to };
    }
    if remaining > 1e-6 {
        // Extremely large dt beyond the segment guard: finish one more partial
        // clamp so the caller still gets a finite delta.
        let to = remaining.min(duration_s);
        let seg = root_motion_delta_selected_by_name(
            source_asset,
            retarget_clip,
            target_asset,
            clip_name,
            0.0,
            to,
        )?;
        acc = compose_root_delta(acc, seg);
    }
    acc
}

pub(super) fn apply_clip_root_motion_to_entity(
    state: &mut State,
    id: EntityId,
    asset: &ModelAsset,
    source_asset: Option<&ModelAsset>,
    retarget_clip: Option<&str>,
    clip_name: &str,
    from_t: f32,
    dt: f32,
    loop_: bool,
) {
    if dt <= 0.0 {
        return;
    }
    let Some(effective) = effective_clip_by_name(source_asset, retarget_clip, asset, clip_name)
    else {
        return;
    };
    let duration_s = effective.clip.duration_s;
    let Some((delta, rotation)) = root_motion_delta_over_interval(
        source_asset,
        retarget_clip,
        asset,
        clip_name,
        from_t,
        dt,
        duration_s,
        loop_,
    ) else {
        return;
    };
    let Some(transform) = state.world.get_mut::<Transform>(id) else {
        return;
    };
    apply_root_motion_to_transform(transform, delta, rotation);
}

/// Applies a root-motion delta to an entity transform exactly once: planar
/// (XZ) translation in the entity's local frame, and the extracted yaw delta
/// composed onto the rotation. Vertical component is ignored (physics/gravity
/// owns Y for grounded characters).
pub(super) fn apply_root_motion_to_transform(
    transform: &mut Transform,
    delta: Vec3,
    rotation: Quat,
) {
    let planar = Vec3::new(delta.x, 0.0, delta.z);
    if planar.length_squared() > 1e-10 {
        let scaled = Vec3::new(
            planar.x * transform.scale.x,
            0.0,
            planar.z * transform.scale.z,
        );
        transform.position += transform.rotation * scaled;
    }
    let local_yaw = extract_yaw_quat(rotation);
    if local_yaw != Quat::IDENTITY {
        transform.rotation = (transform.rotation * local_yaw).normalize();
    }
}

/// Matriz del joint raíz en el espacio normalizado del modelo (mismo `norm`
/// que usa el skinning), para que el delta sea comparable con el render.
pub(super) fn root_joint_matrix(
    asset: &ModelAsset,
    clip: &AnimationClip,
    ji: usize,
    time_s: f32,
) -> Option<Mat4> {
    let joint_count = asset.joint_parents.len().min(MAX_JOINTS);
    let mut locals = asset.bind_local[..joint_count].to_vec();
    apply_clip_to_locals(clip, time_s, &mut locals);
    let globals = retarget_asset_globals(asset, &locals);
    let global = *globals.get(ji)?;
    let norm = asset.mesh_normalize;
    Some(norm * global * norm.inverse())
}

/// Delta de posición y rotación del hueso raíz entre dos instantes del clip.
pub fn root_motion_delta(
    asset: &ModelAsset,
    clip: &AnimationClip,
    from_t: f32,
    to_t: f32,
) -> Option<(Vec3, Quat)> {
    let ji = root_joint_index(asset, clip)?;
    let before = root_joint_matrix(asset, clip, ji, from_t)?;
    let after = root_joint_matrix(asset, clip, ji, to_t)?;
    let delta = after * before.inverse();
    let (_, rotation, translation) = delta.to_scale_rotation_translation();
    Some((translation, rotation))
}

/// Retargeted counterpart of [`root_joint_matrix`] on the target rig:
/// locals built by retargeting `source_clip` from `source_asset` onto
/// `target_asset`, global of the (already mapped) `target_joint`, in the
/// target's normalized space — the same space the skinning render uses,
/// so the delta stays comparable with the render exactly as the plain
/// [`root_joint_matrix`] guarantees for a single rig.
pub(super) fn root_joint_matrix_retargeted(
    source_asset: &ModelAsset,
    source_clip: &AnimationClip,
    target_asset: &ModelAsset,
    target_joint: usize,
    time_s: f32,
) -> Option<Mat4> {
    let joint_count = target_asset.joint_parents.len().min(MAX_JOINTS);
    let mut locals = target_asset.bind_local[..joint_count].to_vec();
    if !apply_clip_to_locals_retargeted(
        source_asset,
        source_clip,
        target_asset,
        time_s,
        &mut locals,
    ) {
        return None;
    }
    let globals = retarget_asset_globals(target_asset, &locals);
    let global = *globals.get(target_joint)?;
    let norm = target_asset.mesh_normalize;
    Some(norm * global * norm.inverse())
}

/// Root-motion delta for a target-side clip selection, applying
/// clip/root resolution: under an active retarget (see [`effective_clip`])
/// the locomotion root is resolved on the *source* asset/clip, mapped onto
/// the target rig via [`mapped_target_root_joint`], and the delta is
/// measured between the retargeted target poses at that joint. In every
/// other case — no source, gate failure (non-retargetable map), no
/// homonymous source clip, or a source root
/// with no mapped target counterpart — this is exactly the plain
/// [`root_motion_delta`] on the target asset/clip, paired with the plain
/// lock in [`lock_root_planar_translation_selected`].
///
/// Height scaling: when the mapped root is `Hips` (the locomotion root
/// `root_joint_index` prefers), its retargeted local translation already
/// carries the bind-height ratio (`target_height_y / source_height_y`)
/// exactly once, inside [`apply_clip_to_locals_retargeted`]; the delta
/// between two retargeted frames therefore inherits that scaled stride
/// (`(anim_to - anim_from) * ratio` in local space) and is measured in the
/// target's normalized space. No second ratio is applied here — doing so
/// would double-scale and would mix the source rig's normalized space
/// into a delta that must stay comparable with the target render.
#[cfg(test)]
pub(super) fn root_motion_delta_selected(
    source_asset: Option<&ModelAsset>,
    retarget_clip: Option<&str>,
    target_asset: &ModelAsset,
    target_clip: &AnimationClip,
    from_t: f32,
    to_t: f32,
) -> Option<(Vec3, Quat)> {
    if let Some(delta) = root_motion_delta_selected_by_name(
        source_asset,
        retarget_clip,
        target_asset,
        &clip_id(target_clip),
        from_t,
        to_t,
    ) {
        return Some(delta);
    }
    // Sin clip del target con ese nombre no hay clip propio que aplicar: el
    // nombre solo-en-origen sin raíz mapeable ya devolvió `None` arriba.
    let has_target_clip = target_asset
        .clips
        .iter()
        .any(|c| clip_id(c) == clip_id(target_clip));
    if has_target_clip {
        root_motion_delta(target_asset, target_clip, from_t, to_t)
    } else {
        None
    }
}

/// Como [`root_motion_delta_selected`] pero seleccionando por nombre: cubre
/// clips que solo existen en la fuente de retarget (sin clip del target no
/// hay fallback sin retarget posible; si la raíz de la fuente no mapea, `None`).
pub(super) fn root_motion_delta_selected_by_name(
    source_asset: Option<&ModelAsset>,
    retarget_clip: Option<&str>,
    target_asset: &ModelAsset,
    clip_name: &str,
    from_t: f32,
    to_t: f32,
) -> Option<(Vec3, Quat)> {
    let effective = effective_clip_by_name(source_asset, retarget_clip, target_asset, clip_name)?;
    if let Some(source) = effective.source
        && let Some(mapped) = mapped_target_root_joint(source, effective.clip, target_asset)
    {
        let before =
            root_joint_matrix_retargeted(source, effective.clip, target_asset, mapped, from_t)?;
        let after =
            root_joint_matrix_retargeted(source, effective.clip, target_asset, mapped, to_t)?;
        let delta = after * before.inverse();
        let (_, rotation, translation) = delta.to_scale_rotation_translation();
        return Some((translation, rotation));
    }
    let target_clip = effective.target_clip?;
    root_motion_delta(target_asset, target_clip, from_t, to_t)
}
