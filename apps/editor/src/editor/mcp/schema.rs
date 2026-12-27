//! Command schema read from the IPC source files themselves, so `describe_command`
//! covers every command and unknown fields can be rejected without a hand-kept table.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde_json::{Map, Value, json};

const COMMON: &str = include_str!("../../../../../crates/core/src/ipc/commands.rs");
const ONLY_3D: &str =
    include_str!("../../../../../crates/engine-3d/src/engine3d/engine_command.rs");
const ONLY_2D: &str =
    include_str!("../../../../../crates/engine-2d/src/engine2d/engine_command.rs");
/// Files declaring the types nested inside command fields.
const NESTED: &[&str] = &[
    COMMON,
    include_str!("../../../../../crates/core/src/ipc/types.rs"),
    include_str!("../../../../../crates/core/src/camera_filters.rs"),
    include_str!("../../../../../crates/core/src/terraform.rs"),
    include_str!("../../../../../crates/core/src/sculpt.rs"),
    include_str!("../../../../../crates/core/src/player_ui/animation/types.rs"),
    include_str!("../../../../../crates/core/src/player_ui/animation/preview.rs"),
    include_str!("../../../../../crates/engine-3d/src/engine3d/config_3d/npc_ai.rs"),
    include_str!("../../../../../crates/engine-3d/src/engine3d/ipc/types/editor_events.rs"),
    include_str!("../../../../../crates/engine-3d/src/engine3d/ipc/types/world_snapshots.rs"),
    include_str!("../../../../../crates/engine-2d/src/engine2d/ipc/project_loaded.rs"),
];

/// Accepted ranges or values enforced by the engine. `"*"` applies to any command.
const RANGES: &[(&str, &str, &str)] = &[
    ("*", "color", "RGBA, each 0..1"),
    ("add_water_source", "color", "RGB, each 0..1"),
    (
        "add_water_source",
        "amount",
        "0.1..64 water cubes (1.5 m3 each at cell 0.5); 512 in the scene, 256 sources",
    ),
    (
        "add_water_source",
        "cell_size",
        "0.25..2 m, shared by all water",
    ),
    (
        "add_water_source",
        "fill_level",
        "world Y; fills the closed basin at `position`, reports water_limit if open",
    ),
    ("add_mass_water", "color", "RGB, each 0..1"),
    (
        "add_mass_water",
        "size",
        "[width, length] m around `position`; 0 on either = the whole world (sea); 16 elements",
    ),
    (
        "add_mass_water",
        "level",
        "world Y of the surface; never simulated, terrain above it stays dry",
    ),
    ("*", "fill_color", "RGBA, each 0..1"),
    ("*", "background_color", "RGBA, each 0..1"),
    ("*", "text_color", "RGBA, each 0..1"),
    ("*", "border_color", "RGBA, each 0..1"),
    ("*", "rotation", "unit quaternion [x,y,z,w]"),
    (
        "add_player_ui_button",
        "backgroundColor",
        "hex string #RRGGBB",
    ),
    ("add_player_ui_button", "textColor", "hex string #RRGGBB"),
    ("add_player_ui_button", "borderColor", "hex string #RRGGBB"),
    (
        "add_player_ui_button",
        "transparencyBackground",
        "0..100 (percent)",
    ),
    (
        "add_player_ui_button",
        "transparencyText",
        "0..100 (percent)",
    ),
    (
        "add_player_ui_button",
        "type",
        "rect|circle|diamond|triangle",
    ),
    (
        "set_player_ui_hud_element_props",
        "element_kind",
        "text|button|image|object|text_input|range|select|radio|life_bar",
    ),
    (
        "set_player_ui_hud_element_props",
        "shape_type",
        "rect|circle|diamond|triangle",
    ),
    (
        "set_player_ui_hud_element_props",
        "center",
        "each -2..2 (NDC, screen is -1..1, +y up)",
    ),
    (
        "set_player_ui_hud_element_props",
        "size",
        "each > 0 and <= 4 (NDC, 2 = whole screen)",
    ),
    ("set_player_ui_hud_element_props", "round", "0..64 px"),
    (
        "set_player_ui_hud_element_props",
        "border_weight",
        ">= 0 px",
    ),
    (
        "set_player_ui_hud_element_props",
        "font_size",
        "8..120 px at 1080p",
    ),
    (
        "set_player_ui_hud_element_props",
        "padding_x",
        "0..64 px at 1080p",
    ),
    (
        "set_player_ui_hud_element_props",
        "padding_y",
        "0..64 px at 1080p",
    ),
    ("set_player_max_life", "max_health", "> 0"),
    ("set_target_fps", "fps", "0 (unlimited) or 1..1000"),
    ("set_grid_cell_size", "size", "0.05..100 m"),
    ("set_camera_fov", "fov_y", "radians, 0.1..1.56"),
    ("set_play_editor_frustum_distance", "distance", "0.5..50 m"),
    ("set_interactable", "max_distance", "0.5..100 m"),
    ("set_interactable", "tooltip_distance", "0.5..100 m"),
    ("set_interactable", "trigger", "press|hold"),
    ("spawn_editor_box", "steps", "1..64"),
    ("spawn_plane_area", "kind", "wall|trigger"),
    (
        "spawn_plane_area",
        "size",
        "[width,height] in metres, each > 0 (min 0.05)",
    ),
    ("spawn_editor_box", "scale", "each >= 0.05 m"),
    ("set_shadow_tier", "tier", "off|low|medium|high|ultra"),
    ("set_msaa_tier", "tier", "low|medium|high|ultra"),
    ("set_ssaa_tier", "tier", "low|medium|high|ultra"),
    ("set_graphics_texture_tier", "tier", "low|medium|high|ultra"),
    ("set_reflection_tier", "tier", "off|low|medium|high|ultra"),
    ("set_rt_tier", "tier", "off|low|medium|high|ultra"),
    ("set_reflection_mode", "mode", "off|ssr|rt"),
    ("set_npc_ai", "config.speed", "0..20 m/s"),
    ("set_npc_ai", "config.vision_range", "0..200 m"),
    ("set_npc_ai", "config.patrol_radius", "0..100 m"),
    ("set_npc_ai", "config.damage", "0..10000"),
];

