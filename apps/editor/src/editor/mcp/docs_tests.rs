//! Keeps the RAI-AGENT documentation (`docs/ai` and the agent prompt) in step
//! with the commands, editor actions, tools and Rhai API it describes.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use rai_engine_core::scripting::{ScriptEngineProfile, console_completion_candidates};

use super::{catalog, schema};

const AGENT: &str = include_str!("../plugin_runtime/agent.md");

/// Characters the agent carries on every turn. Raise only with a reason:
/// 5000 leaves room for the senior game-dev persona and behavior rules.
const AGENT_BUDGET: usize = 5_000;
const TOOLS_BUDGET: usize = 9_000;
/// Characters of the largest document read on demand.
const DOC_BUDGET: usize = 7_500;

fn docs_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/ai")
}

fn doc(name: &str) -> String {
    let path = docs_dir().join(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .replace("\r\n", "\n")
}

fn docs() -> Vec<(String, String)> {
    let mut names: Vec<String> = std::fs::read_dir(docs_dir())
        .expect("docs/ai")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .into_string()
                .expect("name")
        })
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let text = doc(&name);
            (name, text)
        })
        .collect()
}

fn is_word(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'
}

/// Contents of the single-backtick spans that are one lowercase identifier.
fn backticked(text: &str) -> BTreeSet<String> {
    text.lines()
        .flat_map(|line| line.split('`').skip(1).step_by(2))
        .filter(|span| !span.is_empty() && span.chars().all(is_word))
        .map(str::to_string)
        .collect()
}

/// Identifiers that follow `prefix` anywhere in `text`.
fn after(text: &str, prefix: &str) -> BTreeSet<String> {
    text.split(prefix)
        .skip(1)
        .map(|rest| rest.chars().take_while(|c| is_word(*c)).collect::<String>())
        .filter(|name| !name.is_empty())
        .collect()
}

#[test]
fn commands_doc_lists_exactly_the_engine_commands() {
    let real: BTreeSet<String> = schema::commands(true)
        .chain(schema::commands(false))
        .map(|item| item.name.clone())
        .collect();
    let documented = backticked(&doc("commands.md"));
    let missing: Vec<_> = real.difference(&documented).collect();
    let unknown: Vec<_> = documented.difference(&real).collect();
    assert!(missing.is_empty(), "add to commands.md: {missing:?}");
    assert!(unknown.is_empty(), "not engine commands: {unknown:?}");
}

#[test]
fn mcp_doc_lists_exactly_the_editor_actions() {
    let tools = catalog::tools();
    let tool = tools
        .iter()
        .find(|tool| tool["name"] == "editor_action")
        .expect("editor_action");
    let real: BTreeSet<String> = tool["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .expect("actions")
        .iter()
        .map(|action| action.as_str().expect("action").to_string())
        .collect();
    let text = doc("mcp.md");
    let section = text
        .split("\n## Editor actions\n")
        .nth(1)
        .and_then(|rest| rest.split("\n## ").next())
        .expect("Editor actions section");
    let bullets: String = section
        .lines()
        .filter_map(|line| line.strip_prefix("- "))
        .filter_map(|line| line.split_once(':'))
        .map(|(names, _)| format!("{names}\n"))
        .collect();
    assert_eq!(backticked(&bullets), real);
    let description = tool["description"].as_str().expect("description");
    for action in &real {
        assert!(
            description.contains(action.as_str()),
            "no args for {action}"
        );
    }
}

#[test]
fn rhai_doc_lists_exactly_the_engine_functions() {
    let real: BTreeSet<String> = [ScriptEngineProfile::Engine2d, ScriptEngineProfile::Engine3d]
        .into_iter()
        .flat_map(console_completion_candidates)
        .filter(|candidate| candidate.label.starts_with("engine."))
        .map(|candidate| candidate.name)
        .collect();
    let documented = after(&doc("rhai.md"), "engine.");
    let missing: Vec<_> = real.difference(&documented).collect();
    assert!(missing.is_empty(), "add to rhai.md: {missing:?}");
    for (name, text) in docs() {
        let unknown: Vec<_> = after(&text, "engine.").difference(&real).cloned().collect();
        assert!(unknown.is_empty(), "{name} invents engine.{unknown:?}");
    }
}

#[test]
fn documented_tools_and_files_exist() {
    let tools: BTreeSet<String> = catalog::tools()
        .iter()
        .map(|tool| tool["name"].as_str().expect("name").to_string())
        .collect();
    let files: BTreeSet<String> = docs().into_iter().map(|(name, _)| name).collect();
    let mut texts = docs();
    texts.push(("agent.md".into(), AGENT.to_string()));
    for (name, text) in &texts {
        for tool in after(text, "rai_engine_") {
            assert!(tools.contains(&tool), "{name} names the tool {tool}");
        }
        for rest in text.split("docs/ai/").skip(1) {
            let path: String = rest
                .chars()
                .take_while(|c| is_word(*c) || matches!(c, '-' | '.'))
                .collect();
            let file = path.trim_end_matches('.');
            assert!(
                file.is_empty() || files.contains(file),
                "{name} points at {file}"
            );
        }
    }
    for file in &files {
        let path = format!("docs/ai/{file}");
        assert!(AGENT.contains(&path), "the agent index misses {path}");
    }
}

#[test]
fn context_stays_within_budget() {
    assert!(AGENT.len() <= AGENT_BUDGET, "agent prompt: {}", AGENT.len());
    let tools = serde_json::Value::Array(catalog::tools()).to_string();
    assert!(tools.len() <= TOOLS_BUDGET, "tool schemas: {}", tools.len());
    for (name, text) in docs() {
        assert!(text.len() <= DOC_BUDGET, "{name}: {}", text.len());
    }
}
