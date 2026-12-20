use std::collections::HashMap;

use glam::{Mat4, Quat, Vec3};

use super::{
    apply_clip_to_locals_retargeted_with_options, asset_joint_globals_with_clip,
    asset_joint_globals_with_clip_retargeted, cached_retarget_plan, extract_yaw_quat,
    retarget_asset_globals, retarget_bind_globals, retarget_uses_ibm_bind, root_joint_index,
    sample_rotation, sample_scale, sample_translation, target_joint_hierarchy,
};
use crate::engine3d::config_3d::model_asset::{
    AnimChannel, AnimProperty, AnimationClip, MAX_JOINTS, ModelAsset, compute_gltf_joint_worlds,
    gltf_bind_globals_from_ibm,
};

/// Clip chosen for one playback of a binding: the effective clip to apply
/// plus the source rig to retarget it from (`Some` only on the retargeted
/// path). `target_clip` is the target asset's own clip for the selected
/// name (by `ActiveModelClip::clip_name`; see the normalization in
/// [`effective_clip`]) when the target has one; it is kept for the
/// unmapped-root legacy fallback and because on the legacy path it *is*
/// `clip`. `None` only on the source-only path: the name exists solely in
/// the source asset and passed the retarget gate, so there is no target
/// clip to fall back to (lock/delta degrade to no root motion instead of
/// legacy-applying source-space indices on the target rig).
pub(super) struct EffectiveClip<'a> {
    pub(super) clip: &'a AnimationClip,
    pub(super) target_clip: Option<&'a AnimationClip>,
    pub(super) source: Option<&'a ModelAsset>,
}

/// Resolve which clip actually plays for a binding whose target-side
/// selection is `target_clip`.
///
/// Precondition (debug-only, see the `debug_assert!` below): a clip with
/// `target_clip`'s name exists in `target_asset.clips`. Membership is
/// checked by name, not pointer identity — zero cost in release, and the
/// homonym lookup is what the unmapped-root fallback actually needs.
///
/// The returned `target_clip` is always the target asset's own clip for
/// that name: if the caller hands in the homonymous *source* clip by
/// mistake, it is normalized back to the target reference here, so the
/// legacy lock fallback can never read source-space channel indices
/// against target joints. Callers that start from the target selection
/// (every production path) pass that very reference, so normalization is
/// the identity there.
///
/// Retargeted path — only when *every* condition holds: a source asset is
/// present, [`retarget_gate`] passes for the pair (both maps retargetable,
/// resolved joints in bounds, IBM binds supported), and the
/// source asset holds a clip with the *same name* as `target_clip`. Then
/// `clip` is that source clip and `source` is `Some(source_asset)`.
///
/// Every other case — no source, gate failure, or no homonymous source
/// clip — is the exact legacy selection: `clip == target_clip` and
/// `source == None`, even when the binding carries a source asset, so
/// downstream application never mixes a source clip with a legacy pose
/// (or vice versa). With no source at all this returns the identical
/// references the pre-3b code used, preserving its behaviour bit-for-bit.
///
/// Phase 3c notes: this rebuilds two `HumanoidMap::resolve_asset` per
/// call and is invoked several times per entity/frame (`update_skinned_animations`,
/// `write_joint_matrices_all_parts`, `_for_entity` for sockets/picking,
/// root motion) — acceptable today, same order as the phase‑1 resolution
/// each retarget already paid; cache the maps on `ModelAsset` if
/// populating `source_asset` generalizes. Playback selection still
/// validates against the *target* asset's clips (`play_model_clip` and
/// the first lookup in `update_skinned_animations`), so a clip existing
/// only in the source is not eligible yet: the UI must list source
/// clips (or the name intersection) and that validation must accept
/// source homonyms.
pub(super) fn effective_clip<'a>(
    source_asset: Option<&'a ModelAsset>,
    retarget_clip: Option<&str>,
    target_asset: &'a ModelAsset,
    target_clip: &'a AnimationClip,
) -> EffectiveClip<'a> {
    if let Some(effective) =
        effective_clip_by_name(source_asset, retarget_clip, target_asset, &target_clip.name)
    {
        return effective;
    }
    // Sin clip con ese nombre ni en el target ni (bajo gate) en la fuente:
    // el llamador entregó la selección del target fuera del asset (los
    // tests de retarget lo hacen con rigs sintéticos). Se conserva el
    // fallback histórico: ese mismo clip como legado exacto.
    EffectiveClip {
        clip: target_clip,
        target_clip: Some(target_clip),
        source: None,
    }
}

