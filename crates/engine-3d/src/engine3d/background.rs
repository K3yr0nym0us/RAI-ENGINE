//! Progress reporting for long-running background tasks (fusion, cut, GLB export).

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::engine3d::ipc::{EngineEvent, send_event};

pub(crate) const KIND_FUSE_ENTITIES: &str = "fuse_entities";
pub(crate) const KIND_CUT_ENTITY: &str = "cut_entity";
pub(crate) const KIND_EXPORT_GLB: &str = "export_glb";

const STATUS_RUNNING: &str = "running";
const STATUS_DONE: &str = "done";
const STATUS_FAILED: &str = "failed";
/// Progress events are throttled to at most ~10 per second.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

static NEXT_TASK_ID: AtomicU64 = AtomicU64::new(1);

/// Unique id for one background task of `kind`.
pub(crate) fn next_task_id(kind: &str) -> String {
    let id = NEXT_TASK_ID.fetch_add(1, Ordering::Relaxed);
    format!("{kind}-{id}")
}

pub(crate) fn emit_running(
    task_id: &str,
    kind: &str,
    done: u32,
    total: u32,
    message: Option<String>,
) {
    emit(task_id, kind, STATUS_RUNNING, done, total, message);
}

pub(crate) fn emit_done(task_id: &str, kind: &str, done: u32, total: u32) {
    emit(task_id, kind, STATUS_DONE, done, total, None);
}

pub(crate) fn emit_failed(
    task_id: &str,
    kind: &str,
    done: u32,
    total: u32,
    message: impl Into<String>,
) {
    emit(
        task_id,
        kind,
        STATUS_FAILED,
        done,
        total,
        Some(message.into()),
    );
}

fn emit(task_id: &str, kind: &str, status: &str, done: u32, total: u32, message: Option<String>) {
    send_event(&EngineEvent::BackgroundTask {
        task_id: task_id.to_string(),
        kind: kind.to_string(),
        status: status.to_string(),
        done,
        total,
        message,
    });
}

fn should_emit(elapsed: Duration, done: u32, total: u32, last: Option<u32>) -> bool {
    if last == Some(done) {
        return false;
    }
    elapsed >= PROGRESS_INTERVAL || done >= total
}

/// Throttled `running` progress for a background worker.
pub(crate) struct TaskProgress {
    task_id: String,
    kind: &'static str,
    total: u32,
    last_emit: Instant,
    last_done: Option<u32>,
}

impl TaskProgress {
    pub(crate) fn new(task_id: String, kind: &'static str, total: u32) -> Self {
        Self {
            task_id,
            kind,
            total,
            last_emit: Instant::now(),
            last_done: None,
        }
    }

    pub(crate) fn set_total(&mut self, total: u32) {
        self.total = total.max(1);
    }

    pub(crate) fn report(&mut self, done: u32) {
        let now = Instant::now();
        if !should_emit(
            now.duration_since(self.last_emit),
            done,
            self.total,
            self.last_done,
        ) {
            return;
        }
        self.last_emit = now;
        self.last_done = Some(done);
        emit_running(&self.task_id, self.kind, done, self.total, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_ids_are_unique() {
        let first = next_task_id(KIND_FUSE_ENTITIES);
        let second = next_task_id(KIND_FUSE_ENTITIES);
        assert_ne!(first, second);
        assert!(first.starts_with("fuse_entities-"));
    }

    #[test]
    fn progress_is_throttled_but_always_emits_completion() {
        let interval = PROGRESS_INTERVAL;
        assert!(!should_emit(Duration::from_millis(10), 1, 10, None));
        assert!(should_emit(interval, 1, 10, None));
        assert!(!should_emit(interval, 1, 10, Some(1)));
        assert!(should_emit(Duration::from_millis(0), 10, 10, None));
    }
}
