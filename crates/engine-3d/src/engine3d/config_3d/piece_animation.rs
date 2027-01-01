//! Minimal keyframe animation over separate scene pieces (doors, lids, drawers,
//! levers, platforms). A clip holds per-piece tracks with translation, rotation
//! and scale deltas relative to the piece rest transform, plus an optional
//! hinge (`pivot`) in the piece local space. Sampling is pure and shared by the
//! runtime, the editor timeline preview and the GLB exporter.

use std::collections::HashMap;

use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::engine3d::ecs::{EntityId, Transform};
use crate::engine3d::engine::State;
use crate::engine3d::ipc::{EngineEvent, send_event};

/// Limits shared with the MCP schema and the editor timeline.
pub const MIN_PIECE_CLIP_DURATION_S: f32 = 0.05;
pub const MAX_PIECE_CLIP_DURATION_S: f32 = 600.0;
pub const MAX_PIECE_TRACKS_PER_CLIP: usize = 128;
pub const MAX_PIECE_KEYFRAMES_PER_TRACK: usize = 512;
pub const MAX_PIECE_CLIPS: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PieceInterpolation {
    #[default]
    Linear,
    Ease,
}

/// Delta transform applied on top of a piece rest transform.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PieceDelta {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for PieceDelta {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }
}

/// One keyframe of a piece track. `interpolation` shapes the segment going
/// from this key to the next one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PieceKeyframe {
    /// Seconds from the clip start, `0..=duration`.
    pub time: f32,
    /// Translation delta (world units) relative to the rest position.
    pub position: [f32; 3],
    /// Rotation delta as unit quaternion `[x, y, z, w]`.
    pub rotation: [f32; 4],
    /// Per-axis scale multiplier relative to the rest scale.
    pub scale: [f32; 3],
    pub interpolation: PieceInterpolation,
}

impl Default for PieceKeyframe {
    fn default() -> Self {
        Self {
            time: 0.0,
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            interpolation: PieceInterpolation::Linear,
        }
    }
}

/// Animation track of one piece entity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PieceTrack {
    /// Entity animated by this track.
    pub entity_id: EntityId,
    /// Hinge / pivot in the piece local space (e.g. `[-width/2, 0, 0]`).
    pub pivot: [f32; 3],
    /// Sorted keyframes (`time` ascending).
    pub keyframes: Vec<PieceKeyframe>,
    /// Rest pose captured when the track was authored; playback and export
    /// sample deltas on top of it.
    pub rest_position: [f32; 3],
    pub rest_rotation: [f32; 4],
    pub rest_scale: [f32; 3],
}

impl Default for PieceTrack {
    fn default() -> Self {
        Self {
            entity_id: 0,
            pivot: [0.0; 3],
            keyframes: Vec::new(),
            rest_position: [0.0; 3],
            rest_rotation: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0; 3],
        }
    }
}

impl PieceTrack {
    pub fn rest_transform(&self) -> Transform {
        Transform {
            position: Vec3::from_array(self.rest_position),
            rotation: sanitize_quat(self.rest_rotation),
            scale: Vec3::from_array(self.rest_scale),
        }
    }
}

/// Named clip over several pieces. `id` is the stable resource id (`anim_...`
/// or the id created by the editor); the display name can change freely.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PieceAnimationClip {
    pub id: String,
    pub name: String,
    /// Total length in seconds.
    pub duration: f32,
    /// Repeat when reaching the end.
    pub loop_: bool,
    /// Default playback direction (reverse plays from the end to 0).
    pub reverse: bool,
    pub tracks: Vec<PieceTrack>,
}

impl Default for PieceAnimationClip {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            duration: 1.0,
            loop_: false,
            reverse: false,
            tracks: Vec::new(),
        }
    }
}

