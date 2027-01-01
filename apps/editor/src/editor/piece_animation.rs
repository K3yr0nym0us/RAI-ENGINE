//! Editor-side authoring state of the 3D piece animation timeline (doors,
//! lids, drawers...). Clips live in `ProjectState.piece_animations` (manifest
//! key `pieceAnimations`) and are kept in sync with the engine, which owns
//! sampling, preview playback and undo.

use glam::{Quat, Vec3};
use serde_json::{Value, json};

use crate::editor::project_state::ProjectState;
use rai_engine_3d::config_3d::piece_animation::{
    MAX_PIECE_CLIP_DURATION_S, MAX_PIECE_CLIPS, MAX_PIECE_KEYFRAMES_PER_TRACK,
    MAX_PIECE_TRACKS_PER_CLIP, MIN_PIECE_CLIP_DURATION_S, PieceAnimationClip, PieceInterpolation,
    PieceKeyframe, PieceTrack,
};

use crate::editor::app::EditorApp;

/// Timeline panel UI state (not saved).
#[derive(Debug, Clone, Default)]
pub struct TimelineState {
    pub open: bool,
    pub selected_clip: Option<String>,
    pub selected_track: Option<u32>,
    pub selected_key: Option<usize>,
    pub time: f32,
    pub playing: bool,
    /// Clip edited locally while dragging a keyframe; sent on drag stop.
    pub pending_sync: Option<String>,
}

pub(crate) fn clips_from_state(state: &ProjectState) -> Vec<PieceAnimationClip> {
    let mut clips: Vec<PieceAnimationClip> = Vec::new();
    for value in state.piece_animations.iter() {
        if let Ok(clip) = serde_json::from_value::<PieceAnimationClip>(value.clone())
            && !clip.id.trim().is_empty()
        {
            clips.push(clip);
        }
    }
    clips
}

pub(crate) fn load_clips(app: &EditorApp) -> Vec<PieceAnimationClip> {
    clips_from_state(&app.project_state)
}

pub(crate) fn store_clips(app: &mut EditorApp, clips: &[PieceAnimationClip]) {
    app.project_state.piece_animations = clips
        .iter()
        .filter_map(|clip| serde_json::to_value(clip).ok())
        .collect();
}

pub(crate) fn find_clip(app: &EditorApp, clip_id: &str) -> Option<PieceAnimationClip> {
    load_clips(app).into_iter().find(|clip| clip.id == clip_id)
}

