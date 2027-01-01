//! glTF node animations (no skins) for exported piece clips.

use glam::{Quat, Vec3};

use super::writer::{GlbAnimation, GlbAnimationChannel, GlbAnimationPath};
use crate::engine3d::config_3d::piece_animation::{
    apply_piece_delta, export_sample_times, sample_track, PieceAnimationClip,
};
use crate::engine3d::ecs::EntityId;

/// Builds one glTF animation per clip that targets at least one exported node.
/// `node_entities[i]` is the entity id of exported node `i` (0 for fused).
pub(crate) fn build_animations(
    clips: &[PieceAnimationClip],
    node_entities: &[EntityId],
    export_pivot: Vec3,
) -> Vec<GlbAnimation> {
    let mut animations = Vec::new();
    for clip in clips {
        let tracks: Vec<_> = clip
            .tracks
            .iter()
            .filter_map(|track| {
                let node = node_entities
                    .iter()
                    .position(|&id| id != 0 && id == track.entity_id)?;
                Some((node, track))
            })
            .collect();
        if tracks.is_empty() {
            continue;
        }
        let times = export_sample_times(clip);
        let mut channels = Vec::with_capacity(tracks.len() * 3);
        for (node, track) in tracks {
            let rest = track.rest_transform();
            let pivot = Vec3::from_array(track.pivot);
            let mut translations = Vec::with_capacity(times.len());
            let mut rotations = Vec::with_capacity(times.len());
            let mut scales = Vec::with_capacity(times.len());
            let mut previous = None::<Quat>;
            for &time in &times {
                let delta = sample_track(track, time);
                let posed = apply_piece_delta(&rest, pivot, &delta);
                let translation = posed.position - export_pivot;
                let mut rotation = (delta.rotation * rest.rotation).normalize();
                if let Some(prev) = previous {
                    if prev.dot(rotation) < 0.0 {
                        rotation = -rotation;
                    }
                } else if rotation.w < 0.0 {
                    rotation = -rotation;
                }
                previous = Some(rotation);
                translations.push([translation.x, translation.y, translation.z, 0.0]);
                rotations.push(rotation.to_array());
                let scale = delta.scale;
                scales.push([scale.x, scale.y, scale.z, 0.0]);
            }
            channels.push(GlbAnimationChannel {
                node,
                path: GlbAnimationPath::Translation,
                times: times.clone(),
                values: translations,
            });
            channels.push(GlbAnimationChannel {
                node,
                path: GlbAnimationPath::Rotation,
                times: times.clone(),
                values: rotations,
            });
            channels.push(GlbAnimationChannel {
                node,
                path: GlbAnimationPath::Scale,
                times: times.clone(),
                values: scales,
            });
        }
        // Use stable clip id as the glTF animation name so re-import/play resolves by id.
        let name = if clip.id.trim().is_empty() {
            clip.name.clone()
        } else {
            clip.id.clone()
        };
        animations.push(GlbAnimation { name, channels });
    }
    animations
}
