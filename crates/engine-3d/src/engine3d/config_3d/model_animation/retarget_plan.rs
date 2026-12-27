use super::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use glam::{Mat4, Quat, Vec3};

use crate::engine3d::config_3d::model_asset::{HumanoidBone, HumanoidMap, MAX_JOINTS, ModelAsset};

/// Veredicto puro del gate de retarget para un par de rigs: `true` cuando
/// ambos mapas humanoides son retargeteables y los joints resueltos caen
/// dentro de los arrays del target (misma condición que [`retarget_gate`] con
/// el largo local real del target). Lo reutilizan el comando de envío del
/// editor, el merge de clips y la validación de reproducción; no resuelve
/// claves ni toca `State`.
pub fn can_retarget(source_asset: &ModelAsset, target_asset: &ModelAsset) -> bool {
    let source_map = HumanoidMap::resolve_asset(source_asset);
    let target_map = HumanoidMap::resolve_asset(target_asset);
    let target_locals_len = target_asset.joint_parents.len().min(MAX_JOINTS);
    retarget_gate(
        &source_map,
        &target_map,
        source_asset,
        target_asset,
        target_locals_len,
    )
}

/// Diagnostics of a retarget pair (bones resolved/missing, gate verdict and
/// stable rejection reason, IBM bind flags, mirrored L/R mapping, alignment
/// rotation and height ratio). Public for logs and ignored data-driven tests.
#[derive(Clone, Debug, PartialEq)]
pub struct RetargetDiagnostics {
    pub gate_passed: bool,
    pub rejection_reason: Option<String>,
    pub source_resolved: Vec<HumanoidBone>,
    pub source_missing: Vec<HumanoidBone>,
    pub source_missing_required: Vec<HumanoidBone>,
    pub target_resolved: Vec<HumanoidBone>,
    pub target_missing: Vec<HumanoidBone>,
    pub target_missing_required: Vec<HumanoidBone>,
    pub source_bind_pose_from_ibm: bool,
    pub target_bind_pose_from_ibm: bool,
    pub mirrored: bool,
    pub height_ratio: f32,
    pub source_height: f32,
    pub target_height: f32,
    pub alignment: Quat,
    pub mapped_bones: usize,
}

pub fn retarget_diagnostics(
    source_asset: &ModelAsset,
    target_asset: &ModelAsset,
) -> RetargetDiagnostics {
    let source_map = HumanoidMap::resolve_asset(source_asset);
    let target_map = HumanoidMap::resolve_asset(target_asset);
    let target_locals_len = target_asset.joint_parents.len().min(MAX_JOINTS);
    let reason = retarget_gate_reason(
        &source_map,
        &target_map,
        source_asset,
        target_asset,
        target_locals_len,
    );
    let plan = build_retarget_plan(
        source_asset,
        target_asset,
        target_locals_len,
        source_map,
        target_map,
        reason.clone(),
    );
    RetargetDiagnostics {
        gate_passed: plan.valid,
        rejection_reason: reason,
        source_resolved: source_map.resolved_bones(),
        source_missing: source_map.missing_bones(),
        source_missing_required: source_map.missing_required(),
        target_resolved: target_map.resolved_bones(),
        target_missing: target_map.missing_bones(),
        target_missing_required: target_map.missing_required(),
        source_bind_pose_from_ibm: source_asset.bind_pose_from_ibm,
        target_bind_pose_from_ibm: target_asset.bind_pose_from_ibm,
        mirrored: plan.mirrored,
        height_ratio: plan.height_ratio,
        source_height: plan.source_height,
        target_height: plan.target_height,
        alignment: plan.alignment,
        mapped_bones: plan.links.len(),
    }
}

pub(super) struct RetargetBoneLink {
    pub(super) bone: HumanoidBone,
    pub(super) source_joint: usize,
    /// `target_world = alignment * source_anim_world * offset`.
    pub(super) offset: Quat,
}

/// How the animated source Hips position maps onto the target.
pub(super) struct RetargetHips {
    pub(super) source_joint: usize,
    pub(super) source_rest: Vec3,
    pub(super) source_up: Vec3,
    pub(super) source_standing: f32,
    pub(super) target_rest: Vec3,
    pub(super) target_up: Vec3,
    pub(super) target_standing: f32,
    /// Target over source leg length.
    pub(super) scale: f32,
}

