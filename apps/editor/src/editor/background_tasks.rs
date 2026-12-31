//! Store of background task progress for the editor toasts.
//!
//! Engine events `background_task` report long-running actions (`merge_entities`,
//! `export_glb`): running progress, done (shown briefly, then removed) and
//! failed (kept until the user dismisses it).

use std::time::{Duration, Instant};

use serde_json::Value;

/// How long a finished task stays visible before disappearing.
pub const DONE_LINGER: Duration = Duration::from_secs(3);

/// Background action kind: engine tasks or an editor-owned project save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskKind {
    MergeEntities,
    CutEntity,
    ExportGlb,
    SaveProject,
}

impl TaskKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "merge_entities" => Some(Self::MergeEntities),
            "cut_entity" => Some(Self::CutEntity),
            "export_glb" => Some(Self::ExportGlb),
            _ => None,
        }
    }

    /// English source key for the toast header title.
    pub fn title_key(self) -> &'static str {
        match self {
            Self::MergeEntities => "Merge entities",
            Self::CutEntity => "Cut entity",
            Self::ExportGlb => "Export GLB",
            Self::SaveProject => "Save project",
        }
    }

    /// English source key for the default running message.
    pub fn running_key(self) -> &'static str {
        match self {
            Self::MergeEntities => "Merging entities…",
            Self::CutEntity => "Cutting entity…",
            Self::ExportGlb => "Exporting .glb…",
            Self::SaveProject => "Saving project…",
        }
    }
}

/// Lifecycle of a background task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStatus {
    Running,
    Done,
    Failed,
}

impl TaskStatus {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "running" => Some(Self::Running),
            "done" => Some(Self::Done),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

/// One task shown as a toast until it finishes or is dismissed.
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundTask {
    pub id: String,
    pub kind: TaskKind,
    pub status: TaskStatus,
    pub done: u32,
    pub total: u32,
    pub message: Option<String>,
    /// When a done/failed task reached its terminal state.
    pub finished_at: Option<Instant>,
}

impl BackgroundTask {
    /// Progress fraction in 0..=1; a done task is always complete.
    pub fn progress(&self) -> f32 {
        if self.status == TaskStatus::Done {
            return 1.0;
        }
        if self.total == 0 {
            return 0.0;
        }
        (self.done as f32 / self.total as f32).clamp(0.0, 1.0)
    }
}

/// In-memory task list owned by [`EditorApp`](crate::editor::app::EditorApp).
#[derive(Debug, Default)]
pub struct BackgroundTaskStore {
    tasks: Vec<BackgroundTask>,
}

/// Id of the single editor-owned save task shown in the toast stack.
pub const SAVE_TASK_ID: &str = "editor_save";

impl BackgroundTaskStore {
    pub fn tasks(&self) -> &[BackgroundTask] {
        &self.tasks
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }

    pub fn has_running(&self) -> bool {
        self.tasks
            .iter()
            .any(|task| task.status == TaskStatus::Running)
    }

    pub fn has_done(&self) -> bool {
        self.tasks
            .iter()
            .any(|task| task.status == TaskStatus::Done)
    }

    /// Applies a `background_task` engine event (ignores other or malformed
    /// events). Repeating a `task_id` updates the existing task in place.
    pub fn apply_event(&mut self, event: &Value, now: Instant) {
        if event.get("event").and_then(Value::as_str) != Some("background_task") {
            return;
        }
        let Some(id) = event
            .get("task_id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        else {
            return;
        };
        let Some(kind) = event
            .get("kind")
            .and_then(Value::as_str)
            .and_then(TaskKind::parse)
        else {
            return;
        };
        let Some(status) = event
            .get("status")
            .and_then(Value::as_str)
            .and_then(TaskStatus::parse)
        else {
            return;
        };
        let done = count_field(event, "done");
        let total = count_field(event, "total");
        let message = event
            .get("message")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|message| !message.is_empty())
            .map(str::to_owned);

