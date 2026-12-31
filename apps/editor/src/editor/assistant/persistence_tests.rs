use super::*;
use crate::editor::plugin_runtime::ProjectScope;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rai-assistant-state-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn sample_scope(root: &str) -> ProjectScope {
    ProjectScope::for_normalized_root(root.to_string())
}

fn sample_record(scope: &ProjectScope, session_id: &str) -> PersistedSession {
    PersistedSession::new(scope, session_id, "rai-assistant", "opencode/model")
        .expect("durable record")
}

#[test]
fn persisted_session_roundtrips_and_replaces_atomically() {
    let dir = temp_dir("roundtrip");
    let path = dir.join("p-1.json");
    let scope = sample_scope("c:/games/alpha");
    let first = sample_record(&scope, "ses_1");
    save_file(&path, &first).expect("save first");
    assert_eq!(load_file(&path, Some("c:/games/alpha")), Some(first));

    let second = sample_record(&scope, "ses_2");
    save_file(&path, &second).expect("replace");
    assert_eq!(load_file(&path, Some("c:/games/alpha")), Some(second));
    let leftovers: Vec<_> = fs::read_dir(&dir)
        .expect("read dir")
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "temporary state files must be removed"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn corrupted_missing_or_foreign_state_falls_back_to_none() {
    let dir = temp_dir("corrupt");
    let path = dir.join("p-1.json");
    assert!(load_file(&path, Some("c:/games/alpha")).is_none());
    fs::write(&path, "{ broken").expect("write corrupt");
    assert!(load_file(&path, Some("c:/games/alpha")).is_none());

    let scope = sample_scope("c:/games/alpha");
    save_file(&path, &sample_record(&scope, "ses_1")).expect("save");
    assert!(load_file(&path, Some("c:/games/beta")).is_none());

    let mut wrong_version = sample_record(&scope, "ses_1");
    wrong_version.version = 99;
    fs::write(&path, serde_json::to_string(&wrong_version).unwrap()).expect("write");
    assert!(load_file(&path, Some("c:/games/alpha")).is_none());

    let mut unsafe_id = sample_record(&scope, "ses_1");
    unsafe_id.session_id = "../escape".to_string();
    fs::write(&path, serde_json::to_string(&unsafe_id).unwrap()).expect("write");
    assert!(load_file(&path, Some("c:/games/alpha")).is_none());

    clear_file(&path);
    assert!(!path.exists());
    clear_file(&path);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn ephemeral_projects_never_persist_state() {
    let scope = ProjectScope::ephemeral();
    assert!(!scope.durable);
    assert!(PersistedSession::new(&scope, "ses_1", "rai-assistant", "m").is_none());
    assert!(session_path(&scope).is_none());
    assert!(load_for_scope(&scope).is_none());
    save_for_scope(&scope, &sample_record(&sample_scope("c:/games/a"), "ses_1"))
        .expect("ephemeral save is a no-op");
    clear_for_scope(&scope);
}

#[test]
fn each_project_store_only_its_own_session_and_different_keys_never_collide() {
    let dir = temp_dir("projects");
    let alpha = sample_scope("c:/games/alpha");
    let beta = sample_scope("c:/games/beta");
    assert_ne!(alpha.key, beta.key);
    assert_eq!(alpha, sample_scope("c:/games/alpha"));

    let alpha_path = dir.join(format!("{}.json", alpha.key));
    let beta_path = dir.join(format!("{}.json", beta.key));
    save_file(&alpha_path, &sample_record(&alpha, "ses_alpha")).expect("save alpha");
    save_file(&beta_path, &sample_record(&beta, "ses_beta")).expect("save beta");
    assert_eq!(
        load_file(&alpha_path, alpha.root.as_deref()).map(|r| r.session_id),
        Some("ses_alpha".to_string())
    );
    assert_eq!(
        load_file(&beta_path, beta.root.as_deref()).map(|r| r.session_id),
        Some("ses_beta".to_string())
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn other_sessions_listing_ignores_malformed_and_temp_files() {
    let dir = temp_dir("listing");
    let alpha = sample_scope("c:/games/alpha");
    let beta = sample_scope("c:/games/beta");
    save_file(
        &dir.join(format!("{}.json", alpha.key)),
        &sample_record(&alpha, "ses_alpha"),
    )
    .expect("save alpha");
    save_file(
        &dir.join(format!("{}.json", beta.key)),
        &sample_record(&beta, "ses_beta"),
    )
    .expect("save beta");
    fs::write(dir.join("broken.json"), "not json").expect("write broken");
    fs::write(dir.join("ignored.tmp"), "{}").expect("write temp");
    fs::create_dir_all(dir.join("folder.json")).expect("dir named json");

    let records = read_all_valid(&dir);
    let keys: Vec<&str> = records.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(keys, {
        let mut expected = vec![alpha.key.as_str(), beta.key.as_str()];
        expected.sort();
        expected
    });
    let _ = fs::remove_dir_all(dir);
}
