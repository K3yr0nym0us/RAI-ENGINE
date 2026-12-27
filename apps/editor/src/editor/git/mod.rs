//! Built-in git of a project folder. Git always runs on a worker thread; the
//! panel only polls for its answer.

mod command;
pub mod repo;
#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub use repo::{Change, ChangeKind, Status, UrlProblem};

/// How often an open panel looks for changes made outside the editor.
pub const REFRESH: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitProblem {
    Missing,
    InsideOtherRepository,
    UnsafeConfig(String),
    NoIdentity,
    NoRemote,
    Detached,
    TimedOut,
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Done {
    Committed,
    Pushed,
}

#[derive(Debug, Clone)]
enum Job {
    Refresh,
    Commit {
        paths: Vec<String>,
        message: String,
    },
    Push,
    /// Sets the remote, then pushes to it.
    AddRemote(String),
}

struct Outcome {
    done: Option<Result<Done, GitProblem>>,
    status: Result<Status, GitProblem>,
}

fn perform(dir: &Path, job: Job) -> Outcome {
    let done = match job {
        Job::Refresh => None,
        Job::Commit { paths, message } => {
            Some(repo::commit(dir, &paths, &message).map(|()| Done::Committed))
        }
        Job::Push => Some(repo::push(dir).map(|()| Done::Pushed)),
        Job::AddRemote(url) => Some(
            repo::add_remote(dir, &url)
                .and_then(|()| repo::push(dir))
                .map(|()| Done::Pushed),
        ),
    };
    Outcome {
        done,
        status: repo::status(dir),
    }
}

#[derive(Default)]
pub struct GitPanel {
    dir: Option<PathBuf>,
    pub status: Option<Status>,
    /// Why the repository cannot be read.
    pub unavailable: Option<GitProblem>,
    /// Result of the last commit or push.
    pub last: Option<Result<Done, GitProblem>>,
    pub message: String,
    /// Paths the user unticked; everything else is committed.
    excluded: HashSet<String>,
    /// Address being typed in the remote window.
    pub remote_draft: Option<String>,
    pending: Option<(mpsc::Receiver<Outcome>, bool)>,
    refreshed: Option<Instant>,
}

impl GitPanel {
    /// Follows the open project and collects finished work. Opening a project
    /// creates its repository.
    pub fn sync(&mut self, project_dir: Option<&Path>) {
        if self.dir.as_deref() != project_dir {
            *self = Self {
                dir: project_dir.map(Path::to_path_buf),
                ..Self::default()
            };
            self.start(Job::Refresh);
        }
        let Some((receiver, _)) = &self.pending else {
            return;
        };
        match receiver.try_recv() {
            Ok(outcome) => self.finish(outcome),
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.pending = None,
        }
    }

    fn finish(&mut self, outcome: Outcome) {
        self.pending = None;
        match outcome.status {
            Ok(status) => {
                self.excluded
                    .retain(|path| status.changes.iter().any(|change| &change.path == path));
                self.status = Some(status);
                self.unavailable = None;
            }
            Err(problem) => {
                self.status = None;
                self.unavailable = Some(problem);
            }
        }
        if let Some(done) = outcome.done {
            match &done {
                Ok(Done::Committed) => self.message.clear(),
                Err(GitProblem::NoRemote) => self.remote_draft = Some(String::new()),
                _ => {}
            }
            self.last = Some(done);
        }
    }

    fn start(&mut self, job: Job) {
        let Some(dir) = self.dir.clone() else {
            return;
        };
        let action = !matches!(job, Job::Refresh);
        let (sender, receiver) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("editor-git".into())
            .spawn(move || {
                let _ = sender.send(perform(&dir, job));
            });
        match spawned {
            Ok(_) => {
                self.pending = Some((receiver, action));
                self.refreshed = Some(Instant::now());
            }
            Err(error) => self.unavailable = Some(GitProblem::Failed(error.to_string())),
        }
    }

    /// A commit or push is running.
    pub fn busy(&self) -> bool {
        self.pending.as_ref().is_some_and(|(_, action)| *action)
    }

    pub fn loading(&self) -> bool {
        self.pending.is_some()
    }

    pub fn refresh_if_stale(&mut self) {
        if self.pending.is_none() && self.refreshed.is_none_or(|at| at.elapsed() >= REFRESH) {
            self.start(Job::Refresh);
        }
    }

    pub fn refresh(&mut self) {
        if self.pending.is_none() {
            self.start(Job::Refresh);
        }
    }

    pub fn is_selected(&self, path: &str) -> bool {
        !self.excluded.contains(path)
    }

    pub fn select(&mut self, path: &str, selected: bool) {
        if selected {
            self.excluded.remove(path);
        } else {
            self.excluded.insert(path.to_string());
        }
    }

    pub fn selected(&self) -> Vec<String> {
        self.status
            .iter()
            .flat_map(|status| &status.changes)
            .filter(|change| self.is_selected(&change.path))
            .map(|change| change.path.clone())
            .collect()
    }

    /// Starts an action, dropping a background refresh that may be running.
    fn act(&mut self, job: Job) {
        if !self.busy() {
            self.last = None;
            self.start(job);
        }
    }

    pub fn commit(&mut self) {
        let paths = self.selected();
        let message = self.message.trim().to_string();
        if !paths.is_empty() && !message.is_empty() {
            self.act(Job::Commit { paths, message });
        }
    }

    pub fn push(&mut self) {
        self.act(Job::Push);
    }

    /// Confirms the remote window.
    pub fn add_remote(&mut self) {
        let Some(url) = self.remote_draft.as_deref() else {
            return;
        };
        if let Ok(url) = repo::validate_remote_url(url) {
            let url = url.to_string();
            self.remote_draft = None;
            self.act(Job::AddRemote(url));
        }
    }
}