        if let Some(task) = self.tasks.iter_mut().find(|task| task.id == id) {
            task.kind = kind;
            task.done = done;
            task.total = total;
            if message.is_some() {
                task.message = message;
            }
            match status {
                TaskStatus::Running => {
                    task.status = status;
                    task.finished_at = None;
                }
                TaskStatus::Done => {
                    if task.status != TaskStatus::Done {
                        task.finished_at = Some(now);
                    }
                    task.status = status;
                }
                TaskStatus::Failed => {
                    task.status = status;
                    task.finished_at = Some(now);
                }
            }
        } else {
            let finished_at = match status {
                TaskStatus::Running => None,
                TaskStatus::Done | TaskStatus::Failed => Some(now),
            };
            self.tasks.push(BackgroundTask {
                id: id.to_owned(),
                kind,
                status,
                done,
                total,
                message,
                finished_at,
            });
        }
    }

    /// Removes finished tasks whose short linger elapsed; running and failed
    /// tasks stay (failed ones until dismissed).
    pub fn tick(&mut self, now: Instant) {
        self.tasks.retain(|task| match task.status {
            TaskStatus::Done => task
                .finished_at
                .is_some_and(|at| now.saturating_duration_since(at) < DONE_LINGER),
            TaskStatus::Running | TaskStatus::Failed => true,
        });
    }

    /// Dismisses a task by id (the close button of a failed toast).
    pub fn dismiss(&mut self, id: &str) {
        self.tasks.retain(|task| task.id != id);
    }

    /// A project save started: waiting for the engine snapshot (step 0 of 2).
    pub fn save_started(&mut self, now: Instant) {
        self.upsert_local(TaskKind::SaveProject, TaskStatus::Running, 0, 2, None, now);
    }

    /// The snapshot arrived and the project is being written (step 1 of 2).
    pub fn save_writing(&mut self, now: Instant) {
        self.upsert_local(TaskKind::SaveProject, TaskStatus::Running, 1, 2, None, now);
    }

    /// The save finished successfully; the toast lingers with the other done ones.
    pub fn save_done(&mut self, now: Instant) {
        self.upsert_local(TaskKind::SaveProject, TaskStatus::Done, 2, 2, None, now);
    }

    /// The save failed; the toast keeps the message until dismissed.
    pub fn save_failed(&mut self, message: String, now: Instant) {
        self.upsert_local(
            TaskKind::SaveProject,
            TaskStatus::Failed,
            0,
            2,
            Some(message),
            now,
        );
    }

    fn upsert_local(
        &mut self,
        kind: TaskKind,
        status: TaskStatus,
        done: u32,
        total: u32,
        message: Option<String>,
        now: Instant,
    ) {
        let finished_at = match status {
            TaskStatus::Running => None,
            TaskStatus::Done | TaskStatus::Failed => Some(now),
        };
        if let Some(task) = self.tasks.iter_mut().find(|task| task.id == SAVE_TASK_ID) {
            task.kind = kind;
            task.status = status;
            task.done = done;
            task.total = total;
            task.message = message;
            task.finished_at = finished_at;
        } else {
            self.tasks.push(BackgroundTask {
                id: SAVE_TASK_ID.to_owned(),
                kind,
                status,
                done,
                total,
                message,
                finished_at,
            });
        }
    }
}

