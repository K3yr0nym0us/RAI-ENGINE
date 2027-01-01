//! Canonical humanoid bone set and joint-name recognition for retargeting.
//!
//! The canonical set is 52 bones: the 21 core body bones (`Hips`, the spine
//! chain `Spine`/`Spine1`/`Chest`, `Neck`, `Head`, shoulders, arms, hands,
//! legs, feet, toes) plus the 30 optional finger bones (5 fingers × 3
//! phalanges × 2 hands) and `Spine1`. Extra finger/twist/IK helper bones
//! (`twist`, etc.) are rejected so they never steal canonical slots.
//! Fingers and `Spine1` are optional: `REQUIRED_FOR_RETARGET` only demands
//! the core locomotion and arm bones, and narrowed rigs without `Spine`,
//! `Foot*` or fingers still retarget (missing optional bones stay in the
//! target bind pose).

use super::ModelAsset;

/// One bone of the canonical humanoid rig used for retargeting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HumanoidBone {
    Hips,
    Spine,
    Spine1,
    Chest,
    Neck,
    Head,
    ShoulderL,
    ShoulderR,
    UpperArmL,
    UpperArmR,
    LowerArmL,
    LowerArmR,
    HandL,
    HandR,
    UpperLegL,
    UpperLegR,
    LowerLegL,
    LowerLegR,
    FootL,
    FootR,
    ToesL,
    ToesR,
    Thumb1L,
    Thumb2L,
    Thumb3L,
    Index1L,
    Index2L,
    Index3L,
    Middle1L,
    Middle2L,
    Middle3L,
    Ring1L,
    Ring2L,
    Ring3L,
    Pinky1L,
    Pinky2L,
    Pinky3L,
    Thumb1R,
    Thumb2R,
    Thumb3R,
    Index1R,
    Index2R,
    Index3R,
    Middle1R,
    Middle2R,
    Middle3R,
    Ring1R,
    Ring2R,
    Ring3R,
    Pinky1R,
    Pinky2R,
    Pinky3R,
}

impl HumanoidBone {
    /// Number of bones in the canonical set.
    pub const COUNT: usize = 52;

    /// All canonical bones, in index order.
    pub const ALL: [HumanoidBone; Self::COUNT] = [
        HumanoidBone::Hips,
        HumanoidBone::Spine,
        HumanoidBone::Spine1,
        HumanoidBone::Chest,
        HumanoidBone::Neck,
        HumanoidBone::Head,
        HumanoidBone::ShoulderL,
        HumanoidBone::ShoulderR,
        HumanoidBone::UpperArmL,
        HumanoidBone::UpperArmR,
        HumanoidBone::LowerArmL,
        HumanoidBone::LowerArmR,
        HumanoidBone::HandL,
        HumanoidBone::HandR,
        HumanoidBone::UpperLegL,
        HumanoidBone::UpperLegR,
        HumanoidBone::LowerLegL,
        HumanoidBone::LowerLegR,
        HumanoidBone::FootL,
        HumanoidBone::FootR,
        HumanoidBone::ToesL,
        HumanoidBone::ToesR,
        HumanoidBone::Thumb1L,
        HumanoidBone::Thumb2L,
        HumanoidBone::Thumb3L,
        HumanoidBone::Index1L,
        HumanoidBone::Index2L,
        HumanoidBone::Index3L,
        HumanoidBone::Middle1L,
        HumanoidBone::Middle2L,
        HumanoidBone::Middle3L,
        HumanoidBone::Ring1L,
        HumanoidBone::Ring2L,
        HumanoidBone::Ring3L,
        HumanoidBone::Pinky1L,
        HumanoidBone::Pinky2L,
        HumanoidBone::Pinky3L,
        HumanoidBone::Thumb1R,
        HumanoidBone::Thumb2R,
        HumanoidBone::Thumb3R,
        HumanoidBone::Index1R,
        HumanoidBone::Index2R,
        HumanoidBone::Index3R,
        HumanoidBone::Middle1R,
        HumanoidBone::Middle2R,
        HumanoidBone::Middle3R,
        HumanoidBone::Ring1R,
        HumanoidBone::Ring2R,
        HumanoidBone::Ring3R,
        HumanoidBone::Pinky1R,
        HumanoidBone::Pinky2R,
        HumanoidBone::Pinky3R,
    ];

    /// Bones that must be resolved on both rigs before a retarget may run.
    /// `Spine` (covered by `Chest` when absent), `Spine1`, `Chest`, `Neck`,
    /// `Shoulder*`, `Hand*`, `Foot*`, `Toes*` and every finger are optional:
    /// when absent on either side they simply stay in the target bind pose.
    pub const REQUIRED_FOR_RETARGET: [HumanoidBone; 10] = [
        HumanoidBone::Hips,
        HumanoidBone::Head,
        HumanoidBone::UpperArmL,
        HumanoidBone::UpperArmR,
        HumanoidBone::LowerArmL,
        HumanoidBone::LowerArmR,
        HumanoidBone::UpperLegL,
        HumanoidBone::UpperLegR,
        HumanoidBone::LowerLegL,
        HumanoidBone::LowerLegR,
    ];

    /// Stable index of this bone inside [`HumanoidMap::joints`].
    pub fn index(self) -> usize {
        self as usize
    }