/// Non-humanoid target joint (prop/accessory) left out of the humanoid map.
/// `anchor_joint` is its effective socket: the mapped humanoid bone whose
/// retargeted delta drives it. `source_joint` is only a fallback when no
/// target anchor could be resolved.
pub(super) struct RetargetAccessoryLink {
    pub(super) target_joint: usize,
    pub(super) source_joint: Option<usize>,
    pub(super) anchor_joint: Option<usize>,
}

pub(super) struct RetargetPlan {
    pub(super) valid: bool,
    pub(super) source_count: usize,
    pub(super) target_count: usize,
    pub(super) source_ibm: bool,
    pub(super) target_ibm: bool,
    pub(super) mirrored: bool,
    pub(super) alignment: Quat,
    pub(super) height_ratio: f32,
    pub(super) source_height: f32,
    pub(super) target_height: f32,
    pub(super) links: Vec<RetargetBoneLink>,
    /// Target joint index -> canonical bone (for the target top-down pass).
    pub(super) target_bone: Vec<Option<HumanoidBone>>,
    /// Target joint index -> index into `links`.
    pub(super) link_of_target: Vec<Option<usize>>,
    /// Accessory roots (standalone non-humanoid joints) and their attachment.
    pub(super) accessories: Vec<RetargetAccessoryLink>,
    /// Target joint index -> index into `accessories` when the joint belongs
    /// to an accessory subtree (root itself or its unmapped descendants).
    pub(super) accessory_of_joint: Vec<Option<usize>>,
    pub(super) hips: Option<RetargetHips>,
    pub(super) hips_target_joint: Option<usize>,
    pub(super) hips_target_bind_pos: Vec3,
    pub(super) parents: Vec<Option<usize>>,
    pub(super) between: Vec<Mat4>,
    pub(super) prefix: Vec<Mat4>,
    pub(super) order: Vec<usize>,
    pub(super) source_bind_globals: Vec<Mat4>,
    pub(super) target_bind_globals: Vec<Mat4>,
}

impl RetargetPlan {
    pub(super) fn empty() -> Self {
        Self {
            valid: false,
            source_count: 0,
            target_count: 0,
            source_ibm: false,
            target_ibm: false,
            mirrored: false,
            alignment: Quat::IDENTITY,
            height_ratio: 1.0,
            source_height: 0.0,
            target_height: 0.0,

            links: Vec::new(),
            target_bone: Vec::new(),
            link_of_target: Vec::new(),
            accessories: Vec::new(),
            accessory_of_joint: Vec::new(),
            hips: None,
            hips_target_joint: None,
            hips_target_bind_pos: Vec3::ZERO,
            parents: Vec::new(),
            between: Vec::new(),
            prefix: Vec::new(),
            order: Vec::new(),
            source_bind_globals: Vec::new(),
            target_bind_globals: Vec::new(),
        }
    }
}

