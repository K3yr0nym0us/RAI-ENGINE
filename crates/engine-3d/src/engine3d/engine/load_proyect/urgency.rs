//! Which manifest entities must exist before the first frame (see
//! `engine::scene_stream`).

use std::collections::{HashMap, HashSet};

use glam::Vec3;

use super::paths::is_ball_path;
use super::restore::{build_generic_pending_restore, resolve_saved_entity_transform};
use super::{ActiveSaveView, PendingRestore, ProjectSaveData, SavedEntity3D, State};
use crate::engine3d::assets::model_radius::read_raiasset_radius;
use crate::engine3d::engine::scene_stream::plan::{EntityFacts, is_essential};
use crate::engine3d::engine::scene_stream::{StreamItem, StreamSpawn};

/// Points the near ring is measured from: saved player and saved camera eye.
pub fn load_anchors(state: &State, view: &ActiveSaveView) -> Vec<Vec3> {
    let player = view.player.as_ref().map(|p| Vec3::from_array(p.position));
    let camera = view
        .config_camera
        .as_ref()
        .and_then(|c| c.camera_eye_position)
        .map(Vec3::from_array);
    let anchors: Vec<Vec3> = [player, camera].into_iter().flatten().collect();
    if anchors.is_empty() {
        vec![state.camera_world_position()]
    } else {
        anchors
    }
}

fn entity_facts(
    entity: &SavedEntity3D,
    pending: &PendingRestore,
    hosts: &HashSet<u32>,
) -> EntityFacts {
    let dynamic_ball =
        is_ball_path(&entity.model) && entity.physics_type.as_deref() != Some("static");
    EntityFacts {
        moves: pending.is_npc
            || dynamic_ball
            || (pending.physics_enabled && pending.physics_type != "static"),
        behaves: pending.scripts.as_ref().is_some_and(|s| !s.is_empty())
            || pending.animations.as_ref().is_some_and(|a| !a.is_empty())
            || pending.control_bindings.is_some()
            || pending.interactable.is_some(),
        linked: entity.attach_parent_id.is_some()
            || entity.attach_socket_host_id.is_some()
            || hosts.contains(&entity.id)
            || !entity.sockets.is_empty()
            || !entity.bone_physics.is_empty()
            || entity.category == "projectile"
            || pending.visual_model_path.is_some()
            || pending.retarget_source_model_id.is_some()
            || !pending.retarget_clips.is_empty()
            || pending.retarget_model_wide_source_model_id.is_some(),
    }
}

type QueuedModel<'a> = (String, PendingRestore, &'a SavedEntity3D);

/// Splits the model entities into "load now" and "stream in later".
pub fn split_by_urgency<'a>(
    state: &State,
    view: &ActiveSaveView,
    queue: Vec<QueuedModel<'a>>,
) -> (Vec<QueuedModel<'a>>, Vec<StreamItem>) {
    let anchors = load_anchors(state, view);
    let hosts: HashSet<u32> = view
        .entities
        .iter()
        .chain(view.player.iter())
        .flat_map(|e| [e.attach_parent_id, e.attach_socket_host_id])
        .flatten()
        .collect();
    let mut radii: HashMap<String, Option<f32>> = HashMap::new();
    let mut now = Vec::new();
    let mut later = Vec::new();
    for (model, pending, entity) in queue {
        let base = *radii.entry(model.clone()).or_insert_with(|| {
            let entry = state.imported_model_registry.get(&model)?;
            read_raiasset_radius(&entry.raiasset_path)
        });
        let radius = base.map(|radius| {
            let [x, y, z] = pending.transform.scale;
            radius * x.abs().max(y.abs()).max(z.abs())
        });
        let position = Vec3::from_array(pending.transform.position);
        let facts = entity_facts(entity, &pending, &hosts);
        match radius {
            Some(radius) if !is_essential(facts, position, Some(radius), &anchors) => {
                later.push(StreamItem {
                    model,
                    position,
                    radius,
                    spawn: StreamSpawn::Entity(Box::new(pending)),
                });
            }
            _ => now.push((model, pending, entity)),
        }
    }
    (now, later)
}

/// Scripts or moving things anywhere in the scene: play must not start on a
/// partial world, because they can reach entities that are not there yet.
pub fn scene_needs_full_world(
    state: &State,
    project: &ProjectSaveData,
    view: &ActiveSaveView,
) -> bool {
    let has_text = |source: Option<&str>| source.is_some_and(|s| !s.trim().is_empty());
    let scene_script = project
        .scenes
        .iter()
        .any(|scene| has_text(scene.sceneScriptRhai.as_deref()))
        || state
            .play_scenes
            .scripts
            .values()
            .any(|source| has_text(Some(source)));
    let ui_script = project
        .playerUiScreens
        .iter()
        .chain(project.menuUiScreens.iter())
        .any(|screen| has_text(Some(&screen.script_rhai)));
    if scene_script || ui_script {
        return true;
    }
    let hosts = HashSet::new();
    let player_scripted = view
        .player
        .as_ref()
        .and_then(|p| p.scripts.as_ref())
        .is_some_and(|s| !s.is_empty());
    player_scripted
        || view.entities.iter().any(|entity| {
            let transform = resolve_saved_entity_transform(entity);
            let pending = build_generic_pending_restore(entity, transform, &project.blueprints);
            let facts = entity_facts(entity, &pending, &hosts);
            facts.moves || facts.behaves
        })
}
