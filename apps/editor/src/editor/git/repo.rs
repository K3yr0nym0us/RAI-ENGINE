//! What the editor does with a project's repository. Every entry point checks
//! the repository configuration before running anything that could execute it.

use std::path::Path;

use super::GitProblem;
use super::command::{self, PUSH_TIMEOUT, checked, run, run_with};

/// Files this large are warned about: hosting services reject them.
pub const LARGE_FILE_BYTES: u64 = 50 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Conflicted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub kind: ChangeKind,
    pub size: u64,
}

impl Change {
    pub fn is_large(&self) -> bool {
        self.size >= LARGE_FILE_BYTES
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    pub branch: String,
    pub changes: Vec<Change>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlProblem {
    Invalid,
    Credentials,
}

/// Creates the repository of a project that has none. An existing repository is
/// left as it is, and a project inside another one is not touched.
pub fn ensure_repo(dir: &Path) -> Result<(), GitProblem> {
    if dir.join(".git").symlink_metadata().is_ok() {
        return Ok(());
    }
    if dir
        .ancestors()
        .skip(1)
        .any(|parent| parent.join(".git").symlink_metadata().is_ok())
    {
        return Err(GitProblem::InsideOtherRepository);
    }
    checked(dir, &["init", "--quiet"]).map(drop)
}

/// Whether a repository setting makes git run a program of its choosing.
fn runs_programs(key: &str) -> bool {
    const SECTIONS: &[&str] = &["filter.", "credential.", "gpg.", "include.", "includeif."];
    const KEYS: &[&str] = &[
        "core.sshcommand",
        "core.askpass",
        "core.gitproxy",
        "core.worktree",
        "uploadpack.packobjectshook",
    ];
    const SUFFIXES: &[&str] = &[
        ".receivepack",
        ".uploadpack",
        ".mirror",
        ".vcs",
        ".program",
        ".helper",
        ".driver",
    ];
    let key = key.to_ascii_lowercase();
    SECTIONS.iter().any(|section| key.starts_with(section))
        || KEYS.contains(&key.as_str())
        || SUFFIXES.iter().any(|suffix| key.ends_with(suffix))
}

/// The project has its own repository and its settings are inert.
fn check(dir: &Path) -> Result<(), GitProblem> {
    ensure_repo(dir)?;
    let output = checked(
        dir,
        &["config", "--list", "--show-scope", "--includes", "-z"],
    )?;
    let text = String::from_utf8_lossy(&output.stdout);
    let mut fields = text.split('\0');
    while let (Some(scope), Some(entry)) = (fields.next(), fields.next()) {
        let key = entry.split('\n').next().unwrap_or_default();
        if matches!(scope, "local" | "worktree") && runs_programs(key) {
            return Err(GitProblem::UnsafeConfig(key.to_string()));
        }
    }
    Ok(())
}

pub fn status(dir: &Path) -> Result<Status, GitProblem> {
    check(dir)?;
    let output = checked(
        dir,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--no-renames",
            "--ignore-submodules=all",
        ],
    )?;
    let changes = String::from_utf8_lossy(&output.stdout)
        .split('\0')
        .filter_map(|record| {
            let (code, path) = (record.get(..2)?, record.get(3..)?);
            let kind = match code {
                "DD" | "AA" => ChangeKind::Conflicted,
                _ if code.contains('U') => ChangeKind::Conflicted,
                "??" => ChangeKind::Added,
                _ if code.contains('D') => ChangeKind::Deleted,
                _ if code.starts_with('A') => ChangeKind::Added,
                _ => ChangeKind::Modified,
            };
            let size = std::fs::symlink_metadata(dir.join(path))
                .map(|meta| meta.len())
                .unwrap_or(0);
            Some(Change {
                path: path.to_string(),
                kind,
                size,
            })
        })
        .collect();
    // Also answers for a repository without commits.
    let branch = run(dir, &["symbolic-ref", "--quiet", "--short", "HEAD"])?.text();
    Ok(Status { branch, changes })
}

/// Commits exactly `paths`, whatever else is staged.
pub fn commit(dir: &Path, paths: &[String], message: &str) -> Result<(), GitProblem> {
    check(dir)?;
    for key in ["user.name", "user.email"] {
        if run(dir, &["config", "--get", key])?.text().is_empty() {
            return Err(GitProblem::NoIdentity);
        }
    }
    let pathspec: Vec<u8> = paths
        .iter()
        .flat_map(|path| path.bytes().chain([0]))
        .collect();
    let from_stdin = ["--pathspec-from-file=-", "--pathspec-file-nul"];
    for args in [
        vec!["add", "--all"],
        vec!["commit", "--quiet", "--no-verify", "--message", message],
    ] {
        let args: Vec<&str> = args.into_iter().chain(from_stdin).collect();
        let output = run_with(dir, &args, Some(pathspec.clone()), command::LOCAL_TIMEOUT)?;
        if !output.success {
            return Err(output.failure());
        }
    }
    Ok(())
}

/// Sends the current branch to its remote. Never forces.
pub fn push(dir: &Path) -> Result<(), GitProblem> {
    check(dir)?;
    let branch = run(dir, &["symbolic-ref", "--quiet", "--short", "HEAD"])?.text();
    if branch.is_empty() {
        return Err(GitProblem::Detached);
    }
    let remotes = checked(dir, &["remote"])?.text();
    let setting = |key: &str| run(dir, &["config", "--get", key]).map(|out| out.text());
    let upstream_remote = setting(&format!("branch.{branch}.remote"))?;
    let (remote, target) = if remotes.lines().any(|name| name == upstream_remote) {
        let merge = setting(&format!("branch.{branch}.merge"))?;
        let target = if merge.is_empty() {
            format!("refs/heads/{branch}")
        } else {
            merge
        };
        (upstream_remote, target)
    } else {
        let remote = remotes
            .lines()
            .find(|name| *name == "origin")
            .or_else(|| remotes.lines().next())
            .ok_or(GitProblem::NoRemote)?;
        (remote.to_string(), format!("refs/heads/{branch}"))
    };
    let refspec = format!("refs/heads/{branch}:{target}");
    let output = run_with(
        dir,
        &[
            "push",
            "--quiet",
            "--no-verify",
            "--set-upstream",
            "--end-of-options",
            &remote,
            &refspec,
        ],
        None,
        PUSH_TIMEOUT,
    )?;
    if output.success {
        Ok(())
    } else {
        Err(output.failure())
    }
}

/// An address git can push to, without secrets that would be stored in clear.
pub fn validate_remote_url(url: &str) -> Result<&str, UrlProblem> {
    let url = url.trim();
    if url.is_empty()
        || url.starts_with('-')
        || url.chars().any(char::is_control)
        || url.contains("::")
    {
        return Err(UrlProblem::Invalid);
    }
    if let Some((scheme, rest)) = url.split_once("://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if let Some((user, _)) = authority.rsplit_once('@') {
            // Over HTTP even a bare user name is usually an access token.
            if user.contains(':') || scheme.to_ascii_lowercase().starts_with("http") {
                return Err(UrlProblem::Credentials);
            }
        }
    }
    Ok(url)
}

/// Adds the first remote of the project.
pub fn add_remote(dir: &Path, url: &str) -> Result<(), GitProblem> {
    check(dir)?;
    let url = validate_remote_url(url).map_err(|_| GitProblem::NoRemote)?;
    checked(dir, &["remote", "add", "--end-of-options", "origin", url]).map(drop)
}