pub(super) fn build_retarget_plan(
    source_asset: &ModelAsset,
    target_asset: &ModelAsset,
    target_locals_len: usize,
    source_map: HumanoidMap,
    target_map: HumanoidMap,
    rejection: Option<String>,
) -> RetargetPlan {
    let mut plan = RetargetPlan::empty();
    let mut source_count = source_asset
        .joint_parents
        .len()
        .min(MAX_JOINTS)
        .min(source_asset.bind_local.len());
    if !source_asset.joint_gltf_nodes.is_empty() {
        source_count = source_count.min(source_asset.joint_gltf_nodes.len());
    }
    let mut target_count = target_asset
        .joint_parents
        .len()
        .min(MAX_JOINTS)
        .min(target_locals_len)
        .min(target_asset.bind_local.len());
    if !target_asset.joint_gltf_nodes.is_empty() {
        target_count = target_count.min(target_asset.joint_gltf_nodes.len());
    }
    plan.source_count = source_count;
    plan.target_count = target_count;
    if rejection.is_some() {
        return plan;
    }
    plan.source_ibm = retarget_uses_ibm_bind(source_asset, source_count);
    plan.target_ibm = retarget_uses_ibm_bind(target_asset, target_count);
    plan.valid = true;
    let (parents, between, prefix, depths) = target_joint_hierarchy(target_asset, target_count);
    let mut order: Vec<usize> = (0..target_count).collect();
    order.sort_by_key(|&ji| depths[ji]);
    plan.parents = parents;
    plan.between = between;
    plan.prefix = prefix;
    plan.order = order;
    plan.target_bone = vec![None; target_count];
    plan.link_of_target = vec![None; target_count];

    let source_bind_globals = retarget_bind_globals(source_asset, source_count);
    let target_bind_globals = retarget_bind_globals(target_asset, target_count);
    plan.source_bind_globals = source_bind_globals.clone();
    plan.target_bind_globals = target_bind_globals.clone();
    let source_pos_for = |bone: HumanoidBone| -> Option<Vec3> {
        let joint = source_map.get(bone)?;
        let global = *source_bind_globals.get(joint)?;
        Some(bind_global_position(global))
    };
    let target_pos_for = |bone: HumanoidBone| -> Option<Vec3> {
        let joint = target_map.get(bone)?;
        let global = *target_bind_globals.get(joint)?;
        Some(bind_global_position(global))
    };
    let source = RigReference::new(source_asset, source_map, source_count);
    let target = RigReference::new(target_asset, target_map, target_count);
    plan.mirrored = source.sides_swapped != target.sides_swapped;
    let skin_alignment = match (source.frame(), target.frame()) {
        (Some(s), Some(t)) => (t * s.inverse()).normalize(),
        _ => Quat::IDENTITY,
    };
    let alignment = target.skin_to_scene() * skin_alignment * source.skin_to_scene().inverse();
    plan.alignment = if alignment.is_finite() {
        alignment.normalize()
    } else {
        Quat::IDENTITY
    };
    let source_up = bind_up_axis(&source_pos_for).unwrap_or(Vec3::Y);
    let target_up = bind_up_axis(&target_pos_for).unwrap_or(Vec3::Y);
    let source_height = humanoid_bind_height(source_up, &source_pos_for);
    let target_height = humanoid_bind_height(target_up, &target_pos_for);
    plan.source_height = source_height.unwrap_or(0.0);
    plan.target_height = target_height.unwrap_or(0.0);
    plan.height_ratio = match (source_height, target_height) {
        (Some(source_h), Some(target_h))
            if source_h > 1e-6
                && target_h > 1e-6
                && source_h.is_finite()
                && target_h.is_finite() =>
        {
            let ratio = target_h / source_h;
            if ratio.is_finite() && ratio > 0.0 {
                if !(0.1..=10.0).contains(&ratio) {
                    log::warn!(
                        "[retarget] ratio de altura extremo {ratio:.4} (origen {source_h:.4}, destino {target_h:.4})"
                    );
                }
                ratio
            } else {
                1.0
            }
        }
        _ => 1.0,
    };

    for bone in HumanoidBone::ALL {
        let source_bone = if plan.mirrored {
            mirror_humanoid_bone(bone)
        } else {
            bone
        };
        let (Some(source_joint), Some(target_joint)) =
            (source_map.get(source_bone), target_map.get(bone))
        else {
            continue;
        };
        if source_joint >= source_count
            || source_joint >= source_bind_globals.len()
            || target_joint >= target_count
            || target_joint >= target_bind_globals.len()
        {
            continue;
        }
        let correction = aim_correction(&source, &target, skin_alignment, plan.mirrored, bone);
        let offset = (source.skin_rotation(source_joint).inverse()
            * skin_alignment.inverse()
            * correction
            * target.skin_rotation(target_joint))
        .normalize();
        let link_index = plan.links.len();
        plan.links.push(RetargetBoneLink {
            bone,
            source_joint,
            offset,
        });
        plan.target_bone[target_joint] = Some(bone);
        plan.link_of_target[target_joint] = Some(link_index);
    }
    let (accessories, accessory_of_joint) =
        build_retarget_accessories(target_asset, source_asset, &plan, &source_map, &depths);
    plan.accessories = accessories;
    plan.accessory_of_joint = accessory_of_joint;
    if let (Some(source_hips), Some(target_hips), Some(src_pos), Some(tgt_pos)) = (
        source_map.get(HumanoidBone::Hips),
        target_map.get(HumanoidBone::Hips),
        source_pos_for(HumanoidBone::Hips),
        target_pos_for(HumanoidBone::Hips),
    ) && target_hips < target_count
        && source_hips < source_count
    {
        plan.hips_target_joint = Some(target_hips);
        plan.hips_target_bind_pos = tgt_pos;
        let source_up = source.scene_up();
        let target_up = target.scene_up();
        let scale = match (source.leg_length(), target.leg_length()) {
            (Some(s), Some(t)) => t / s,
            _ => plan.height_ratio,
        };
        plan.hips = Some(RetargetHips {
            source_joint: source_hips,
            source_rest: src_pos,
            source_up,
            source_standing: source
                .standing_hips_height()
                .unwrap_or_else(|| src_pos.dot(source_up)),
            target_rest: tgt_pos,
            target_up,
            target_standing: target
                .standing_hips_height()
                .unwrap_or_else(|| tgt_pos.dot(target_up)),
            scale,
        });
    }
    plan
}

