//! Closing the editor. Nothing can close it while the project is being saved.

use super::*;
use crate::editor::i18n::tr;

impl EditorApp {
    /// A close request from the OS. Returns `true` to exit right away;
    /// otherwise the exit confirmation stays (or becomes) open.
    pub(crate) fn request_close(&mut self, confirm: bool) -> bool {
        if !confirm {
            if !self.saving {
                return true;
            }
            // No question to ask: leave as soon as the save succeeds.
            self.exit_after_save = true;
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