/// Resolve the effective clip for a playback selected *by name*
///
/// Retargeted path — only when every condition holds: a source asset is
/// present, [`retarget_gate`] passes for the pair, the source asset holds
/// a clip with that name, and the per-clip restriction allows it
/// (`retarget_clip` is `None` — model-wide legacy — or equals
/// `clip_name`). Then `clip` is that source clip and `source` is
/// `Some(source_asset)`; `target_clip` is the target's own clip of the
/// same name when it exists (`None` for source-only names).
///
/// Legacy path: no source, gate failure, restriction rejects the name,
/// or no source clip with that name — but the target does hold one, so
/// `clip == target_clip` (the target reference) and `source == None`,
/// the exact pre-existing selection: every non-sent clip plays the
/// target's own animation exactly as if no source were bound.
///
/// `None` overall when neither asset holds the name under a passing path:
/// callers treat that as "not playable" (bind pose / no root motion), never
/// as a license to legacy-apply a source-space clip on the target rig.
pub(super) fn effective_clip_by_name<'a>(
    source_asset: Option<&'a ModelAsset>,
    retarget_clip: Option<&str>,
    target_asset: &'a ModelAsset,
    clip_name: &str,
) -> Option<EffectiveClip<'a>> {
    let target_clip = target_asset.clips.iter().find(|c| c.name == clip_name);
    let restriction_allows = retarget_clip.is_none_or(|sent| sent == clip_name);
    if restriction_allows && let Some(source) = source_asset {
        let target_joint_count = target_asset.joint_parents.len().min(MAX_JOINTS);
        if cached_retarget_plan(source, target_asset, target_joint_count).valid
            && let Some(source_clip) = source.clips.iter().find(|c| c.name == clip_name)
        {
            return Some(EffectiveClip {
                clip: source_clip,
                target_clip,
                source: Some(source),
            });
        }
    }
    target_clip.map(|clip| EffectiveClip {
        clip,
        target_clip: Some(clip),
        source: None,
    })
}

/// Apply `clip` to `target_locals`: retargeted from `source_asset` when one
/// is present, exact legacy ([`apply_clip_to_locals`]) when it is `None`.
///
/// Returns whether the retarget actually ran. This is a direct primitive:
/// when `source_asset` is `Some`, `clip` is assumed authored on that source
/// rig. Callers that start from a target-side selection
/// (`update_skinned_animations`, `write_joint_matrices_all_parts`,
/// [`State::asset_joint_globals_with_clip_for_entity`]) first resolve it
/// through [`effective_clip`], which takes the homonymous source clip (or
/// downgrades the binding source to `None` for an exact legacy playback,
/// so no source clip is ever legacy-applied onto target locals). When a
/// source is present but either rig is not retargetable,
/// [`apply_clip_to_locals_retargeted`] itself falls back to the exact legacy
/// application and returns `false`, so every non-retarget case is
/// bit-identical to the legacy path by construction.
/// Partial maps are intentional:
/// `HumanoidMap::is_retargetable` (`model_asset/humanoid.rs`,
/// `REQUIRED_FOR_RETARGET`) only requires the core bones — optional ones
/// (`Chest`/`Neck`/`Shoulder*`/`Hand*`/`Toes*`) absent on either side simply
/// stay in the target bind pose.
#[cfg(test)]
pub(super) fn apply_clip_to_locals_selected(
    source_asset: Option<&ModelAsset>,
    clip: &AnimationClip,
    target_asset: &ModelAsset,
    time_s: f32,
    target_locals: &mut [Mat4],
) -> bool {
    apply_clip_to_locals_selected_with_options(
        source_asset,
        clip,
        target_asset,
        time_s,
        target_locals,
        false,
    )
}

