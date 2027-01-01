//! Background task toasts stacked in the bottom-right corner of the right
//! sidebar, above the Build game footer and below RAI-AGENT.
//!
//! Placement is pure rect math over the right sidebar and its footer; drawing
//! is a non-blocking foreground `Area` per toast using the catalog widget
//! [`task_toast`](rai_engine_ui::widgets::task_toast).

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::editor::app::EditorApp;
use crate::editor::background_tasks::{BackgroundTask, TaskKind, TaskStatus};
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::ui::components::{TASK_TOAST_HEIGHT, TaskToast, TaskToastStatus, task_toast};

/// Horizontal margin keeping every toast inside the right sidebar rect.
pub(crate) const TOAST_SIDE_MARGIN: f32 = 10.0;
/// Vertical gap between the toast stack and the Build game footer bar.
pub(crate) const TOAST_FOOTER_GAP: f32 = 10.0;
/// Vertical gap between stacked toasts.
pub(crate) const TOAST_STACK_GAP: f32 = 8.0;
/// Vertical gap kept between RAI-AGENT (pet/chat) and the top toast.
pub(crate) const TOAST_PET_GAP: f32 = 10.0;
/// Wider sidebars never stretch a toast past this width.
const MAX_TOAST_WIDTH: f32 = 248.0;
/// Repaint cadence while only linger timers (done toasts) are pending.
const LINGER_REPAINT: Duration = Duration::from_millis(100);

/// Stack layout for `count` toasts inside the right `sidebar`, above `footer`.
/// Returns the visible toast rects bottom-most first; cards that do not fit in
/// a small window are left out rather than overlapping the footer or leaving
/// the sidebar horizontal bounds.
pub(crate) fn toast_stack_rects(
    count: usize,
    sidebar: egui::Rect,
    footer: egui::Rect,
) -> Vec<egui::Rect> {
    if count == 0 || sidebar.width() <= 0.0 || sidebar.height() <= 0.0 {
        return Vec::new();
    }
    let width = (sidebar.width() - 2.0 * TOAST_SIDE_MARGIN).clamp(0.0, MAX_TOAST_WIDTH);
    if width <= 0.0 {
        return Vec::new();
    }
    let x = (sidebar.right() - TOAST_SIDE_MARGIN - width).max(sidebar.left());
    let min_top = sidebar.top() + TOAST_SIDE_MARGIN;
    let bottom_limit = (footer.top() - TOAST_FOOTER_GAP).min(sidebar.bottom() - TOAST_SIDE_MARGIN);
    let mut next_bottom = bottom_limit;
    let mut rects = Vec::with_capacity(count.min(8));
    for _ in 0..count {
        let top = next_bottom - TASK_TOAST_HEIGHT;
        if top < min_top {
            break;
        }
        rects.push(egui::Rect::from_min_size(
            egui::pos2(x, top),
            egui::vec2(width, TASK_TOAST_HEIGHT),
        ));
        next_bottom = top - TOAST_STACK_GAP;
    }
    rects
}

/// Extra bottom offset for the RAI-AGENT spawn anchor so the pet/chat stays
/// above the visible toast stack. Zero without toasts (or without room).
pub(crate) fn agent_bottom_lift(
    content: egui::Rect,
    sidebar: Option<egui::Rect>,
    footer: Option<egui::Rect>,
    toast_count: usize,
    base_bottom_margin: f32,
) -> f32 {
    let (Some(sidebar), Some(footer)) = (sidebar, footer) else {
        return 0.0;
    };
    let rects = toast_stack_rects(toast_count, sidebar, footer);
    let Some(top) = rects.last().map(|rect| rect.top()) else {
        return 0.0;
    };
    let default_pet_bottom = content.bottom() - base_bottom_margin;
    let target_pet_bottom = top - TOAST_PET_GAP;
    (default_pet_bottom - target_pet_bottom).max(0.0)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LauncherUpdateToast {
    phase: LauncherUpdatePhase,
    percent: u8,
    version: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LauncherUpdatePhase {
    Downloading,
    Ready,
}

fn read_launcher_update_status() -> Option<LauncherUpdateToast> {
    let path = rai_engine_core::platform::user_data_dir().join("launcher-update-status.json");
    let text = std::fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let phase = value.get("phase").and_then(serde_json::Value::as_str)?;
    let percent = value
        .get("percent")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0)
        .min(100) as u8;
    let version = value
        .get("version")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned);

    match phase {
        "downloading" => Some(LauncherUpdateToast {
            phase: LauncherUpdatePhase::Downloading,
            percent,
            version,
        }),
        "ready" => Some(LauncherUpdateToast {
            phase: LauncherUpdatePhase::Ready,
            percent: 100,
            version,
        }),
        _ => None,
    }
}

