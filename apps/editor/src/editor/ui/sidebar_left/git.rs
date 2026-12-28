//! «Git status» accordion: changed files of the project, commit and push.

use egui_phosphor::regular as icons;

use crate::editor::cli::Locale;
use crate::editor::git::{Change, ChangeKind, Done, GitPanel, REFRESH};
use crate::editor::i18n::{t_ctx, tr};
use crate::editor::theme;
use crate::editor::ui::components::{self as ui_kit, ModalButtonStyle};

use super::super::git_text::problem_text;

const LIST_HEIGHT: f32 = 220.0;
const MESSAGE_ROWS: usize = 3;
const LARGE_FILES_SHOWN: usize = 3;
/// Room a row takes besides its path, and the mean width of a character.
const ROW_EXTRA: f32 = 48.0;
const CHAR_WIDTH: f32 = 7.5;

pub(super) fn git_body(ui: &mut egui::Ui, panel: &mut GitPanel, saving: bool, locale: Locale) {
    panel.refresh_if_stale();
    // Comes back to collect the answer and to notice outside changes.
    ui.ctx().request_repaint_after(if panel.loading() {
        std::time::Duration::from_millis(100)
    } else {
        REFRESH
    });

    if let Some(problem) = panel.unavailable.clone() {
        ui_kit::body_text(ui, &problem_text(locale, &problem));
        ui.add_space(8.0);
        if ui_kit::modal_button(
            ui,
            icons::ARROWS_CLOCKWISE,
            tr(locale, "Refresh"),
            ModalButtonStyle::Secondary,
            ui.available_width(),
            true,
        ) {
            panel.refresh();
        }
        return;
    }
    let Some(status) = panel.status.clone() else {
        let text = if panel.loading() {
            "Reading the repository…"
        } else {
            "Save the project to use Git."
        };
        ui_kit::note(ui, tr(locale, text));
        return;
    };

    ui_kit::label_value(ui, tr(locale, "Branch"), &status.branch);
    ui.add_space(6.0);
    if status.changes.is_empty() {
        ui_kit::note(ui, tr(locale, "No changes."));
    } else {
        file_list(ui, panel, &status.changes, locale);
    }

    let selected = panel.selected();
    let large: Vec<&Change> = status
        .changes
        .iter()
        .filter(|change| change.is_large() && panel.is_selected(&change.path))
        .collect();
    if !large.is_empty() {
        ui.add_space(6.0);
        ui_kit::danger_text(
            ui,
            tr(
                locale,
                "Very large files: hosting services may reject them.",
            ),
        );
        for change in large.iter().take(LARGE_FILES_SHOWN) {
            ui_kit::note(
                ui,
                &format!("{} ({} MB)", change.path, change.size / (1024 * 1024)),
            );
        }
    }

    ui.add_space(8.0);
    ui_kit::caption(ui, tr(locale, "Commit message"));
    ui.add_space(4.0);
    ui_kit::text_area(ui, &mut panel.message, MESSAGE_ROWS, "");
    ui.add_space(8.0);
    let idle = !panel.busy() && !saving;
    let can_commit = idle && !selected.is_empty() && !panel.message.trim().is_empty();
    ui.horizontal(|ui| {
        let width = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
        if ui_kit::modal_button(
            ui,
            icons::GIT_COMMIT,
            tr(locale, "Commit"),
            ModalButtonStyle::Primary,
            width,
            can_commit,
        ) {
            panel.commit();
        }
        if ui_kit::modal_button(
            ui,
            icons::UPLOAD_SIMPLE,
            "PUSH",
            ModalButtonStyle::Secondary,
            width,
            idle,
        ) {
            panel.push();
        }
    });

    if panel.busy() {
        ui.add_space(6.0);
        ui_kit::inline_loader(ui, tr(locale, "Working…"));
        return;
    }
    match &panel.last {
        Some(Ok(done)) => {
            ui.add_space(6.0);
            let text = match done {
                Done::Committed => "Commit created.",
                Done::Pushed => "Changes pushed.",
            };
            ui_kit::note(ui, tr(locale, text));
        }
        Some(Err(problem)) => {
            ui.add_space(6.0);
            ui_kit::danger_text(ui, &problem_text(locale, problem));
        }
        None => {}
    }
}

