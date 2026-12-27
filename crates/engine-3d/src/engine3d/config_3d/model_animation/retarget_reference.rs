//! Per-rig reference data of a retarget pair.
//!
//! The node-rest pose of an imported rig is whatever pose the file was saved
//! in (often a walk or aim frame, with the arms anywhere), so it cannot be the
//! common pose two rigs are compared in. The skin bind (inverse bind
//! matrices) is the pose the mesh was modelled in; bone directions are then
//! rebuilt from the bone-local child offsets, which no pose changes.

use glam::{Mat3, Mat4, Quat, Vec3};

use super::*;

/// Skeleton of one rig as the retarget sees it.
pub(super) struct RigReference {
    /// Node-rest globals, in the space the animation is evaluated in.
    rest: Vec<Mat4>,
    /// Skin bind rotation per joint (node-rest when the rig has no usable
    /// inverse bind matrices).
    skin_rot: Vec<Quat>,
    /// Skin bind joint positions.
    skin_pos: Vec<Vec3>,
    /// Rotation from skin bind space into the animation space.
    skin_to_scene: Quat,
    map: HumanoidMap,
    /// The rig's `Left*` joints are on the character's anatomical right.
    pub(super) sides_swapped: bool,
}

impl RigReference {
    pub(super) fn new(asset: &ModelAsset, map: HumanoidMap, joint_count: usize) -> Self {
        let rest = retarget_bind_globals(asset, joint_count);
        let skin = skin_bind_globals(asset, &map, &rest);
        let skin = skin.unwrap_or_else(|| rest.clone());
        let mut reference = Self {
            skin_rot: skin.iter().map(|m| bind_global_rotation(*m)).collect(),
            skin_pos: skin.iter().map(|m| bind_global_position(*m)).collect(),
            rest,
            skin_to_scene: Quat::IDENTITY,
            map,
            sides_swapped: false,
        };
        reference.sides_swapped = reference.detect_swapped_sides();
        reference.skin_to_scene = reference.detect_skin_to_scene();
        reference
    }

    /// Axis conversion between skin bind and animation space (glTF exports
    /// often keep the bind Z-up under a rotated armature). Only quarter turns:
    /// whatever is left is how the rest pose happens to stand or look.
    fn detect_skin_to_scene(&self) -> Quat {
        use HumanoidBone::{Head, Hips, UpperLegL, UpperLegR};
        let rest = |bone| self.rest_position(bone);
        let (Some(frame), Some(head), Some(hips), Some(leg_l), Some(leg_r)) = (
            self.frame(),
            rest(Head),
            rest(Hips),
            rest(UpperLegL),
            rest(UpperLegR),
        ) else {
            return Quat::IDENTITY;
        };
        // Up is the world axis both the torso and the legs lean towards: a
        // rest pose bent at the waist or crouched is not a lying model.
        let legs: Vec3 = [HumanoidBone::FootL, HumanoidBone::FootR]
            .into_iter()
            .filter_map(|foot| (hips - rest(foot)?).try_normalize())
            .sum();
        let lean = (head - hips).normalize_or_zero() + legs.normalize_or_zero();
        if lean.length_squared() < 1e-6 {
            return Quat::IDENTITY;
        }
        let up = dominant_axis(lean);
        let tilt = Quat::from_rotation_arc((frame * Vec3::Y).normalize(), up);
        let left = if self.sides_swapped {
            leg_r - leg_l
        } else {
            leg_l - leg_r
        };
        let planar = |v: Vec3| (v - up * up.dot(v)).try_normalize();
        let (Some(skin_left), Some(rest_left)) = (planar(tilt * (frame * Vec3::X)), planar(left))
        else {
            return tilt;
        };
        let yaw = skin_left
            .cross(rest_left)
            .dot(up)
            .atan2(skin_left.dot(rest_left));
        if yaw.abs() <= 70.0_f32.to_radians() {
            return tilt;
        }
        let quarter = std::f32::consts::FRAC_PI_2;
        Quat::from_axis_angle(up, (yaw / quarter).round() * quarter) * tilt
    }