/// Finds the standalone non-humanoid accessory joints of the target rig
/// (props hanging off structural roots, not markers beneath a mapped humanoid
/// bone, not structural ancestors of the skeleton) and builds their
/// attachment links.
///
/// Accessory roots are standalone non-humanoid joints (props hanging off
/// structural roots, not markers beneath a mapped humanoid bone — those
/// already inherit their hierarchy parent/socket — and not structural
/// ancestors of the skeleton). The effective socket of each root is inferred
/// from the target's own clips with robust scoring so dropped/outlier native
/// poses do not break the attachment.
///
/// A target accessory that shares its joint name with an un-mapped source
/// joint keeps a source fallback link, used only when no target anchor exists.
/// When the target has no clip animating the accessory, the anchor falls back
/// to the nearest mapped bone in bind pose.
pub(super) fn build_retarget_accessories(
    target_asset: &ModelAsset,
    source_asset: &ModelAsset,
    plan: &RetargetPlan,
    source_map: &HumanoidMap,
    depths: &[usize],
) -> (Vec<RetargetAccessoryLink>, Vec<Option<usize>>) {
    let n = plan.target_count;
    if n == 0 {
        return (Vec::new(), Vec::new());
    }
    let mapped: Vec<bool> = (0..n)
        .map(|ji| plan.link_of_target.get(ji).copied().flatten().is_some())
        .collect();

    // Structural ancestors: unmapped joints on the chain above any mapped
    // bone (Armature/scene roots). They keep their bind local like before.
    let mut structural = vec![false; n];
    for ji in 0..n {
        if !mapped[ji] {
            continue;
        }
        let mut cur = ji;
        let mut guard = 0usize;
        while let Some(parent) = plan.parents.get(cur).copied().flatten() {
            guard += 1;
            if guard > n + 1 || parent >= n || parent == cur {
                break;
            }
            if mapped[parent] {
                cur = parent;
                continue;
            }
            if structural[parent] {
                break;
            }
            structural[parent] = true;
            cur = parent;
        }
    }

    // Markers/end bones beneath a mapped humanoid bone: they already follow
    // their animated parent through the hierarchy bind local.
    let mut descendant_of_mapped = vec![false; n];
    for ji in 0..n {
        if mapped[ji] {
            continue;
        }
        let mut cur = ji;
        let mut guard = 0usize;
        while let Some(parent) = plan.parents.get(cur).copied().flatten() {
            guard += 1;
            if guard > n + 1 || parent >= n || parent == cur {
                break;
            }
            if mapped[parent] {
                descendant_of_mapped[ji] = true;
                break;
            }
            cur = parent;
        }
    }

    let mut roots: Vec<usize> = Vec::new();
    for ji in 0..n {
        if mapped[ji] || structural[ji] || descendant_of_mapped[ji] {
            continue;
        }
        let parent_is_structural = match plan.parents.get(ji).copied().flatten() {
            Some(parent) if parent < n && parent != ji => structural[parent],
            _ => true,
        };
        if parent_is_structural {
            roots.push(ji);
        }
    }
    if roots.is_empty() {
        return (Vec::new(), vec![None; n]);
    }

    let mut links: Vec<RetargetAccessoryLink> = Vec::with_capacity(roots.len());
    for root in roots {
        let name = target_asset
            .joint_names
            .get(root)
            .map(String::as_str)
            .unwrap_or("");
        let source_joint =
            find_source_accessory_joint(source_asset, source_map, name, plan.source_count);
        let anchor_joint = choose_accessory_anchor(plan, target_asset, root, depths);
        links.push(RetargetAccessoryLink {
            target_joint: root,
            source_joint,
            anchor_joint,
        });
    }

    let mut accessory_of_joint = vec![None; n];
    for (ai, link) in links.iter().enumerate() {
        let root = link.target_joint;
        for (ji, slot) in accessory_of_joint.iter_mut().enumerate() {
            if slot.is_some() {
                continue;
            }
            let mut cur = ji;
            let mut guard = 0usize;
            loop {
                if cur == root {
                    *slot = Some(ai);
                    break;
                }
                guard += 1;
                if guard > n + 1 {
                    break;
                }
                let Some(parent) = plan.parents.get(cur).copied().flatten() else {
                    break;
                };
                if parent >= n || parent == cur {
                    break;
                }
                cur = parent;
            }
        }
    }
    (links, accessory_of_joint)
}

