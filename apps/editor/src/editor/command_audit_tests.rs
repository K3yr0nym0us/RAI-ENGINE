//! An engine command the parser rejects is dropped with only a log line, so
//! every command the editor emits is checked against the IPC declarations.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value};

use crate::editor::mcp::schema;

/// Sites whose command name is not a literal. A new one fails the audit until
/// its names are listed in `DYNAMIC_COMMANDS`.
const DYNAMIC_SITES: &[&str] = &[
    "script_editors.rs",
    "ui/entity_delete.rs",
    "ui/hud_editor_modal/creation.rs",
    "ui/remove_asset_modal.rs",
    "ui/sidebar_left/actions.rs",
    "world/settings.rs",
];

const DYNAMIC_COMMANDS: &[&str] = &[
    "load_background_asset",
    "load_character",
    "load_font",
    "load_hud_image",
    "load_model_asset",
    "load_projectile",
    "load_scenario",
    "load_sound",
    "load_sprite",
    "remove_background_asset",
    "remove_font",
    "remove_hud_image",
    "remove_model_asset",
    "remove_particle_emitter",
    "remove_player_ui_button",
    "remove_player_ui_image",
    "remove_player_ui_life_bar",
    "remove_player_ui_object",
    "remove_player_ui_radio_group",
    "remove_player_ui_range",
    "remove_player_ui_select",
    "remove_player_ui_text_box",
    "remove_player_ui_text_input",
    "remove_sound",
    "remove_sprite",
    "remove_water_source",
    "remove_mass_water",
    "set_directional_light",
];

fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("source directory") {
        let path = entry.expect("source entry").path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // The MCP catalog examples have their own test.
        if name.contains("tests") || name == "command_catalog.rs" {
            continue;
        }
        if path.is_dir() {
            sources(&path, found);
        } else if name.ends_with(".rs") {
            found.push(path);
        }
    }
}

/// Top-level keys of the object literal that starts `text` (after its `{`).
fn object_keys(text: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let mut depth = 0usize;
    let mut chars = text.char_indices();
    while let Some((start, c)) = chars.next() {
        match c {
            '{' | '[' | '(' => depth += 1,
            '}' | ']' | ')' if depth == 0 => break,
            '}' | ']' | ')' => depth -= 1,
            '"' => {
                let mut end = start;
                while let Some((index, c)) = chars.next() {
                    match c {
                        '\\' => {
                            chars.next();
                        }
                        '"' => {
                            end = index;
                            break;
                        }
                        _ => {}
                    }
                }
                let after = text[end + 1..].trim_start();
                if depth == 0 && after.starts_with(':') && !after.starts_with("::") {
                    keys.push(text[start + 1..end].to_string());
                }
            }
            _ => {}
        }
    }
    keys
}

/// Problems of one emitted command. Every engine that declares it must get its
/// required fields; a field one engine ignores is fine if the other reads it.
fn check(name: &str, keys: Option<&[String]>) -> Vec<String> {
    let engines: Vec<bool> = [true, false]
        .into_iter()
        .filter(|is_3d| schema::command(name, *is_3d).is_some())
        .collect();
    if engines.is_empty() {
        return vec![format!("no engine parses '{name}'")];
    }
    let Some(keys) = keys else {
        return Vec::new();
    };
    let mut problems = Vec::new();
    for is_3d in &engines {
        let item = schema::command(name, *is_3d).expect("declared");
        for field in item.fields.iter().filter(|field| field.required) {
            if !keys
                .iter()
                .any(|key| *key == field.name || field.aliases.contains(key))
            {
                problems.push(format!("'{name}' misses field '{}'", field.name));
            }
        }
    }
    for key in keys.iter().filter(|key| *key != "cmd") {
        let mut probe = Map::new();
        probe.insert("cmd".into(), Value::String(name.to_string()));
        probe.insert(key.clone(), Value::Null);
        let probe = Value::Object(probe);
        if engines
            .iter()
            .all(|is_3d| schema::check_unknown_fields(*is_3d, &probe).is_err())
        {
            problems.push(format!("'{name}' has no field '{key}'"));
        }
    }
    problems
}
#[test]
fn every_command_the_editor_emits_is_parsed_by_an_engine() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/editor");
    let mut files = Vec::new();
    sources(&root, &mut files);

    let mut problems = BTreeSet::new();
    let mut checked = 0;
    for path in files {
        let text = std::fs::read_to_string(&path).expect("source file");
        let text = text.replace("\r\n", "\n");
        // Inline test modules close their file.
        let code = text.split("#[cfg(test)]\nmod tests {").next().unwrap_or("");
        let relative = path
            .strip_prefix(&root)
            .expect("inside root")
            .to_string_lossy()
            .replace('\\', "/");
        for (at, _) in code.match_indices("\"cmd\"") {
            let before = code[..at].trim_end();
            let Some(value) = code[at + 5..].trim_start().strip_prefix(':') else {
                // `fields.insert("cmd".into(), ..)`; other uses only read it.
                if before.ends_with("insert(") && !DYNAMIC_SITES.contains(&relative.as_str()) {
                    problems.insert(format!("{relative}: unlisted dynamic command"));
                }
                continue;
            };
            if !before.ends_with('{') {
                continue;
            }
            match value.trim_start().strip_prefix('"') {
                Some(literal) => {
                    let name = literal.split('"').next().unwrap_or("");
                    let keys = object_keys(&code[before.len()..]);
                    checked += 1;
                    for problem in check(name, Some(&keys)) {
                        problems.insert(format!("{relative}: {problem}"));
                    }
                }
                // An object is a JSON schema describing the key, not a command.
                None if value.trim_start().starts_with('{') => {}
                None if DYNAMIC_SITES.contains(&relative.as_str()) => {}
                None => {
                    problems.insert(format!("{relative}: unlisted dynamic command"));
                }
            }
        }
    }
    for name in DYNAMIC_COMMANDS {
        problems.extend(check(name, None));
    }

    assert!(checked > 100, "the scan found only {checked} commands");
    assert!(problems.is_empty(), "{problems:#?}");
}