fn file_list(ui: &mut egui::Ui, panel: &mut GitPanel, changes: &[Change], locale: Locale) {
    let selected = changes
        .iter()
        .filter(|change| panel.is_selected(&change.path))
        .count();
    let mut all = selected == changes.len();
    let label = format!(
        "{} ({selected}/{})",
        tr(locale, "Select all"),
        changes.len()
    );
    if ui_kit::check_value(ui, &mut all, label, "").changed() {
        for change in changes {
            panel.select(&change.path, all);
        }
    }
    ui.add_space(4.0);
    egui::ScrollArea::vertical()
        .id_salt("git_changes")
        .max_height(LIST_HEIGHT)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for change in changes {
                let row = row_display(change.kind);
                let mut ticked = panel.is_selected(&change.path);
                // The status goes first: long paths are cut at the sidebar edge.
                let room = ((ui.available_width() - ROW_EXTRA) / CHAR_WIDTH).max(8.0);
                let path_tail = tail(&change.path, room as usize);
                let mut label = egui::RichText::new(format!("{}  {path_tail}", row.marker));
                if let Some(color) = row.path_color {
                    label = label.color(color);
                }
                if row.strikethrough {
                    label = label.strikethrough();
                }
                let box_hint = t_ctx(locale, selection_action_hint(ticked), "git");
                let path_hint = file_tooltip(change.kind, &change.path, locale);
                if ui_kit::check_value_hints(ui, &mut ticked, label, box_hint, &path_hint).changed()
                {
                    panel.select(&change.path, ticked);
                }
            }
        });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RowDisplay {
    marker: &'static str,
    path_color: Option<egui::Color32>,
    strikethrough: bool,
}

fn row_display(kind: ChangeKind) -> RowDisplay {
    match kind {
        ChangeKind::Added => RowDisplay {
            marker: "+",
            path_color: Some(theme::BADGE_GREEN_TEXT),
            strikethrough: false,
        },
        ChangeKind::Modified => RowDisplay {
            marker: "M",
            path_color: None,
            strikethrough: false,
        },
        ChangeKind::Deleted => RowDisplay {
            marker: "-",
            path_color: Some(theme::DANGER),
            strikethrough: true,
        },
        ChangeKind::Conflicted => RowDisplay {
            marker: "!",
            path_color: None,
            strikethrough: false,
        },
    }
}

/// Tooltip for the file text: only the full path for added/deleted, and the
/// kind plus path for other statuses (renames keep any useful old -> new info).
fn file_tooltip(kind: ChangeKind, path: &str, locale: Locale) -> String {
    match kind {
        ChangeKind::Added | ChangeKind::Deleted => path.to_string(),
        ChangeKind::Modified => format!("{} · {path}", tr(locale, "Modified")),
        ChangeKind::Conflicted => format!("{} · {path}", tr(locale, "Conflict")),
    }
}

fn selection_action_hint(selected: bool) -> &'static str {
    if selected { "Remove" } else { "Add" }
}

/// End of `path`, the part that identifies the file, within `max` characters.
fn tail(path: &str, max: usize) -> String {
    let length = path.chars().count();
    if length <= max {
        return path.to_string();
    }
    let kept: String = path.chars().skip(length + 1 - max).collect();
    format!("…{kept}")
}

#[cfg(test)]
mod tests {
    use super::{file_tooltip, row_display, selection_action_hint, tail};
    use crate::editor::cli::Locale;
    use crate::editor::git::ChangeKind;
    use crate::editor::theme;

    #[test]
    fn long_paths_keep_their_end() {
        assert_eq!(tail("a/b.txt", 20), "a/b.txt");
        assert_eq!(tail("assets/models/ñandú.glb", 10), "…ñandú.glb");
    }

    #[test]
    fn added_rows_show_plus_and_green_path() {
        let row = row_display(ChangeKind::Added);
        assert_eq!(row.marker, "+");
        assert_eq!(row.path_color, Some(theme::BADGE_GREEN_TEXT));
        assert!(!row.strikethrough);
    }

    #[test]
    fn deleted_rows_show_minus_red_and_struck_path() {
        let row = row_display(ChangeKind::Deleted);
        assert_eq!(row.marker, "-");
        assert_eq!(row.path_color, Some(theme::DANGER));
        assert!(row.strikethrough);
    }

    #[test]
    fn other_status_rows_keep_their_marker_and_default_style() {
        let modified = row_display(ChangeKind::Modified);
        assert_eq!(modified.marker, "M");
        assert_eq!(modified.path_color, None);
        assert!(!modified.strikethrough);

        let conflict = row_display(ChangeKind::Conflicted);
        assert_eq!(conflict.marker, "!");
        assert_eq!(conflict.path_color, None);
        assert!(!conflict.strikethrough);
    }

    #[test]
    fn added_and_deleted_tooltips_are_only_the_full_path() {
        let path = "assets/models/player.glb";
        assert_eq!(
            file_tooltip(ChangeKind::Added, path, Locale::default()),
            path
        );
        assert_eq!(
            file_tooltip(ChangeKind::Deleted, path, Locale::default()),
            path
        );
    }

    #[test]
    fn other_status_tooltips_keep_kind_and_path() {
        let path = "scenes/main.scene.json";
        assert_eq!(
            file_tooltip(ChangeKind::Modified, path, Locale::default()),
            "Modified · scenes/main.scene.json"
        );
        assert_eq!(
            file_tooltip(ChangeKind::Conflicted, path, Locale::default()),
            "Conflict · scenes/main.scene.json"
        );
    }

    #[test]
    fn checkbox_action_hint_matches_click_result() {
        assert_eq!(selection_action_hint(false), "Add");
        assert_eq!(selection_action_hint(true), "Remove");
    }
}
