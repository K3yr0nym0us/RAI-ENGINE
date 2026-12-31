//! Pure rules of the progressive scene load: what must exist before the first
//! frame, in which order the rest arrives and which commands have to wait.

use glam::Vec3;

use crate::engine3d::ipc::{
    EngineCommand, EngineCommand3dOnly, EngineCommandCommon, EntitiesCommand, SceneCommand,
};

/// Models closer than this (surface distance, metres) load before the first frame.
pub const NEAR_RADIUS: f32 = 30.0;

/// Why an entity can or cannot arrive after the world is already on screen.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EntityFacts {
    /// Moves on its own: dynamic/kinematic body or NPC.
    pub moves: bool,
    /// Scripts, interaction, animations or input bindings.
    pub behaves: bool,
    /// Sockets, bone physics, attachments, projectile, retarget or visual override.
    pub linked: bool,
}

/// Distance from the closest anchor (player, camera) to the model surface.
pub fn surface_distance(position: Vec3, radius: f32, anchors: &[Vec3]) -> f32 {
    anchors
        .iter()
        .map(|anchor| (position.distance(*anchor) - radius).max(0.0))
        .fold(f32::INFINITY, f32::min)
}

/// `radius` is the scaled model size; `None` (unknown) is always essential.
pub fn is_essential(
    facts: EntityFacts,
    position: Vec3,
    radius: Option<f32>,
    anchors: &[Vec3],
) -> bool {
    if facts.moves || facts.behaves || facts.linked {
        return true;
    }
    radius.is_none_or(|radius| surface_distance(position, radius, anchors) <= NEAR_RADIUS)
}

/// Index of the pending item closest to the anchors; ties keep manifest order.
pub fn nearest_index(items: impl Iterator<Item = (Vec3, f32)>, anchors: &[Vec3]) -> Option<usize> {
    items
        .map(|(position, radius)| surface_distance(position, radius, anchors))
        .enumerate()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(index, _)| index)
}

/// Commands that may run while entities are still missing. Everything else
/// (save snapshot, undo, list, edits, scene switch) waits for the whole world.
pub fn runs_while_streaming(cmd: &EngineCommand, hold_play: bool) -> bool {
    match cmd {
        EngineCommand::Common(EngineCommandCommon::SetPreviewPlaying { playing }) => {
            !*playing || !hold_play
        }
        EngineCommand::Common(
            EngineCommandCommon::Ping
            | EngineCommandCommon::Shutdown
            | EngineCommandCommon::Resize { .. }
            | EngineCommandCommon::SetScene { .. }
            | EngineCommandCommon::SetTargetFps { .. }
            | EngineCommandCommon::SetLanguage { .. }
            | EngineCommandCommon::SetFormattingLocale { .. }
            | EngineCommandCommon::SyncUiMenus { .. }
            | EngineCommandCommon::SyncPlayerUiScreens { .. },
        )
        | EngineCommand::Only3d(
            EngineCommand3dOnly::Entities(EntitiesCommand::SyncInteractionTooltips { .. })
            | EngineCommand3dOnly::Scene(SceneCommand::CaptureViewport { .. }),
        ) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::*;

    fn command(json: &str) -> EngineCommand {
        serde_json::from_str(json).expect("command")
    }

    #[test]
    fn pending_models_arrive_nearest_first() {
        let mut items = vec![
            (Vec3::new(200.0, 0.0, 0.0), 1.0),
            (Vec3::new(40.0, 0.0, 0.0), 1.0),
            // Far origin but huge: its surface is the closest.
            (Vec3::new(90.0, 0.0, 0.0), 80.0),
            (Vec3::new(0.0, 0.0, -60.0), 1.0),
        ];
        let anchors = [Vec3::ZERO];
        let mut order = Vec::new();
        while let Some(index) = nearest_index(items.iter().copied(), &anchors) {
            order.push(items.remove(index).0.length() as u32);
        }
        assert_eq!(order, vec![90, 40, 60, 200]);
    }

    #[test]
    fn only_distant_passive_models_are_deferred() {
        let anchors = [Vec3::ZERO, Vec3::new(500.0, 0.0, 0.0)];
        let far = Vec3::new(0.0, 0.0, 100.0);
        let passive = EntityFacts::default();
        assert!(!is_essential(passive, far, Some(2.0), &anchors));
        // Near the player or near the camera.
        assert!(is_essential(
            passive,
            Vec3::new(0.0, 0.0, 10.0),
            Some(2.0),
            &anchors
        ));
        assert!(is_essential(
            passive,
            Vec3::new(510.0, 0.0, 0.0),
            Some(2.0),
            &anchors
        ));
        // A large floor under the player, or a size nobody knows.
        assert!(is_essential(passive, far, Some(90.0), &anchors));
        assert!(is_essential(passive, far, None, &anchors));
        for facts in [
            EntityFacts {
                moves: true,
                ..passive
            },
            EntityFacts {
                behaves: true,
                ..passive
            },
            EntityFacts {
                linked: true,
                ..passive
            },
        ] {
            assert!(is_essential(facts, far, Some(2.0), &anchors));
        }
    }

    #[test]
    fn saving_listing_and_editing_wait_for_the_whole_world() {
        for json in [
            r#"{"cmd":"export_save_snapshot"}"#,
            r#"{"cmd":"list_entities"}"#,
            r#"{"cmd":"undo"}"#,
            r#"{"cmd":"remove_entity","id":1}"#,
            r#"{"cmd":"switch_editor_scene","scene_id":2}"#,
        ] {
            assert!(!runs_while_streaming(&command(json), false), "{json}");
        }
        assert!(runs_while_streaming(&command(r#"{"cmd":"ping"}"#), false));
        let play = command(r#"{"cmd":"set_preview_playing","playing":true}"#);
        assert!(!runs_while_streaming(&play, true));
        assert!(runs_while_streaming(&play, false));
    }
}
