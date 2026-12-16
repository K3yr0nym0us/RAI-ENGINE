//! Canonical humanoid bone set and joint-name recognition for retargeting.
//!
//! The canonical set is deliberately small and stable (21 bones): the spine
//! chain collapses to `Spine` + `Chest` (extra spine links in a source rig,
//! e.g. Mixamo `Spine1` or Unreal `spine_02`, resolve to `Spine` duplicates
//! and lose to the first occurrence), and there is no separate root or
//! upper-chest bone (`UpperChest` aliases to `Chest`, `pelvis` aliases to
//! `Hips`). Fingers, twist helpers and IK/pole bones are intentionally not
//! part of the set: `classify_joint_name` rejects names containing
//! `finger`, `thumb`, `middle`, `index`, `pinky` or `twist` so finger bones
//! (e.g. `LeftHandMiddle1`) can never steal the `Hand` slot.

use super::ModelAsset;

/// One bone of the canonical humanoid rig used for retargeting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HumanoidBone {
    Hips,
    Spine,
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
}

impl HumanoidBone {
    /// Number of bones in the canonical set.
    pub const COUNT: usize = 21;

    /// All canonical bones, in index order.
    pub const ALL: [HumanoidBone; Self::COUNT] = [
        HumanoidBone::Hips,
        HumanoidBone::Spine,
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
    ];

    /// Bones that must be resolved on both rigs before a retarget may run.
    /// `Chest`, `Neck`, `Shoulder*`, `Hand*` and `Toes*` are optional: when
    /// absent on either side they simply stay in the target bind pose.
    pub const REQUIRED_FOR_RETARGET: [HumanoidBone; 13] = [
        HumanoidBone::Hips,
        HumanoidBone::Spine,
        HumanoidBone::Head,
        HumanoidBone::UpperArmL,
        HumanoidBone::UpperArmR,
        HumanoidBone::LowerArmL,
        HumanoidBone::LowerArmR,
        HumanoidBone::UpperLegL,
        HumanoidBone::UpperLegR,
        HumanoidBone::LowerLegL,
        HumanoidBone::LowerLegR,
        HumanoidBone::FootL,
        HumanoidBone::FootR,
    ];

    /// Stable index of this bone inside [`HumanoidMap::joints`].
    pub fn index(self) -> usize {
        match self {
            HumanoidBone::Hips => 0,
            HumanoidBone::Spine => 1,
            HumanoidBone::Chest => 2,
            HumanoidBone::Neck => 3,
            HumanoidBone::Head => 4,
            HumanoidBone::ShoulderL => 5,
            HumanoidBone::ShoulderR => 6,
            HumanoidBone::UpperArmL => 7,
            HumanoidBone::UpperArmR => 8,
            HumanoidBone::LowerArmL => 9,
            HumanoidBone::LowerArmR => 10,
            HumanoidBone::HandL => 11,
            HumanoidBone::HandR => 12,
            HumanoidBone::UpperLegL => 13,
            HumanoidBone::UpperLegR => 14,
            HumanoidBone::LowerLegL => 15,
            HumanoidBone::LowerLegR => 16,
            HumanoidBone::FootL => 17,
            HumanoidBone::FootR => 18,
            HumanoidBone::ToesL => 19,
            HumanoidBone::ToesR => 20,
        }
    }

    /// Human-readable canonical name (diagnostics only; joint recognition
    /// uses the alias table, not this string).
    pub fn as_str(self) -> &'static str {
        match self {
            HumanoidBone::Hips => "Hips",
            HumanoidBone::Spine => "Spine",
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
        }
    }
}

