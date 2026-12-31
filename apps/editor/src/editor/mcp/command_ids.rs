//! Entity ids touched by commands whose source/target lives in nested fields.

use serde_json::Value;

fn push_id(ids: &mut Vec<u64>, value: Option<&Value>) {
    if let Some(id) = value.and_then(Value::as_u64)
        && !ids.contains(&id)
    {
        ids.push(id);
    }
}

/// Pushes the target `id` and the `set_entity_material.copy_material.id` source.
pub(crate) fn push_command_ids(cmd: &str, command: &Value, ids: &mut Vec<u64>) {
    push_id(ids, command.get("id"));
    if cmd == "set_entity_material" {
        push_id(
            ids,
            command
                .get("copy_material")
                .and_then(|source| source.get("id")),
        );
    }
}
