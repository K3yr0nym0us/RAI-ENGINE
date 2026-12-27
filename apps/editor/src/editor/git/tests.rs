use std::path::{Path, PathBuf};

use super::command::{checked, scrub};
use super::repo::{self, ChangeKind};
use super::{GitProblem, UrlProblem};

struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("rai-git-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// A repository with its own identity, independent of the machine's.
    fn repo(name: &str) -> Self {
        let temp = Self::new(name);
        repo::ensure_repo(&temp.0).unwrap();
        for args in [
            ["config", "user.name", "Test"],
            ["config", "user.email", "test@example.invalid"],
            ["config", "commit.gpgsign", "false"],
        ] {
            checked(&temp.0, &args).unwrap();
        }
        temp
    }

    fn write(&self, path: &str, text: &str) {
        std::fs::write(self.0.join(path), text).unwrap();
    }

    fn changes(&self) -> Vec<(String, ChangeKind)> {
        repo::status(&self.0)
            .unwrap()
            .changes
            .into_iter()
            .map(|change| (change.path, change.kind))
            .collect()
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn paths(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|path| path.to_string()).collect()
}

#[test]
fn commits_only_the_ticked_files() {
    let temp = Temp::repo("commit");
    temp.write("a b.txt", "a");
    temp.write("-c[1].txt", "c");
    temp.write("other.txt", "o");
    repo::commit(&temp.0, &paths(&["a b.txt", "-c[1].txt"]), "first").unwrap();
    assert_eq!(temp.changes(), [("other.txt".into(), ChangeKind::Added)]);

    std::fs::remove_file(temp.0.join("a b.txt")).unwrap();
    temp.write("-c[1].txt", "changed");
    repo::commit(&temp.0, &paths(&["a b.txt"]), "remove").unwrap();
    assert_eq!(
        temp.changes(),
        [
            ("-c[1].txt".into(), ChangeKind::Modified),
            ("other.txt".into(), ChangeKind::Added),
        ]
    );
}

#[test]
fn an_existing_or_parent_repository_is_not_initialised_again() {
    let temp = Temp::repo("parent");
    let head = std::fs::read(temp.0.join(".git/HEAD")).unwrap();
    repo::ensure_repo(&temp.0).unwrap();
    assert_eq!(std::fs::read(temp.0.join(".git/HEAD")).unwrap(), head);

    let inner = temp.0.join("inner");
    std::fs::create_dir(&inner).unwrap();
    assert_eq!(repo::status(&inner), Err(GitProblem::InsideOtherRepository));
    assert!(!inner.join(".git").exists());
}

#[test]
fn a_repository_that_would_run_programs_is_refused() {
    let temp = Temp::repo("unsafe");
    checked(&temp.0, &["config", "filter.x.clean", "calc"]).unwrap();
    temp.write("a.txt", "a");
    let refused = Err(GitProblem::UnsafeConfig("filter.x.clean".into()));
    assert_eq!(repo::status(&temp.0), refused);
    assert!(repo::commit(&temp.0, &paths(&["a.txt"]), "no").is_err());
    assert!(repo::push(&temp.0).is_err());
}

#[test]
fn hooks_of_the_repository_do_not_run() {
    let temp = Temp::repo("hooks");
    std::fs::create_dir_all(temp.0.join(".git/hooks")).unwrap();
    temp.write(".git/hooks/pre-commit", "#!/bin/sh\nexit 1\n");
    temp.write(".git/hooks/post-commit", "#!/bin/sh\necho ran > ran.txt\n");
    temp.write("a.txt", "a");
    repo::commit(&temp.0, &paths(&["a.txt"]), "first").unwrap();
    assert!(!temp.0.join("ran.txt").exists());
}

#[test]
fn pushes_to_the_added_remote_without_forcing() {
    let remote = Temp::new("remote");
    checked(&remote.0, &["init", "--quiet", "--bare"]).unwrap();
    let url = remote.0.to_string_lossy().replace('\\', "/");

    let temp = Temp::repo("push");
    temp.write("a.txt", "a");
    repo::commit(&temp.0, &paths(&["a.txt"]), "first").unwrap();
    assert_eq!(repo::push(&temp.0), Err(GitProblem::NoRemote));
    repo::add_remote(&temp.0, &url).unwrap();
    repo::push(&temp.0).unwrap();

    checked(&temp.0, &["commit", "--amend", "--quiet", "-m", "other"]).unwrap();
    checked(
        &temp.0,
        &["config", "remote.origin.push", "+refs/heads/*:refs/heads/*"],
    )
    .unwrap();
    assert!(matches!(repo::push(&temp.0), Err(GitProblem::Failed(_))));
}

#[test]
fn remote_addresses_cannot_carry_secrets_or_commands() {
    for url in [
        "https://github.com/me/game.git",
        "git@github.com:me/game.git",
        "ssh://git@host/me/game.git",
        "C:/repos/game.git",
    ] {
        assert_eq!(repo::validate_remote_url(url), Ok(url));
    }
    for url in [
        "https://token@github.com/me/game.git",
        "https://me:secret@github.com/me/game.git",
        "ssh://me:secret@host/game.git",
    ] {
        assert_eq!(repo::validate_remote_url(url), Err(UrlProblem::Credentials));
    }
    for url in ["", "--upload-pack=calc", "ext::sh -c calc"] {
        assert_eq!(repo::validate_remote_url(url), Err(UrlProblem::Invalid));
    }
    assert_eq!(
        scrub("fatal: 'https://me:secret@host/game.git/' not found"),
        "fatal: 'https://host/game.git/' not found"
    );
}

#[test]
fn a_folder_without_git_problems_reports_its_branch() {
    let temp = Temp::repo("branch");
    assert!(!repo::status(Path::new(&temp.0)).unwrap().branch.is_empty());
}