/// Resolved joint index per canonical bone (`None` when the rig has no
/// recognizable joint for that bone). The first joint in input order wins
/// a slot, which is what makes numbered spine duplicates (`Spine1`,
/// `spine_02`, `spine.001`, ...) harmless.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HumanoidMap {
    pub joints: [Option<usize>; HumanoidBone::COUNT],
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

    /// True when every bone in [`HumanoidBone::REQUIRED_FOR_RETARGET`] is
    /// resolved, i.e. this rig may take part in a retarget.
    pub fn is_retargetable(&self) -> bool {
        HumanoidBone::REQUIRED_FOR_RETARGET
            .iter()
            .all(|bone| self.get(*bone).is_some())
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

    /// Resolve from a loaded model asset's joint names.
    pub fn resolve_asset(asset: &ModelAsset) -> Self {
        Self::resolve_joint_names(&asset.joint_names)
    }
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
/// `Armature:mixamorig:Hips` and `DEF-thigh.L` both reduce to the core.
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

/// Substrings that mark a joint as outside the canonical set. Keeps finger
/// and twist bones from claiming `Hand`/`UpperArm` slots.
const EXCLUDED_MARKERS: &[&str] = &["finger", "thumb", "middle", "index", "pinky", "twist"];

/// Alias table over normalized names (`LeftUpperArm` -> `leftupperarm`,
/// `L_UpperArm` -> `lupperarm`, `upperarm_l` -> `upperarml`, ...).
/// Recognized families: Mixamo (`LeftArm` = upper arm, `LeftForeArm`,
/// `LeftUpLeg`, `LeftLeg` = lower leg, `LeftToeBase`, `Spine2` = chest),
/// Blender Rigify deform bones (`DEF-forearm.L`, `DEF-shin.L`,
/// `DEF-toe.L`, `DEF-clavicle.L`, `DEF-spine.003` = chest), VRM
/// (`J_Bip_L_UpperArm`, `J_Bip_L_Toes`), Unreal Mannequin (`pelvis`,
/// `spine_01`/`spine_03`, `clavicle_l`, `calf_l`, `ball_l`) and Unity-style
/// humanoid names (`LeftUpperArm`, `LeftToes`, `UpperChest`).
fn lookup_alias(normalized: &str) -> Option<HumanoidBone> {
    Some(match normalized {
        "hips" | "pelvis" | "hip" => HumanoidBone::Hips,
        "spine" | "spine1" | "spine01" | "spine001" | "spine02" => HumanoidBone::Spine,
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
/// normalized name, then after stripping common rig prefixes, then after
/// additionally stripping trailing digits and suffix words. Later stages
/// only run when earlier ones missed, so numbered spine names keep their
/// meaning (`spine2`/`spine03` = chest) instead of being digit-stripped
/// down to `spine`.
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
    while let Some(prefix) = JOINT_PREFIXES.iter().find(|prefix| {
        stripped
            .strip_prefix(**prefix)
            .is_some_and(|rest| !rest.is_empty())
    }) {
        stripped = stripped
            .strip_prefix(*prefix)
            .expect("prefix checked above");
    }
    if stripped.len() != normalized.len()
        && let Some(bone) = lookup_alias(stripped)
    {
        return Some(bone);
    }

    let mut core = stripped;
    loop {
        let mut changed = false;
        // Trim trailing export/duplicate digits one at a time so numbered
        // suffixes keep their base meaning: `mixamorig:Spine2_04` ->
        // `spine204` -> `spine2` = Chest (bulk digit trimming collapsed it
        // to `spine`, dropping the upper-chest bone of Sketchfab/FBX rigs).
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
    }

    #[test]
    fn mixamo_names_resolve() {
        assert_family_resolves_in_order(
            "Mixamo",
            &[
                "mixamorig:Hips",
                "mixamorig:Spine",
                "mixamorig:Spine2",
                "mixamorig:Neck",
                "mixamorig:Head",
                "mixamorig:LeftShoulder",
                "mixamorig:RightShoulder",
                "mixamorig:LeftArm",
                "mixamorig:RightArm",
                "mixamorig:LeftForeArm",
                "mixamorig:RightForeArm",
                "mixamorig:LeftHand",
                "mixamorig:RightHand",
                "mixamorig:LeftUpLeg",
                "mixamorig:RightUpLeg",
                "mixamorig:LeftLeg",
                "mixamorig:RightLeg",
                "mixamorig:LeftFoot",
                "mixamorig:RightFoot",
                "mixamorig:LeftToeBase",
                "mixamorig:RightToeBase",
            ],
        );
    }

    #[test]
    fn rigify_names_resolve() {
        assert_family_resolves_in_order(
            "Rigify",
            &[
                "DEF-hips",
                "DEF-spine",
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
            ],
        );
    }

    #[test]
    fn vrm_names_resolve() {
        assert_family_resolves_in_order(
            "VRM",
            &[
                "J_Bip_C_Hips",
                "J_Bip_C_Spine",
                "J_Bip_C_Chest",
                "J_Bip_C_Neck",
                "J_Bip_C_Head",
                "J_Bip_L_Shoulder",
                "J_Bip_R_Shoulder",
                "J_Bip_L_UpperArm",
                "J_Bip_R_UpperArm",
                "J_Bip_L_LowerArm",
                "J_Bip_R_LowerArm",
                "J_Bip_L_Hand",
                "J_Bip_R_Hand",
                "J_Bip_L_UpperLeg",
                "J_Bip_R_UpperLeg",
                "J_Bip_L_LowerLeg",
                "J_Bip_R_LowerLeg",
                "J_Bip_L_Foot",
                "J_Bip_R_Foot",
                "J_Bip_L_Toes",
                "J_Bip_R_Toes",
            ],
        );
    }

    #[test]
    fn unreal_mannequin_names_resolve() {
        assert_family_resolves_in_order(
            "Unreal",
            &[
                "pelvis",
                "spine_01",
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
            ],
        );
    }

    #[test]
    fn unity_names_resolve() {
        assert_family_resolves_in_order(
            "Unity",
            &[
                "Hips",
                "Spine",
                "Chest",
                "Neck",
                "Head",
                "LeftShoulder",
                "RightShoulder",
                "LeftUpperArm",
                "RightUpperArm",
                "LeftLowerArm",
                "RightLowerArm",
                "LeftHand",
                "RightHand",
                "LeftUpperLeg",
                "RightUpperLeg",
                "LeftLowerLeg",
                "RightLowerLeg",
                "LeftFoot",
                "RightFoot",
                "LeftToes",
                "RightToes",
            ],
        );
    }

    #[test]
    fn numbered_spine_duplicates_keep_first_spine() {
        // Unreal / Mixamo spine chains carry extra links between Spine and
        // Chest; the first spine link wins `Spine`, `spine_03` is `Chest`.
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
        assert_eq!(map.get(HumanoidBone::Chest), Some(3));
        assert_eq!(map.get(HumanoidBone::Neck), Some(4));
        assert_eq!(map.get(HumanoidBone::Head), Some(5));
    }

    #[test]
    fn rigify_numbered_spine_links_keep_chest_on_third_link() {
        // Rigify: DEF-spine.002 is a middle spine link and must not steal
        // Chest from DEF-spine.003 one link above it.
        let map = HumanoidMap::resolve_joint_names(&[
            "DEF-hips".to_string(),
            "DEF-spine".to_string(),
            "DEF-spine.001".to_string(),
            "DEF-spine.002".to_string(),
            "DEF-spine.003".to_string(),
        ]);
        assert_eq!(map.get(HumanoidBone::Hips), Some(0));
        assert_eq!(map.get(HumanoidBone::Spine), Some(1));
        assert_eq!(map.get(HumanoidBone::Chest), Some(4));
    }

    #[test]
    fn sketchfab_suffixed_mixamo_names_keep_spine2_as_chest() {
        // su_vgdc-style export: each node gets a numeric suffix that can
        // contain spine digits (`Spine2_04` -> normalized `spine204`). The
        // numeric suffix must be peeled from the right and preserve the
        // underlying `Spine2` = Chest mapping; `Spine1_03` duplicates Spine
        // (first occurrence `Spine_02` wins).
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
        ]);
        assert_eq!(map.get(HumanoidBone::Hips), Some(0));
        assert_eq!(map.get(HumanoidBone::Spine), Some(1));
        assert_eq!(map.get(HumanoidBone::Chest), Some(3));
        assert_eq!(map.get(HumanoidBone::Neck), Some(4));
        assert_eq!(map.get(HumanoidBone::Head), Some(5));
        assert_eq!(map.get(HumanoidBone::UpperArmL), Some(8));
        assert_eq!(map.get(HumanoidBone::LowerArmL), Some(10));
        assert_eq!(map.get(HumanoidBone::HandR), Some(13));
        assert_eq!(map.get(HumanoidBone::ToesR), Some(21));
        assert_eq!(map.resolved_count(), HumanoidBone::COUNT);
        assert!(map.is_retargetable());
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
        assert_eq!(map.get(HumanoidBone::UpperArmL), None);
        assert_eq!(map.get(HumanoidBone::Hips), Some(3));
        assert!(!map.is_retargetable());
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
        assert_eq!(map.get(HumanoidBone::ToesR), Some(HumanoidBone::COUNT - 1));
    }
}
