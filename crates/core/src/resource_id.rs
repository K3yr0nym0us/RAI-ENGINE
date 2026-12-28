//! Ids of project resources: what saved data, commands and scripts refer to.
//! Names are only shown to people.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// A new id such as `snd_18f2a9c01_0`.
#[must_use]
pub fn new_resource_id(prefix: &str) -> String {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis());
    let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}_{millis:x}_{counter:x}")
}

/// Deterministic id for an imported item whose stable key is `key` (for
/// example a glTF clip source name): the same key always yields the same id.
#[must_use]
pub fn stable_id(prefix: &str, key: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in key.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{prefix}_{hash:016x}")
}
/// Stable animation id derived from an imported clip source name.
#[must_use]
pub fn stable_animation_id(source_name: &str) -> String {
    stable_id("anim", source_name)
}

/// Loaded library resources of one kind: id -> (path, display name).
pub type AssetStore = HashMap<String, (String, String)>;

/// Display name of the resource whose file is `path`. A library file lives in
/// the folder of its resource, so the path identifies it.
#[must_use]
pub fn name_of_path<'a>(store: &'a AssetStore, path: &str) -> Option<&'a str> {
    store
        .values()
        .find(|(file, _)| file == path)
        .map(|(_, name)| name.as_str())
}

/// The id a load command carries, or the one the file already has in the
/// store, or a new one.
#[must_use]
pub fn load_id<'a>(
    id: Option<String>,
    prefix: &str,
    path: &str,
    loaded: impl IntoIterator<Item = (&'a String, &'a str)>,
) -> String {
    id.or_else(|| {
        loaded
            .into_iter()
            .find(|(_, file)| *file == path)
            .map(|(id, _)| id.clone())
    })
    .unwrap_or_else(|| new_resource_id(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_load_keeps_its_id_or_the_one_of_its_file_whatever_the_name() {
        let mut store = AssetStore::new();
        store.insert("fnt_1".into(), ("library/fnt_1/a.ttf".into(), "Old".into()));
        let id_for = |id: Option<&str>, path: &str| {
            load_id(
                id.map(str::to_string),
                "fnt",
                path,
                store.iter().map(|(id, entry)| (id, entry.0.as_str())),
            )
        };
        assert_eq!(id_for(Some("fnt_9"), "library/fnt_1/a.ttf"), "fnt_9");
        assert_eq!(id_for(None, "library/fnt_1/a.ttf"), "fnt_1");
        assert_ne!(id_for(None, "library/fnt_2/a.ttf"), "fnt_1");
    }
}
