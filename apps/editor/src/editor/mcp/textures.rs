//! MCP `list_textures`: the built-in texture library.

use rai_engine_core::texture_library::{self, REFERENCE_PREFIX};
use serde_json::{Value, json};

pub(crate) fn list_textures(category: Option<&str>, name: Option<&str>) -> Value {
    let name = name.map(str::to_lowercase);
    let textures: Vec<Value> = texture_library::materials()
        .iter()
        .filter(|m| category.is_none_or(|c| m.category.eq_ignore_ascii_case(c)))
        .filter(|m| {
            name.as_deref()
                .is_none_or(|n| m.id.contains(n) || m.name.to_lowercase().contains(n))
        })
        .map(|m| {
            json!({
                "id": m.id,
                "name": m.name,
                "category": m.category,
                "tile_meters": m.tile_meters,
                "texture_path": format!("{REFERENCE_PREFIX}{}", m.id),
                "downloaded": m.color_path().is_some(),
                "source": format!("ambientCG {}", m.asset),
                "license": texture_library::license(),
            })
        })
        .collect();
    json!({ "textures": textures })
}

#[cfg(test)]
mod tests {
    use super::*;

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
    }
}
