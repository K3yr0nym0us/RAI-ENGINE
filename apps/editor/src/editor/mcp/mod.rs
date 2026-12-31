pub(crate) mod activity;
pub(crate) mod asset_files;
pub(crate) mod authoring;
pub(crate) mod caps;
pub(crate) mod catalog;
pub(crate) mod command_catalog;
mod command_ids;
pub(crate) mod coordination;
#[cfg(test)]
mod docs_tests;
pub(crate) mod events;
pub(crate) mod idempotency;
pub(crate) mod input;
pub(crate) mod lease;
pub(crate) mod logs;
pub(crate) mod material_report;
pub(crate) mod protocol;
pub(crate) mod schema;
pub(crate) mod server;
pub(crate) mod state;
#[cfg(test)]
mod tests;
mod textures;
pub(crate) mod validate;

use serde_json::Value;

#[derive(Debug, Clone)]
pub(crate) struct UiResult {
    pub value: Value,
    pub baseline_seq: u64,
}

pub(crate) struct UiCall {
    pub tool: String,
    pub arguments: Value,
    pub reply: std::sync::mpsc::SyncSender<Result<UiResult, String>>,
}

pub(crate) use events::{record_editor_event, record_engine_event};
pub(crate) use server::{publish_for_active_scope, shutdown_for_exit, start};