    /// Toes pointing against `left x up` mean the side names are mirrored.
    fn detect_swapped_sides(&self) -> bool {
        use HumanoidBone::{FootL, FootR, ToesL, ToesR};
        let (Some(up), Some(left)) = (self.skin_up(), self.named_left()) else {
            return false;
        };
        let toes: Vec3 = [(ToesL, FootL), (ToesR, FootR)]
            .into_iter()
            .filter_map(|(toe, foot)| Some(self.skin_position(toe)? - self.skin_position(foot)?))
            .sum();
        let toes = toes - up * up.dot(toes);
        toes.normalize_or_zero()
            .dot(left.cross(up).normalize_or_zero())
            < -0.3
    }

    fn skin_position(&self, bone: HumanoidBone) -> Option<Vec3> {
        self.skin_pos.get(self.map.get(bone)?).copied()
    }

    fn rest_position(&self, bone: HumanoidBone) -> Option<Vec3> {
        self.rest
            .get(self.map.get(bone)?)
            .map(|m| bind_global_position(*m))
    }

    fn skin_up(&self) -> Option<Vec3> {
        let v = self.skin_position(HumanoidBone::Head)? - self.skin_position(HumanoidBone::Hips)?;
        v.try_normalize()
    }

    fn named_left(&self) -> Option<Vec3> {
        use HumanoidBone::{UpperArmL, UpperArmR, UpperLegL, UpperLegR};
        [(UpperLegL, UpperLegR), (UpperArmL, UpperArmR)]
            .into_iter()
            .find_map(|(l, r)| (self.skin_position(l)? - self.skin_position(r)?).try_normalize())
    }

    /// Anatomical frame (left, up, forward) of the skin bind. Axes close to a
    /// cardinal one snap to it: a slightly hunched spine or a staggered
    /// stance is not a different orientation of the model.
    pub(super) fn frame(&self) -> Option<Quat> {
        let up = snap_to_axis(self.skin_up()?);
        let mut left = self.named_left()?;
        if self.sides_swapped {
            left = -left;
        }
        let left = snap_to_axis((left - up * up.dot(left)).try_normalize()?);
        let left = (left - up * up.dot(left)).try_normalize()?;
        Some(Quat::from_mat3(&Mat3::from_cols(left, up, left.cross(up))).normalize())
    }

    pub(super) fn skin_to_scene(&self) -> Quat {
        self.skin_to_scene
    }

    pub(super) fn skin_rotation(&self, joint: usize) -> Quat {
        self.skin_rot.get(joint).copied().unwrap_or(Quat::IDENTITY)
    }

    /// Direction of `from -> to` with the rig posed in its skin bind.
    fn skin_direction(&self, from: HumanoidBone, to: HumanoidBone) -> Option<Vec3> {
        let joint = self.map.get(from)?;
        let offset = self.rest_position(to)? - self.rest_position(from)?;
        let rest_rot = bind_global_rotation(*self.rest.get(joint)?);
        (self.skin_rotation(joint) * (rest_rot.inverse() * offset)).try_normalize()
    }

    fn length(&self, from: HumanoidBone, to: HumanoidBone) -> Option<f32> {
        Some((self.rest_position(to)? - self.rest_position(from)?).length())
    }

    /// Mean hip-to-ankle length, a pose independent size of the character.
    pub(super) fn leg_length(&self) -> Option<f32> {
        use HumanoidBone::{FootL, FootR, LowerLegL, LowerLegR, UpperLegL, UpperLegR};
        let legs: Vec<f32> = [(UpperLegL, LowerLegL, FootL), (UpperLegR, LowerLegR, FootR)]
            .into_iter()
            .filter_map(|(hip, knee, foot)| {
                Some(self.length(hip, knee)? + self.length(knee, foot)?)
            })
            .filter(|length| *length > 1e-6)
            .collect();
        (!legs.is_empty()).then(|| legs.iter().sum::<f32>() / legs.len() as f32)
    }