fn count_field(event: &Value, key: &str) -> u32 {
    event
        .get(key)
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(u64::from(u32::MAX)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::app::EditorApp;
    use crate::editor::cli::Cli;
    use serde_json::json;

    fn event(task_id: &str, kind: &str, status: &str, done: u32, total: u32) -> Value {
        json!({
            "event": "background_task",
            "task_id": task_id,
            "kind": kind,
            "status": status,
            "done": done,
            "total": total,
        })
    }

    #[test]
    fn running_updates_progress_and_done_lingers_briefly() {
        let t0 = Instant::now();
        let mut store = BackgroundTaskStore::default();
        store.apply_event(&event("m1", "merge_entities", "running", 1, 4), t0);
        assert_eq!(store.tasks().len(), 1);
        assert_eq!(store.tasks()[0].progress(), 0.25);
        assert!(store.has_running());

        store.apply_event(&event("m1", "merge_entities", "running", 3, 4), t0);
        assert_eq!(store.tasks()[0].progress(), 0.75);
        assert_eq!(store.tasks()[0].status, TaskStatus::Running);

        store.apply_event(&event("m1", "merge_entities", "done", 4, 4), t0);
        assert_eq!(store.tasks()[0].status, TaskStatus::Done);
        assert_eq!(store.tasks()[0].progress(), 1.0);
        assert!(store.has_done());

        store.tick(t0 + DONE_LINGER);
        assert!(store.is_empty());
    }

    #[test]
    fn done_stays_during_the_linger_then_disappears() {
        let t0 = Instant::now();
        let mut store = BackgroundTaskStore::default();
        store.apply_event(&event("g1", "export_glb", "done", 1, 1), t0);
        store.tick(t0 + DONE_LINGER / 2);
        assert_eq!(store.tasks().len(), 1);
        store.tick(t0 + DONE_LINGER);
        assert!(store.is_empty());
    }

    #[test]
    fn failed_task_keeps_its_message_until_dismissed() {
        let t0 = Instant::now();
        let mut store = BackgroundTaskStore::default();
        let mut failed = event("g2", "export_glb", "failed", 0, 1);
        failed["message"] = json!("Disk is full");
        store.apply_event(&failed, t0);
        store.tick(t0 + Duration::from_secs(3600));
        assert_eq!(store.tasks().len(), 1);
        assert_eq!(store.tasks()[0].status, TaskStatus::Failed);
        assert_eq!(store.tasks()[0].message.as_deref(), Some("Disk is full"));

        store.dismiss("g2");
        assert!(store.is_empty());
    }

    #[test]
    fn multiple_tasks_keep_their_own_state_and_order() {
        let t0 = Instant::now();
        let mut store = BackgroundTaskStore::default();
        store.apply_event(&event("a", "merge_entities", "running", 2, 5), t0);
        store.apply_event(&event("b", "export_glb", "running", 1, 2), t0);
        store.apply_event(&event("c", "merge_entities", "done", 1, 1), t0);
        assert_eq!(
            store
                .tasks()
                .iter()
                .map(|task| task.id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b", "c"]
        );

        store.tick(t0 + DONE_LINGER);
        assert_eq!(
            store
                .tasks()
                .iter()
                .map(|task| task.id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b"]
        );
        assert_eq!(store.tasks()[0].progress(), 0.4);
        assert_eq!(store.tasks()[1].progress(), 0.5);
    }

    #[test]
    fn save_task_reports_both_steps_and_lingers_when_done() {
        let t0 = Instant::now();
        let mut store = BackgroundTaskStore::default();
        store.save_started(t0);
        assert_eq!(store.tasks().len(), 1);
        let task = &store.tasks()[0];
        assert_eq!(task.id, SAVE_TASK_ID);
        assert_eq!(task.kind, TaskKind::SaveProject);
        assert_eq!(task.status, TaskStatus::Running);
        assert_eq!(task.done, 0);
        assert_eq!(task.total, 2);
        assert_eq!(task.progress(), 0.0);
        assert!(task.message.is_none());

        store.save_writing(t0);
        let task = &store.tasks()[0];
        assert_eq!(store.tasks().len(), 1);
        assert_eq!(task.status, TaskStatus::Running);
        assert_eq!(task.done, 1);
        assert_eq!(task.progress(), 0.5);

        store.save_done(t0);
        let task = &store.tasks()[0];
        assert_eq!(task.status, TaskStatus::Done);
        assert_eq!(task.progress(), 1.0);
        store.tick(t0 + DONE_LINGER / 2);
        assert_eq!(store.tasks().len(), 1);
        store.tick(t0 + DONE_LINGER);
        assert!(store.is_empty());
    }

    #[test]
    fn failed_save_task_keeps_the_message_until_dismissed_and_a_new_save_replaces_it() {
        let t0 = Instant::now();
        let mut store = BackgroundTaskStore::default();
        store.save_started(t0);
        store.save_failed("Disk is full".into(), t0);
        store.tick(t0 + Duration::from_secs(3600));
        assert_eq!(store.tasks().len(), 1);
        assert_eq!(store.tasks()[0].status, TaskStatus::Failed);
        assert_eq!(store.tasks()[0].message.as_deref(), Some("Disk is full"));

        store.save_started(t0);
        assert_eq!(store.tasks().len(), 1);
        assert_eq!(store.tasks()[0].status, TaskStatus::Running);
        assert!(store.tasks()[0].message.is_none());

        store.save_failed("Failed again".into(), t0);
        store.dismiss(SAVE_TASK_ID);
        assert!(store.is_empty());
    }

    #[test]
    fn save_task_stacks_with_engine_tasks_in_one_list() {
        let t0 = Instant::now();
        let mut store = BackgroundTaskStore::default();
        store.apply_event(&event("m1", "merge_entities", "running", 1, 4), t0);
        store.save_started(t0);
        store.apply_event(&event("g1", "export_glb", "running", 1, 2), t0);
        assert_eq!(
            store
                .tasks()
                .iter()
                .map(|task| task.id.as_str())
                .collect::<Vec<_>>(),
            vec!["m1", SAVE_TASK_ID, "g1"]
        );
        assert!(store.has_running());
        store.save_done(t0);
        store.tick(t0 + DONE_LINGER);
        assert_eq!(
            store
                .tasks()
                .iter()
                .map(|task| task.id.as_str())
                .collect::<Vec<_>>(),
            vec!["m1", "g1"]
        );
    }

    #[test]
    fn save_kind_keys_are_defined_and_not_engine_parseable() {
        assert_eq!(TaskKind::SaveProject.title_key(), "Save project");
        assert_eq!(TaskKind::SaveProject.running_key(), "Saving project…");
        assert_eq!(TaskKind::parse("save_project"), None);
    }

    #[test]
    fn malformed_and_unknown_events_are_ignored() {
        let t0 = Instant::now();
        let mut store = BackgroundTaskStore::default();
        store.apply_event(&json!({"event": "other", "task_id": "x"}), t0);
        store.apply_event(&event("", "export_glb", "running", 1, 2), t0);
        store.apply_event(&event("x", "unknown", "running", 1, 2), t0);
        store.apply_event(&event("x", "export_glb", "paused", 1, 2), t0);
        assert!(store.is_empty());
    }

    #[test]
    fn editor_routes_background_task_events_to_the_store() {
        let mut app = EditorApp::new(Cli::default());
        app.handle_engine_event(&event("m1", "merge_entities", "running", 1, 3));
        assert_eq!(app.background_tasks.tasks().len(), 1);
        assert_eq!(app.background_tasks.tasks()[0].status, TaskStatus::Running);

        let failed = json!({
            "event": "background_task",
            "task_id": "g1",
            "kind": "export_glb",
            "status": "failed",
            "done": 0,
            "total": 1,
            "message": "Export failed",
        });
        app.handle_engine_event(&failed);
        assert_eq!(app.background_tasks.tasks().len(), 2);
        assert_eq!(app.background_tasks.tasks()[1].status, TaskStatus::Failed);

        let done = json!({
            "event": "background_task",
            "task_id": "g1",
            "kind": "export_glb",
            "status": "done",
            "done": 1,
            "total": 1,
        });
        app.handle_engine_event(&done);
        assert_eq!(app.background_tasks.tasks()[1].status, TaskStatus::Done);
    }
}
