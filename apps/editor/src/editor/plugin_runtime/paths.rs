use std::{
    fs,
    path::{Path, PathBuf},
};

use super::ASSISTANT_ID;

#[cfg(windows)]
const OPENCODE_EXE_NAME: &str = "opencode.exe";
#[cfg(not(windows))]
const OPENCODE_EXE_NAME: &str = "opencode";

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

pub(super) fn prepare_workspace() -> Result<(), String> {
    let workspace = workspace_dir();
    fs::create_dir_all(&workspace).map_err(|error| error.to_string())?;
    // Legacy per-language agents (before the single English guide) must not
    // linger in an existing workspace.
    for legacy in ["rai-assistant-es.md", "rai-assistant-en.md"] {
        let _ = fs::remove_file(workspace.join(".opencode/agents").join(legacy));
    }
    let files = [
        ("opencode.jsonc", PROJECT_CONFIG),
        (".opencode/agents/rai-assistant.md", AGENT),
        (".opencode/plugins/rai-ui/index.ts", RAI_UI_PLUGIN),
    ];
    for (relative, content) in files {
        let path = workspace.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        fs::write(
            path,
            content.replace("__LOG__", &ui_actions_log().to_string_lossy()),
        )
        .map_err(|error| error.to_string())?;
    }
    fs::write(workspace.join("ui-actions.log"), "").map_err(|error| error.to_string())?;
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

pub(super) fn ui_actions_log() -> PathBuf {
    workspace_dir().join("ui-actions.log")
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

const PROJECT_CONFIG: &str = r#"{
  "$schema": "https://opencode.ai/config.json",
  "default_agent": "rai-assistant",
  "update": "disable",
  "snapshots": false,
  "formatter": false,
  "plugins": ["./.opencode/plugins/rai-ui"],
  "permissions": [
    { "action": "*", "resource": "*", "effect": "deny" },
    { "action": "read", "resource": "docs/ai/**", "effect": "allow" },
    { "action": "glob", "resource": "docs/ai/**", "effect": "allow" },
    { "action": "grep", "resource": "docs/ai/**", "effect": "allow" },
    { "action": "rai_ui_*", "resource": "*", "effect": "allow" }
  ]
}
"#;

const AGENT: &str = "---\ndescription: RAI-AGENT assistant for the RAI-ENGINE editor (docs/ai only)\nmode: primary\nsteps: 10\n---\n\nYou are RAI-AGENT, the official assistant of the RAI-ENGINE editor. The documentation in docs/ai is in English and is your only knowledge source (e.g. docs/ai/AI_Assistant_Editor_Guide.en.prompt.txt). Always answer in the language the user writes in their message (the language of the conversation), whatever language the editor is configured in ÔÇö translating the guide's guidance into that language as needed. Never switch the reply language because of the editor's configured language or because of quoted UI labels: button and menu names are quoted exactly as they appear on screen (see the guide's label lists), while the conversation stays in the user's language. Always read with relative paths inside docs/ai; never use absolute paths, permissions only allow docs/ai/**.\n";

// ---------------------------------------------------------------------------
// Servidor OpenCode
// ---------------------------------------------------------------------------

pub(super) const RAI_UI_PLUGIN: &str = r#"import { appendFile } from 'node:fs/promises'
import { Plugin } from '@opencode/plugin'

const LOG_FILE = '__LOG__'

async function record(entry) {
  await appendFile(LOG_FILE, JSON.stringify({ at: new Date().toISOString(), ...entry }) + '\n', 'utf8')
  return 'OK'
}

export default Plugin.define({
  id: 'rai-ui',
  async setup(ctx) {
    await ctx.tool.transform((editor) => {
      editor.namespace({ name: 'rai_ui', description: 'Acciones de UI del editor RAI-ENGINE' })
      editor.add({
        name: 'open_accordion',
        description: 'Abre un acordeón del panel izquierdo del editor RAI-ENGINE',
        input: { type: 'object', properties: { accordionKey: { type: 'string' } }, required: ['accordionKey'] },
        options: { namespace: 'rai_ui', codemode: false },
        execute: async (input) => ({ content: await record({ tool: 'open_accordion', accordionKey: input.accordionKey }) }),
      })
      editor.add({
        name: 'highlight',
        description: 'Resalta un control de la UI del editor RAI-ENGINE',
        input: { type: 'object', properties: { targetId: { type: 'string' } }, required: ['targetId'] },
        options: { namespace: 'rai_ui', codemode: false },
        execute: async (input) => ({ content: await record({ tool: 'highlight', targetId: input.targetId }) }),
      })
    })
  },
})
"#;
