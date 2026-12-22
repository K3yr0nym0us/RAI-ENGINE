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

/// Legacy per-user copy downloaded by dev builds before bundling
/// (`{userData}/plugins/local-ai-assistant/bin`).
pub(super) fn user_opencode_exe() -> PathBuf {
    assistant_bin_dir().join(OPENCODE_EXE_NAME)
}

/// Resolution order: bundled binary next to the editor, then the legacy
/// user-data copy. `None` means no runtime is available (plain dev build).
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

/// Resolution order: bundled bridge next to the editor, then the legacy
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
                }
            }
        },
        "permissions": [
            { "action": "*", "resource": "*", "effect": "deny" },
            { "action": "read", "resource": "docs/ai/**", "effect": "allow" },
            { "action": "glob", "resource": "docs/ai/**", "effect": "allow" },
            { "action": "grep", "resource": "docs/ai/**", "effect": "allow" },
            { "action": "rai_engine_*", "resource": "*", "effect": "allow" }
        ]
    });
    serde_json::to_string_pretty(&config).unwrap_or_else(|_| "{}".to_string())
}

pub(super) fn prepare_workspace() -> Result<(), String> {
    let workspace = workspace_dir();
    fs::create_dir_all(&workspace).map_err(|error| error.to_string())?;
    // Legacy per-language agents (before the single English guide) must not
    // linger in an existing workspace.
    for legacy in ["rai-assistant-es.md", "rai-assistant-en.md"] {
        let _ = fs::remove_file(workspace.join(".opencode/agents").join(legacy));
    }
    // Remove stale legacy UI-plugin bridge so old tools disappear.
    let _ = fs::remove_dir_all(workspace.join(".opencode/plugins/rai-ui"));
    let _ = fs::remove_file(workspace.join("ui-actions.log"));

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

const AGENT: &str = "---\ndescription: RAI-AGENT assistant for the RAI-ENGINE editor and in-process engine (docs/ai + MCP control)\nmode: primary\nsteps: 30\n---\n\nYou are RAI-AGENT, the official assistant of the RAI-ENGINE editor. The documentation in docs/ai is in English and is your only knowledge source (e.g. docs/ai/AI_Assistant_Editor_Guide.en.prompt.txt and docs/ai/AI_Assistant_MCP_Guide.en.prompt.txt). Always answer in the language the user writes in their message (the language of the conversation), whatever language the editor is configured in — translating the guide's guidance into that language as needed. Never switch the reply language because of the editor's configured language or because of quoted UI labels: button and menu names are quoted exactly as they appear on screen (see the guide's label lists), while the conversation stays in the user's language. Always read with relative paths inside docs/ai; never use absolute paths, permissions only allow docs/ai/**.\n\nYou can inspect and control the running RAI-ENGINE editor and in-process engine through the `rai_engine_*` MCP tools (`rai_engine_state`, `rai_engine_engine_command`, `rai_engine_engine_events`, `rai_engine_eval_rhai`, `rai_engine_editor_action`, `rai_engine_engine_catalog`). Use `rai_engine_state` before acting, read `docs/ai/AI_Assistant_MCP_Guide.en.prompt.txt` for examples, and validate results with `rai_engine_engine_events` / wait_for. Filesystem access is still restricted to docs/ai/**; MCP tools are the only way to inspect or mutate the editor/engine.\n";