    /// Human-readable canonical name (diagnostics only; joint recognition
    /// uses the alias table, not this string).
    pub fn as_str(self) -> &'static str {
        match self {
            HumanoidBone::Hips => "Hips",
            HumanoidBone::Spine => "Spine",
            HumanoidBone::Spine1 => "Spine1",
            HumanoidBone::Chest => "Chest",
            HumanoidBone::Neck => "Neck",
            HumanoidBone::Head => "Head",
            HumanoidBone::ShoulderL => "ShoulderL",
            HumanoidBone::ShoulderR => "ShoulderR",
            HumanoidBone::UpperArmL => "UpperArmL",
            HumanoidBone::UpperArmR => "UpperArmR",
            HumanoidBone::LowerArmL => "LowerArmL",
            HumanoidBone::LowerArmR => "LowerArmR",
            HumanoidBone::HandL => "HandL",
            HumanoidBone::HandR => "HandR",
            HumanoidBone::UpperLegL => "UpperLegL",
            HumanoidBone::UpperLegR => "UpperLegR",
            HumanoidBone::LowerLegL => "LowerLegL",
            HumanoidBone::LowerLegR => "LowerLegR",
            HumanoidBone::FootL => "FootL",
            HumanoidBone::FootR => "FootR",
            HumanoidBone::ToesL => "ToesL",
            HumanoidBone::ToesR => "ToesR",
            HumanoidBone::Thumb1L => "Thumb1L",
            HumanoidBone::Thumb2L => "Thumb2L",
            HumanoidBone::Thumb3L => "Thumb3L",
            HumanoidBone::Index1L => "Index1L",
            HumanoidBone::Index2L => "Index2L",
            HumanoidBone::Index3L => "Index3L",
            HumanoidBone::Middle1L => "Middle1L",
            HumanoidBone::Middle2L => "Middle2L",
            HumanoidBone::Middle3L => "Middle3L",
            HumanoidBone::Ring1L => "Ring1L",
            HumanoidBone::Ring2L => "Ring2L",
            HumanoidBone::Ring3L => "Ring3L",
            HumanoidBone::Pinky1L => "Pinky1L",
            HumanoidBone::Pinky2L => "Pinky2L",
            HumanoidBone::Pinky3L => "Pinky3L",
            HumanoidBone::Thumb1R => "Thumb1R",
            HumanoidBone::Thumb2R => "Thumb2R",
            HumanoidBone::Thumb3R => "Thumb3R",
            HumanoidBone::Index1R => "Index1R",
            HumanoidBone::Index2R => "Index2R",
            HumanoidBone::Index3R => "Index3R",
            HumanoidBone::Middle1R => "Middle1R",
            HumanoidBone::Middle2R => "Middle2R",
            HumanoidBone::Middle3R => "Middle3R",
            HumanoidBone::Ring1R => "Ring1R",
            HumanoidBone::Ring2R => "Ring2R",
            HumanoidBone::Ring3R => "Ring3R",
            HumanoidBone::Pinky1R => "Pinky1R",
            HumanoidBone::Pinky2R => "Pinky2R",
            HumanoidBone::Pinky3R => "Pinky3R",
        }
    }
}

/// Resolved joint index per canonical bone (`None` when the rig has no
/// recognizable joint for that bone). The first joint in input order wins
/// a slot, which is what makes numbered spine duplicates (`Spine.001`,
/// `Spine1`, ...) harmless.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HumanoidMap {
    pub joints: [Option<usize>; HumanoidBone::COUNT],
}

impl Default for HumanoidMap {
    fn default() -> Self {
        Self {
            joints: [None; HumanoidBone::COUNT],
        }
    }
}

impl HumanoidMap {
    /// Joint index resolved for `bone`, if any.
    pub fn get(&self, bone: HumanoidBone) -> Option<usize> {
        self.joints[bone.index()]
    }

    /// Number of canonical bones resolved.
    pub fn resolved_count(&self) -> usize {
        self.joints.iter().filter(|j| j.is_some()).count()
    }

    /// Canonical bones resolved on this rig.
    pub fn resolved_bones(&self) -> Vec<HumanoidBone> {
        HumanoidBone::ALL
            .iter()
            .copied()
            .filter(|bone| self.get(*bone).is_some())
            .collect()
    }

    /// Canonical bones missing on this rig.
    pub fn missing_bones(&self) -> Vec<HumanoidBone> {
        HumanoidBone::ALL
            .iter()
            .copied()
            .filter(|bone| self.get(*bone).is_none())
            .collect()
    }

    /// Required bones missing on this rig (empty when retargetable).
    pub fn missing_required(&self) -> Vec<HumanoidBone> {
        HumanoidBone::REQUIRED_FOR_RETARGET
            .iter()
            .copied()
            .filter(|bone| self.get(*bone).is_none())
            .collect()
    }

    /// True when every bone in [`HumanoidBone::REQUIRED_FOR_RETARGET`] is
    /// resolved, i.e. this rig may take part in a retarget.
    pub fn is_retargetable(&self) -> bool {
        self.missing_required().is_empty()
    }

    /// Resolve from the joint names of a rig, in joint order.
    pub fn resolve_joint_names<N: AsRef<str>>(joint_names: &[N]) -> Self {
        let mut map = HumanoidMap::default();
        for (index, name) in joint_names.iter().enumerate() {
            if let Some(bone) = classify_joint_name(name.as_ref()) {
                let slot = &mut map.joints[bone.index()];
                if slot.is_none() {
                    *slot = Some(index);
                }
            }
        }
        map
    }

    /// Resolve from a loaded model asset's joint names and hierarchy.
    pub fn resolve_asset(asset: &ModelAsset) -> Self {
        let mut map = Self::resolve_joint_names(&asset.joint_names);
        map.raise_hips_to_body_root(asset);
        map
    }