    /// World up of the character in animation space.
    pub(super) fn scene_up(&self) -> Vec3 {
        self.frame()
            .map_or(Vec3::Y, |frame| self.skin_to_scene * (frame * Vec3::Y))
    }

    /// Hips height (along [`Self::scene_up`]) of the character standing as
    /// modelled. The floor is the modelled one; the rest pose's lowest foot
    /// only stands in when the model is not authored around its origin.
    pub(super) fn standing_hips_height(&self) -> Option<f32> {
        use HumanoidBone::{FootL, FootR, Hips};
        let up = self.scene_up();
        let rest_feet = [FootL, FootR]
            .into_iter()
            .filter_map(|b| self.rest_position(b))
            .map(|p| p.dot(up))
            .reduce(f32::min)?;
        let skin_up = self.frame()? * Vec3::Y;
        let skin_hips = self.skin_position(Hips)?.dot(skin_up);
        let skin_feet = [FootL, FootR]
            .into_iter()
            .filter_map(|b| self.skin_position(b))
            .map(|p| p.dot(skin_up))
            .reduce(f32::min)?;
        let skin_leg: f32 = {
            use HumanoidBone::{LowerLegL, UpperLegL};
            let thigh = self.skin_position(LowerLegL)? - self.skin_position(UpperLegL)?;
            let shin = self.skin_position(FootL)? - self.skin_position(LowerLegL)?;
            thigh.length() + shin.length()
        };
        // The skin bind may be in other units than the nodes (cm vs m).
        let leg = self.leg_length()?;
        let unit = leg / skin_leg.max(1e-6);
        let modelled_feet = skin_feet * unit;
        let floor = if (modelled_feet - rest_feet).abs() < 0.2 * leg {
            modelled_feet
        } else {
            rest_feet
        };
        Some(floor + (skin_hips - skin_feet) * unit)
    }
}

/// Skin bind globals, or `None` when the inverse bind matrices are missing or
/// placeholders (they must reproduce the proportions of the skeleton).
fn skin_bind_globals(asset: &ModelAsset, map: &HumanoidMap, rest: &[Mat4]) -> Option<Vec<Mat4>> {
    let fbx = asset.joint_gltf_nodes.is_empty();
    // FBX bakes `geometry_to_world` into the vertices and its inverse bind
    // matrices start from geometry space.
    let mesh_world = match asset.parts.first() {
        Some(part) if fbx => part.mesh_bind_world,
        _ => Mat4::IDENTITY,
    };
    let skin: Vec<Mat4> = rest
        .iter()
        .enumerate()
        .map(|(joint, rest)| {
            asset
                .inverse_bind
                .get(joint)
                .and_then(model_asset::mat4_from_ibm_inverse)
                .map_or(*rest, |global| mesh_world * global)
        })
        .collect();
    let torso_over_thigh = |globals: &[Mat4]| -> Option<f32> {
        let at = |bone| {
            globals
                .get(map.get(bone)?)
                .map(|m| bind_global_position(*m))
        };
        let torso = (at(HumanoidBone::Head)? - at(HumanoidBone::Hips)?).length();
        let thigh = (at(HumanoidBone::LowerLegL)? - at(HumanoidBone::UpperLegL)?).length();
        (torso > 1e-6 && thigh > 1e-6).then(|| torso / thigh)
    };
    let ratio = torso_over_thigh(&skin)? / torso_over_thigh(rest)?;
    (0.6..=1.6).contains(&ratio).then_some(skin)
}

fn dominant_axis(v: Vec3) -> Vec3 {
    let a = v.abs();
    if a.y >= a.x && a.y >= a.z {
        Vec3::Y * v.y.signum()
    } else if a.x >= a.z {
        Vec3::X * v.x.signum()
    } else {
        Vec3::Z * v.z.signum()
    }
}

