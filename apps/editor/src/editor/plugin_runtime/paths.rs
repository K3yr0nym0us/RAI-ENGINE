use std::{
    fs,
    path::{Path, PathBuf},
};

use super::ASSISTANT_ID;

#[cfg(windows)]
const OPENCODE_EXE_NAME: &str = "opencode.exe";
#[cfg(not(windows))]
const OPENCODE_EXE_NAME: &str = "opencode";

#[cfg(windows)]
const MCP_EXE_NAME: &str = "rai_engine_mcp.exe";
#[cfg(not(windows))]
const MCP_EXE_NAME: &str = "rai_engine_mcp";

// ---------------------------------------------------------------------------
// Rutas
// ---------------------------------------------------------------------------

/// Directorio de datos de usuario compartido con el launcher y el editor.
pub fn user_data_dir() -> PathBuf {
    rai_engine_core::platform::user_data_dir()
}

pub fn plugins_dir() -> PathBuf {
    user_data_dir().join("plugins")
}

pub fn plugin_dir(id: &str) -> PathBuf {
    super::plugins_dir().join(id)
}

pub(super) fn assistant_bin_dir() -> PathBuf {
    plugin_dir(ASSISTANT_ID).join("bin")
}

/// Directory holding the editor executable. In the packaged layout this is
/// also where `build-dist` places the bundled OpenCode binary and `docs/ai`.
fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Bundled binary shipped next to the editor executable (packaged builds).
pub(super) fn bundled_opencode_exe() -> PathBuf {
    exe_dir().join(OPENCODE_EXE_NAME)
}

/// Per-user copy used by dev builds
/// (`{userData}/plugins/local-ai-assistant/bin`).
pub(super) fn user_opencode_exe() -> PathBuf {
    assistant_bin_dir().join(OPENCODE_EXE_NAME)
}

/// Resolution order: bundled binary next to the editor, then the per-user
/// data copy. `None` means no runtime is available (plain dev build).
pub(super) fn resolved_opencode_exe() -> Option<PathBuf> {
    let bundled = bundled_opencode_exe();
    if bundled.is_file() {
        return Some(bundled);
    }
    let user = user_opencode_exe();
    user.is_file().then_some(user)
}

pub(super) fn opencode_exe() -> PathBuf {
    resolved_opencode_exe().unwrap_or_else(user_opencode_exe)
}

/// Bundled MCP bridge shipped next to the editor executable.
pub(super) fn bundled_mcp_exe() -> PathBuf {
    exe_dir().join(MCP_EXE_NAME)
}

/// Resolution order: bundled bridge next to the editor, then the
/// assistant bin dir.
pub(super) fn resolved_mcp_exe() -> Option<PathBuf> {
    let bundled = bundled_mcp_exe();
    if bundled.is_file() {
        return Some(bundled);
    }
    let legacy = assistant_bin_dir().join(MCP_EXE_NAME);
    legacy.is_file().then_some(legacy)
}

pub(super) fn workspace_dir() -> PathBuf {
    plugin_dir(ASSISTANT_ID).join("workspace")
}

pub(super) fn xdg_dir(name: &str) -> PathBuf {
    plugin_dir(ASSISTANT_ID).join("xdg").join(name)
}

pub(super) fn service_json() -> PathBuf {
    xdg_dir("state").join("opencode").join("service.json")
}

pub(super) fn docs_ai_source() -> Option<PathBuf> {
    // Packaged builds bundle `docs/ai` next to the editor executable (see
    // `build-dist`); dev builds resolve it from the repo checkout.
    let packaged = exe_dir().join("docs/ai");
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/ai");
    [packaged, repo, PathBuf::from("docs/ai")]
        .into_iter()
        .find(|dir| dir.is_dir())
}

// ---------------------------------------------------------------------------
// Workspace del asistente
// ---------------------------------------------------------------------------