pub(super) fn apply_clip_to_locals_selected_with_options(
    source_asset: Option<&ModelAsset>,
    clip: &AnimationClip,
    target_asset: &ModelAsset,
    time_s: f32,
    target_locals: &mut [Mat4],
    strip_root_yaw: bool,
) -> bool {
    match source_asset {
        Some(source) => apply_clip_to_locals_retargeted_with_options(
            source,
            clip,
            target_asset,
            time_s,
            target_locals,
            strip_root_yaw,
        ),
        None => {
            apply_clip_to_locals(clip, time_s, target_locals);
            if strip_root_yaw {
                strip_root_yaw_from_locals(target_asset, clip, target_locals);
            }
            false
        }
    }
}

/// Legacy (non-retarget) counterpart of `root_yaw_strip`: removes the yaw of
/// the clip's locomotion root from the target pose in world space, rotating
/// every joint around the root position so the entity transform can own the
/// turn without double rotation.
pub(super) fn strip_root_yaw_from_locals(
    asset: &ModelAsset,
    clip: &AnimationClip,
    locals: &mut [Mat4],
) {
    let joint_count = locals.len().min(asset.joint_parents.len()).min(MAX_JOINTS);
    if joint_count == 0 {
        return;
    }
    let Some(root) = root_joint_index(asset, clip) else {
        return;
    };
    if root >= joint_count {
        return;
    }
    let globals = retarget_asset_globals(asset, &locals[..joint_count]);
    let bind_globals = retarget_bind_globals(asset, joint_count);
    let (Some(anim_global), Some(bind_global)) =
        (globals.get(root).copied(), bind_globals.get(root).copied())
    else {
        return;
    };
    let (_, anim_rot, _) = anim_global.to_scale_rotation_translation();
    let (_, bind_rot, _) = bind_global.to_scale_rotation_translation();
    if !anim_rot.is_finite() || !bind_rot.is_finite() {
        return;
    }
    let yaw = extract_yaw_quat(anim_rot * bind_rot.inverse());
    if yaw.angle_between(Quat::IDENTITY) < 1e-5 {
        return;
    }
    let pivot = anim_global.transform_point3(Vec3::ZERO);
    let pivot_rot = Mat4::from_translation(pivot)
        * Mat4::from_quat(yaw.inverse())
        * Mat4::from_translation(-pivot);
    if retarget_uses_ibm_bind(asset, joint_count) {
        for ji in 0..joint_count.min(globals.len()).min(bind_globals.len()) {
            let desired = pivot_rot * globals[ji];
            let local = bind_globals[ji].inverse() * desired * asset.bind_local[ji];
            if local.is_finite() {
                locals[ji] = local;
            }
        }
        return;
    }
    let (parents, between, prefix, depths) = target_joint_hierarchy(asset, joint_count);
    let mut order: Vec<usize> = (0..joint_count).collect();
    order.sort_by_key(|&ji| depths[ji]);
    let mut new_globals = vec![Mat4::IDENTITY; joint_count];
    for &ji in &order {
        let eff_parent = match parents[ji] {
            Some(parent) => new_globals[parent] * between[ji],
            None => prefix[ji],
        };
        let desired = pivot_rot * globals[ji];
        let local = eff_parent.inverse() * desired;
        if local.is_finite() {
            locals[ji] = local;
            new_globals[ji] = eff_parent * local;
        } else {
            new_globals[ji] = eff_parent * locals[ji];
        }
    }
}

/// Joint globals of `target_asset` playing `clip`, selecting the retargeted
/// path when `source_asset` is `Some` and the exact legacy
/// [`asset_joint_globals_with_clip`] when it is `None`. With `clip == None`
/// both paths degenerate to the target bind pose. Direct contract: when
/// `source_asset` is `Some`, `clip` is assumed authored on the source rig.
/// Sockets/bone picking enter through
/// [`State::asset_joint_globals_with_clip_for_entity`], which first
/// resolves the target-selected clip through [`effective_clip`] (homonymous
/// source clip under the retarget gate, exact legacy otherwise) and only
/// then delegates here. Either way this reproduces the retarget selection
/// of the GPU path, not its final pose bit-for-bit, since
/// `write_joint_matrices_all_parts` also applies the root planar lock and
/// bone physics after selecting locals.
pub fn asset_joint_globals_with_clip_selected(
    source_asset: Option<&ModelAsset>,
    clip: Option<&AnimationClip>,
    time_s: f32,
    target_asset: &ModelAsset,
) -> Vec<Mat4> {
    match source_asset {
        Some(source) => {
            asset_joint_globals_with_clip_retargeted(source, clip, time_s, target_asset)
        }
        None => asset_joint_globals_with_clip(target_asset, clip, time_s),
    }
}