#[derive(Debug, Clone, Default)]
pub(crate) struct Field {
    pub name: String,
    pub aliases: Vec<String>,
    pub ty: String,
    pub required: bool,
    pub doc: String,
    flatten: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Item {
    /// Wire name (after `rename`/`rename_all`).
    pub name: String,
    pub doc: String,
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone)]
enum TypeDef {
    Struct(Vec<Field>),
    UnitEnum(Vec<String>),
}

struct Schema {
    common: Vec<Item>,
    only_2d: Vec<Item>,
    only_3d: Vec<Item>,
    types: BTreeMap<String, TypeDef>,
}

fn schema() -> &'static Schema {
    static SCHEMA: OnceLock<Schema> = OnceLock::new();
    SCHEMA.get_or_init(|| {
        let mut types = BTreeMap::new();
        for source in NESTED {
            collect_types(source, &mut types);
        }
        let commands = |source, name| {
            let mut items = parse_enum(source, name);
            for item in &mut items {
                flatten_fields(&mut item.fields, &types);
            }
            items
        };
        Schema {
            common: commands(COMMON, "EngineCommandCommon"),
            only_2d: commands(ONLY_2D, "EngineCommand2dOnly"),
            only_3d: commands(ONLY_3D, "EngineCommand3dOnly"),
            types,
        }
    })
}

/// Every command the active engine accepts.
pub(crate) fn commands(is_3d: bool) -> impl Iterator<Item = &'static Item> {
    let schema = schema();
    let specific = if is_3d {
        &schema.only_3d
    } else {
        &schema.only_2d
    };
    schema.common.iter().chain(specific)
}

pub(crate) fn command(cmd: &str, is_3d: bool) -> Option<&'static Item> {
    commands(is_3d).find(|item| item.name == cmd)
}

pub(crate) fn scope_of(cmd: &str, is_3d: bool) -> &'static str {
    if schema().common.iter().any(|item| item.name == cmd) {
        "common"
    } else if is_3d {
        "3d"
    } else {
        "2d"
    }
}

/// Type name without `Option`/`Box`/`Vec` wrappers or module path.
fn base_type(ty: &str) -> &str {
    let mut ty = ty.trim();
    while let Some(inner) = ["Option<", "Box<", "Vec<"]
        .iter()
        .find_map(|wrapper| ty.strip_prefix(wrapper))
    {
        ty = inner.strip_suffix('>').unwrap_or(inner).trim();
    }
    ty.rsplit("::").next().unwrap_or(ty)
}

