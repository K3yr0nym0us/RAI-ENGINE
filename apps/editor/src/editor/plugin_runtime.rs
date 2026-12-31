//! Gestión de plugins 100 % Rust: estado en disco, descargas, instalación y
//! servidor OpenCode.
//!
//! Las operaciones largas se ejecutan en un hilo y publican su avance y result
//! through `UserEvent::PluginProgress` / `UserEvent::PluginFinished`.

mod child_guard;
mod child_output;
mod install;
mod paths;
mod process;
mod project_scope;
mod server;
mod state;
#[cfg(test)]
mod tests;

/// Internal storage id of the native assistant runtime (`state.json` key and
/// install directory). It is intentionally not a plugins-catalog entry: the
/// assistant lifecycle lives in its settings popup, not in the catalog modal.
pub(crate) const ASSISTANT_ID: &str = "local-ai-assistant";

pub(crate) use process::process_alive;
pub(crate) use project_scope::{ProjectScope, activate_project, active_scope, set_active_scope};
#[cfg(test)]
pub(crate) use server::set_test_endpoint;
pub(crate) use server::{
    assistant_api, assistant_discovery_path, assistant_selected_model, assistant_track_session,
    assistant_workspace_dir, prepare_active_workspace, workspace_dir_for_scope,
};

pub use install::{
    apply_finished, apply_progress, cancel_install, install_async, run_action_async,
};
pub use server::{
    assistant_settings, connect_go, disconnect_go, list_models, llm_snapshot_value,
    open_opencode_install_page, reply_permission, server_ready, server_running, set_model,
    shutdown_for_exit, start_login, start_server_async,
};
pub use state::{
    assistant_installed, library_path_for, plugin_install_available, read_state,
    texture_upscale_library_path, texture_upscale_ready, worldgen_library_path, write_state,
};

pub fn user_data_dir() -> std::path::PathBuf {
    paths::user_data_dir()
}

pub fn plugins_dir() -> std::path::PathBuf {
    paths::plugins_dir()
}

pub fn plugin_dir(id: &str) -> std::path::PathBuf {
    paths::plugin_dir(id)
}

pub fn start_server() -> Result<(), String> {
    server::start_server()
}

pub fn stop_server() -> Result<(), String> {
    server::stop_server()
}

pub fn preferences(plugin_id: &str) -> serde_json::Value {
    state::preferences(plugin_id)
}

pub fn update_preferences(plugin_id: &str, patch: serde_json::Value) {
    state::update_preferences(plugin_id, patch);
}
