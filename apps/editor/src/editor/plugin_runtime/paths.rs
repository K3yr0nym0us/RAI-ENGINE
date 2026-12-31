use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use super::ASSISTANT_ID;
use super::project_scope::{self, ProjectScope};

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

/// Isolated working directory for the OpenCode server process (no binary is
/// installed here; the CLI comes from the system).
pub(super) fn assistant_bin_dir() -> PathBuf {
    plugin_dir(ASSISTANT_ID).join("bin")
}

/// Directory holding the editor executable; packaged builds place `docs/ai`
/// and the MCP bridge next to it.
fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Resolves the OpenCode CLI installed on the system: first `opencode` on
/// `PATH` (on Windows also the native binary behind npm's `opencode.cmd`
/// shim), then the documented default install dir `$HOME/.opencode/bin`.
/// Cached for the editor session; installing OpenCode later asks for a
/// restart.
pub(super) fn resolved_opencode_exe() -> Option<PathBuf> {
    static RESOLVED: OnceLock<Option<PathBuf>> = OnceLock::new();
    RESOLVED
        .get_or_init(|| {
            let path_var = std::env::var_os("PATH");
            let home = std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .or_else(|| std::env::var_os("USERPROFILE").filter(|value| !value.is_empty()))
                .map(PathBuf::from);
            resolve_opencode_exe(path_var.as_deref(), home.as_deref())
        })
        .clone()
}

pub(super) fn resolve_opencode_exe(
    path_var: Option<&OsStr>,
    home: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(path_var) = path_var {
        for dir in std::env::split_paths(path_var) {
            if let Some(exe) = resolve_opencode_in_dir(&dir) {
                return Some(exe);
            }
        }
    }
    let home = home?;
    resolve_opencode_in_dir(&home.join(".opencode").join("bin"))
}

/// Native npm target next to a global `opencode` shim (for example
/// `%APPDATA%/npm/node_modules/@opencode/cli/bin/opencode.exe`).
fn npm_shim_target(dir: &Path) -> Option<PathBuf> {
    let target = dir
        .join("node_modules")
        .join("@opencode")
        .join("cli")
        .join("bin")
        .join(OPENCODE_EXE_NAME);
    target.is_file().then_some(target)
}

#[cfg(windows)]
fn resolve_opencode_in_dir(dir: &Path) -> Option<PathBuf> {
    let exe = dir.join(OPENCODE_EXE_NAME);
    if exe.is_file() {
        return Some(exe);
    }
    for shim in ["opencode.cmd", "opencode.bat"] {
        if dir.join(shim).is_file()
            && let Some(target) = npm_shim_target(dir)
        {
            return Some(target);
        }
    }
    None
}

#[cfg(not(windows))]
fn resolve_opencode_in_dir(dir: &Path) -> Option<PathBuf> {
    let exe = dir.join(OPENCODE_EXE_NAME);
    let meta = std::fs::metadata(&exe).ok()?;
    if !meta.is_file() {
        return None;
    }
    use std::os::unix::fs::PermissionsExt as _;
    if meta.permissions().mode() & 0o111 == 0 {
        return None;
    }
    // npm installs a small executable shell shim in the global bin dir;
    // prefer the real native binary it forwards to so process tracking and
    // cleanup compare the actual running image.
    if meta.len() <= 4096
        && let Some(target) = npm_shim_target(dir)
    {
        return Some(target);
    }
    Some(exe)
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

pub(super) fn workspace_dir_for(scope: &ProjectScope) -> PathBuf {
    plugin_dir(ASSISTANT_ID).join("workspaces").join(&scope.key)
}

pub(super) fn workspace_dir() -> PathBuf {
    workspace_dir_for(&project_scope::active_scope())
}

/// Per-project MCP discovery file handed to the OpenCode MCP bridge. A
/// previous project's bridge keeps its old path, so it can never reach this
/// project's editor even if its server process survives a crash.
pub(super) fn discovery_path_for(scope: &ProjectScope) -> PathBuf {
    plugin_dir(ASSISTANT_ID)
        .join("runtime")
        .join(format!("mcp-{}.json", scope.key))
}

pub(super) fn active_discovery_path() -> PathBuf {
    discovery_path_for(&project_scope::active_scope())
}

pub(super) fn service_project_file() -> PathBuf {
    plugin_dir(ASSISTANT_ID).join("opencode-service-project.json")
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
                "system": "You research the web for the user's project. Use playwright_* tools only for what the user asked; the first browser call in a task asks the user for approval and then stays allowed for that task. Report source URLs, licenses, sizes and exact findings concisely. Never edit the project or claim to have imported anything.",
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
                "system": "You build and modify scenes and systems in the running RAI-ENGINE editor using rai_engine_* MCP tools. Read docs/ai as needed. After moving, rotating or resizing an entity, always check and fix the movement scripts on it and its tooltips (see docs/ai/build.md). Parallel builders: use a distinct agent_id and lease your zone first. Report results and problems concisely; the user tests your builds.",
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
    let scope = project_scope::active_scope();
    let workspace = workspace_dir_for(&scope);
    let discovery = discovery_path_for(&scope);
    fs::create_dir_all(&workspace).map_err(|error| error.to_string())?;
    let mcp_exe = resolved_mcp_exe().unwrap_or_else(bundled_mcp_exe);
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
