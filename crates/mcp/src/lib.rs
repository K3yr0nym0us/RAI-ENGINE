//! Shared MCP discovery, HTTP transport, and stdio bridge helpers for RAI-ENGINE.

pub mod bridge;
pub mod discovery;
pub mod http;

pub use discovery::{
    DISCOVERY_FILE_NAME, McpDiscovery, default_discovery_path, discovery_path, read_discovery,
    remove_discovery_if_pid, resolve_endpoint, write_discovery,
};
pub use http::{HttpResponse, MAX_HTTP_BODY_BYTES, post_json};
