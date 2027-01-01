//! Estado raíz de la aplicación egui.

mod build;
mod events;
mod logs;
mod project_name;
mod runtime;
mod save;
mod state;
#[cfg(test)]
mod tests;
mod types;

pub use self::build::{AndroidPreflightStatus, BuildEvent, BuildPlatform, PendingBuild};
pub(crate) use self::events::SCRIPTS_CLEARED;
pub use self::events::{CameraViewMode, ControlSummary, DebugMetrics, PlayView, SelectedEntity};
pub use self::logs::LogEntry;
#[cfg(test)]
pub use self::logs::format_log_entries;
pub(crate) use self::save::{EditorSaveOverlay, apply_save_overlay};
pub use self::save::{PendingSave, SaveStart};
pub use self::state::EditorApp;
pub(crate) use self::types::{ExitAction, RecentSave};
mod exit;
pub use self::types::{EditorStatus, MAX_LOG_ENTRIES, MAX_LOG_HISTORY};

// Restored from the original root so existing child modules that do
// `use super::*;` keep resolving the same names.
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};
use winit::event_loop::EventLoopProxy;

use crate::editor::assets::AssetLists;
use crate::editor::cli::Cli;
use crate::editor::project_state::ProjectState;
pub use crate::editor::project_state::{SaveSnapshotMirror, SharedProjectState};
use crate::editor::save::SaveSuccess;
use crate::editor::scenes::SceneList;
use crate::editor::socket_config::SocketConfigState;
use crate::editor::ui::sidebar_left::SidebarLeftState;
use crate::editor::ui::sidebar_right::SidebarRightState;
use crate::editor::ui_screens::{UiScreenEntry, UiScreenLists};
use crate::editor::user_event::UserEvent;
use crate::editor::world::WorldSettings;