pub(crate) fn describe_field(cmd: &str, field: &Field) -> Value {
    describe_nested(cmd, &field.name, field, 0)
}

fn describe_nested(cmd: &str, path: &str, field: &Field, depth: u8) -> Value {
    let mut out = Map::new();
    out.insert("name".into(), json!(field.name));
    out.insert("type".into(), json!(field.ty));
    out.insert("required".into(), json!(field.required));
    out.insert("note".into(), json!(field.doc));
    if !field.aliases.is_empty() {
        out.insert("aliases".into(), json!(field.aliases));
    }
    let range = RANGES
        .iter()
        .find(|(c, f, _)| *c == cmd && *f == path)
        .or_else(|| RANGES.iter().find(|(c, f, _)| *c == "*" && *f == path));
    if let Some((_, _, range)) = range {
        out.insert("range".into(), json!(range));
    } else if base_type(&field.ty).starts_with('u') && !field.ty.contains('[') {
        out.insert("range".into(), json!(">= 0"));
    }
    match schema().types.get(base_type(&field.ty)) {
        Some(TypeDef::Struct(fields)) if depth < 2 => {
            let nested: Vec<Value> = fields
                .iter()
                .map(|f| describe_nested(cmd, &format!("{path}.{}", f.name), f, depth + 1))
                .collect();
            out.insert("fields".into(), json!(nested));
        }
        Some(TypeDef::UnitEnum(values)) => {
            out.insert("values".into(), json!(values));
        }
        _ => {}
    }
    Value::Object(out)
}

/// Rejects keys that no command or nested struct field would read.
pub(crate) fn check_unknown_fields(is_3d: bool, value: &Value) -> Result<(), String> {
    let Some(object) = value.as_object() else {
        return Ok(());
    };
    let Some(cmd) = object.get("cmd").and_then(Value::as_str) else {
        return Ok(());
    };
    let Some(item) = command(cmd, is_3d) else {
        return Ok(());
    };
    check_object(cmd, "", object, &item.fields)
}