    /// Hips must carry both the legs and the torso. Rigs with a `Hip` root
    /// and a `Pelvis` child that only holds the legs (Character Creator)
    /// would otherwise leave the spine behind when the Hips move.
    fn raise_hips_to_body_root(&mut self, asset: &ModelAsset) {
        let (Some(hips), Some(head), Some(left), Some(right)) = (
            self.get(HumanoidBone::Hips),
            self.get(HumanoidBone::Head),
            self.get(HumanoidBone::UpperLegL),
            self.get(HumanoidBone::UpperLegR),
        ) else {
            return;
        };
        let head_chain = joint_ancestors(asset, head);
        if head_chain.is_empty() || head_chain.contains(&hips) {
            return;
        }
        let right_chain = joint_ancestors(asset, right);
        let body_root = joint_ancestors(asset, left)
            .into_iter()
            .find(|joint| right_chain.contains(joint) && head_chain.contains(joint));
        // Only a joint that is itself a hips candidate, never an armature.
        if let Some(joint) = body_root
            && asset
                .joint_names
                .get(joint)
                .and_then(|name| classify_joint_name(name))
                == Some(HumanoidBone::Hips)
        {
            self.joints[HumanoidBone::Hips.index()] = Some(joint);
        }
    }
}

/// Joints above `joint`, nearest first, following the glTF node chain when the
/// asset has one.
pub(crate) fn joint_ancestors(asset: &ModelAsset, joint: usize) -> Vec<usize> {
    let mut out = Vec::new();
    if let Some(&start) = asset.joint_gltf_nodes.get(joint) {
        let mut node = start;
        for _ in 0..512 {
            let Some(&parent) = asset.gltf_scene_parents.get(&node) else {
                break;
            };
            node = parent;
            if let Some(ancestor) = asset.joint_gltf_nodes.iter().position(|&n| n == node) {
                out.push(ancestor);
            }
        }
        return out;
    }
    let mut current = joint;
    for _ in 0..asset.joint_parents.len() {
        let Some(parent) = asset.joint_parents.get(current).copied().flatten() else {
            break;
        };
        out.push(parent);
        current = parent;
    }
    out
}
/// Lowercase ASCII alphanumerics only: `mixamorig:LeftArm` ->
/// `mixamorigleftarm`, `DEF-upper_arm.L` -> `defupperarml`,
/// `J_Bip_C_Hips` -> `jbipchips`, `spine_01` -> `spine01`.
fn normalize_joint_name(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Common rig prefixes (already normalized) stripped repeatedly, so
/// `Armature:mixamorig:Hips`, `Bip01 Pelvis` and `DEF-thigh.L` all reduce
/// to the core. Leading digits after a prefix (`mixamorig1:Hips`,
/// `Bip01 L UpperArm` -> `bip` + `01`) are stripped with it.
const JOINT_PREFIXES: &[&str] = &[
    "mixamorig",
    "mixamo",
    "jbipc",
    "jbip",
    "bip",
    "armature",
    "def",
    "j",
];

/// Common rig suffix words stripped (after trailing digits) as a last
/// resort, e.g. `HipsJoint` -> `hips`, `upperarml001` -> `upperarml`.
const JOINT_SUFFIXES: &[&str] = &["joint", "jnt", "bone", "node", "piv"];

/// Substrings that mark a helper joint outside the canonical set. Twist
/// bones must never claim `UpperArm`/`LowerArm`/`UpperLeg` slots; fingers
/// are now canonical and matched explicitly by the alias table.
const EXCLUDED_MARKERS: &[&str] = &["twist"];

/// Finger aliases for one side (`L`/`R`) over normalized names. Supports
/// Mixamo (`lefthandthumb1`), Unreal (`thumb01l`), Rigify/Vision (`thumb01l`,
/// `findex01l`, `thumb1l`), VRM (`lthumb1`), and `HandIndex1L` variants.
fn lookup_finger_alias(normalized: &str, side: char) -> Option<HumanoidBone> {
    if side == 'l' {
        Some(match normalized {
            "lefthandthumb1" | "lthumb1" | "thumb1l" | "thumb01l" | "handthumb1l" => {
                HumanoidBone::Thumb1L
            }
            "lefthandthumb2" | "lthumb2" | "thumb2l" | "thumb02l" | "handthumb2l" => {
                HumanoidBone::Thumb2L
            }
            "lefthandthumb3" | "lthumb3" | "thumb3l" | "thumb03l" | "handthumb3l" => {
                HumanoidBone::Thumb3L
            }
            "lefthandindex1" | "lindex1" | "index1l" | "index01l" | "findex01l" | "handindex1l" => {
                HumanoidBone::Index1L
            }
            "lefthandindex2" | "lindex2" | "index2l" | "index02l" | "findex02l" | "handindex2l" => {
                HumanoidBone::Index2L
            }
            "lefthandindex3" | "lindex3" | "index3l" | "index03l" | "findex03l" | "handindex3l" => {
                HumanoidBone::Index3L
            }
            "lefthandmiddle1" | "lmiddle1" | "middle1l" | "middle01l" | "fmiddle01l"
            | "handmiddle1l" => HumanoidBone::Middle1L,
            "lefthandmiddle2" | "lmiddle2" | "middle2l" | "middle02l" | "fmiddle02l"
            | "handmiddle2l" => HumanoidBone::Middle2L,
            "lefthandmiddle3" | "lmiddle3" | "middle3l" | "middle03l" | "fmiddle03l"
            | "handmiddle3l" => HumanoidBone::Middle3L,
            "lefthandring1" | "lring1" | "ring1l" | "ring01l" | "fring01l" | "handring1l" => {
                HumanoidBone::Ring1L
            }
            "lefthandring2" | "lring2" | "ring2l" | "ring02l" | "fring02l" | "handring2l" => {
                HumanoidBone::Ring2L
            }
            "lefthandring3" | "lring3" | "ring3l" | "ring03l" | "fring03l" | "handring3l" => {
                HumanoidBone::Ring3L
            }
            "lefthandpinky1" | "lpinky1" | "pinky1l" | "pinky01l" | "fpinky01l" | "handpinky1l" => {
                HumanoidBone::Pinky1L
            }
            "lefthandpinky2" | "lpinky2" | "pinky2l" | "pinky02l" | "fpinky02l" | "handpinky2l" => {
                HumanoidBone::Pinky2L
            }
            "lefthandpinky3" | "lpinky3" | "pinky3l" | "pinky03l" | "fpinky03l" | "handpinky3l" => {
                HumanoidBone::Pinky3L
            }
            _ => return None,
        })
    } else {
        Some(match normalized {
            "righthandthumb1" | "rthumb1" | "thumb1r" | "thumb01r" | "handthumb1r" => {
                HumanoidBone::Thumb1R
            }
            "righthandthumb2" | "rthumb2" | "thumb2r" | "thumb02r" | "handthumb2r" => {
                HumanoidBone::Thumb2R
            }
            "righthandthumb3" | "rthumb3" | "thumb3r" | "thumb03r" | "handthumb3r" => {
                HumanoidBone::Thumb3R
            }
            "righthandindex1" | "rindex1" | "index1r" | "index01r" | "findex01r"
            | "handindex1r" => HumanoidBone::Index1R,
            "righthandindex2" | "rindex2" | "index2r" | "index02r" | "findex02r"
            | "handindex2r" => HumanoidBone::Index2R,
            "righthandindex3" | "rindex3" | "index3r" | "index03r" | "findex03r"
            | "handindex3r" => HumanoidBone::Index3R,
            "righthandmiddle1" | "rmiddle1" | "middle1r" | "middle01r" | "fmiddle01r"
            | "handmiddle1r" => HumanoidBone::Middle1R,
            "righthandmiddle2" | "rmiddle2" | "middle2r" | "middle02r" | "fmiddle02r"
            | "handmiddle2r" => HumanoidBone::Middle2R,
            "righthandmiddle3" | "rmiddle3" | "middle3r" | "middle03r" | "fmiddle03r"
            | "handmiddle3r" => HumanoidBone::Middle3R,
            "righthandring1" | "rring1" | "ring1r" | "ring01r" | "fring01r" | "handring1r" => {
                HumanoidBone::Ring1R
            }
            "righthandring2" | "rring2" | "ring2r" | "ring02r" | "fring02r" | "handring2r" => {
                HumanoidBone::Ring2R
            }
            "righthandring3" | "rring3" | "ring3r" | "ring03r" | "fring03r" | "handring3r" => {
                HumanoidBone::Ring3R
            }
            "righthandpinky1" | "rpinky1" | "pinky1r" | "pinky01r" | "fpinky01r"
            | "handpinky1r" => HumanoidBone::Pinky1R,
            "righthandpinky2" | "rpinky2" | "pinky2r" | "pinky02r" | "fpinky02r"
            | "handpinky2r" => HumanoidBone::Pinky2R,
            "righthandpinky3" | "rpinky3" | "pinky3r" | "pinky03r" | "fpinky03r"
            | "handpinky3r" => HumanoidBone::Pinky3R,
            _ => return None,
        })
    }
}

/// Alias table over normalized names (`LeftUpperArm` -> `leftupperarm`,
/// `L_UpperArm` -> `lupperarm`, `upperarm_l` -> `upperarml`, ...).
/// Recognized families: Mixamo (`LeftArm` = upper arm, `LeftForeArm`,
/// `LeftUpLeg`, `LeftLeg` = lower leg, `LeftToeBase`, `Spine1`/`Spine2`),
/// Blender Rigify deform bones (`DEF-forearm.L`, `DEF-shin.L`,
/// `DEF-toe.L`, `DEF-clavicle.L`, `DEF-spine.001` = Spine1,
/// `DEF-spine.003` = chest, fingers `DEF-f_index.01.L`), VRM
/// (`J_Bip_L_UpperArm`, `J_Bip_L_Toes`, `J_Bip_L_Thumb1`), Unreal
/// Mannequin (`pelvis`, `spine_01`/`spine_02`/`spine_03`, `clavicle_l`,
/// `calf_l`, `ball_l`, fingers `thumb_01_l`), Unity-style humanoid names
/// (`LeftUpperArm`, `LeftToes`, `UpperChest`) and 3ds Max Biped
/// (`Bip01 Pelvis`, `Bip01 L UpperArm`).
fn lookup_alias(normalized: &str) -> Option<HumanoidBone> {
    if let Some(bone) =
        lookup_finger_alias(normalized, 'l').or_else(|| lookup_finger_alias(normalized, 'r'))
    {
        return Some(bone);
    }
    Some(match normalized {
        "hips" | "pelvis" | "hip" => HumanoidBone::Hips,
        "spine" | "spine01" => HumanoidBone::Spine,
        "spine1" | "spine02" | "spine001" | "spine002" => HumanoidBone::Spine1,
        "chest" | "upperchest" | "thorax" | "spine2" | "spine3" | "spine03" | "spine003" => {
            HumanoidBone::Chest
        }
        "neck" | "neck1" | "neck01" | "neck001" => HumanoidBone::Neck,
        "head" | "head1" | "head01" | "head001" => HumanoidBone::Head,
        "shoulderl" | "leftshoulder" | "lshoulder" | "claviclel" | "leftclavicle" | "lclavicle" => {
            HumanoidBone::ShoulderL
        }
        "shoulderr" | "rightshoulder" | "rshoulder" | "clavicler" | "rightclavicle"
        | "rclavicle" => HumanoidBone::ShoulderR,
        "upperarml" | "leftupperarm" | "lupperarm" | "leftarm" | "larm" | "armleft" => {
            HumanoidBone::UpperArmL
        }
        "upperarmr" | "rightupperarm" | "rupperarm" | "rightarm" | "rarm" | "armright" => {
            HumanoidBone::UpperArmR
        }
        "lowerarml" | "leftlowerarm" | "llowerarm" | "forearml" | "leftforearm" | "lforearm"
        | "elbowl" | "leftelbow" => HumanoidBone::LowerArmL,
        "lowerarmr" | "rightlowerarm" | "rlowerarm" | "forearmr" | "rightforearm" | "rforearm"
        | "elbowr" | "rightelbow" => HumanoidBone::LowerArmR,
        "handl" | "lefthand" | "lhand" | "wristl" | "leftwrist" | "lwrist" => HumanoidBone::HandL,
        "handr" | "righthand" | "rhand" | "wristr" | "rightwrist" | "rwrist" => HumanoidBone::HandR,
        "upperlegl" | "leftupperleg" | "lupperleg" | "thighl" | "leftthigh" | "lthigh"
        | "uplegl" | "leftupleg" | "lupleg" => HumanoidBone::UpperLegL,
        "upperlegr" | "rightupperleg" | "rupperleg" | "thighr" | "rightthigh" | "rthigh"
        | "uplegr" | "rightupleg" | "rupleg" => HumanoidBone::UpperLegR,
        "lowerlegl" | "leftlowerleg" | "llowerleg" | "shinl" | "leftshin" | "lshin" | "calfl"
        | "leftcalf" | "lcalf" | "legl" | "leftleg" | "lleg" => HumanoidBone::LowerLegL,
        "lowerlegr" | "rightlowerleg" | "rlowerleg" | "shinr" | "rightshin" | "rshin" | "calfr"
        | "rightcalf" | "rcalf" | "legr" | "rightleg" | "rleg" => HumanoidBone::LowerLegR,
        "footl" | "leftfoot" | "lfoot" | "anklel" | "leftankle" | "lankle" => HumanoidBone::FootL,
        "footr" | "rightfoot" | "rfoot" | "ankler" | "rightankle" | "rankle" => HumanoidBone::FootR,
        "toesl" | "lefttoes" | "ltoes" | "toel" | "lefttoe" | "ltoe" | "toebasel"
        | "lefttoebase" | "ltoebase" | "balll" | "leftball" | "lball" => HumanoidBone::ToesL,
        "toesr" | "righttoes" | "rtoes" | "toer" | "righttoe" | "rtoe" | "toebaser"
        | "righttoebase" | "rtoebase" | "ballr" | "rightball" | "rball" => HumanoidBone::ToesR,
        _ => return None,
    })
}

/// Classify one raw joint name into the canonical set.
///
/// Matching runs in stages, most specific first: exact alias on the fully
/// normalized name, then after stripping common rig prefixes (and any
/// leading index digits the prefix carried, e.g. `mixamorig1`, `Bip01`),
/// then after additionally stripping trailing digits and suffix words.
/// Later stages only run when earlier ones missed, so numbered spine names
/// keep their meaning (`spine2`/`spine03` = chest) instead of being
/// digit-stripped down to `spine`.
pub fn classify_joint_name(name: &str) -> Option<HumanoidBone> {
    let normalized = normalize_joint_name(name);
    if normalized.is_empty()
        || EXCLUDED_MARKERS
            .iter()
            .any(|marker| normalized.contains(marker))
    {
        return None;
    }
    if let Some(bone) = lookup_alias(&normalized) {
        return Some(bone);
    }

    let mut stripped = normalized.as_str();
    let mut stripped_mixamo = false;
    while let Some(prefix) = JOINT_PREFIXES.iter().find(|prefix| {
        stripped
            .strip_prefix(**prefix)
            .is_some_and(|rest| !rest.is_empty())
    }) {
        if *prefix == "mixamorig" || *prefix == "mixamo" {
            stripped_mixamo = true;
        }
        stripped = stripped
            .strip_prefix(*prefix)
            .expect("prefix checked above");
        stripped = stripped.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    if stripped.len() != normalized.len() {
        // Sketchfab glTF exports append numeric node suffixes to Mixamo names
        // (`mixamorig:Spine_02`, `mixamorig:Spine1_03`): with a Mixamo
        // prefix, `spine02` is the exported suffix of the lower `Spine`, not
        // Unreal's `spine_02` (Spine1).
        let alias_target = if stripped_mixamo && stripped == "spine02" {
            Some(HumanoidBone::Spine)
        } else {
            lookup_alias(stripped)
        };
        if let Some(bone) = alias_target {
            return Some(bone);
        }
    }

    let mut core = stripped;
    loop {
        let mut changed = false;
        // Trim trailing export/duplicate digits one at a time so numbered
        // suffixes keep their base meaning: `mixamorig:Spine2_04` ->
        // `spine204` -> `spine2` = Chest (bulk digit trimming collapsed it
        // to `spine`, dropping the upper-chest bone of Sketchfab glTF rigs).
        while core.len() > 1 && core.ends_with(|c: char| c.is_ascii_digit()) {
            core = &core[..core.len() - 1];
            changed = true;
            if let Some(bone) = lookup_alias(core) {
                return Some(bone);
            }
        }
        let trimmed = JOINT_SUFFIXES
            .iter()
            .find_map(|suffix| core.strip_suffix(suffix))
            .filter(|rest| !rest.is_empty())
            .unwrap_or(core);
        if trimmed.len() != core.len() {
            core = trimmed;
            changed = true;
            if let Some(bone) = lookup_alias(core) {
                return Some(bone);
            }
        }
        if !changed {
            break;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn assert_family_resolves_in_order(family: &str, names: &[&str]) {
        assert_eq!(names.len(), HumanoidBone::COUNT, "{family}: test list size");
        let owned: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        let map = HumanoidMap::resolve_joint_names(&owned);
        for (index, bone) in HumanoidBone::ALL.iter().enumerate() {
            assert_eq!(
                map.get(*bone),
                Some(index),
                "{family}: {} ({}) should resolve to joint {index}",
                bone.as_str(),
                names[index]
            );
        }
        assert!(
            map.is_retargetable(),
            "{family}: full rig must be retargetable"
        );
        assert_eq!(map.resolved_count(), HumanoidBone::COUNT);
    }

    fn finger_names_mixamo(side: &str) -> Vec<String> {
        let mut out = Vec::new();
        for finger in ["Thumb", "Index", "Middle", "Ring", "Pinky"] {
            for segment in 1..=3 {
                out.push(format!("mixamorig:{side}Hand{finger}{segment}"));
            }
        }
        out
    }

    fn core_names(mixamo: bool) -> Vec<String> {
        let p = if mixamo { "mixamorig:" } else { "" };
        let names = [
            "Hips",
            "Spine",
            "Spine1",
            "Spine2",
            "Neck",
            "Head",
            "LeftShoulder",
            "RightShoulder",
            "LeftArm",
            "RightArm",
            "LeftForeArm",
            "RightForeArm",
            "LeftHand",
            "RightHand",
            "LeftUpLeg",
            "RightUpLeg",
            "LeftLeg",
            "RightLeg",
            "LeftFoot",
            "RightFoot",
            "LeftToeBase",
            "RightToeBase",
        ];
        let mut out: Vec<String> = names.iter().map(|n| format!("{p}{n}")).collect();
        out.extend(finger_names_mixamo("Left"));
        out.extend(finger_names_mixamo("Right"));
        out
    }

    #[test]
    fn mixamo_names_resolve() {
        let core = core_names(true);
        let refs: Vec<&str> = core.iter().map(String::as_str).collect();
        assert_family_resolves_in_order("Mixamo", &refs);
    }

    #[test]
    fn rigify_names_resolve() {
        let mut names: Vec<String> = [
            "DEF-hips",
            "DEF-spine",
            "DEF-spine.001",
            "DEF-spine.003",
            "DEF-neck",
            "DEF-head",
            "DEF-clavicle.L",
            "DEF-clavicle.R",
            "DEF-upper_arm.L",
            "DEF-upper_arm.R",
            "DEF-forearm.L",
            "DEF-forearm.R",
            "DEF-hand.L",
            "DEF-hand.R",
            "DEF-thigh.L",
            "DEF-thigh.R",
            "DEF-shin.L",
            "DEF-shin.R",
            "DEF-foot.L",
            "DEF-foot.R",
            "DEF-toe.L",
            "DEF-toe.R",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        for (side, suffix) in [("L", "L"), ("R", "R")] {
            for finger in ["thumb", "f_index", "f_middle", "f_ring", "f_pinky"] {
                for seg in ["01", "02", "03"] {
                    names.push(format!("DEF-{finger}.{seg}.{suffix}"));
                    let _ = side;
                }
            }
        }
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        assert_family_resolves_in_order("Rigify", &refs);
    }

    #[test]
    fn unreal_mannequin_names_resolve() {
        let mut names: Vec<String> = [
            "pelvis",
            "spine_01",
            "spine_02",
            "spine_03",
            "neck_01",
            "head",
            "clavicle_l",
            "clavicle_r",
            "upperarm_l",
            "upperarm_r",
            "lowerarm_l",
            "lowerarm_r",
            "hand_l",
            "hand_r",
            "thigh_l",
            "thigh_r",
            "calf_l",
            "calf_r",
            "foot_l",
            "foot_r",
            "ball_l",
            "ball_r",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        for side in ["l", "r"] {
            for finger in ["thumb", "index", "middle", "ring", "pinky"] {
                for seg in ["01", "02", "03"] {
                    names.push(format!("{finger}_{seg}_{side}"));
                }
            }
        }
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        assert_family_resolves_in_order("Unreal", &refs);
    }

    #[test]
    fn vrm_and_unity_core_names_resolve() {
        let vrm = [
            ("J_Bip_C_Hips", HumanoidBone::Hips),
            ("J_Bip_C_Spine", HumanoidBone::Spine),
            ("J_Bip_C_Chest", HumanoidBone::Chest),
            ("J_Bip_C_Neck", HumanoidBone::Neck),
            ("J_Bip_C_Head", HumanoidBone::Head),
            ("J_Bip_L_Shoulder", HumanoidBone::ShoulderL),
            ("J_Bip_R_Shoulder", HumanoidBone::ShoulderR),
            ("J_Bip_L_UpperArm", HumanoidBone::UpperArmL),
            ("J_Bip_R_UpperArm", HumanoidBone::UpperArmR),
            ("J_Bip_L_LowerArm", HumanoidBone::LowerArmL),
            ("J_Bip_R_LowerArm", HumanoidBone::LowerArmR),
            ("J_Bip_L_Hand", HumanoidBone::HandL),
            ("J_Bip_R_Hand", HumanoidBone::HandR),
            ("J_Bip_L_UpperLeg", HumanoidBone::UpperLegL),
            ("J_Bip_R_UpperLeg", HumanoidBone::UpperLegR),
            ("J_Bip_L_LowerLeg", HumanoidBone::LowerLegL),
            ("J_Bip_R_LowerLeg", HumanoidBone::LowerLegR),
            ("J_Bip_L_Foot", HumanoidBone::FootL),
            ("J_Bip_R_Foot", HumanoidBone::FootR),
            ("J_Bip_L_Toes", HumanoidBone::ToesL),
            ("J_Bip_R_Toes", HumanoidBone::ToesR),
            ("J_Bip_L_Thumb1", HumanoidBone::Thumb1L),
            ("J_Bip_R_Index3", HumanoidBone::Index3R),
            ("J_Bip_L_Pinky2", HumanoidBone::Pinky2L),
        ];
        for (name, expected) in vrm {
            assert_eq!(classify_joint_name(name), Some(expected), "{name}");
        }

        let unity = [
            ("Hips", HumanoidBone::Hips),
            ("Spine", HumanoidBone::Spine),
            ("Chest", HumanoidBone::Chest),
            ("Neck", HumanoidBone::Neck),
            ("Head", HumanoidBone::Head),
            ("LeftShoulder", HumanoidBone::ShoulderL),
            ("RightShoulder", HumanoidBone::ShoulderR),
            ("LeftUpperArm", HumanoidBone::UpperArmL),
            ("RightUpperArm", HumanoidBone::UpperArmR),
            ("LeftLowerArm", HumanoidBone::LowerArmL),
            ("RightLowerArm", HumanoidBone::LowerArmR),
            ("LeftHand", HumanoidBone::HandL),
            ("RightHand", HumanoidBone::HandR),
            ("LeftUpperLeg", HumanoidBone::UpperLegL),
            ("RightUpperLeg", HumanoidBone::UpperLegR),
            ("LeftLowerLeg", HumanoidBone::LowerLegL),
            ("RightLowerLeg", HumanoidBone::LowerLegR),
            ("LeftFoot", HumanoidBone::FootL),
            ("RightFoot", HumanoidBone::FootR),
            ("LeftToes", HumanoidBone::ToesL),
            ("RightToes", HumanoidBone::ToesR),
        ];
        for (name, expected) in unity {
            assert_eq!(classify_joint_name(name), Some(expected), "{name}");
        }
    }

    #[test]
    fn numbered_spine_duplicates_keep_first_spine() {
        let map = HumanoidMap::resolve_joint_names(&[
            "pelvis".to_string(),
            "spine_01".to_string(),
            "spine_02".to_string(),
            "spine_03".to_string(),
            "neck_01".to_string(),
            "head".to_string(),
        ]);
        assert_eq!(map.get(HumanoidBone::Hips), Some(0));
        assert_eq!(map.get(HumanoidBone::Spine), Some(1));
        assert_eq!(map.get(HumanoidBone::Spine1), Some(2));
        assert_eq!(map.get(HumanoidBone::Chest), Some(3));
        assert_eq!(map.get(HumanoidBone::Neck), Some(4));
        assert_eq!(map.get(HumanoidBone::Head), Some(5));
    }

    #[test]
    fn rigify_numbered_spine_links_keep_chest_on_third_link() {
        let map = HumanoidMap::resolve_joint_names(&[
            "DEF-hips".to_string(),
            "DEF-spine".to_string(),
            "DEF-spine.001".to_string(),
            "DEF-spine.002".to_string(),
            "DEF-spine.003".to_string(),
        ]);
        assert_eq!(map.get(HumanoidBone::Hips), Some(0));
        assert_eq!(map.get(HumanoidBone::Spine), Some(1));
        assert_eq!(map.get(HumanoidBone::Spine1), Some(2));
        assert_eq!(map.get(HumanoidBone::Chest), Some(4));
    }

    #[test]
    fn sketchfab_suffixed_mixamo_names_keep_spine2_as_chest() {
        // Sketchfab/Mixamo-style export: each node gets a numeric suffix that can
        // contain spine digits (`Spine2_04` -> normalized `spine204`). The
        // numeric suffix must be peeled from the right and preserve the
        // underlying `Spine2` = Chest mapping; `Spine_02` stays Spine and
        // `Spine1_03` resolves Spine1 (first occurrence wins).
        let map = HumanoidMap::resolve_joint_names(&[
            "mixamorig:Hips_01".to_string(),
            "mixamorig:Spine_02".to_string(),
            "mixamorig:Spine1_03".to_string(),
            "mixamorig:Spine2_04".to_string(),
            "mixamorig:Neck_05".to_string(),
            "mixamorig:Head_06".to_string(),
            "mixamorig:LeftShoulder_08".to_string(),
            "mixamorig:RightShoulder_032".to_string(),
            "mixamorig:LeftArm_09".to_string(),
            "mixamorig:RightArm_033".to_string(),
            "mixamorig:LeftForeArm_010".to_string(),
            "mixamorig:RightForeArm_034".to_string(),
            "mixamorig:LeftHand_011".to_string(),
            "mixamorig:RightHand_035".to_string(),
            "mixamorig:LeftUpLeg_055".to_string(),
            "mixamorig:RightUpLeg_060".to_string(),
            "mixamorig:LeftLeg_056".to_string(),
            "mixamorig:RightLeg_061".to_string(),
            "mixamorig:LeftFoot_057".to_string(),
            "mixamorig:RightFoot_062".to_string(),
            "mixamorig:LeftToeBase_058".to_string(),
            "mixamorig:RightToeBase_063".to_string(),
            "mixamorig:LeftHandThumb1_012".to_string(),
            "mixamorig:RightHandPinky3_045".to_string(),
        ]);
        assert_eq!(map.get(HumanoidBone::Hips), Some(0));
        assert_eq!(map.get(HumanoidBone::Spine), Some(1));
        assert_eq!(map.get(HumanoidBone::Spine1), Some(2));
        assert_eq!(map.get(HumanoidBone::Chest), Some(3));
        assert_eq!(map.get(HumanoidBone::Neck), Some(4));
        assert_eq!(map.get(HumanoidBone::Head), Some(5));
        assert_eq!(map.get(HumanoidBone::UpperArmL), Some(8));
        assert_eq!(map.get(HumanoidBone::LowerArmL), Some(10));
        assert_eq!(map.get(HumanoidBone::HandR), Some(13));
        assert_eq!(map.get(HumanoidBone::ToesR), Some(21));
        assert_eq!(map.get(HumanoidBone::Thumb1L), Some(22));
        assert_eq!(map.get(HumanoidBone::Pinky3R), Some(23));
        assert!(map.is_retargetable());
    }

    #[test]
    fn biped_and_numeric_prefix_aliases_resolve() {
        let cases = [
            ("Bip01 Pelvis", HumanoidBone::Hips),
            ("Bip01 Spine", HumanoidBone::Spine),
            ("Bip01 Spine1", HumanoidBone::Spine1),
            ("Bip01 Spine2", HumanoidBone::Chest),
            ("Bip01 L UpperArm", HumanoidBone::UpperArmL),
            ("Bip01 R UpperArm", HumanoidBone::UpperArmR),
            ("Bip01 L Forearm", HumanoidBone::LowerArmL),
            ("Bip01 L Hand", HumanoidBone::HandL),
            ("Bip01 L Thigh", HumanoidBone::UpperLegL),
            ("Bip01 L Calf", HumanoidBone::LowerLegL),
            ("Bip01 L Foot", HumanoidBone::FootL),
            ("mixamorig1:Hips", HumanoidBone::Hips),
            ("mixamorig1:LeftArm", HumanoidBone::UpperArmL),
            ("mixamorig12:Spine2", HumanoidBone::Chest),
        ];
        for (name, expected) in cases {
            assert_eq!(classify_joint_name(name), Some(expected), "{name}");
        }
    }

    #[test]
    fn affixes_and_numbering_are_tolerated() {
        let map = HumanoidMap::resolve_joint_names(&[
            "Armature:Hips.001".to_string(),
            "mixamorigLeftArm001".to_string(),
            "J_Bip_R_LowerArm".to_string(),
            "DEF-toe.L.001".to_string(),
            "LeftHandJoint".to_string(),
        ]);
        assert_eq!(map.get(HumanoidBone::Hips), Some(0));
        assert_eq!(map.get(HumanoidBone::UpperArmL), Some(1));
        assert_eq!(map.get(HumanoidBone::LowerArmR), Some(2));
        assert_eq!(map.get(HumanoidBone::ToesL), Some(3));
        assert_eq!(map.get(HumanoidBone::HandL), Some(4));
    }

    #[test]
    fn finger_and_twist_bones_do_not_steal_slots() {
        let map = HumanoidMap::resolve_joint_names(&[
            "LeftHandMiddle1".to_string(),
            "DEF-upper_arm.L_twist".to_string(),
            "LeftHand".to_string(),
            "Hips".to_string(),
        ]);
        assert_eq!(map.get(HumanoidBone::HandL), Some(2));
        assert_eq!(map.get(HumanoidBone::Middle1L), Some(0));
        assert_eq!(map.get(HumanoidBone::UpperArmL), None);
        assert_eq!(map.get(HumanoidBone::Hips), Some(3));
        assert!(!map.is_retargetable());
    }

    #[test]
    fn relaxed_required_set_accepts_rig_without_spine_feet_or_fingers() {
        let map = HumanoidMap::resolve_joint_names(&[
            "Hips",
            "Chest",
            "Head",
            "LeftUpperArm",
            "RightUpperArm",
            "LeftLowerArm",
            "RightLowerArm",
            "LeftUpperLeg",
            "RightUpperLeg",
            "LeftLowerLeg",
            "RightLowerLeg",
        ]);
        assert_eq!(map.get(HumanoidBone::Spine), None);
        assert_eq!(map.get(HumanoidBone::FootL), None);
        assert!(map.is_retargetable());
        assert!(map.missing_required().is_empty());
        assert!(map.missing_bones().contains(&HumanoidBone::Spine));
        assert!(map.missing_bones().contains(&HumanoidBone::FootL));
    }

    #[test]
    fn resolve_asset_uses_joint_names() {
        let names: Vec<String> = HumanoidBone::ALL
            .iter()
            .map(|bone| bone.as_str().to_string())
            .collect();
        let count = names.len();
        let asset = ModelAsset {
            path: String::new(),
            instance_id: 0,
            joint_parents: vec![None; count],
            inverse_bind: vec![glam::Mat4::IDENTITY.to_cols_array_2d(); count],
            bind_local: vec![glam::Mat4::IDENTITY; count],
            joint_prefix_world: vec![glam::Mat4::IDENTITY; count],
            joint_names: names,
            parts: Vec::new(),
            clips: Vec::new(),
            mesh_normalize: glam::Mat4::IDENTITY,
            facing_forward_xz: glam::Vec2::X,
            joint_gltf_nodes: Vec::new(),
            gltf_scene_parents: HashMap::new(),
            gltf_bind_node_local: HashMap::new(),
            bind_pose_from_ibm: false,
        };
        let map = HumanoidMap::resolve_asset(&asset);
        assert_eq!(map.resolved_count(), HumanoidBone::COUNT);
        assert_eq!(map.get(HumanoidBone::Hips), Some(0));
        assert_eq!(
            map.get(HumanoidBone::Pinky3R),
            Some(HumanoidBone::COUNT - 1)
        );
    }
}
