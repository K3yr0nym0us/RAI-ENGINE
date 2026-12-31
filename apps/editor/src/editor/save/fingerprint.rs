//! In-memory fingerprint of the exact manifest a save writes.
//!
//! Used only during this process lifetime to tell whether the live project
//! still matches the last successful save.

use serde_json::Value;

use crate::editor::project_state::ProjectState;

use super::manifest::{self, ManifestInput};

/// Deterministic 64-bit FNV-1a hash of a JSON value's canonical encoding.
pub fn document_fingerprint(document: &Value) -> u64 {
    let bytes = serde_json::to_vec(document).unwrap_or_default();
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Fingerprint of the manifest built from the same inputs `write_save` uses.
pub fn manifest_fingerprint(
    engine_scene: &Value,
    state: &ProjectState,
    project_type: &str,
    game_style: &str,
) -> u64 {
    let document = manifest::build_manifest(&ManifestInput {
        engine_scene,
        state,
        project_type,
        game_style,
    });
    document_fingerprint(&document)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn document_fingerprint_tracks_content_changes() {
        let first = json!({ "scenes": [{ "id": 1, "entities": [] }], "i18n": {} });
        let same = first.clone();
        let mut changed = first.clone();
        changed["scenes"][0]["entities"] = json!([{ "id": 2 }]);

        assert_eq!(document_fingerprint(&first), document_fingerprint(&same));
        assert_ne!(document_fingerprint(&first), document_fingerprint(&changed));
    }

    #[test]
    fn manifest_fingerprint_tracks_project_state_changes() {
        let scene = json!({});
        let state = ProjectState::default();
        let base = manifest_fingerprint(&scene, &state, "3D", "first-person");

        let mut changed = state.clone();
        changed.items.push(json!({ "id": "item", "name": "Item" }));
        assert_ne!(
            base,
            manifest_fingerprint(&scene, &changed, "3D", "first-person")
        );
        assert_eq!(
            base,
            manifest_fingerprint(&scene, &state, "3D", "first-person")
        );
    }
}