fn check_object(
    cmd: &str,
    path: &str,
    object: &Map<String, Value>,
    fields: &[Field],
) -> Result<(), String> {
    for (key, value) in object {
        if path.is_empty() && key == "cmd" {
            continue;
        }
        let Some(field) = fields
            .iter()
            .find(|f| f.name == *key || f.aliases.iter().any(|a| a == key))
        else {
            let expected: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
            return Err(format!(
                "unknown field '{path}{key}' for command '{cmd}'; expected: {}",
                if expected.is_empty() {
                    "no fields".to_string()
                } else {
                    expected.join(", ")
                }
            ));
        };
        let Some(TypeDef::Struct(nested)) = schema().types.get(base_type(&field.ty)) else {
            continue;
        };
        if field.ty.contains("HashMap") {
            continue;
        }
        let nested_path = format!("{path}{key}.");
        match value {
            Value::Object(map) => check_object(cmd, &nested_path, map, nested)?,
            Value::Array(items) => {
                for map in items.iter().filter_map(Value::as_object) {
                    check_object(cmd, &nested_path, map, nested)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn flatten_fields(fields: &mut Vec<Field>, types: &BTreeMap<String, TypeDef>) {
    let mut out = Vec::new();
    for field in fields.drain(..) {
        match types.get(base_type(&field.ty)) {
            Some(TypeDef::Struct(inner)) if field.flatten => out.extend(inner.iter().cloned()),
            _ => out.push(field),
        }
    }
    *fields = out;
}

// ---- Minimal parser for the serde declarations used by the IPC contract ----

/// One comma-separated member of a braced body, with its attributes and docs.
#[derive(Default)]
struct Member {
    docs: String,
    attrs: String,
    text: String,
}

fn split_members(body: &str) -> Vec<Member> {
    let mut members = Vec::new();
    let mut current = Member::default();
    let mut depth = 0i32;
    let mut chars = body.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            current.text.push(c);
            if c == '\\' {
                current.text.extend(chars.next());
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '/' if chars.peek() == Some(&'/') => {
                let mut line = String::new();
                for next in chars.by_ref() {
                    if next == '\n' {
                        break;
                    }
                    line.push(next);
                }
                if let Some(doc) = line.strip_prefix("//")
                    && depth == 0
                {
                    if !current.docs.is_empty() {
                        current.docs.push(' ');
                    }
                    current.docs.push_str(doc.trim());
                }
            }
            '#' if chars.peek() == Some(&'[') && depth == 0 => {
                let mut brackets = 0;
                for next in chars.by_ref() {
                    current.attrs.push(next);
                    match next {
                        '[' => brackets += 1,
                        ']' => {
                            brackets -= 1;
                            if brackets == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
            }
            ',' if depth == 0 => {
                members.push(std::mem::take(&mut current));
            }
            _ => {
                match c {
                    '{' | '(' | '[' | '<' => depth += 1,
                    '}' | ')' | ']' | '>' => depth -= 1,
                    '"' => in_string = true,
                    _ => {}
                }
                current.text.push(c);
            }
        }
    }
    members.push(current);
    members.retain(|m| !m.text.trim().is_empty());
    members
}

/// Text between the brace that opens at or after `from` and its match.
fn braced(source: &str, from: usize) -> Option<&str> {
    let open = from + source[from..].find('{')?;
    let mut depth = 0i32;
    let mut in_comment = false;
    let mut previous = ' ';
    for (offset, c) in source[open..].char_indices() {
        if in_comment {
            in_comment = c != '\n';
        } else if c == '/' && previous == '/' {
            in_comment = true;
        } else if c == '{' {
            depth += 1;
        } else if c == '}' {
            depth -= 1;
            if depth == 0 {
                return Some(&source[open + 1..open + offset]);
            }
        }
        previous = c;
    }
    None
}

/// Value of `key = "..."` inside serde attributes.
fn attr_values(attrs: &str, key: &str) -> Vec<String> {
    let needle = format!("{key} = \"");
    attrs
        .match_indices(&needle)
        .filter(|(at, _)| {
            !attrs[..*at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
        })
        .filter_map(|(at, _)| {
            let rest = &attrs[at + needle.len()..];
            rest.find('"').map(|end| rest[..end].to_string())
        })
        .collect()
}

fn has_flag(attrs: &str, flag: &str) -> bool {
    attrs
        .split(['(', ')', ',', '[', ']'])
        .any(|part| part.trim() == flag || part.trim().starts_with(&format!("{flag} =")))
}

fn snake_case(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_uppercase() && !out.is_empty() {
            out.push('_');
        }
        out.extend(c.to_lowercase());
    }
    out
}

fn apply_case(name: &str, rule: Option<&str>) -> String {
    match rule {
        Some("snake_case") => snake_case(name),
        Some("lowercase") => name.to_lowercase(),
        Some("camelCase") => {
            let mut parts = name.split('_');
            let mut out = parts.next().unwrap_or_default().to_string();
            if let Some(first) = out.get(0..1).map(str::to_lowercase) {
                out.replace_range(0..1, &first);
            }
            for part in parts {
                let mut chars = part.chars();
                if let Some(first) = chars.next() {
                    out.extend(first.to_uppercase());
                    out.push_str(chars.as_str());
                }
            }
            out
        }
        _ => name.to_string(),
    }
}

fn parse_fields(body: &str, container_default: bool, rule: Option<&str>) -> Vec<Field> {
    split_members(body)
        .into_iter()
        .filter_map(|member| {
            let text = member.text.trim();
            let (name, ty) = text.split_once(':')?;
            let name = name.split_whitespace().last()?.trim_start_matches("r#");
            let ty = ty.split_whitespace().collect::<Vec<_>>().join(" ");
            if has_flag(&member.attrs, "skip") || has_flag(&member.attrs, "skip_deserializing") {
                return None;
            }
            let renamed = attr_values(&member.attrs, "rename").pop();
            let custom = member.attrs.contains("deserialize_with");
            let required = !container_default
                && !has_flag(&member.attrs, "default")
                && (custom || !ty.starts_with("Option<"));
            Some(Field {
                name: renamed.unwrap_or_else(|| apply_case(name, rule)),
                aliases: attr_values(&member.attrs, "alias"),
                required,
                doc: member.docs,
                flatten: has_flag(&member.attrs, "flatten"),
                ty,
            })
        })
        .collect()
}

fn parse_enum(source: &str, name: &str) -> Vec<Item> {
    let Some(start) = source.find(&format!("pub enum {name} {{")) else {
        return Vec::new();
    };
    let Some(body) = braced(source, start) else {
        return Vec::new();
    };
    split_members(body)
        .into_iter()
        .filter_map(|member| {
            let text = member.text.trim();
            let variant: String = text
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if variant.is_empty() {
                return None;
            }
            let fields = braced(text, 0)
                .map(|body| parse_fields(body, false, None))
                .unwrap_or_default();
            let renamed = attr_values(&member.attrs, "rename").pop();
            Some(Item {
                name: renamed.unwrap_or_else(|| snake_case(&variant)),
                doc: member.docs,
                fields,
            })
        })
        .collect()
}

/// Collects structs and plain enums declared at the top level of `source`.
fn collect_types(source: &str, types: &mut BTreeMap<String, TypeDef>) {
    let mut offset = 0;
    let mut attrs = String::new();
    for line in source.split_inclusive('\n') {
        let trimmed = line.trim();
        let is_struct = trimmed.strip_prefix("pub struct ");
        let is_enum = trimmed.strip_prefix("pub enum ");
        if trimmed.starts_with("#[") {
            attrs.push_str(trimmed);
        } else if let Some(rest) = is_struct.or(is_enum)
            && trimmed.ends_with('{')
            && let Some(body) = braced(source, offset)
        {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            let rule = attr_values(&attrs, "rename_all").pop();
            if is_struct.is_some() {
                let default = attrs.contains("#[serde(default)]");
                let fields = parse_fields(body, default, rule.as_deref());
                types.insert(name, TypeDef::Struct(fields));
            } else {
                let members = split_members(body);
                if members.iter().all(|m| !m.text.contains(['{', '('])) {
                    let values = members
                        .iter()
                        .map(|m| {
                            attr_values(&m.attrs, "rename")
                                .pop()
                                .unwrap_or_else(|| apply_case(m.text.trim(), rule.as_deref()))
                        })
                        .collect();
                    types.insert(name, TypeDef::UnitEnum(values));
                }
            }
            attrs.clear();
        } else if !trimmed.starts_with("//") {
            attrs.clear();
        }
        offset += line.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_command_enum() {
        assert!(commands(true).count() > 150);
        assert!(commands(false).count() > 90);
        let transform = command("set_transform", true).expect("set_transform");
        assert!(
            transform
                .fields
                .iter()
                .any(|f| f.name == "id" && f.required)
        );
        assert!(
            transform
                .fields
                .iter()
                .any(|f| f.name == "position" && !f.required)
        );
    }

    #[test]
    fn flattens_payloads_and_keeps_aliases() {
        let button = command("add_player_ui_button", true).expect("button");
        let field = button
            .fields
            .iter()
            .find(|f| f.name == "transparencyBackground")
            .expect("flattened field");
        assert_eq!(field.aliases, ["transparency_background"]);
        let described = describe_field("add_player_ui_button", field);
        assert_eq!(described["range"], "0..100 (percent)");
    }

    #[test]
    fn describes_nested_structs_and_enum_values() {
        let ai = command("set_npc_ai", true).expect("set_npc_ai");
        let config = ai.fields.iter().find(|f| f.name == "config").unwrap();
        let described = describe_field("set_npc_ai", config);
        let nested = described["fields"].as_array().expect("nested");
        assert!(
            nested
                .iter()
                .any(|f| f["values"] == json!(["idle", "patrol", "chase"]))
        );
    }

    #[test]
    fn rejects_unknown_top_level_and_nested_fields() {
        let typo = json!({"cmd":"set_transform","id":1,"postion":[0.0,0.0,0.0]});
        assert!(
            check_unknown_fields(true, &typo)
                .unwrap_err()
                .contains("postion")
        );
        let nested = json!({"cmd":"set_npc_ai","id":1,"config":{"sped":1.0}});
        assert!(
            check_unknown_fields(true, &nested)
                .unwrap_err()
                .contains("config.sped")
        );
        let alias = json!({"cmd":"play_animation","id":1,"name":"a","loop":true});
        assert!(check_unknown_fields(true, &alias).is_ok());
    }

    #[test]
    fn ranges_point_at_real_fields() {
        for (cmd, path, _) in RANGES.iter().filter(|(c, _, _)| *c != "*") {
            let item = command(cmd, true).unwrap_or_else(|| panic!("command {cmd}"));
            let root = path.split('.').next().unwrap();
            assert!(
                item.fields.iter().any(|f| f.name == root),
                "{cmd} has no field {root}"
            );
        }
    }
}
