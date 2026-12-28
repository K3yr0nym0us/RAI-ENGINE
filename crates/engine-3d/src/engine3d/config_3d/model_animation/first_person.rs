//! First person view of the player's own body: the main camera draws it without
//! neck and head, and the eye moves along with the animated neck so the torso
//! stays behind it. Shadows and reflections keep the whole body.

use glam::{Mat4, Vec3};

use super::*;
use crate::engine3d::config_3d::model_asset::joint_ancestors;

/// Furthest the eye may sit from the head and still count as first person.
const FIRST_PERSON_REACH: f32 = 0.35;
/// Cap for the eye following the neck, so a lying pose cannot throw it away.
const MAX_EYE_FOLLOW: f32 = 0.6;
/// Where eyes sit ahead of the neck joint; also keeps swinging arms behind.
const EYE_AHEAD_OF_NECK: f32 = 0.16;
/// Not zero: the vertex shader inverts the skin matrix for the normals.
const HIDDEN_SCALE: f32 = 1e-4;

/// Joints of one asset that the first person view hides.
pub struct FirstPersonRig {
    asset_id: u64,
    neck: Option<usize>,
    hidden: Vec<usize>,
}

impl FirstPersonRig {
    fn resolve(asset: &ModelAsset) -> Self {
        let map = HumanoidMap::resolve_asset(asset);
        let neck = map
            .get(HumanoidBone::Neck)
            .or_else(|| map.get(HumanoidBone::Head));
        Self {
            asset_id: asset.instance_id,
            neck,
            hidden: neck.map_or_else(Vec::new, |root| {
                joint_subtree(asset.joint_names.len(), root, |joint| {
                    joint_ancestors(asset, joint)
                })
            }),
        }
    }
}

/// `root` and every joint below it.
fn joint_subtree(count: usize, root: usize, ancestors: impl Fn(usize) -> Vec<usize>) -> Vec<usize> {
    (0..count)
        .filter(|&joint| joint == root || ancestors(joint).contains(&root))
        .collect()
}

/// Horizontal eye offset: how far the neck moved, plus a step ahead of it.
fn eye_follow(model: Mat4, neck_moved: Vec3, facing: glam::Vec2) -> Vec3 {
    let mut follow = model.transform_vector3(neck_moved);
    follow.y = 0.0;
    let forward = model.transform_vector3(Vec3::new(facing.x, 0.0, facing.y));
    follow += forward.normalize_or_zero() * EYE_AHEAD_OF_NECK;
    follow.clamp_length_max(MAX_EYE_FOLLOW)
}

/// Folds every hidden joint onto `pivot`, a point in posed vertex space.
fn hide_joints(palette: &mut [[[f32; 4]; 4]], hidden: &[usize], pivot: Vec3) {
    let folded = Mat4::from_translation(pivot) * Mat4::from_scale(Vec3::splat(HIDDEN_SCALE));
    for &joint in hidden {
        if let Some(matrix) = palette.get_mut(joint) {
            *matrix = folded.to_cols_array_2d();
        }
    }
}

impl State {
    /// The play camera is the player's own eyes, not a follow camera.
    /// Head hiding / neck follow is active ONLY in first-person view.
    pub(crate) fn first_person_view_active(&self) -> bool {
        self.play_camera_view.is_first_person()
            && self.is_play_controller_active()
            && self.uses_player_fps_viewport()
            && self
                .play_camera_eye_position
                .distance(self.play_character_head_world())
                < FIRST_PERSON_REACH
    }

    /// Eye the play viewport renders from.
    pub(crate) fn play_view_eye(&self) -> Vec3 {
        if self.first_person_view_active() {
            self.play_camera_eye_position + self.first_person_eye_follow
        } else {
            self.play_camera_eye_position
        }
    }

    /// Updates the headless palette of one player part and, from the first one,
    /// how far the animated neck has carried the eye. `posed` and `rest` are
    /// joint globals in the same space.
    pub(super) fn update_first_person_part(
        &mut self,
        entity_id: EntityId,
        asset: &ModelAsset,
        part: usize,
        gpu_idx: usize,
        posed: &[Mat4],
        rest: impl FnOnce() -> Vec<Mat4>,
    ) {
        if self.play_character_entity != Some(entity_id) || !self.is_play_controller_active() {
            return;
        }
        if self
            .first_person_rig
            .as_ref()
            .is_none_or(|rig| rig.asset_id != asset.instance_id)
        {
            self.first_person_rig = Some(FirstPersonRig::resolve(asset));
        }
        let Some(rig) = self.first_person_rig.as_ref() else {
            return;
        };
        let Some(neck) = rig.neck.filter(|&joint| joint < posed.len()) else {
            return;
        };
        let pivot = (asset.mesh_normalize * posed[neck]).w_axis.truncate();
        if let Some(entry) = self.skinned_gpu_meshes.get_mut(gpu_idx)
            && entry.is_live()
        {
            let mut palette = std::mem::take(&mut entry.first_person_palette);
            palette.clear();
            palette.extend_from_slice(entry.palette_slice());
            hide_joints(&mut palette, &rig.hidden, pivot);
            entry.first_person_palette = palette;
        }
        if part != 0 {
            return;
        }
        let Some(model) = self
            .world
            .get::<Transform>(entity_id)
            .map(|t| t.to_matrix())
        else {
            return;
        };
        let rest = rest();
        let Some(rest_neck) = rest.get(neck) else {
            return;
        };
        let rest_pivot = (asset.mesh_normalize * *rest_neck).w_axis.truncate();
        // The direction the body is oriented by; the file's own facing hint
        // can point backwards.
        let follow = eye_follow(
            model,
            pivot - rest_pivot,
            self.play_character_mesh_forward_xz,
        );
        let eye = self.play_camera_eye_position;
        self.first_person_eye_follow = if follow.is_finite() {
            self.resolve_play_camera_eye_line_of_sight(eye, eye + follow) - eye
        } else {
            Vec3::ZERO
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_neck_and_what_hangs_from_it_is_hidden() {
        // hips > chest > {neck > head > eye, arm}
        let ancestors = |joint: usize| match joint {
            0 => vec![],
            1 => vec![0],
            2 | 5 => vec![1, 0],
            3 => vec![2, 1, 0],
            _ => vec![3, 2, 1, 0],
        };
        assert_eq!(joint_subtree(6, 2, ancestors), vec![2, 3, 4]);
    }

    #[test]
    fn the_eye_sits_ahead_of_the_neck_in_the_body_direction() {
        let turned = Mat4::from_rotation_y(std::f32::consts::PI);

        let follow = eye_follow(turned, Vec3::ZERO, glam::Vec2::Y);

        assert!(follow.distance(Vec3::new(0.0, 0.0, -EYE_AHEAD_OF_NECK)) < 1e-5);
    }

    #[test]
    fn hidden_joints_fold_every_vertex_onto_the_neck() {
        let mut palette = vec![Mat4::IDENTITY.to_cols_array_2d(); 3];
        let neck = Vec3::new(0.0, 1.5, 0.1);

        hide_joints(&mut palette, &[1], neck);

        let top_of_head = Vec3::new(0.1, 1.8, 0.2);
        let folded = Mat4::from_cols_array_2d(&palette[1]);
        assert!(folded.transform_point3(top_of_head).distance(neck) < 1e-3);
        assert!(folded.determinant() != 0.0);
        assert_eq!(palette[0], Mat4::IDENTITY.to_cols_array_2d());
    }
}
