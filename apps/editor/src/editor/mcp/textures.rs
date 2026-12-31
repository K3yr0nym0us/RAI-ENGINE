//! MCP `list_textures`: the built-in texture library.

use rai_engine_core::texture_library::{self, REFERENCE_PREFIX};
use serde_json::{Value, json};

use super::caps;

pub(crate) fn list_textures(category: Option<&str>, name: Option<&str>) -> Value {
    let name = name.map(str::to_lowercase);
    let matched: Vec<_> = texture_library::materials()
        .iter()
        .filter(|m| category.is_none_or(|c| m.category.eq_ignore_ascii_case(c)))
        .filter(|m| {
            name.as_deref()
                .is_none_or(|n| m.id.contains(n) || m.name.to_lowercase().contains(n))
        })
        .collect();
    let total = matched.len();
    let truncated = total > caps::DEFAULT_PAGE_LIMIT;
    let textures: Vec<Value> = matched
        .into_iter()
        .take(caps::DEFAULT_PAGE_LIMIT)
        .map(|m| {
            json!({
                "id": m.id,
                "name": m.name,
                "category": m.category,
                "tile_meters": m.tile_meters,
                "texture_path": format!("{REFERENCE_PREFIX}{}", m.id),
                "downloaded": m.sources().is_some(),
            })
        })
        .collect();
    let mut out = json!({
        "source": "ambientCG, Poly Haven",
        "license": texture_library::license(),
        "total": total,
        "textures": textures,
    });
    if truncated {
        caps::add_hint(&mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::mcp::caps;

    #[test]
    fn filters_by_category_and_name() {
        let ground = list_textures(Some("Ground"), Some("gra"));
        let ids: Vec<&str> = ground["textures"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["id"].as_str())
            .collect();
        assert_eq!(ids, ["grass", "gravel"]);
        assert_eq!(ground["truncated"], serde_json::Value::Null);
    }

    #[test]
    fn caps_unfiltered_library_and_hints_truncation() {
        let all = list_textures(None, None);
        let textures = all["textures"].as_array().unwrap();
        assert_eq!(textures.len(), caps::DEFAULT_PAGE_LIMIT);
        assert!(all["total"].as_u64().unwrap() > caps::DEFAULT_PAGE_LIMIT as u64);
        assert_eq!(all["truncated"], true);
        assert_eq!(all["hint"], caps::TRUNCATED_HINT);
    }
}