pub(super) fn asset_joint_globals_with_locals(asset: &ModelAsset, locals: &[Mat4]) -> Vec<Mat4> {
    if asset.bind_pose_from_ibm && !asset.joint_gltf_nodes.is_empty() {
        return gltf_bind_globals_from_ibm(&asset.inverse_bind, &asset.bind_local, locals);
    }
    if !asset.joint_gltf_nodes.is_empty() {
        compute_gltf_joint_worlds(
            &asset.joint_gltf_nodes[..locals.len()],
            locals,
            &asset.gltf_scene_parents,
            &asset.gltf_bind_node_local,
        )
    } else {
        compute_joint_globals(
            &asset.joint_parents[..locals.len()],
            locals,
            &asset.joint_prefix_world[..locals.len()],
        )
    }
}

/// Resuelve globals aunque los padres estén después en el array (ancestros añadidos al final).
pub(super) fn compute_joint_globals(
    joint_parents: &[Option<usize>],
    locals: &[Mat4],
    prefix_world: &[Mat4],
) -> Vec<Mat4> {
    let n = locals
        .len()
        .min(joint_parents.len())
        .min(prefix_world.len());
    let mut global = vec![Mat4::IDENTITY; n];
    let mut done = vec![false; n];
    let mut remaining = n;
    while remaining > 0 {
        let mut progressed = false;
        for ji in 0..n {
            if done[ji] {
                continue;
            }
            match joint_parents[ji] {
                None => {
                    global[ji] = prefix_world[ji] * locals[ji];
                    done[ji] = true;
                    progressed = true;
                    remaining -= 1;
                }
                Some(p) if p < n && done[p] => {
                    global[ji] = global[p] * locals[ji];
                    done[ji] = true;
                    progressed = true;
                    remaining -= 1;
                }
                _ => {}
            }
        }
        if !progressed {
            for ji in 0..n {
                if !done[ji] {
                    global[ji] = prefix_world[ji] * locals[ji];
                    done[ji] = true;
                }
            }
            break;
        }
    }
    global
}

pub(super) fn apply_clip_to_locals(clip: &AnimationClip, time_s: f32, locals: &mut [Mat4]) {
    let channels_by_joint: HashMap<usize, Vec<&AnimChannel>> =
        clip.channels.iter().fold(HashMap::new(), |mut m, ch| {
            m.entry(ch.joint_index).or_default().push(ch);
            m
        });

    for (ji, channels) in channels_by_joint {
        if ji >= locals.len() {
            continue;
        }
        let mut translation = Vec3::ZERO;
        let mut rotation = Quat::IDENTITY;
        let mut scale = Vec3::ONE;
        let mut has_t = false;
        let mut has_r = false;
        let mut has_s = false;

        for ch in channels {
            match ch.property {
                AnimProperty::Translation => {
                    if let Some(v) = sample_translation(&ch.keyframes, time_s) {
                        translation = v;
                        has_t = true;
                    }
                }
                AnimProperty::Rotation => {
                    if let Some(q) = sample_rotation(&ch.keyframes, time_s) {
                        rotation = q;
                        has_r = true;
                    }
                }
                AnimProperty::Scale => {
                    if let Some(v) = sample_scale(&ch.keyframes, time_s) {
                        scale = v;
                        has_s = true;
                    }
                }
            }
        }

        let (base_s, base_r, base_t) = locals[ji].to_scale_rotation_translation();
        let t = if has_t { translation } else { base_t };
        let r = if has_r { rotation } else { base_r };
        let s = if has_s { scale } else { base_s };
        locals[ji] = Mat4::from_scale_rotation_translation(s, r, t);
    }
}
