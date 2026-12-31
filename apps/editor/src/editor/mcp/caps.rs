//! Bounded MCP output: shared page sizes, truncation hints and generic
//! shrinking for embedded event payloads.

use serde_json::Value;

pub(crate) const TRUNCATED_HINT: &str = "truncated, narrow with filters";
pub(crate) const DEFAULT_PAGE_LIMIT: usize = 20;
pub(crate) const MAX_PAGE_LIMIT: usize = 200;
pub(crate) const MAX_RESULT_ITEMS: usize = 50;
pub(crate) const MAX_RESULT_STRING_CHARS: usize = 2_000;

/// Marks an object result as truncated and tells the agent how to narrow it.
pub(crate) fn add_hint(value: &mut Value) {
    if let Some(object) = value.as_object_mut() {
        object.insert("truncated".into(), Value::Bool(true));
        object.insert("hint".into(), Value::String(TRUNCATED_HINT.into()));
    }
}

/// Keeps the first `limit` items and reports total and truncation.
pub(crate) fn take_limit<T>(items: Vec<T>, limit: usize) -> (Vec<T>, usize, bool) {
    let total = items.len();
    let truncated = total > limit;
    let kept = items.into_iter().take(limit).collect();
    (kept, total, truncated)
}

/// Shrinks nested arrays, objects and oversized strings in place. Returns
/// whether anything was cut so the caller can surface the truncation hint.
pub(crate) fn cap_value(value: &mut Value) -> bool {
    match value {
        Value::String(text) => {
            if text.chars().count() <= MAX_RESULT_STRING_CHARS {
                return false;
            }
            let mut cut: String = text.chars().take(MAX_RESULT_STRING_CHARS).collect();
            cut.push_str("... [truncated, narrow with filters]");
            *text = cut;
            true
        }
        Value::Array(items) => {
            let mut truncated = items.len() > MAX_RESULT_ITEMS;
            if truncated {
                items.truncate(MAX_RESULT_ITEMS);
            }
            for item in items.iter_mut() {
                truncated |= cap_value(item);
            }
            truncated
        }
        Value::Object(map) => {
            let mut truncated = false;
            if map.len() > MAX_RESULT_ITEMS {
                let keep: Vec<String> = map.keys().take(MAX_RESULT_ITEMS).cloned().collect();
                map.retain(|key, _| keep.contains(key));
                truncated = true;
            }
            for value in map.values_mut() {
                truncated |= cap_value(value);
            }
            truncated
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn take_limit_reports_total_and_truncation() {
        let (kept, total, truncated) = take_limit(vec![1, 2, 3, 4], 2);
        assert_eq!(kept, vec![1, 2]);
        assert_eq!(total, 4);
        assert!(truncated);
        let (kept, total, truncated) = take_limit(vec![1], 2);
        assert_eq!(kept, vec![1]);
        assert_eq!(total, 1);
        assert!(!truncated);
    }

    #[test]
    fn cap_value_truncates_arrays_objects_and_strings() {
        let items: Vec<Value> = (0..(MAX_RESULT_ITEMS + 5)).map(|i| json!(i)).collect();
        let mut array = Value::Array(items);
        assert!(cap_value(&mut array));
        assert_eq!(array.as_array().unwrap().len(), MAX_RESULT_ITEMS);

        let mut map = serde_json::Map::new();
        for i in 0..(MAX_RESULT_ITEMS + 5) {
            map.insert(format!("k{i:03}"), json!(i));
        }
        let mut object = Value::Object(map);
        assert!(cap_value(&mut object));
        assert_eq!(object.as_object().unwrap().len(), MAX_RESULT_ITEMS);

        let long = "x".repeat(MAX_RESULT_STRING_CHARS + 10);
        let mut value = json!({"text": long});
        assert!(cap_value(&mut value));
        assert!(value["text"].as_str().unwrap().contains("truncated"));
        assert!(!cap_value(&mut json!({"ok": true, "n": 1})));
    }

    #[test]
    fn add_hint_sets_truncated_and_hint() {
        let mut value = json!({"ok": true});
        add_hint(&mut value);
        assert_eq!(value["truncated"], true);
        assert_eq!(value["hint"], TRUNCATED_HINT);
    }
}