fn snap_to_axis(v: Vec3) -> Vec3 {
    [Vec3::X, Vec3::Y, Vec3::Z]
        .into_iter()
        .flat_map(|axis| [axis, -axis])
        .find(|axis| axis.dot(v) > 25.0_f32.to_radians().cos())
        .unwrap_or(v)
}

/// Bone whose direction `bone` must reproduce. Torso, clavicles and feet keep
/// their own modelled direction: there it is anatomy, not pose.
fn aim_child(bone: HumanoidBone) -> Option<HumanoidBone> {
    use HumanoidBone::*;
    Some(match bone {
        UpperArmL => LowerArmL,
        UpperArmR => LowerArmR,
        LowerArmL => HandL,
        LowerArmR => HandR,
        HandL => Middle1L,
        HandR => Middle1R,
        UpperLegL => LowerLegL,
        UpperLegR => LowerLegR,
        LowerLegL => FootL,
        LowerLegR => FootR,
        Thumb1L => Thumb2L,
        Thumb2L => Thumb3L,
        Index1L => Index2L,
        Index2L => Index3L,
        Middle1L => Middle2L,
        Middle2L => Middle3L,
        Ring1L => Ring2L,
        Ring2L => Ring3L,
        Pinky1L => Pinky2L,
        Pinky2L => Pinky3L,
        Thumb1R => Thumb2R,
        Thumb2R => Thumb3R,
        Index1R => Index2R,
        Index2R => Index3R,
        Middle1R => Middle2R,
        Middle2R => Middle3R,
        Ring1R => Ring2R,
        Ring2R => Ring3R,
        Pinky1R => Pinky2R,
        Pinky2R => Pinky3R,
        _ => return None,
    })
}

/// Bone whose correction a bone without an aim child of its own carries on.
fn aim_parent(bone: HumanoidBone) -> Option<HumanoidBone> {
    use HumanoidBone::*;
    Some(match bone {
        HandL => LowerArmL,
        HandR => LowerArmR,
        Thumb1L | Index1L | Middle1L | Ring1L | Pinky1L => HandL,
        Thumb1R | Index1R | Middle1R | Ring1R | Pinky1R => HandR,
        Thumb2L => Thumb1L,
        Thumb3L => Thumb2L,
        Index2L => Index1L,
        Index3L => Index2L,
        Middle2L => Middle1L,
        Middle3L => Middle2L,
        Ring2L => Ring1L,
        Ring3L => Ring2L,
        Pinky2L => Pinky1L,
        Pinky3L => Pinky2L,
        Thumb2R => Thumb1R,
        Thumb3R => Thumb2R,
        Index2R => Index1R,
        Index3R => Index2R,
        Middle2R => Middle1R,
        Middle3R => Middle2R,
        Ring2R => Ring1R,
        Ring3R => Ring2R,
        Pinky2R => Pinky1R,
        Pinky3R => Pinky2R,
        _ => return None,
    })
}

/// Rotation, in target skin space, that brings the target's `bone` onto the
/// direction the source bone has in its own skin bind (A-pose vs T-pose).
pub(super) fn aim_correction(
    source: &RigReference,
    target: &RigReference,
    skin_alignment: Quat,
    mirrored: bool,
    bone: HumanoidBone,
) -> Quat {
    let side = |b| {
        if mirrored { mirror_humanoid_bone(b) } else { b }
    };
    let mut current = bone;
    loop {
        if let Some(child) = aim_child(current)
            && let Some(from) = target.skin_direction(current, child)
            && let Some(to) = source.skin_direction(side(current), side(child))
        {
            return Quat::from_rotation_arc(from, (skin_alignment * to).normalize());
        }
        match aim_parent(current) {
            Some(parent) => current = parent,
            None => return Quat::IDENTITY,
        }
    }
}
