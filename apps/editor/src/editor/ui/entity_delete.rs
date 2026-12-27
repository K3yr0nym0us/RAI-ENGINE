//! Entity deletion shared by the properties window and the viewport menu:
//! protection rules, confirmation content and the resulting commands.

use serde_json::{Value, json};

use crate::editor::cli::Locale;
use crate::editor::entity_properties::{ConfirmAction, ConfirmDialog};
use crate::editor::i18n::tr;

/// An entity the user asked to delete.
#[derive(Debug, Clone)]
pub(crate) struct DeleteTarget {
    pub id: u64,
    pub name: String,
    /// Why it cannot be deleted (catalog key), if it cannot.
    pub blocked: Option<&'static str>,
}

/// State of a delete button: always visible, disabled for Player and camera.
pub(crate) fn delete_button(is_player: bool, is_camera: bool) -> (bool, &'static str) {
    if is_player {
        (false, "The player cannot be deleted")
    } else if is_camera {
        (false, "The camera cannot be deleted")
    } else {
        (true, "Delete")
    }
}

/// Catalog reason for a protection reported by the engine.
pub(crate) fn protection_reason(protection: &str) -> &'static str {
    match protection {
        "camera" => "The camera cannot be deleted",
        _ => delete_button(true, false).1,
    }
}

fn confirm_label(locale: Locale) -> String {
    format!("{} {}", tr(locale, "Yes,"), tr(locale, "delete"))
}

/// Confirmation of the delete button of one entity (no undo).
/// The sun is only hidden, so its deletion can be undone.
pub(crate) fn single_dialog(locale: Locale, id: u64, is_sun: bool) -> ConfirmDialog {
    ConfirmDialog {
        title: tr(locale, "Confirm action").to_string(),
        message: format!(
            "{}\n\n{}",
            tr(locale, "Are you sure you want to delete this entity?"),
            tr(
                locale,
                if is_sun {
                    "You can undo this with Ctrl+Z."
                } else {
                    "This action cannot be undone."
                }
            )
        ),
        confirm_label: confirm_label(locale),
        action: ConfirmAction::RemoveEntity(id),
    }
}

/// Confirmation of the delete button of a particle emitter or liquid source.
/// Their ids are `u64`, outside the entity id range `remove_entity` accepts.
pub(crate) fn emitter_dialog(locale: Locale, id: u64, material: &str) -> ConfirmDialog {
    ConfirmDialog {
        action: ConfirmAction::RemoveEmitter {
            id,
            liquid_source: material == "liquid_cube",
            mass_water: material == "mass_water",
        },
        ..single_dialog(locale, id, false)
    }
}

/// Confirmation for a set of entities, removed as one undoable step. Protected
/// ones are listed with their reason and left out; an empty `confirm_label`
/// means nothing can be deleted.
pub(crate) fn group_dialog(locale: Locale, targets: &[DeleteTarget]) -> ConfirmDialog {
    let mut allowed = Vec::new();
    let mut blocked = String::new();
    for target in targets {
        match target.blocked {
            Some(reason) => {
                blocked.push_str(&format!("\n• {}: {}", target.name, tr(locale, reason)));
            }
            None => allowed.push(target.id),
        }
    }
    let mut message = String::new();
    if !allowed.is_empty() {
        message = if targets.len() == 1 {
            tr(locale, "Are you sure you want to delete this entity?").to_string()
        } else {
            format!(
                "{} {} {}?",
                tr(locale, "Are you sure you want to delete"),
                allowed.len(),
                tr(locale, "entities")
            )
        };
        message.push_str("\n\n");
        message.push_str(tr(locale, "You can undo this with Ctrl+Z."));
    }
    if !blocked.is_empty() {
        if !message.is_empty() {
            message.push_str("\n\n");
        }
        message.push_str(tr(locale, "These cannot be deleted:"));
        message.push_str(&blocked);
    }
    ConfirmDialog {
        title: tr(locale, "Confirm action").to_string(),
        message,
        confirm_label: if allowed.is_empty() {
            String::new()
        } else {
            confirm_label(locale)
        },
        action: ConfirmAction::RemoveMultiple(allowed),
    }
}

/// Engine command of a confirmed deletion.
pub(crate) fn delete_command(action: &ConfirmAction) -> Option<Value> {
    match action {
        ConfirmAction::RemoveEntity(id) => Some(json!({ "cmd": "remove_entity", "id": id })),
        ConfirmAction::RemoveMultiple(ids) => Some(json!({ "cmd": "delete_entities", "ids": ids })),
        ConfirmAction::RemoveEmitter {
            id,
            liquid_source,
            mass_water,
        } => {
            let cmd = if *mass_water {
                "remove_mass_water"
            } else if *liquid_source {
                "remove_water_source"
            } else {
                "remove_particle_emitter"
            };
            Some(json!({ "cmd": cmd, "id": id }))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(id: u64, is_player: bool) -> DeleteTarget {
        let blocked = is_player.then(|| protection_reason("player"));
        DeleteTarget {
            id,
            name: format!("e{id}"),
            blocked,
        }
    }

    #[test]
    fn protected_entities_are_listed_and_left_out() {
        let dialog = group_dialog(Locale::parse("en"), &[target(1, false), target(2, true)]);
        assert!(dialog.message.contains("e2"));
        assert_eq!(
            delete_command(&dialog.action),
            Some(json!({ "cmd": "delete_entities", "ids": [1] }))
        );
    }

    #[test]
    fn deleting_an_emitter_sends_a_command_the_engine_parses() {
        let id = 6_917_529_027_641_081_857;
        for (material, cmd) in [
            ("fire", "remove_particle_emitter"),
            ("liquid_cube", "remove_water_source"),
            ("mass_water", "remove_mass_water"),
        ] {
            let dialog = emitter_dialog(Locale::parse("en"), id, material);
            let command = delete_command(&dialog.action).expect("command");
            assert_eq!(command, json!({ "cmd": cmd, "id": id }));
            assert!(rai_engine_3d::ipc::parse_command(&command).is_some());
        }
        // Why it cannot travel as an entity: entity ids are `u32`.
        let entity = delete_command(&ConfirmAction::RemoveEntity(id)).expect("command");
        assert!(rai_engine_3d::ipc::parse_command(&entity).is_none());
    }

    #[test]
    fn only_protected_entities_offer_no_confirmation() {
        let dialog = group_dialog(Locale::parse("en"), &[target(2, true)]);
        assert!(dialog.confirm_label.is_empty());
    }
}
