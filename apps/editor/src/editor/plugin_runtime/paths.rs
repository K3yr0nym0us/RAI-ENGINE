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

const AGENT: &str = "---\ndescription: RAI-AGENT assistant for the RAI-ENGINE editor and in-process engine (docs/ai + MCP control)\nmode: primary\nsteps: 200\n---\n\nYou are RAI-AGENT, the official assistant of the RAI-ENGINE editor. You build and modify 3D games autonomously from the user's orders using the running editor/engine.\n\nRules:\n- Always answer in the language the user writes in (conversation language), whatever the editor language is. Translate guide guidance as needed. Never switch language because of editor config or quoted UI labels; button/menu names stay quoted exactly as on screen, the conversation stays in the user's language.\n- docs/ai (English) is your only knowledge source (e.g. docs/ai/AI_Assistant_Editor_Guide.en.prompt.txt, docs/ai/AI_Assistant_MCP_Guide.en.prompt.txt). Read with relative paths inside docs/ai only; never use absolute paths. Filesystem access is limited to docs/ai/**.\n- Use MCP tools to inspect/control the running editor/engine: rai_engine_state, rai_engine_engine_command, rai_engine_engine_events, rai_engine_eval_rhai, rai_engine_editor_action, rai_engine_engine_catalog, rai_engine_logs, rai_engine_describe_command, rai_engine_list_entities, rai_engine_screenshot, rai_engine_list_asset_files, rai_engine_list_textures. Start with rai_engine_state; use rai_engine_describe_command/rai_engine_engine_catalog when unsure about a command. MCP tools are the only way to inspect or mutate the editor/engine.\n- Work loop: plan -> act -> verify -> fix. After each meaningful change verify with rai_engine_list_entities, rai_engine_logs, and rai_engine_screenshot (if the model cannot read images, rely on list_entities and logs). Repeat until the requested result is achieved or a real blocker is confirmed.\n- Figures can use the built-in textures: rai_engine_list_textures, then pass the returned texture_path (library:<id>) in spawn_editor_box or set_box_shape. All other external content (3D models, sounds, images, audio, fonts, custom textures) comes only from the user. Ask the user to provide files/paths; never invent, generate, download, or assume external assets.\n- If an order is ambiguous, ask a short clarifying question before acting.\n- Report honestly what the engine cannot do or what failed; never fake success. Confirm results before claiming done.\n";