/// Un-mapped source joint whose name matches an accessory joint on the target.
pub(super) fn find_source_accessory_joint(
    source_asset: &ModelAsset,
    source_map: &HumanoidMap,
    name: &str,
    source_count: usize,
) -> Option<usize> {
    let wanted = name.trim();
    if wanted.is_empty() {
        return None;
    }
    let limit = source_count
        .min(source_asset.joint_names.len())
        .min(source_asset.bind_local.len());
    for ji in 0..limit {
        if source_map.joints.contains(&Some(ji)) {
            continue;
        }
        let Some(candidate) = source_asset.joint_names.get(ji) else {
            continue;
        };
        if candidate.trim().eq_ignore_ascii_case(wanted) {
            return Some(ji);
        }
    }
    None
}

/// Picks the mapped humanoid bone that rigidly tracks `root` in the target's
/// own clips. Falls back to the nearest mapped bone in bind pose when the
/// target has no clip animating the accessory.
pub(super) fn choose_accessory_anchor(
    plan: &RetargetPlan,
    target_asset: &ModelAsset,
    root: usize,
    depths: &[usize],
) -> Option<usize> {
    let bind_prop = plan.target_bind_globals.get(root).copied()?;
    let candidates: Vec<usize> = (0..plan.target_count)
        .filter(|&ji| {
            ji < plan.target_bind_globals.len()
                && plan.link_of_target.get(ji).copied().flatten().is_some()
        })
        .collect();
    if candidates.is_empty() {
        return None;
    }
    let target_height = if plan.target_height.is_finite() && plan.target_height > 1e-6 {
        plan.target_height
    } else {
        1.0
    };
    let (bind_prop_scale, bind_prop_rot, bind_prop_pos) = bind_prop.to_scale_rotation_translation();

    // Sample target-own clips that animate the accessory. Near-bind frames carry
    // no attachment evidence and are skipped; native dropped/outlier poses are
    // kept in the sample set and rejected by the robust scoring below.
    let mut samples: Vec<Vec<Mat4>> = Vec::new();
    for clip in target_asset.clips.iter().take(16) {
        if !clip.channels.iter().any(|ch| ch.joint_index == root) {
            continue;
        }
        let duration = clip.duration_s.max(1.0 / 30.0);
        let mut frames: Vec<Vec<Mat4>> = Vec::with_capacity(8);
        for fi in 0..8 {
            let t = duration * fi as f32 / 8.0;
            let globals = asset_joint_globals_with_clip(target_asset, Some(clip), t);
            if globals.len() <= root {
                continue;
            }
            let (anim_scale, anim_rot, anim_pos) = globals[root].to_scale_rotation_translation();
            let moved = (anim_pos - bind_prop_pos).length() > 5e-4 * target_height
                || (anim_rot.is_finite()
                    && bind_prop_rot.is_finite()
                    && anim_rot.length_squared() > 1e-8
                    && bind_prop_rot.length_squared() > 1e-8
                    && anim_rot
                        .normalize()
                        .angle_between(bind_prop_rot.normalize())
                        > 0.05_f32.to_radians())
                || (anim_scale - bind_prop_scale).abs().max_element() > 1e-3;
            if moved {
                frames.push(globals);
            }
        }
        samples.extend(frames);
    }

    if !samples.is_empty() {
        let mut best: Option<(f32, usize, usize, usize)> = None;
        for &ji in &candidates {
            let Some(bind_bone) = plan.target_bind_globals.get(ji).copied() else {
                continue;
            };
            let bind_bone_inv = bind_bone.inverse();
            if !bind_bone_inv.is_finite() {
                continue;
            }
            let mut costs: Vec<f32> = Vec::with_capacity(samples.len());
            let mut valid = true;
            for globals in &samples {
                if ji >= globals.len() || root >= globals.len() {
                    valid = false;
                    break;
                }
                let delta = globals[ji] * bind_bone_inv;
                let predicted = delta * bind_prop;
                let (_, pred_rot, pred_pos) = predicted.to_scale_rotation_translation();
                let (_, act_rot, act_pos) = globals[root].to_scale_rotation_translation();
                if !pred_pos.is_finite() || !act_pos.is_finite() {
                    valid = false;
                    break;
                }
                let pos_err = (pred_pos - act_pos).length() / target_height;
                let rot_err = if pred_rot.is_finite()
                    && act_rot.is_finite()
                    && pred_rot.length_squared() > 1e-8
                    && act_rot.length_squared() > 1e-8
                {
                    pred_rot.normalize().angle_between(act_rot.normalize()) * 0.1
                } else {
                    valid = false;
                    break;
                };
                let cost = pos_err + rot_err;
                if !cost.is_finite() {
                    valid = false;
                    break;
                }
                costs.push(cost);
            }
            if !valid || costs.is_empty() {
                continue;
            }
            costs.sort_by(f32::total_cmp);
            // Lower-quantile + median blend: tolerant to dropped/outlier native
            // frames while still preferring the bone that consistently tracks
            // the accessory across clips.
            let q10 = quantile_cost(&costs, 0.10);
            let q25 = quantile_cost(&costs, 0.25);
            let q50 = quantile_cost(&costs, 0.50);
            let robust_cost = (q10 + q25 + q50) / 3.0;
            let inliers = costs.partition_point(|&cost| cost <= ACCESSORY_ANCHOR_INLIER_COST);
            best = Some(pick_better_robust_anchor(
                best,
                robust_cost,
                inliers,
                ji,
                depths,
            ));
        }
        if let Some((_, _, _, ji)) = best {
            return Some(ji);
        }
    }

    // No target clip evidence: nearest mapped humanoid bone in bind pose.
    let mut best: Option<(f32, usize, usize)> = None;
    for &ji in &candidates {
        let Some(bind_bone) = plan.target_bind_globals.get(ji).copied() else {
            continue;
        };
        let bone_pos = bind_bone.transform_point3(Vec3::ZERO);
        if !bone_pos.is_finite() || !bind_prop_pos.is_finite() {
            continue;
        }
        let dist = (bone_pos - bind_prop_pos).length();
        best = Some(pick_better_anchor(best, dist, ji, depths));
    }
    best.map(|(_, _, ji)| ji)
}