pub(super) fn opencode_config(mcp_exe: &Path, discovery: &Path) -> String {
    let config = serde_json::json!({
        "$schema": "https://opencode.ai/config.json",
        "default_agent": "rai-assistant",
        "update": "disable",
        "snapshots": false,
        "formatter": false,
        "agents": {
            "researcher": {
                "description": "Searches the web for 3D models, textures and asset info in the background; reports findings without editing the project",
                "mode": "subagent",
                "system": "You research the web for the user's project. Use playwright_* tools only for what the user asked; every call asks the user for approval. Report source URLs, licenses, sizes and exact findings concisely. Never edit the project or claim to have imported anything.",
                "permissions": [
                    { "action": "*", "resource": "*", "effect": "deny" },
                    { "action": "playwright_*", "resource": "*", "effect": "ask" },
                    { "action": "read", "resource": "docs/ai/**", "effect": "allow" },
                    { "action": "glob", "resource": "docs/ai/**", "effect": "allow" },
                    { "action": "grep", "resource": "docs/ai/**", "effect": "allow" }
                ]
            },
            "builder": {
                "description": "Builds and edits scenes, entities and UI in the running editor using rai_engine_* tools",
                "mode": "subagent",
                "system": "You build and modify scenes and systems in the running RAI-ENGINE editor using rai_engine_* MCP tools. Read docs/ai as needed. Report results and problems concisely; the user tests your builds.",
                "permissions": [
                    { "action": "*", "resource": "*", "effect": "deny" },
                    { "action": "rai_engine_*", "resource": "*", "effect": "allow" },
                    { "action": "rai_engine_agent_camera", "resource": "*", "effect": "ask" },
                    { "action": "rai_engine_screenshot", "resource": "*", "effect": "ask" },
                    { "action": "read", "resource": "docs/ai/**", "effect": "allow" },
                    { "action": "glob", "resource": "docs/ai/**", "effect": "allow" },
                    { "action": "grep", "resource": "docs/ai/**", "effect": "allow" }
                ]
            }
        },
        "mcp": {
            "servers": {
                "rai_engine": {
                    "type": "local",
                    "command": [mcp_exe],
                    "environment": {
                        "RAI_MCP_DISCOVERY": discovery
                    },
                    "codemode": false,
                    "protocol": "legacy"
                },
                "playwright": {
                    "type": "local",
                    "command": ["npx", "-y", "@playwright/mcp@latest", "--headless", "--isolated"],
                    "codemode": false,
                    "protocol": "legacy"
                }
            }
        },
        "permissions": [
            { "action": "*", "resource": "*", "effect": "deny" },
            { "action": "playwright_*", "resource": "*", "effect": "ask" },
            { "action": "subagent", "resource": "researcher", "effect": "allow" },
            { "action": "subagent", "resource": "builder", "effect": "allow" },
            { "action": "read", "resource": "docs/ai/**", "effect": "allow" },
            { "action": "glob", "resource": "docs/ai/**", "effect": "allow" },
            { "action": "grep", "resource": "docs/ai/**", "effect": "allow" },
            { "action": "rai_engine_*", "resource": "*", "effect": "allow" },
            { "action": "rai_engine_agent_camera", "resource": "*", "effect": "ask" },
            { "action": "rai_engine_screenshot", "resource": "*", "effect": "ask" }
        ]
    });
    serde_json::to_string_pretty(&config).unwrap_or_else(|_| "{}".to_string())
}

pub(super) fn prepare_workspace() -> Result<(), String> {
    let workspace = workspace_dir();
    fs::create_dir_all(&workspace).map_err(|error| error.to_string())?;
    let mcp_exe = resolved_mcp_exe().unwrap_or_else(bundled_mcp_exe);
    let discovery = rai_engine_mcp::discovery::discovery_path();
    let config = opencode_config(&mcp_exe, &discovery);

    let files = [
        ("opencode.jsonc", config),
        (".opencode/agents/rai-assistant.md", AGENT.to_string()),
    ];
    for (relative, content) in files {
        let path = workspace.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        fs::write(path, content).map_err(|error| error.to_string())?;
    }
    if let Some(source) = docs_ai_source() {
        let target = workspace.join("docs/ai");
        if target.exists() {
            let _ = fs::remove_dir_all(&target);
        }
        copy_dir(&source, &target)?;
    }
    let global = xdg_dir("config").join("opencode/opencode.json");
    if let Some(parent) = global.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    fs::write(global, GLOBAL_CONFIG).map_err(|error| error.to_string())
}

pub(super) fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|error| error.to_string())?;
    for entry in fs::read_dir(from).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

const GLOBAL_CONFIG: &str = r#"{
  "$schema": "https://opencode.ai/config.json",
  "update": "disable",
  "snapshots": false,
  "formatter": false
}
"#;

const AGENT: &str = include_str!("agent.md");