fn cached_launcher_update_toast(now: Instant) -> Option<LauncherUpdateToast> {
    struct Cache {
        next_poll: Option<Instant>,
        value: Option<LauncherUpdateToast>,
    }
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let mutex = CACHE.get_or_init(|| {
        Mutex::new(Cache {
            next_poll: None,
            value: None,
        })
    });
    let mut cache = mutex.lock().ok()?;
    let should_poll = cache.next_poll.is_none_or(|deadline| now >= deadline);
    if should_poll {
        cache.value = read_launcher_update_status();
        cache.next_poll = Some(now + Duration::from_secs(1));
    }
    cache.value.clone()
}

fn launcher_update_message(
    toast: &LauncherUpdateToast,
    locale: Locale,
) -> (String, String, TaskToastStatus, f32) {
    let is_es = locale.as_str().starts_with("es");
    match toast.phase {
        LauncherUpdatePhase::Downloading => {
            let title = if is_es {
                "Actualización".to_owned()
            } else {
                "Update".to_owned()
            };
            let message = if is_es {
                format!("Descargando actualización... {}%", toast.percent)
            } else {
                format!("Downloading update... {}%", toast.percent)
            };
            (
                title,
                message,
                TaskToastStatus::Running,
                toast.percent as f32 / 100.0,
            )
        }
        LauncherUpdatePhase::Ready => {
            let title = if is_es {
                "Actualización".to_owned()
            } else {
                "Update".to_owned()
            };
            let message = match (&toast.version, is_es) {
                (Some(version), true) => format!("Reinicia para actualizar a v{version}"),
                (Some(version), false) => format!("Restart to update to v{version}"),
                (None, true) => "Reinicia para actualizar".to_owned(),
                (None, false) => "Restart to update".to_owned(),
            };
            (title, message, TaskToastStatus::Done, 1.0)
        }
    }
}

/// Short body line shown inside one toast, translated through `tr`.
fn toast_message(task: &BackgroundTask, locale: Locale) -> String {
    if task.kind == TaskKind::SaveProject && task.status == TaskStatus::Running {
        let step = if task.done == 0 {
            "Reading the scene from the engine..."
        } else {
            "Writing the project file..."
        };
        return tr(locale, step).to_owned();
    }
    if let Some(message) = task
        .message
        .as_deref()
        .filter(|message| !message.is_empty())
    {
        return message.to_owned();
    }
    match task.status {
        TaskStatus::Running => tr(locale, task.kind.running_key()).to_owned(),
        TaskStatus::Done => tr(locale, "Completed").to_owned(),
        TaskStatus::Failed => tr(locale, "The task could not be completed").to_owned(),
    }
}

fn toast_status(status: TaskStatus) -> TaskToastStatus {
    match status {
        TaskStatus::Running => TaskToastStatus::Running,
        TaskStatus::Done => TaskToastStatus::Done,
        TaskStatus::Failed => TaskToastStatus::Failed,
    }
}