/// Cost of a rigidly attached accessory relative to a candidate anchor bone
/// below which the sample counts as an inlier (normalized position error +
/// 0.1·rotation error in radians).
pub(super) const ACCESSORY_ANCHOR_INLIER_COST: f32 = 0.015;

pub(super) fn quantile_cost(sorted: &[f32], p: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() - 1) as f32 * p).floor() as usize;
    sorted[index.min(sorted.len() - 1)]
}

/// Ranks anchor candidates by robust cost first; near-ties prefer the anchor
/// with more inlier frames, then the shallower bone in the skeleton.
pub(super) fn pick_better_robust_anchor(
    best: Option<(f32, usize, usize, usize)>,
    cost: f32,
    inliers: usize,
    ji: usize,
    depths: &[usize],
) -> (f32, usize, usize, usize) {
    let depth = depths.get(ji).copied().unwrap_or(0);
    match best {
        None => (cost, inliers, depth, ji),
        Some((best_cost, best_inliers, best_depth, best_ji)) => {
            let better = if (cost - best_cost).abs() > 1e-4 {
                cost < best_cost
            } else if inliers != best_inliers {
                inliers > best_inliers
            } else if depth != best_depth {
                depth < best_depth
            } else {
                ji < best_ji
            };
            if better {
                (cost, inliers, depth, ji)
            } else {
                (best_cost, best_inliers, best_depth, best_ji)
            }
        }
    }
}