fn sanitize(clip: &mut PieceAnimationClip) {
    if clip.duration.is_nan() || clip.duration <= 0.0 {
        clip.duration = 1.0;
    }
    clip.duration = clip
        .duration
        .clamp(MIN_PIECE_CLIP_DURATION_S, MAX_PIECE_CLIP_DURATION_S);
    clip.tracks.truncate(MAX_PIECE_TRACKS_PER_CLIP);
    for track in &mut clip.tracks {
        track.keyframes.sort_by(|a, b| {
            a.time
                .partial_cmp(&b.time)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        track.keyframes.truncate(MAX_PIECE_KEYFRAMES_PER_TRACK);
        for key in &mut track.keyframes {
            key.time = key.time.clamp(0.0, clip.duration);
        }
    }
}

/// Writes `clips` to the project state and sends the engine commands.
fn commit(app: &mut EditorApp, clips: Vec<PieceAnimationClip>, commands: Vec<Value>) {
    store_clips(app, &clips);
    for command in commands {
        app.send_engine(command);
    }
}

fn set_command(clip: &PieceAnimationClip, track_undo: bool) -> Value {
    json!({
        "cmd": "set_piece_animation",
        "clip": serde_json::to_value(clip).unwrap_or(Value::Null),
        "track_undo": track_undo,
    })
}

/// Creates a new clip (stable resource id `anim_...`) and selects it.
pub(crate) fn create_clip(app: &mut EditorApp, name: &str) -> Option<String> {
    let mut clips = load_clips(app);
    if clips.len() >= MAX_PIECE_CLIPS {
        return None;
    }
    let name = name.trim();
    let name = if name.is_empty() {
        "Animation".to_string()
    } else {
        name.to_string()
    };
    let id = rai_engine_core::resource_id::new_resource_id("anim");
    let mut clip = PieceAnimationClip {
        id: id.clone(),
        name,
        duration: 1.0,
        loop_: false,
        reverse: false,
        tracks: Vec::new(),
    };
    sanitize(&mut clip);
    clips.push(clip.clone());
    app.timeline.selected_clip = Some(id.clone());
    app.timeline.selected_track = None;
    app.timeline.selected_key = None;
    app.timeline.time = 0.0;
    app.timeline.playing = false;
    commit(app, clips, vec![set_command(&clip, true)]);
    Some(id)
}

pub(crate) fn delete_clip(app: &mut EditorApp, clip_id: &str) {
    let clips: Vec<PieceAnimationClip> = load_clips(app)
        .into_iter()
        .filter(|clip| clip.id != clip_id)
        .collect();
    stop_timeline_preview(app);
    if app.timeline.selected_clip.as_deref() == Some(clip_id) {
        app.timeline.selected_clip = clips.first().map(|clip| clip.id.clone());
        app.timeline.selected_track = None;
        app.timeline.selected_key = None;
        app.timeline.time = 0.0;
    }
    commit(
        app,
        clips,
        vec![json!({ "cmd": "remove_piece_animation", "id": clip_id, "track_undo": true })],
    );
}

pub(crate) fn rename_clip(app: &mut EditorApp, clip_id: &str, name: &str) {
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    edit_clip(app, clip_id, |clip| clip.name = name.to_string());
}

pub(crate) fn set_clip_duration(app: &mut EditorApp, clip_id: &str, duration: f32) {
    edit_clip(app, clip_id, |clip| {
        clip.duration = duration;
    });
}

pub(crate) fn set_clip_flags(
    app: &mut EditorApp,
    clip_id: &str,
    loop_: Option<bool>,
    reverse: Option<bool>,
) {
    edit_clip(app, clip_id, |clip| {
        if let Some(loop_) = loop_ {
            clip.loop_ = loop_;
        }
        if let Some(reverse) = reverse {
            clip.reverse = reverse;
        }
    });
}

fn edit_clip(app: &mut EditorApp, clip_id: &str, edit: impl FnOnce(&mut PieceAnimationClip)) {
    let mut clips = load_clips(app);
    let Some(clip) = clips.iter_mut().find(|clip| clip.id == clip_id) else {
        return;
    };
    edit(clip);
    let mut clip = clip.clone();
    sanitize(&mut clip);
    let command = set_command(&clip, true);
    if let Some(slot) = clips.iter_mut().find(|c| c.id == clip_id) {
        *slot = clip;
    }
    commit(app, clips, vec![command]);
}

/// Adds the selected entity as a piece track (rest pose captured from the
/// current selection transform; identity pose when it is not selected).
pub(crate) fn add_selected_piece(app: &mut EditorApp, clip_id: &str) -> bool {
    let Some(selected) = app.selected_entity.clone() else {
        return false;
    };
    add_piece_track(
        app,
        clip_id,
        selected.id as u32,
        selected.position,
        selected.rotation,
        selected.scale,
    );
    true
}

/// Adds all currently selected pieces (multi-selection when present).
pub(crate) fn add_selected_pieces(app: &mut EditorApp, clip_id: &str) -> usize {
    let mut ids: Vec<u32> = app
        .entity_properties
        .multi_ids
        .iter()
        .map(|id| *id as u32)
        .collect();
    if ids.is_empty() {
        if let Some(selected) = app.selected_entity.clone() {
            ids.push(selected.id as u32);
        }
    }
    let mut added = 0usize;
    for entity_id in ids {
        let before = find_clip(app, clip_id).map(|c| c.tracks.len()).unwrap_or(0);
        let (position, rotation, scale) = if let Some(selected) = app.selected_entity.as_ref() {
            if selected.id as u32 == entity_id {
                (selected.position, selected.rotation, selected.scale)
            } else {
                ([0.0; 3], [0.0, 0.0, 0.0, 1.0], [1.0; 3])
            }
        } else {
            ([0.0; 3], [0.0, 0.0, 0.0, 1.0], [1.0; 3])
        };
        add_piece_track(app, clip_id, entity_id, position, rotation, scale);
        let after = find_clip(app, clip_id).map(|c| c.tracks.len()).unwrap_or(0);
        if after > before {
            added += 1;
        }
    }
    added
}

pub(crate) fn add_piece_track(
    app: &mut EditorApp,
    clip_id: &str,
    entity_id: u32,
    rest_position: [f32; 3],
    rest_rotation: [f32; 4],
    rest_scale: [f32; 3],
) {
    edit_clip(app, clip_id, |clip| {
        if clip.tracks.iter().any(|track| track.entity_id == entity_id) {
            return;
        }
        if clip.tracks.len() >= MAX_PIECE_TRACKS_PER_CLIP {
            return;
        }
        let quat = if rest_rotation.iter().all(|v| v.is_finite()) {
            Quat::from_array(rest_rotation).normalize()
        } else {
            Quat::IDENTITY
        };
        clip.tracks.push(PieceTrack {
            entity_id,
            pivot: [0.0; 3],
            keyframes: vec![PieceKeyframe::default()],
            rest_position,
            rest_rotation: quat.to_array(),
            rest_scale,
        });
    });
    app.timeline.selected_track = Some(entity_id);
    app.timeline.selected_key = Some(0);
}

pub(crate) fn remove_piece_track(app: &mut EditorApp, clip_id: &str, entity_id: u32) {
    edit_clip(app, clip_id, |clip| {
        clip.tracks.retain(|track| track.entity_id != entity_id);
    });
    if app.timeline.selected_track == Some(entity_id) {
        app.timeline.selected_track = None;
        app.timeline.selected_key = None;
    }
}

pub(crate) fn set_track_pivot(app: &mut EditorApp, clip_id: &str, entity_id: u32, pivot: [f32; 3]) {
    edit_clip(app, clip_id, |clip| {
        if let Some(track) = clip.tracks.iter_mut().find(|t| t.entity_id == entity_id) {
            track.pivot = pivot;
        }
    });
}

/// Delta of the current selected entity transform relative to the track rest.
fn selected_delta(app: &EditorApp, track: &PieceTrack) -> Option<([f32; 3], [f32; 4], [f32; 3])> {
    let selected = app.selected_entity.as_ref()?;
    if selected.id as u32 != track.entity_id {
        return None;
    }
    let rest_pos = Vec3::from_array(track.rest_position);
    let rest_rot = Quat::from_array(track.rest_rotation).normalize();
    let rest_scale = Vec3::from_array(track.rest_scale);
    let cur_pos = Vec3::from_array(selected.position);
    let cur_rot = Quat::from_array(selected.rotation).normalize();
    let cur_scale = Vec3::from_array(selected.scale);
    let position = (cur_pos - rest_pos).to_array();
    let rotation = (cur_rot * rest_rot.inverse()).normalize().to_array();
    let scale = Vec3::new(
        if rest_scale.x.abs() > 1e-6 {
            cur_scale.x / rest_scale.x
        } else {
            1.0
        },
        if rest_scale.y.abs() > 1e-6 {
            cur_scale.y / rest_scale.y
        } else {
            1.0
        },
        if rest_scale.z.abs() > 1e-6 {
            cur_scale.z / rest_scale.z
        } else {
            1.0
        },
    )
    .to_array();
    Some((position, rotation, scale))
}

/// Adds (or replaces) a keyframe at `time` with the selected piece pose.
pub(crate) fn add_keyframe_from_selection(
    app: &mut EditorApp,
    clip_id: &str,
    entity_id: u32,
    time: f32,
    interpolation: PieceInterpolation,
) -> bool {
    let clips = load_clips(app);
    let Some(clip) = clips.iter().find(|clip| clip.id == clip_id) else {
        return false;
    };
    let Some(track) = clip.tracks.iter().find(|t| t.entity_id == entity_id) else {
        return false;
    };
    let (position, rotation, scale) =
        selected_delta(app, track).unwrap_or(([0.0; 3], [0.0, 0.0, 0.0, 1.0], [1.0; 3]));
    let duration = clip.duration;
    let time = time.clamp(0.0, duration);
    upsert_keyframe(
        app,
        clip_id,
        entity_id,
        PieceKeyframe {
            time,
            position,
            rotation,
            scale,
            interpolation,
        },
    );
    // Return the piece to rest after capturing the keyframe so the scene is not left moved.
    stop_timeline_preview(app);
    app.timeline.time = time;
    true
}

fn upsert_keyframe(
    app: &mut EditorApp,
    clip_id: &str,
    entity_id: u32,
    key: PieceKeyframe,
) -> Option<usize> {
    let mut index_after = None;
    edit_clip(app, clip_id, |clip| {
        let Some(track) = clip.tracks.iter_mut().find(|t| t.entity_id == entity_id) else {
            return;
        };
        if let Some(existing) = track
            .keyframes
            .iter_mut()
            .find(|k| (k.time - key.time).abs() < 1e-3)
        {
            *existing = key.clone();
        } else {
            if track.keyframes.len() >= MAX_PIECE_KEYFRAMES_PER_TRACK {
                return;
            }
            track.keyframes.push(key.clone());
        }
        track.keyframes.sort_by(|a, b| {
            a.time
                .partial_cmp(&b.time)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        index_after = track
            .keyframes
            .iter()
            .position(|k| (k.time - key.time).abs() < 1e-3);
    });
    if index_after.is_some() {
        app.timeline.selected_track = Some(entity_id);
        app.timeline.selected_key = index_after;
    }
    index_after
}

/// Adds a keyframe with explicit deltas (MCP / scripted authoring).
pub(crate) fn add_keyframe_explicit(
    app: &mut EditorApp,
    clip_id: &str,
    entity_id: u32,
    key: PieceKeyframe,
) -> bool {
    let clips = load_clips(app);
    let Some(clip) = clips.iter().find(|clip| clip.id == clip_id) else {
        return false;
    };
    if !clip.tracks.iter().any(|track| track.entity_id == entity_id) {
        return false;
    }
    upsert_keyframe(app, clip_id, entity_id, key).is_some()
}

pub(crate) fn delete_keyframe(
    app: &mut EditorApp,
    clip_id: &str,
    entity_id: u32,
    key_index: usize,
) {
    edit_clip(app, clip_id, |clip| {
        if let Some(track) = clip.tracks.iter_mut().find(|t| t.entity_id == entity_id) {
            if key_index < track.keyframes.len() {
                track.keyframes.remove(key_index);
            }
        }
    });
    app.timeline.selected_key = None;
}

/// Moves a keyframe during a drag (local state only; commit on drag stop).
pub(crate) fn move_keyframe_local(
    app: &mut EditorApp,
    clip_id: &str,
    entity_id: u32,
    key_index: usize,
    time: f32,
) -> Option<usize> {
    let mut clips = load_clips(app);
    let clip = clips.iter_mut().find(|clip| clip.id == clip_id)?;
    let duration = clip.duration;
    let track = clip.tracks.iter_mut().find(|t| t.entity_id == entity_id)?;
    let key = track.keyframes.get_mut(key_index)?;
    key.time = time.clamp(0.0, duration);
    let moved_time = key.time;
    track.keyframes.sort_by(|a, b| {
        a.time
            .partial_cmp(&b.time)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let new_index = track
        .keyframes
        .iter()
        .position(|k| (k.time - moved_time).abs() < 1e-4);
    store_clips(app, &clips);
    app.timeline.pending_sync = Some(clip_id.to_string());
    new_index
}

/// Sends the locally dragged clip to the engine (single undo step).
pub(crate) fn commit_pending_keyframe_move(app: &mut EditorApp, clip_id: &str) {
    if app.timeline.pending_sync.take().as_deref() != Some(clip_id) {
        return;
    }
    if let Some(clip) = find_clip(app, clip_id) {
        app.send_engine(set_command(&clip, true));
    }
}

pub(crate) fn set_keyframe_interpolation(
    app: &mut EditorApp,
    clip_id: &str,
    entity_id: u32,
    key_index: usize,
    interpolation: PieceInterpolation,
) {
    edit_clip(app, clip_id, |clip| {
        if let Some(track) = clip.tracks.iter_mut().find(|t| t.entity_id == entity_id)
            && let Some(key) = track.keyframes.get_mut(key_index)
        {
            key.interpolation = interpolation;
        }
    });
}

/// Request preview playback or stop (editor timeline).
pub(crate) fn play_timeline_preview(app: &mut EditorApp, clip_id: &str, reverse: bool) {
    app.timeline.playing = true;
    app.send_engine(json!({
        "cmd": "play_piece_animation",
        "clip_id": clip_id,
        "reverse": reverse,
        "preview": true,
    }));
}

/// Stops the editor preview and restores the piece transforms.
pub(crate) fn stop_timeline_preview(app: &mut EditorApp) {
    if !app.timeline.playing && app.timeline.pending_sync.is_none() {
        // Still send stop: the timeline may hold a scrubbed pose.
    }
    app.timeline.playing = false;
    app.send_engine(json!({
        "cmd": "stop_piece_animation",
        "preview": true,
    }));
}

pub(crate) fn scrub_timeline(app: &mut EditorApp, clip_id: &str, time: f32) {
    app.timeline.time = time;
    app.timeline.playing = false;
    app.send_engine(json!({
        "cmd": "scrub_piece_animation",
        "clip_id": clip_id,
        "time": time,
    }));
}

/// Applies a `piece_animations_changed` engine event (edits, undo/redo, load).
pub(crate) fn apply_clips_event(app: &mut EditorApp, event: &Value) {
    let Some(list) = event.get("clips").and_then(Value::as_array) else {
        return;
    };
    let clips: Vec<PieceAnimationClip> = list
        .iter()
        .filter_map(|value| serde_json::from_value::<PieceAnimationClip>(value.clone()).ok())
        .collect();
    store_clips(app, &clips);
    if let Some(selected) = app.timeline.selected_clip.as_deref()
        && !clips.iter().any(|clip| clip.id == selected)
    {
        app.timeline.selected_clip = clips.first().map(|clip| clip.id.clone());
        app.timeline.selected_track = None;
        app.timeline.selected_key = None;
        app.timeline.time = 0.0;
        app.timeline.playing = false;
    }
}
