//! Closing the editor. Nothing can close it while the project is being saved.

use super::*;
use crate::editor::i18n::tr;

const FAST_EXIT_WINDOW: std::time::Duration = std::time::Duration::from_secs(60);

impl EditorApp {
    /// Whether a recent successful save could allow skipping the exit modal,
    /// before comparing the live project against that save.
    pub(crate) fn fast_exit_eligible(&self) -> bool {
        self.fast_exit_eligible_at(std::time::Instant::now())
    }

    fn fast_exit_eligible_at(&self, now: std::time::Instant) -> bool {
        let Some(saved) = self.recent_save else {
            return false;
        };
        if now.saturating_duration_since(saved.completed_at) >= FAST_EXIT_WINDOW {
            return false;
        }
        if self.status != EditorStatus::Ready
            || self.saving
            || self.pending_save.is_some()
            || self.save_error.is_some()
            || self.scene_stream.is_some()
            || self.world_sync_pending
            || self.project_name.is_some()
            || !self.pending_engine.borrow().is_empty()
        {
            return false;
        }
        // Any background work may still change the project or save over it.
        if self.background_tasks.has_running()
            || self.worldgen.inputs_locked()
            || self.texture_upscale.has_pending_work()
            || self.build_running
            || self.pending_build.is_some()
            || self.build_android_preflight_rx.is_some()
            || self.assistant.status.is_busy()
        {
            return false;
        }
        true
    }

    fn current_fingerprint(&self, engine_scene: &Value) -> u64 {
        let state = self.current_save_state();
        let project_type = self.project_type_string(&state);
        let game_style = self.game_style_string(&state);
        crate::editor::save::manifest_fingerprint(engine_scene, &state, &project_type, &game_style)
    }

    /// `true` when the recent save is still fresh and the live project matches
    /// what that save wrote.
    pub(crate) fn can_exit_without_confirmation(&self, engine_scene: &Value) -> bool {
        self.can_exit_without_confirmation_at(std::time::Instant::now(), engine_scene)
    }

    fn can_exit_without_confirmation_at(
        &self,
        now: std::time::Instant,
        engine_scene: &Value,
    ) -> bool {
        if !self.fast_exit_eligible_at(now) {
            return false;
        }
        self.recent_save
            .is_some_and(|saved| self.current_fingerprint(engine_scene) == saved.fingerprint)
    }

    /// A close request from the OS. Returns `true` to exit right away;
    /// otherwise the exit confirmation stays (or becomes) open.
    #[cfg(test)]
    pub(crate) fn request_close(&mut self, confirm: bool) -> bool {
        self.request_close_with_snapshot(confirm, None)
    }

    /// Like [`Self::request_close`], with the live engine snapshot available
    /// to skip the confirmation after a fresh, unchanged save.
    pub(crate) fn request_close_with_snapshot(
        &mut self,
        confirm: bool,
        snapshot: Option<&Value>,
    ) -> bool {
        if !confirm {
            if !self.saving {
                return true;
            }
            // No question to ask: leave as soon as the save succeeds.
            self.exit_after_save = true;
        } else if let Some(snapshot) = snapshot
            && self.can_exit_without_confirmation(snapshot)
        {
            self.exit_confirm_open = false;
            self.exit_blocked_reason = None;
            self.exit_after_save = false;
            return true;
        }
        if !self.exit_confirm_open {
            self.exit_blocked_reason = None;
            self.exit_confirm_open = true;
        }
        false
    }

    /// Applies the answer of the exit confirmation. Returns `true` to exit now.
    pub(crate) fn choose_exit(&mut self, action: ExitAction) -> bool {
        if self.saving {
            self.exit_after_save |= action == ExitAction::Save;
            self.exit_confirm_open = true;
            return false;
        }
        self.exit_blocked_reason = None;
        match action {
            ExitAction::Cancel => {
                self.exit_confirm_open = false;
                false
            }
            ExitAction::Discard => {
                self.exit_confirm_open = false;
                true
            }
            ExitAction::Save => {
                self.exit_confirm_open = true;
                if self.preview_playing {
                    self.exit_blocked_reason =
                        Some(tr(self.cli.locale, "Stop Play mode before saving.").to_string());
                } else if self.status != EditorStatus::Ready {
                    self.exit_blocked_reason =
                        Some(tr(self.cli.locale, "The engine is not ready yet.").to_string());
                } else if self.project_dir.is_none() {
                    // The name window replaces this one and resumes the exit.
                    self.exit_confirm_open = false;
                    self.project_name = Some(super::project_name::ProjectNameDraft {
                        exit_after: true,
                        ..Default::default()
                    });
                } else {
                    self.exit_after_save = self.begin_save(false).is_some();
                }
                false
            }
        }
    }

    /// Called when a save ends. Returns `true` when the editor must exit now;
    /// a failure keeps it open and shows why.
    pub(crate) fn finish_exit_save(&mut self, error: Option<String>) -> bool {
        // A queued follow-up save is already running: the exit waits for it.
        if error.is_none() && self.saving {
            return false;
        }
        let exit = std::mem::take(&mut self.exit_after_save);
        let Some(error) = error else {
            return exit;
        };
        // An exit that was waiting for this save must not vanish silently.
        self.exit_confirm_open |= exit;
        if self.exit_confirm_open {
            self.exit_blocked_reason = Some(format!(
                "{} {error}",
                tr(self.cli.locale, "The project could not be saved:")
            ));
        }
        false
    }
}

#[cfg(test)]
#[path = "exit_tests.rs"]
mod tests;