/// Active playback of one piece clip. `preview` marks the editor preview, whose
/// transforms are restored on stop and reset when play mode starts.
#[derive(Debug, Clone, PartialEq)]
pub struct PieceClipPlayback {
    pub clip_id: String,
    pub time: f32,
    /// Seconds per second; negative plays backwards, `0` holds (scrubbing).
    pub speed: f32,
    pub playing: bool,
}

/// Transform snapshot used to undo the editor preview and play changes.
#[derive(Debug, Clone, Copy)]
pub struct SavedPieceTransform {
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

pub fn sanitize_quat(raw: [f32; 4]) -> Quat {
    if raw.iter().all(|v| v.is_finite()) {
        let q = Quat::from_array(raw);
        if q.length_squared() > 1e-12 {
            return q.normalize();
        }
    }
    Quat::IDENTITY
}

fn finite3(raw: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    if raw.iter().all(|v| v.is_finite()) {
        raw
    } else {
        fallback
    }
}

fn sanitize_keyframe(k: &mut PieceKeyframe, duration: f32) {
    if !k.time.is_finite() {
        k.time = 0.0;
    }
    k.time = k.time.clamp(0.0, duration);
    k.position = finite3(k.position, [0.0; 3]);
    k.scale = finite3(k.scale, [1.0; 3]);
    for axis in &mut k.scale {
        if axis.abs() < 1e-6 {
            *axis = 1e-6;
        }
    }
    k.rotation = sanitize_quat(k.rotation).to_array();
}

/// Clamps and normalizes a clip received from the editor, scripts or a save:
/// duration in range, finite values, sorted keyframes, count limits.
pub fn sanitize_clip(clip: &mut PieceAnimationClip) {
    if clip.duration.is_nan() || clip.duration <= 0.0 {
        clip.duration = 1.0;
    }
    clip.duration = clip
        .duration
        .clamp(MIN_PIECE_CLIP_DURATION_S, MAX_PIECE_CLIP_DURATION_S);
    clip.tracks.truncate(MAX_PIECE_TRACKS_PER_CLIP);
    for track in &mut clip.tracks {
        track.pivot = finite3(track.pivot, [0.0; 3]);
        track.rest_position = finite3(track.rest_position, [0.0; 3]);
        track.rest_rotation = sanitize_quat(track.rest_rotation).to_array();
        track.rest_scale = finite3(track.rest_scale, [1.0; 3]);
        for s in &mut track.rest_scale {
            if s.abs() < 1e-6 {
                *s = 1e-6;
            }
        }
        for k in &mut track.keyframes {
            sanitize_keyframe(k, clip.duration);
        }
        track.keyframes.sort_by(|a, b| {
            a.time
                .partial_cmp(&b.time)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        track.keyframes.truncate(MAX_PIECE_KEYFRAMES_PER_TRACK);
    }
}

/// Smoothstep easing `3a² - 2a³`.
pub fn ease_alpha(alpha: f32) -> f32 {
    let a = alpha.clamp(0.0, 1.0);
    a * a * (3.0 - 2.0 * a)
}

pub fn interpolate_delta(
    a: &PieceDelta,
    b: &PieceDelta,
    alpha: f32,
    mode: PieceInterpolation,
) -> PieceDelta {
    let raw = alpha.clamp(0.0, 1.0);
    let t = match mode {
        PieceInterpolation::Linear => raw,
        PieceInterpolation::Ease => ease_alpha(raw),
    };
    PieceDelta {
        position: a.position.lerp(b.position, t),
        rotation: a.rotation.slerp(b.rotation, t).normalize(),
        scale: a.scale.lerp(b.scale, t),
    }
}

pub fn keyframe_delta(key: &PieceKeyframe) -> PieceDelta {
    PieceDelta {
        position: Vec3::from_array(key.position),
        rotation: sanitize_quat(key.rotation),
        scale: Vec3::from_array(key.scale),
    }
}

/// Samples one track at `time` (seconds). Before the first key and after the
/// last key the nearest key value is held. Assumes sorted keyframes.
pub fn sample_track(track: &PieceTrack, time: f32) -> PieceDelta {
    let keys = &track.keyframes;
    if keys.is_empty() {
        return PieceDelta::default();
    }
    let t = if time.is_finite() { time.max(0.0) } else { 0.0 };
    if keys.len() == 1 || t <= keys[0].time {
        return keyframe_delta(&keys[0]);
    }
    let last = keys.len() - 1;
    if t >= keys[last].time {
        return keyframe_delta(&keys[last]);
    }
    let upper = keys.partition_point(|k| k.time <= t);
    let i = upper.saturating_sub(1).min(last - 1);
    let a = &keys[i];
    let b = &keys[i + 1];
    if t == a.time || b.time <= a.time {
        return keyframe_delta(a);
    }
    let span = (b.time - a.time).max(1e-6);
    let alpha = ((t - a.time) / span).clamp(0.0, 1.0);
    interpolate_delta(
        &keyframe_delta(a),
        &keyframe_delta(b),
        alpha,
        a.interpolation,
    )
}

/// Applies a delta on top of the piece rest transform, rotating and scaling
/// around the world-space hinge derived from the local `pivot`.
pub fn apply_piece_delta(rest: &Transform, pivot: Vec3, delta: &PieceDelta) -> Transform {
    let world_pivot = rest.position + rest.rotation * (rest.scale * pivot);
    let rotation = (delta.rotation * rest.rotation).normalize();
    let scale = rest.scale * delta.scale;
    let position = delta.position
        + world_pivot
        + delta.rotation * (delta.scale * (rest.position - world_pivot));
    Transform {
        position,
        rotation,
        scale,
    }
}

/// Resulting world transform of a track at `time`.
pub fn sample_track_transform(track: &PieceTrack, time: f32) -> Transform {
    let rest = track.rest_transform();
    let delta = sample_track(track, time);
    apply_piece_delta(&rest, Vec3::from_array(track.pivot), &delta)
}

/// Times at which the clip must be sampled for export. Ease segments are
/// subdivided so glTF LINEAR interpolation keeps the eased curve.
pub fn export_sample_times(clip: &PieceAnimationClip) -> Vec<f32> {
    const EASE_STEPS: usize = 8;
    let mut times: Vec<f32> = Vec::new();
    for track in &clip.tracks {
        for (i, key) in track.keyframes.iter().enumerate() {
            times.push(key.time);
            if key.interpolation == PieceInterpolation::Ease
                && let Some(next) = track.keyframes.get(i + 1)
            {
                let span = next.time - key.time;
                if span > 1e-4 {
                    for step in 1..EASE_STEPS {
                        times.push(key.time + span * step as f32 / EASE_STEPS as f32);
                    }
                }
            }
        }
    }
    times.push(0.0);
    times.push(clip.duration);
    times.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    times.dedup_by(|a, b| (*a - *b).abs() < 1e-5);
    times
}

/// Playback time after `dt`: returns `(time, finished)`.
pub fn advance_playback(time: f32, dt: f32, speed: f32, duration: f32, loop_: bool) -> (f32, bool) {
    let duration = duration.max(MIN_PIECE_CLIP_DURATION_S);
    let mut next = time + dt * speed;
    if loop_ {
        next = next.rem_euclid(duration);
        return (next, false);
    }
    if speed < 0.0 && next <= 0.0 {
        return (0.0, true);
    }
    if speed >= 0.0 && next >= duration {
        return (duration, true);
    }
    (next.clamp(0.0, duration), false)
}

impl State {
    pub fn piece_clip(&self, clip_id: &str) -> Option<&PieceAnimationClip> {
        self.piece_clips.iter().find(|clip| clip.id == clip_id)
    }

    pub fn find_piece_clip_for_entity(&self, entity_id: EntityId) -> Option<&PieceAnimationClip> {
        self.piece_clips
            .iter()
            .find(|clip| {
                clip.tracks
                    .first()
                    .is_some_and(|t| t.entity_id == entity_id)
            })
            .or_else(|| {
                self.piece_clips
                    .iter()
                    .find(|clip| clip.tracks.iter().any(|t| t.entity_id == entity_id))
            })
    }

    /// Applies a clip snapshot (undo/redo, scene load) and notifies the editor.
    pub(crate) fn set_piece_clips_silent(&mut self, clips: Vec<PieceAnimationClip>) {
        self.stop_all_piece_playbacks(true);
        let mut clips = clips;
        clips.truncate(MAX_PIECE_CLIPS);
        for clip in &mut clips {
            sanitize_clip(clip);
        }
        self.piece_clips = clips;
    }

    pub fn emit_piece_animations_changed(&self) {
        send_event(&EngineEvent::PieceAnimationsChanged {
            clips: self.piece_clips.clone(),
        });
    }

    /// Upserts a clip. Optionally records an undo step (editor edits).
    pub fn set_piece_animation_clip(&mut self, mut clip: PieceAnimationClip, track_undo: bool) {
        if clip.id.trim().is_empty() {
            log::warn!("[piece_anim] clip sin id ignorado");
            return;
        }
        let existing = self.piece_clips.iter().find(|c| c.id == clip.id).cloned();
        for track in &mut clip.tracks {
            let Some(transform) = self.world.get::<Transform>(track.entity_id).cloned() else {
                log::warn!(
                    "[piece_anim] entidad desconocida {} en clip '{}'",
                    track.entity_id,
                    clip.id
                );
                return;
            };
            if let Some(prev) = existing
                .as_ref()
                .and_then(|c| c.tracks.iter().find(|t| t.entity_id == track.entity_id))
            {
                track.rest_position = prev.rest_position;
                track.rest_rotation = prev.rest_rotation;
                track.rest_scale = prev.rest_scale;
            } else {
                track.rest_position = transform.position.to_array();
                track.rest_rotation = [
                    transform.rotation.x,
                    transform.rotation.y,
                    transform.rotation.z,
                    transform.rotation.w,
                ];
                track.rest_scale = transform.scale.to_array();
            }
        }
        sanitize_clip(&mut clip);
        let before = self.piece_clips.clone();
        if let Some(stored) = self.piece_clips.iter_mut().find(|c| c.id == clip.id) {
            *stored = clip;
        } else if self.piece_clips.len() < MAX_PIECE_CLIPS {
            self.piece_clips.push(clip);
        } else {
            log::warn!("[piece_anim] límite de clips alcanzado ({MAX_PIECE_CLIPS})");
            return;
        }
        let after = self.piece_clips.clone();
        if track_undo && !self.is_applying_undo && before != after {
            self.push_undo_piece_animations(before, after);
        }
        self.emit_piece_animations_changed();
    }

    pub fn remove_piece_animation_clip(&mut self, clip_id: &str, track_undo: bool) {
        let before = self.piece_clips.clone();
        self.piece_clips.retain(|clip| clip.id != clip_id);
        if self.piece_clips.len() == before.len() {
            return;
        }
        self.piece_clips.shrink_to_fit();
        self.piece_playbacks.remove(clip_id);
        let after = self.piece_clips.clone();
        if track_undo && !self.is_applying_undo {
            self.push_undo_piece_animations(before, after);
        }
        self.emit_piece_animations_changed();
    }

    fn push_undo_piece_animations(
        &mut self,
        before: Vec<PieceAnimationClip>,
        after: Vec<PieceAnimationClip>,
    ) {
        self.redo_stack.clear();
        self.undo_stack
            .push(crate::engine3d::engine::UndoAction::RestorePieceAnimations { before, after });
        self.sync_editor_scenes_undo_dirty_to_renderer();
    }

    pub fn apply_piece_animations_undo(&mut self, clips: Vec<PieceAnimationClip>) {
        self.set_piece_clips_silent(clips);
        self.emit_piece_animations_changed();
    }

    fn snapshot_piece_transforms(&mut self, clip: &PieceAnimationClip) {
        if self.piece_preview_snapshot.is_some() {
            return;
        }
        let mut saved: HashMap<EntityId, SavedPieceTransform> = HashMap::new();
        for track in &clip.tracks {
            if saved.contains_key(&track.entity_id) {
                continue;
            }
            if let Some(t) = self.world.get::<Transform>(track.entity_id) {
                saved.insert(
                    track.entity_id,
                    SavedPieceTransform {
                        position: t.position.to_array(),
                        rotation: [t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w],
                        scale: t.scale.to_array(),
                    },
                );
            }
        }
        self.piece_preview_snapshot = Some(saved);
    }

    fn restore_piece_preview_snapshot(&mut self) {
        let Some(saved) = self.piece_preview_snapshot.take() else {
            return;
        };
        let mut moved = Vec::new();
        for (id, t) in saved {
            if let Some(transform) = self.world.get_mut::<Transform>(id) {
                transform.position = Vec3::from_array(t.position);
                transform.rotation = sanitize_quat(t.rotation);
                transform.scale = Vec3::from_array(t.scale);
                moved.push(id);
            }
        }
        for id in moved {
            self.sync_attached_children_of(id);
        }
    }

    /// Starts playback of `clip_id` (or stops all when `stop`). `preview` marks
    /// the editor timeline preview, whose transforms are restored on stop.
    pub fn play_piece_animation_clip(
        &mut self,
        clip_id: &str,
        reverse: bool,
        preview: bool,
        entity_id: Option<EntityId>,
    ) {
        let Some(clip) = self.piece_clip(clip_id).cloned() else {
            // Fallback: a GLB imported as model asset stores node animations as model clips.
            if let Some(entity) = entity_id
                && self.model_animation_bindings.contains_key(&entity)
            {
                if reverse {
                    log::warn!(
                        "[piece_anim] reverse no soportado para clip de modelo '{clip_id}', reproduciendo hacia adelante"
                    );
                }
                self.play_model_clip(entity, clip_id, false);
                return;
            }
            log::warn!("[piece_anim] clip inexistente: '{clip_id}'");
            return;
        };
        if let Some(entity) = entity_id
            && !clip.tracks.iter().any(|t| t.entity_id == entity)
        {
            log::warn!("[piece_anim] la entidad {entity} no pertenece al clip '{clip_id}'");
            return;
        }
        if preview && self.preview_playing {
            return;
        }
        if preview {
            self.stop_piece_playbacks(None, true);
            self.snapshot_piece_transforms(&clip);
        }
        let backward = clip.reverse ^ reverse;
        let time = if backward { clip.duration } else { 0.0 };
        self.piece_playbacks.insert(
            clip.id.clone(),
            PieceClipPlayback {
                clip_id: clip.id.clone(),
                time,
                speed: if backward { -1.0 } else { 1.0 },
                playing: true,
            },
        );
    }

    /// Holds the clip at `time` (editor timeline scrubbing). Preview transforms
    /// are snapshotted so stopping restores the scene.
    pub fn scrub_piece_animation_clip(&mut self, clip_id: &str, time: f32) {
        if self.preview_playing {
            return;
        }
        let Some(clip) = self.piece_clip(clip_id).cloned() else {
            return;
        };
        self.stop_piece_playbacks(None, true);
        self.snapshot_piece_transforms(&clip);
        let time = if time.is_finite() {
            time.clamp(0.0, clip.duration)
        } else {
            0.0
        };
        self.piece_playbacks.insert(
            clip.id.clone(),
            PieceClipPlayback {
                clip_id: clip.id.clone(),
                time,
                speed: 0.0,
                playing: false,
            },
        );
        self.apply_piece_playback_at(&clip, time);
    }

    /// Stops one clip or all clips. Preview playbacks restore the saved
    /// transforms; play-mode clips return their pieces to the rest pose.
    pub fn stop_piece_playbacks(&mut self, clip_id: Option<&str>, restore_preview: bool) {
        let mut stopped: Vec<PieceClipPlayback> = Vec::new();
        if let Some(id) = clip_id {
            if let Some(state) = self.piece_playbacks.remove(id) {
                stopped.push(state);
            }
        } else {
            stopped.extend(self.piece_playbacks.drain().map(|(_, state)| state));
        }
        if restore_preview && self.piece_preview_snapshot.is_some() {
            self.restore_piece_preview_snapshot();
            return;
        }
        for playback in stopped {
            if let Some(clip) = self.piece_clip(&playback.clip_id).cloned() {
                for track in &clip.tracks {
                    let rest = track.rest_transform();
                    if let Some(transform) = self.world.get_mut::<Transform>(track.entity_id) {
                        *transform = rest;
                    }
                }
                for track in &clip.tracks {
                    self.sync_attached_children_of(track.entity_id);
                }
            }
        }
    }

    pub fn stop_all_piece_playbacks(&mut self, restore_preview: bool) {
        self.stop_piece_playbacks(None, restore_preview);
        if restore_preview {
            self.restore_piece_preview_snapshot();
        }
    }

    fn apply_piece_playback_at(&mut self, clip: &PieceAnimationClip, time: f32) {
        let mut moved = Vec::with_capacity(clip.tracks.len());
        for track in &clip.tracks {
            let transform = sample_track_transform(track, time);
            if let Some(current) = self.world.get_mut::<Transform>(track.entity_id) {
                *current = transform;
                moved.push(track.entity_id);
            }
        }
        for id in moved {
            self.sync_attached_children_of(id);
        }
        // Pieces with their own track always follow the track, even when they
        // are attached children of another animated piece.
        for track in &clip.tracks {
            let transform = sample_track_transform(track, time);
            if let Some(current) = self.world.get_mut::<Transform>(track.entity_id) {
                *current = transform;
            }
        }
    }

    /// Advances piece clip playback. Called every tick: play-mode clips while
    /// `preview_playing`, preview clips while editing.
    pub fn update_piece_animations(&mut self, dt: f32) {
        if self.piece_playbacks.is_empty() {
            return;
        }
        let mut ids: Vec<String> = self.piece_playbacks.keys().cloned().collect();
        ids.sort();
        for clip_id in ids {
            let Some(clip) = self.piece_clip(&clip_id).cloned() else {
                self.piece_playbacks.remove(&clip_id);
                continue;
            };
            let Some(playback) = self.piece_playbacks.get_mut(&clip_id) else {
                continue;
            };
            if !playback.playing || playback.speed == 0.0 {
                continue;
            }
            let (next, finished) = advance_playback(
                playback.time,
                dt.max(0.0),
                playback.speed,
                clip.duration,
                clip.loop_,
            );
            playback.time = next;
            if finished {
                playback.playing = false;
                playback.speed = 0.0;
            }
            let time = playback.time;
            self.apply_piece_playback_at(&clip, time);
        }
    }

    /// Resets preview/clip state before entering play mode: the authored scene
    /// transforms are restored so play always starts from the saved pose.
    pub fn reset_piece_animations_for_play(&mut self) {
        self.stop_all_piece_playbacks(true);
        self.piece_playbacks.clear();
        for clip in &self.piece_clips {
            for track in &clip.tracks {
                let rest = track.rest_transform();
                if let Some(transform) = self.world.get_mut::<Transform>(track.entity_id) {
                    *transform = rest;
                }
            }
        }
    }

    /// Stops play-mode clips and restores the rest pose when leaving play.
    pub fn end_play_piece_animations(&mut self) {
        self.stop_all_piece_playbacks(true);
    }
}

#[cfg(test)]
#[path = "piece_animation_tests.rs"]
mod tests;
