//! Moves script sources out of the JSON documents into `.rhai` files and back.
//! A field `"source": "..."` becomes `"sourceFile": "scripts/..."`.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

/// Manifest keys whose string value is Rhai code.
const SCRIPT_KEYS: [&str; 3] = ["script_rhai", "scriptRhai", "visualScriptRhai"];
const FILE_SUFFIX: &str = "File";
const SCRIPT_DIR: &str = "scripts";
const MAX_SEGMENT: usize = 40;

/// Replaces every script source in `document` with a reference and collects
/// the files. Names follow ids and names, not array positions, so they stay
/// stable when the project changes.
pub(super) fn externalize(document: &mut Value, scope: &str, files: &mut BTreeMap<String, String>) {
    let mut taken: BTreeSet<String> = files.keys().map(|path| path.to_lowercase()).collect();
    walk_out(document, &mut vec![segment(scope)], &mut taken, files);
}

fn walk_out(
    value: &mut Value,
    context: &mut Vec<String>,
    taken: &mut BTreeSet<String>,
    files: &mut BTreeMap<String, String>,
) {
    match value {
        Value::Array(items) => {
            for item in items {
                walk_out(item, context, taken, files);
            }
        }
        Value::Object(map) => {
            // The root is already named by the scope.
            let label = label_of(map).filter(|_| context.len() > 1);
            let pushed = label.is_some();
            context.extend(label);
            let keys: Vec<String> = map.keys().cloned().collect();
            for key in keys {
                if is_script(map, &key) {
                    let path = unique(context, &key, taken);
                    if let Some(Value::String(source)) = map.remove(&key) {
                        files.insert(path.clone(), source);
                        map.insert(format!("{key}{FILE_SUFFIX}"), Value::String(path));
                    }
                } else if let Some(child) = map.get_mut(&key) {
                    let named = matches!(child, Value::Array(_) | Value::Object(_));
                    // The owner is enough: "scripts" adds nothing to the path.
                    let named = named && key != "scripts";
                    if named {
                        context.push(segment(&key));
                    }
                    walk_out(child, context, taken, files);
                    if named {
                        context.pop();
                    }
                }
            }
            if pushed {
                context.pop();
            }
        }
        _ => {}
    }
}

fn is_script(map: &Map<String, Value>, key: &str) -> bool {
    let Some(text) = map.get(key).and_then(Value::as_str) else {
        return false;
    };
    if text.is_empty() || text.starts_with("@file:") {
        return false;
    }
    if SCRIPT_KEYS.contains(&key) {
        return true;
    }
    let named_script = ["name", "path"].iter().any(|field| {
        map.get(*field)
            .and_then(Value::as_str)
            .is_some_and(|name| name.ends_with(".rhai"))
    });
    key == "source" && (named_script || text.contains('\n') || text.contains('('))
}

fn label_of(map: &Map<String, Value>) -> Option<String> {
    if let Some(id) = map.get("id") {
        match id {
            Value::Number(number) => return Some(segment(&number.to_string())),
            Value::String(text) if !text.is_empty() => return Some(segment(text)),
            _ => {}
        }
    }
    ["name", "path"]
        .iter()
        .find_map(|field| map.get(*field).and_then(Value::as_str))
        .filter(|text| !text.is_empty())
        .map(|text| segment(text.strip_suffix(".rhai").unwrap_or(text)))
}

/// A path part safe on every platform.
fn segment(text: &str) -> String {
    let mut out: String = text
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .take(MAX_SEGMENT)
        .collect();
    let upper = out.to_ascii_uppercase();
    let device = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4 && (upper.starts_with("COM") || upper.starts_with("LPT")));
    if out.is_empty() || device {
        out.insert(0, '_');
    }
    out
}

fn unique(context: &[String], key: &str, taken: &mut BTreeSet<String>) -> String {
    let mut parts: Vec<&str> = context.iter().map(String::as_str).collect();
    if key != "source" {
        parts.push(key);
    }
    let stem = format!("{SCRIPT_DIR}/{}", parts.join("/"));
    let mut path = format!("{stem}.rhai");
    let mut index = 2;
    while !taken.insert(path.to_lowercase()) {
        path = format!("{stem}-{index}.rhai");
        index += 1;
    }
    path
}

/// Restores the sources referenced by `externalize`.
pub(super) fn inline(
    value: &mut Value,
    load: &mut impl FnMut(&str) -> Result<String, String>,
) -> Result<(), String> {
    match value {
        Value::Array(items) => {
            for item in items {
                inline(item, load)?;
            }
        }
        Value::Object(map) => {
            let keys: Vec<String> = map.keys().cloned().collect();
            for key in keys {
                let source_key = key
                    .strip_suffix(FILE_SUFFIX)
                    .filter(|base| *base == "source" || SCRIPT_KEYS.contains(base));
                let reference = map
                    .get(&key)
                    .and_then(Value::as_str)
                    .filter(|path| path.starts_with("scripts/") && path.ends_with(".rhai"))
                    .map(str::to_string);
                match (source_key, reference) {
                    (Some(base), Some(path)) => {
                        let source = load(&path)?;
                        map.remove(&key);
                        map.insert(base.to_string(), Value::String(source));
                    }
                    _ => {
                        if let Some(child) = map.get_mut(&key) {
                            inline(child, load)?;
                        }
                    }
                }
            }
        }
        _ => {}
    }
    Ok(())
}