/// Draws the task toasts over the right sidebar and expires finished ones.
pub(crate) fn show(ctx: &egui::Context, app: &mut EditorApp) {
    let now = Instant::now();
    app.background_tasks.tick(now);
    let launcher_update = cached_launcher_update_toast(now);
    let task_count = app.background_tasks.tasks().len();
    let total_count = task_count + usize::from(launcher_update.is_some());
    if total_count == 0 {
        return;
    }
    if app.background_tasks.has_running()
        || matches!(
            launcher_update.as_ref().map(|toast| toast.phase),
            Some(LauncherUpdatePhase::Downloading)
        )
    {
        ctx.request_repaint();
    } else if app.background_tasks.has_done() {
        ctx.request_repaint_after(LINGER_REPAINT);
    }

    let (Some(sidebar), Some(footer)) = (app.right_sidebar_rect, app.right_sidebar_footer_rect)
    else {
        return;
    };
    let rects = toast_stack_rects(total_count, sidebar, footer);
    if rects.is_empty() {
        return;
    }
    let locale = app.cli.locale;
    let mut dismissed: Option<String> = None;

    let task_rects = if launcher_update.is_some() {
        rects.iter().copied().skip(1).collect::<Vec<_>>()
    } else {
        rects.clone()
    };
    // Rect 0 is the bottom-most: the newest task sits at the bottom corner.
    let visible: Vec<(BackgroundTask, egui::Rect)> = app
        .background_tasks
        .tasks()
        .iter()
        .rev()
        .take(task_rects.len())
        .cloned()
        .zip(task_rects)
        .collect();
    for (task, rect) in visible {
        let title = tr(locale, task.kind.title_key());
        let message = toast_message(&task, locale);
        let status = toast_status(task.status);
        let dismiss_hint = (task.status == TaskStatus::Failed).then(|| tr(locale, "Dismiss"));
        let toast = TaskToast {
            title,
            message: &message,
            progress: task.progress(),
            status,
        };
        egui::Area::new(egui::Id::new(("editor_task_toast", task.id.as_str())))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .movable(false)
            .show(ctx, |ui| {
                ui.push_id(("task_toast", task.id.as_str()), |ui| {
                    if task_toast(ui, rect.width(), &toast, dismiss_hint) {
                        dismissed = Some(task.id.clone());
                    }
                });
            });
    }
    if let Some(id) = dismissed {
        app.background_tasks.dismiss(&id);
    }

    if let Some(update) = launcher_update {
        let rect = rects[0];
        let (title, message, status, progress) = launcher_update_message(&update, locale);
        let toast = TaskToast {
            title: &title,
            message: &message,
            progress,
            status,
        };
        egui::Area::new(egui::Id::new("editor_launcher_update_toast"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .movable(false)
            .show(ctx, |ui| {
                ui.push_id("launcher_update_toast", |ui| {
                    let _ = task_toast(ui, rect.width(), &toast, None);
                });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::theme;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(width, height))
    }

    fn right_sidebar(height: f32) -> egui::Rect {
        rect(
            1920.0 - theme::SIDEBAR_WIDTH,
            0.0,
            theme::SIDEBAR_WIDTH,
            height,
        )
    }

    fn footer(sidebar: egui::Rect) -> egui::Rect {
        rect(
            sidebar.left(),
            sidebar.bottom() - 46.0,
            sidebar.width(),
            46.0,
        )
    }

    #[test]
    fn save_task_message_names_the_current_step_and_done_state() {
        let locale = Locale::parse("es");
        let mut task = BackgroundTask {
            id: "editor_save".to_owned(),
            kind: TaskKind::SaveProject,
            status: TaskStatus::Running,
            done: 0,
            total: 2,
            message: None,
            finished_at: None,
        };
        assert_eq!(
            toast_message(&task, locale),
            "Leyendo la escena del motor..."
        );
        task.done = 1;
        assert_eq!(
            toast_message(&task, locale),
            "Escribiendo el archivo del proyecto..."
        );
        task.status = TaskStatus::Done;
        assert_eq!(toast_message(&task, locale), "Completado");

        task.status = TaskStatus::Failed;
        task.message = Some("disk full".into());
        assert_eq!(toast_message(&task, locale), "disk full");
    }

    #[test]
    fn toasts_stack_inside_the_right_sidebar_above_the_footer() {
        let sidebar = right_sidebar(1080.0);
        let footer = footer(sidebar);
        let rects = toast_stack_rects(3, sidebar, footer);
        assert_eq!(rects.len(), 3);
        assert_eq!(
            rects[0].width(),
            theme::SIDEBAR_WIDTH - 2.0 * TOAST_SIDE_MARGIN
        );
        assert_eq!(rects[0].bottom(), footer.top() - TOAST_FOOTER_GAP);
        for card in &rects {
            assert!(card.left() >= sidebar.left());
            assert!(card.right() <= sidebar.right());
            assert!(card.top() >= sidebar.top());
            assert!(card.bottom() <= footer.top() - TOAST_FOOTER_GAP + 0.01);
        }
        for pair in rects.windows(2) {
            let (lower, upper) = (pair[0], pair[1]);
            assert!(upper.bottom() <= lower.top());
            assert!((lower.top() - upper.bottom() - TOAST_STACK_GAP).abs() < 0.01);
        }
    }

    #[test]
    fn toasts_never_leave_a_narrow_or_collapsed_sidebar() {
        for width in [
            0.0,
            1.0,
            12.0,
            20.0,
            21.0,
            40.0,
            90.0,
            180.0,
            theme::SIDEBAR_WIDTH,
            400.0,
            1200.0,
        ] {
            for left in [0.0, 300.0, 1652.0] {
                let sidebar = rect(left, 0.0, width, 900.0);
                let footer = rect(left, 854.0, width, 46.0);
                for card in toast_stack_rects(4, sidebar, footer) {
                    assert!(card.left() >= sidebar.left() - 0.001, "width={width}");
                    assert!(card.right() <= sidebar.right() + 0.001, "width={width}");
                    assert!(card.width() > 0.0);
                }
            }
        }
        // Collapsed sidebar: no space for a card, so nothing is painted.
        let collapsed = rect(0.0, 0.0, 15.0, 900.0);
        assert!(toast_stack_rects(2, collapsed, rect(0.0, 854.0, 15.0, 46.0)).is_empty());
    }

    #[test]
    fn small_windows_keep_only_the_toasts_that_fit_above_the_footer() {
        let sidebar = right_sidebar(150.0);
        let footer = rect(sidebar.left(), 104.0, sidebar.width(), 46.0);
        let rects = toast_stack_rects(5, sidebar, footer);
        assert_eq!(rects.len(), 1);
        assert!(rects[0].top() >= sidebar.top() + TOAST_SIDE_MARGIN);
        assert!(rects[0].bottom() <= footer.top() - TOAST_FOOTER_GAP);

        let no_room = rect(0.0, 0.0, theme::SIDEBAR_WIDTH, 80.0);
        let no_footer = rect(0.0, 34.0, theme::SIDEBAR_WIDTH, 46.0);
        assert!(toast_stack_rects(1, no_room, no_footer).is_empty());
    }

    #[test]
    fn agent_lift_keeps_the_pet_above_the_top_toast() {
        let content = rect(0.0, 0.0, 1920.0, 1080.0);
        let sidebar = right_sidebar(1080.0);
        let footer = footer(sidebar);
        let base_bottom = 64.0;
        assert_eq!(
            agent_bottom_lift(content, Some(sidebar), Some(footer), 0, base_bottom),
            0.0
        );
        assert_eq!(
            agent_bottom_lift(content, None, Some(footer), 2, base_bottom),
            0.0
        );

        let rects = toast_stack_rects(3, sidebar, footer);
        let lift = agent_bottom_lift(content, Some(sidebar), Some(footer), 3, base_bottom);
        let pet_bottom = content.bottom() - base_bottom - lift;
        assert!((pet_bottom - (rects.last().unwrap().top() - TOAST_PET_GAP)).abs() < 0.01);
        assert!(pet_bottom < rects.last().unwrap().top());

        let more = agent_bottom_lift(content, Some(sidebar), Some(footer), 5, base_bottom);
        assert!(more > lift);
    }
}