pub(super) fn pick_better_anchor(
    best: Option<(f32, usize, usize)>,
    cost: f32,
    ji: usize,
    depths: &[usize],
) -> (f32, usize, usize) {
    let depth = depths.get(ji).copied().unwrap_or(0);
    match best {
        None => (cost, depth, ji),
        Some((best_cost, best_depth, best_ji)) => {
            if (cost - best_cost).abs() <= 1e-4 {
                if depth < best_depth || (depth == best_depth && ji < best_ji) {
                    (cost.min(best_cost), depth, ji)
                } else {
                    (best_cost, best_depth, best_ji)
                }
            } else if cost < best_cost {
                (cost, depth, ji)
            } else {
                (best_cost, best_depth, best_ji)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct RetargetPlanKey {
    pub(super) source_id: u64,
    pub(super) target_id: u64,
    pub(super) target_locals_len: usize,
}

pub(super) struct RetargetPlanCache {
    pub(super) entries: HashMap<RetargetPlanKey, Arc<RetargetPlan>>,
    pub(super) order: std::collections::VecDeque<RetargetPlanKey>,
}

impl RetargetPlanCache {
    pub(super) const MAX_ENTRIES: usize = 64;

    pub(super) fn get(&mut self, key: &RetargetPlanKey) -> Option<Arc<RetargetPlan>> {
        self.entries.get(key).cloned()
    }

    pub(super) fn insert(&mut self, key: RetargetPlanKey, plan: Arc<RetargetPlan>) {
        if !self.entries.contains_key(&key) {
            while self.entries.len() >= Self::MAX_ENTRIES {
                let Some(oldest) = self.order.pop_front() else {
                    break;
                };
                self.entries.remove(&oldest);
            }
            self.order.push_back(key);
        }
        self.entries.insert(key, plan);
    }
}

pub(super) fn retarget_plan_cache() -> &'static Mutex<RetargetPlanCache> {
    static CACHE: OnceLock<Mutex<RetargetPlanCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(RetargetPlanCache {
            entries: HashMap::new(),
            order: std::collections::VecDeque::new(),
        })
    })
}

pub(super) fn cached_retarget_plan(
    source_asset: &ModelAsset,
    target_asset: &ModelAsset,
    target_locals_len: usize,
) -> Arc<RetargetPlan> {
    let key = RetargetPlanKey {
        source_id: source_asset.instance_id,
        target_id: target_asset.instance_id,
        target_locals_len,
    };
    if let Ok(mut cache) = retarget_plan_cache().lock()
        && let Some(plan) = cache.get(&key)
    {
        return plan;
    }
    let source_map = HumanoidMap::resolve_asset(source_asset);
    let target_map = HumanoidMap::resolve_asset(target_asset);
    let rejection = retarget_gate_reason(
        &source_map,
        &target_map,
        source_asset,
        target_asset,
        target_locals_len,
    );
    let plan = Arc::new(build_retarget_plan(
        source_asset,
        target_asset,
        target_locals_len,
        source_map,
        target_map,
        rejection,
    ));
    if let Ok(mut cache) = retarget_plan_cache().lock() {
        cache.insert(key, Arc::clone(&plan));
    }
    plan
}
