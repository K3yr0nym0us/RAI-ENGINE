//! Generic renderer for host-managed plugin UI modals.
//!
//! The plugin returns a declarative JSON view (see
//! `rai_plugin_api::ui_modal` for the schema) and this renderer maps every
//! node to the editor UI component catalog (`ui_kit`) so plugin modals use the
//! same controls, spacing and theme as native editor modals.
//!
//! Spatial layout (skill `egui-spatial-layout-design`): native modal surface
//! copied from `create_scene_modal.rs` (`ui_kit::modal_panel`, caption stacks,
//! right-aligned footer actions). The body is the only scroll area; the footer
//! stays fixed outside it.

use std::collections::HashMap;

use egui_phosphor::regular as icons;
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::plugin_ui_modal::{NumberFieldState, action_payload};
use crate::editor::theme;
use crate::editor::ui::components::{self as ui_kit, ModalButtonStyle};

/// Maximum nesting depth accepted from an untrusted plugin view.
const MAX_NESTING: u8 = 8;
/// Maximum children rendered per container/list.
const MAX_CHILDREN: usize = 512;
/// Vertical panel margin (16 px top + 16 px bottom from `modal_panel`).
const PANEL_VERTICAL_MARGIN: f32 = 32.0;
/// Default width of modal footer/body buttons.
const DEFAULT_BUTTON_WIDTH: f32 = 120.0;
/// Minimum rendered content height (matches `MIN_INNER_HEIGHT`).
const MIN_CONTENT_HEIGHT: f32 = 120.0;
/// Maximum vertical node spacing accepted from a `space` node.
const MAX_SPACE: f32 = 12.0;

struct RenderCtx<'a> {
    drafts: &'a mut HashMap<String, NumberFieldState>,
    action: &'a mut Option<Value>,
}

impl RenderCtx<'_> {
    fn emit(&mut self, action: &str, id: &str, value: Option<Value>) {
        if self.action.is_none() {
            *self.action = Some(action_payload(action, id, value));
        }
    }
}

pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    if app.plugin_ui_modal.library_path.is_empty() {
        ui_kit::modal_panel(ui, |ui| {
            ui_kit::caption(
                ui,
                crate::editor::i18n::tr(app.cli.locale, "Plugin modal is not configured."),
            );
        });
        return;
    }

    let parsed: Value =
        serde_json::from_str(&app.plugin_ui_modal.body_json).unwrap_or_else(|_| json!({}));
    let error = app.plugin_ui_modal.error.clone();
    let body_nodes = root_body_nodes(&parsed);
    let footer_nodes = root_footer_nodes(&parsed);

    let mut body_height = 0.0_f32;
    let mut footer_height = 0.0_f32;
    let mut pending_action: Option<Value> = None;

    let state = &mut app.plugin_ui_modal;
    ui_kit::modal_panel(ui, |ui| {
        if let Some(error) = error.as_deref() {
            ui_kit::danger_text(ui, error);
            ui.add_space(8.0);
        }

        let scroll = egui::ScrollArea::vertical()
            .id_salt("plugin_ui_modal_body")
            .show(ui, |ui| {
                let mut ctx = RenderCtx {
                    drafts: &mut state.number_drafts,
                    action: &mut pending_action,
                };
                render_nodes(ui, body_nodes, "", &mut ctx, 0);
            });
        body_height = scroll.content_size.y;

        if !footer_nodes.is_empty() {
            let footer_top = ui.cursor().min.y;
            render_footer(ui, footer_nodes, "", &mut pending_action);
            footer_height = (ui.cursor().min.y - footer_top).max(0.0);
        }
    });

    let measured_height =
        (body_height + footer_height + PANEL_VERTICAL_MARGIN).max(MIN_CONTENT_HEIGHT);
    state.content_height = measured_height;

    if let Some(action) = pending_action {
        state.send_action(&action);
    }
}

/// Legacy body-only responses are a top-level array; object responses use
/// `"body"`.
fn root_body_nodes(root: &Value) -> &[Value] {
    root.get("body")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .or_else(|| root.as_array().map(Vec::as_slice))
        .unwrap_or(&[])
}

fn root_footer_nodes(root: &Value) -> &[Value] {
    root.get("footer")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn node_kind(node: &Value) -> &str {
    node.get("type").and_then(Value::as_str).unwrap_or("")
}

fn node_str<'a>(node: &'a Value, key: &str) -> &'a str {
    node.get(key).and_then(Value::as_str).unwrap_or("")
}

fn node_enabled(node: &Value) -> bool {
    node.get("enabled").and_then(Value::as_bool).unwrap_or(true)
}

fn node_path(parent: &str, node: &Value, index: usize) -> String {
    match node
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
    {
        Some(id) => format!("{parent}/{id}"),
        None => format!("{parent}#{index}"),
    }
}

fn action_id(node: &Value, path: &str) -> String {
    node.get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .unwrap_or(path)
        .to_string()
}

fn value_to_string(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Null => None,
        _ => None,
    }
}

fn render_nodes(
    ui: &mut egui::Ui,
    nodes: &[Value],
    parent_path: &str,
    ctx: &mut RenderCtx<'_>,
    nesting: u8,
) {
    if nesting > MAX_NESTING {
        return;
    }
    for (index, node) in nodes.iter().take(MAX_CHILDREN).enumerate() {
        let path = node_path(parent_path, node, index);
        if !render_node(ui, node, &path, ctx, nesting) {
            continue;
        }
        match node_kind(node) {
            "space" => {}
            "separator" => ui.add_space(8.0),
            _ => ui.add_space(4.0),
        }
    }
}

/// Renders children inline inside a `row`/`grid` without vertical rhythm.
fn render_inline_nodes(
    ui: &mut egui::Ui,
    nodes: &[Value],
    parent_path: &str,
    ctx: &mut RenderCtx<'_>,
    nesting: u8,
) {
    if nesting > MAX_NESTING {
        return;
    }
    for (index, node) in nodes.iter().take(MAX_CHILDREN).enumerate() {
        let path = node_path(parent_path, node, index);
        let _ = render_node(ui, node, &path, ctx, nesting);
    }
}

/// Returns `false` for unknown/empty nodes (caller skips implicit spacing).
fn render_node(
    ui: &mut egui::Ui,
    node: &Value,
    path: &str,
    ctx: &mut RenderCtx<'_>,
    nesting: u8,
) -> bool {
    let kind = node_kind(node);
    match kind {
        "heading" | "title" => {
            ui_kit::modal_title(ui, node_str(node, "text"));
            true
        }
        "text" => {
            ui_kit::body_text(ui, node_str(node, "text"));
            true
        }
        "caption" => {
            ui_kit::caption(ui, node_str(node, "text"));
            true
        }
        "note" => {
            ui_kit::note(ui, node_str(node, "text"));
            true
        }
        "hint" => {
            ui_kit::hint(ui, node_str(node, "text"));
            true
        }
        "tiny" => {
            ui_kit::tiny(ui, node_str(node, "text"));
            true
        }
        "error" => {
            ui_kit::danger_text(ui, node_str(node, "text"));
            true
        }
        "label_value" => {
            ui_kit::label_value(ui, node_str(node, "label"), node_str(node, "value"));
            true
        }
        "separator" => {
            ui.separator();
            true
        }
        "space" => {
            let amount = node.get("amount").and_then(Value::as_f64).unwrap_or(4.0);
            let amount = clamp_space(amount);
            if amount > 0.0 {
                ui.add_space(amount);
            }
            true
        }
        "row" => {
            let children = node
                .get("children")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let top = node.get("top").and_then(Value::as_bool).unwrap_or(false)
                || node_str(node, "align") == "top";
            if top {
                ui_kit::top_row(ui, |ui| {
                    render_inline_nodes(ui, children, path, ctx, nesting + 1);
                });
            } else {
                ui.horizontal(|ui| {
                    render_inline_nodes(ui, children, path, ctx, nesting + 1);
                });
            }
            true
        }
        "grid" => {
            let columns = node
                .get("columns")
                .and_then(Value::as_u64)
                .unwrap_or(2)
                .clamp(1, 6) as usize;
            let children = node
                .get("children")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            egui::Grid::new(("plugin_ui_modal_grid", path))
                .num_columns(columns)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    for (index, child) in children.iter().take(MAX_CHILDREN).enumerate() {
                        let child_path = node_path(path, child, index);
                        ui.vertical(|ui| {
                            let _ = render_node(ui, child, &child_path, ctx, nesting + 1);
                        });
                        if (index + 1) % columns == 0 {
                            ui.end_row();
                        }
                    }
                    if !children.is_empty() && !children.len().is_multiple_of(columns) {
                        ui.end_row();
                    }
                });
            true
        }
        "accordion" => {
            let open = node.get("open").and_then(Value::as_bool).unwrap_or(false);
            let visual_depth = node
                .get("depth")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                .min(1) as u8;
            let title = node_str(node, "title");
            let icon = resolve_icon(node_str(node, "icon"), icons::LIST);
            let children = node
                .get("children")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let id = action_id(node, path);
            let mut header_clicked = false;
            ui_kit::accordion_item(
                ui,
                egui::Id::new(("plugin_ui_modal_accordion", path)),
                visual_depth,
                open,
                |ui, openness| {
                    let response =
                        ui_kit::accordion_header(ui, icon, title, open, openness, visual_depth);
                    if response.clicked() {
                        header_clicked = true;
                    }
                    response
                },
                |ui| {
                    render_nodes(ui, children, path, ctx, nesting + 1);
                },
            );
            if header_clicked {
                ctx.emit("click", &id, None);
            }
            true
        }
        "button" => {
            render_button(ui, node, path, ctx);
            true
        }
        "input_text" => {
            let id = action_id(node, path);
            let enabled = node_enabled(node);
            let label = node_str(node, "label");
            let placeholder = node_str(node, "placeholder");
            let mut value = node_str(node, "value").to_string();
            let mut changed_value = false;
            ui.add_enabled_ui(enabled, |ui| {
                render_field_label(ui, label);
                let response = ui_kit::text_field_with_id_salt(
                    ui,
                    ui.available_width(),
                    &mut value,
                    placeholder,
                    path,
                );
                changed_value = response.changed();
            });
            if changed_value {
                ctx.emit("change", &id, Some(json!(value)));
            }
            true
        }
        "toggle" | "switch" => {
            let id = action_id(node, path);
            let enabled = node_enabled(node);
            let label = node_str(node, "label");
            let hint = node_str(node, "hint");
            let mut value = node.get("value").and_then(Value::as_bool).unwrap_or(false);
            let mut changed = false;
            ui.add_enabled_ui(enabled, |ui| {
                render_field_label(ui, label);
                changed = ui_kit::switch_value(ui, &mut value, hint);
            });
            if changed {
                ctx.emit("change", &id, Some(json!(value)));
            }
            true
        }
        "checkbox" => {
            let id = action_id(node, path);
            let enabled = node_enabled(node);
            let label = node_str(node, "label");
            let hint = node_str(node, "hint");
            let mut value = node.get("value").and_then(Value::as_bool).unwrap_or(false);
            let mut changed = false;
            ui.add_enabled_ui(enabled, |ui| {
                changed = ui_kit::check_value(ui, &mut value, label, hint).changed();
            });
            if changed {
                ctx.emit("change", &id, Some(json!(value)));
            }
            true
        }
        "slider" | "number" => {
            let id = action_id(node, path);
            let enabled = node_enabled(node);
            let label = node_str(node, "label");
            let min = node.get("min").and_then(Value::as_f64).unwrap_or(0.0);
            let max = node.get("max").and_then(Value::as_f64).unwrap_or(1000.0);
            let step = node
                .get("step")
                .and_then(Value::as_f64)
                .filter(|step| step.is_finite() && *step > 0.0)
                .unwrap_or(1.0);
            let mut value = node.get("value").and_then(Value::as_f64).unwrap_or(0.0);
            let mut changed = false;
            ui.add_enabled_ui(enabled, |ui| {
                render_field_label(ui, label);
                let mut slider_value = value as f32;
                changed = ui_kit::range_slider(
                    ui,
                    &mut slider_value,
                    min as f32,
                    max as f32,
                    step as f32,
                    theme::CONTROL_BLUE,
                );
                value = f64::from(slider_value);
                let left = node_str(node, "left_label");
                let right = node_str(node, "right_label");
                if !left.is_empty() || !right.is_empty() {
                    ui_kit::range_end_labels(ui, left, right);
                }
            });
            if changed {
                ctx.emit("change", &id, Some(json!(value)));
            }
            true
        }
        "number_input" => {
            let id = action_id(node, path);
            let enabled = node_enabled(node);
            let label = node_str(node, "label");
            let min = node.get("min").and_then(Value::as_f64).unwrap_or(0.0);
            let max = node.get("max").and_then(Value::as_f64).unwrap_or(1000.0);
            let step = node
                .get("step")
                .and_then(Value::as_f64)
                .filter(|step| step.is_finite() && *step > 0.0)
                .unwrap_or(1.0);
            let value = node.get("value").and_then(Value::as_f64).unwrap_or(0.0);
            let entry = ctx
                .drafts
                .entry(path.to_string())
                .or_insert_with(|| NumberFieldState {
                    value,
                    text: ui_kit::format_number(value as f32),
                });
            if (entry.value - value).abs() > 1e-4 {
                entry.value = value;
                entry.text = ui_kit::format_number(value as f32);
            }
            let mut committed = None;
            ui.add_enabled_ui(enabled, |ui| {
                render_field_label(ui, label);
                committed = ui_kit::number_input_stepper_text(
                    ui,
                    ui.available_width(),
                    &mut entry.text,
                    value as f32,
                    min as f32,
                    max as f32,
                    step as f32,
                    path,
                );
            });
            if let Some(next) = committed {
                entry.value = f64::from(next);
                entry.text = ui_kit::format_number(next);
                ctx.emit("change", &id, Some(json!(f64::from(next))));
            }
            true
        }
        "combo" | "select" => {
            let id = action_id(node, path);
            let enabled = node_enabled(node);
            let label = node_str(node, "label");
            let options = parse_options(node);
            let mut selected = node.get("value").and_then(value_to_string);
            let mut changed = false;
            ui.add_enabled_ui(enabled, |ui| {
                render_field_label(ui, label);
                changed =
                    ui_kit::combo_string(ui, path, ui.available_width(), &options, &mut selected);
            });
            if changed && let Some(value) = selected {
                ctx.emit("change", &id, Some(json!(value)));
            }
            true
        }
        "pills" | "tier" => {
            let id = action_id(node, path);
            let enabled = node_enabled(node);
            let label = node_str(node, "label");
            let hint = node_str(node, "hint");
            let options = parse_options(node);
            let active = node.get("value").and_then(value_to_string);
            let rows: Vec<(String, bool)> = options
                .iter()
                .map(|(value, label)| (label.clone(), active.as_deref() == Some(value.as_str())))
                .collect();
            let mut picked = None;
            ui.add_enabled_ui(enabled, |ui| {
                render_field_label(ui, label);
                let tiers: Vec<(&str, bool)> = rows
                    .iter()
                    .map(|(label, active)| (label.as_str(), *active))
                    .collect();
                picked = ui_kit::tier_row_choice(ui, &tiers, hint);
            });
            if let Some(index) = picked
                && let Some((value, _)) = options.get(index)
            {
                ctx.emit("change", &id, Some(json!(value)));
            }
            true
        }
        "tabs" => {
            let id = action_id(node, path);
            let active = node.get("active").and_then(value_to_string);
            let tabs = parse_tabs(node);
            let spacing = ui.spacing().item_spacing.x;
            let available = ui.available_width();
            let count = tabs.len().max(1) as f32;
            let computed_width = ((available - spacing * (count - 1.0)) / count).clamp(70.0, 160.0);
            let tab_width = node
                .get("width")
                .and_then(Value::as_f64)
                .filter(|width| width.is_finite())
                .map(|width| (width as f32).clamp(40.0, 400.0))
                .unwrap_or(computed_width);
            let mut selected = None;
            ui.horizontal(|ui| {
                for (index, tab) in tabs.iter().enumerate() {
                    let index_text = index.to_string();
                    let is_active = active.as_deref() == Some(tab.id.as_str())
                        || active.as_deref() == Some(index_text.as_str());
                    let clicked = if let Some(icon) = tab.icon {
                        ui_kit::modal_tab_icon_sized(ui, icon, &tab.label, is_active, tab_width)
                    } else {
                        ui_kit::modal_tab_sized(ui, &tab.label, is_active, tab_width)
                    };
                    if clicked {
                        selected = Some(tab.id.clone());
                    }
                }
            });
            ui.separator();
            if let Some(value) = selected {
                ctx.emit("change", &id, Some(json!(value)));
            }
            true
        }
        "icon_toggle" => {
            let id = action_id(node, path);
            let enabled = node_enabled(node);
            let icon = resolve_icon(node_str(node, "icon"), icons::GEAR);
            let hint = node_str(node, "hint");
            let mut value = node.get("value").and_then(Value::as_bool).unwrap_or(false);
            let mut changed = false;
            ui.add_enabled_ui(enabled, |ui| {
                changed = ui_kit::icon_toggle_value(ui, icon, &mut value, hint);
            });
            if changed {
                ctx.emit("change", &id, Some(json!(value)));
            }
            true
        }
        "color" => {
            let id = action_id(node, path);
            let enabled = node_enabled(node);
            let label = node_str(node, "label");
            let mut color = [1.0_f32; 4];
            if let Some(values) = node.get("value").and_then(Value::as_array) {
                for (slot, value) in color.iter_mut().zip(values.iter()) {
                    if let Some(number) = value.as_f64() {
                        *slot = number as f32;
                    }
                }
            }
            let mut changed = false;
            ui.add_enabled_ui(enabled, |ui| {
                render_field_label(ui, label);
                changed = ui_kit::color_edit_button_rgba(ui, &mut color);
            });
            if changed {
                ctx.emit("change", &id, Some(json!(color)));
            }
            true
        }
        _ => false,
    }
}

fn render_field_label(ui: &mut egui::Ui, label: &str) {
    if !label.is_empty() {
        ui_kit::caption(ui, label);
        ui.add_space(4.0);
    }
}

fn render_button(ui: &mut egui::Ui, node: &Value, path: &str, ctx: &mut RenderCtx<'_>) {
    let id = action_id(node, path);
    let enabled = node_enabled(node);
    let label = node_str(node, "label");
    let hint = node_str(node, "hint");
    let style = button_style(node);
    let variant = node_str(node, "variant");
    let icon = resolve_icon(
        node_str(node, "icon"),
        if variant == "icon" { icons::GEAR } else { "" },
    );
    let requested_width = node
        .get("width")
        .and_then(Value::as_f64)
        .filter(|width| width.is_finite())
        .map(|width| width as f32);
    let raw_available = ui.available_width();
    let wide_available = raw_available.max(40.0);
    let modal_max_width = raw_available.clamp(60.0, 260.0);
    let clicked = match variant {
        "icon" => {
            let mut clicked = false;
            ui.add_enabled_ui(enabled, |ui| {
                clicked = ui_kit::small_icon_button_click(
                    ui,
                    icon,
                    if hint.is_empty() { label } else { hint },
                );
            });
            clicked
        }
        "wide" => {
            let width = requested_width
                .unwrap_or(wide_available)
                .clamp(40.0, wide_available);
            let mut clicked = false;
            ui.add_enabled_ui(enabled, |ui| {
                clicked = ui_kit::wide_button_click_sized(
                    ui,
                    width,
                    icon,
                    label,
                    hint,
                    button_accent(style),
                );
            });
            clicked
        }
        "solid" => {
            let width = requested_width
                .unwrap_or(wide_available)
                .clamp(40.0, wide_available);
            let mut clicked = false;
            ui.add_enabled_ui(enabled, |ui| {
                clicked = ui_kit::wide_button_solid_sized(
                    ui,
                    width,
                    icon,
                    label,
                    hint,
                    button_accent(style),
                    theme::TEXT,
                );
            });
            clicked
        }
        _ => {
            let width = requested_width
                .unwrap_or(DEFAULT_BUTTON_WIDTH)
                .clamp(60.0, modal_max_width);
            ui_kit::modal_button(ui, icon, label, style, width, enabled)
        }
    };
    if clicked {
        ctx.emit("click", &id, None);
    }
}

fn render_footer(
    ui: &mut egui::Ui,
    nodes: &[Value],
    parent_path: &str,
    action: &mut Option<Value>,
) {
    ui.add_space(10.0);
    ui.separator();
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for (index, node) in footer_buttons_ordered(nodes).into_iter().enumerate() {
                let path = node_path(parent_path, node, index);
                let id = action_id(node, &path);
                let enabled = node_enabled(node);
                let label = node_str(node, "label");
                let icon = resolve_icon(node_str(node, "icon"), "");
                let style = button_style(node);
                let available = ui.available_width().max(DEFAULT_BUTTON_WIDTH);
                let width = node
                    .get("width")
                    .and_then(Value::as_f64)
                    .filter(|width| width.is_finite())
                    .map(|width| width as f32)
                    .unwrap_or(DEFAULT_BUTTON_WIDTH)
                    .clamp(60.0, available.min(220.0));
                if ui_kit::modal_button(ui, icon, label, style, width, enabled) && action.is_none()
                {
                    *action = Some(action_payload("click", &id, None));
                }
            }
        });
    });
}

/// Parses `{value,label}` or plain string options into `(value, label)` pairs.
fn parse_options(node: &Value) -> Vec<(String, String)> {
    node.get("options")
        .and_then(Value::as_array)
        .map(|options| {
            options
                .iter()
                .filter_map(|option| {
                    if let Some(text) = option.as_str() {
                        return Some((text.to_string(), text.to_string()));
                    }
                    let value = option.get("value").and_then(value_to_string)?;
                    let label = option
                        .get("label")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .unwrap_or_else(|| value.clone());
                    Some((value, label))
                })
                .collect()
        })
        .unwrap_or_default()
}

struct TabSpec {
    id: String,
    label: String,
    icon: Option<&'static str>,
}

fn parse_tabs(node: &Value) -> Vec<TabSpec> {
    node.get("tabs")
        .and_then(Value::as_array)
        .map(|tabs| {
            tabs.iter()
                .enumerate()
                .map(|(index, tab)| {
                    if let Some(text) = tab.as_str() {
                        return TabSpec {
                            id: text.to_string(),
                            label: text.to_string(),
                            icon: None,
                        };
                    }
                    let id = tab
                        .get("id")
                        .and_then(value_to_string)
                        .unwrap_or_else(|| index.to_string());
                    let label = tab
                        .get("label")
                        .and_then(Value::as_str)
                        .unwrap_or(&id)
                        .to_string();
                    let icon = tab
                        .get("icon")
                        .and_then(Value::as_str)
                        .map(|name| resolve_icon(name, ""))
                        .filter(|icon| !icon.is_empty());
                    TabSpec { id, label, icon }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Footer order for `right_to_left`: primary/danger first (rightmost), then
/// secondary actions, preserving the plugin's order within each rank.
fn footer_buttons_ordered(nodes: &[Value]) -> Vec<&Value> {
    let mut buttons: Vec<(u8, usize, &Value)> = nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| {
            let kind = node_kind(node);
            kind.is_empty() || kind == "button"
        })
        .map(|(index, node)| {
            let rank = match button_style(node) {
                ModalButtonStyle::Primary | ModalButtonStyle::Danger => 0,
                ModalButtonStyle::Secondary => 1,
            };
            (rank, index, node)
        })
        .collect();
    buttons.sort_by_key(|(rank, index, _)| (*rank, *index));
    buttons.into_iter().map(|(_, _, node)| node).collect()
}

fn button_style(node: &Value) -> ModalButtonStyle {
    match node
        .get("style")
        .and_then(Value::as_str)
        .unwrap_or("secondary")
        .to_ascii_lowercase()
        .as_str()
    {
        "primary" | "success" | "confirm" => ModalButtonStyle::Primary,
        "danger" | "destructive" | "delete" => ModalButtonStyle::Danger,
        _ => ModalButtonStyle::Secondary,
    }
}

fn button_accent(style: ModalButtonStyle) -> egui::Color32 {
    match style {
        ModalButtonStyle::Primary => theme::SUCCESS,
        ModalButtonStyle::Danger => theme::DANGER,
        ModalButtonStyle::Secondary => theme::INFO,
    }
}

fn clamp_space(amount: f64) -> f32 {
    if amount.is_finite() {
        (amount as f32).clamp(0.0, MAX_SPACE)
    } else {
        0.0
    }
}

/// Maps catalog icon names (from the JSON protocol) to Phosphor glyphs.
fn resolve_icon(name: &str, fallback: &'static str) -> &'static str {
    let glyph = match name.trim().to_ascii_lowercase().as_str() {
        "check" | "ok" => icons::CHECK,
        "x" | "close" | "cancel" => icons::X,
        "plus" | "add" => icons::PLUS,
        "trash" | "delete" => icons::TRASH,
        "warning" | "warn" => icons::WARNING,
        "info" => icons::INFO,
        "gear" | "settings" => icons::GEAR,
        "save" => icons::FLOPPY_DISK,
        "folder" | "open" => icons::FOLDER_OPEN,
        "file" => icons::FILE,
        "refresh" | "reload" => icons::ARROW_CLOCKWISE,
        "play" => icons::PLAY,
        "stop" => icons::STOP,
        "list" => icons::LIST,
        "sliders" => icons::SLIDERS,
        "grid" => icons::SQUARES_FOUR,
        "eye" => icons::EYE,
        "download" => icons::DOWNLOAD_SIMPLE,
        "upload" => icons::UPLOAD_SIMPLE,
        "copy" => icons::COPY,
        "edit" | "pencil" => icons::PENCIL,
        "link" => icons::LINK,
        "user" => icons::USER,
        "image" => icons::IMAGE,
        "cube" => icons::CUBE,
        "globe" => icons::GLOBE,
        "plug" => icons::PLUG,
        "package" => icons::PACKAGE,
        "clock" => icons::CLOCK,
        "lock" => icons::LOCK,
        "paint" | "brush" => icons::PAINT_BRUSH,
        "rocket" => icons::ROCKET,
        "search" | "magnify" => icons::MAGNIFYING_GLASS,
        "filter" | "funnel" => icons::FUNNEL,
        _ => "",
    };
    if glyph.is_empty() { fallback } else { glyph }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_and_footer_nodes_support_legacy_array_and_object() {
        let legacy = json!([{"type":"text","text":"Hi"}]);
        assert_eq!(root_body_nodes(&legacy).len(), 1);
        assert!(root_footer_nodes(&legacy).is_empty());

        let view = json!({
            "body": [{"type":"text","text":"Body"}],
            "footer": [{"id":"ok","label":"OK","style":"primary"}]
        });
        assert_eq!(root_body_nodes(&view).len(), 1);
        assert_eq!(root_footer_nodes(&view).len(), 1);
    }

    #[test]
    fn footer_orders_primary_and_danger_before_secondary() {
        let footer = vec![
            json!({"id":"cancel","label":"Cancel","style":"secondary"}),
            json!({"id":"save","label":"Save","style":"primary"}),
            json!({"id":"delete","label":"Delete","style":"danger"}),
        ];
        let ordered: Vec<&str> = footer_buttons_ordered(&footer)
            .into_iter()
            .map(|node| node_str(node, "id"))
            .collect();
        assert_eq!(ordered, vec!["save", "delete", "cancel"]);
    }

    #[test]
    fn footer_ignores_non_button_nodes() {
        let footer = vec![
            json!({"id":"note","type":"text","text":"hi"}),
            json!({"id":"ok","label":"OK","style":"primary"}),
        ];
        assert_eq!(footer_buttons_ordered(&footer).len(), 1);
    }

    #[test]
    fn space_is_clamped_and_ignores_non_finite_values() {
        assert_eq!(clamp_space(4.0), 4.0);
        assert_eq!(clamp_space(99.0), MAX_SPACE);
        assert_eq!(clamp_space(-3.0), 0.0);
        assert_eq!(clamp_space(f64::NAN), 0.0);
    }

    #[test]
    fn icon_names_map_to_phosphor_glyphs() {
        assert_eq!(resolve_icon("check", ""), icons::CHECK);
        assert_eq!(resolve_icon("Settings", icons::GEAR), icons::GEAR);
        assert_eq!(resolve_icon("", icons::LIST), icons::LIST);
        assert_eq!(resolve_icon("unknown-icon", ""), "");
    }

    #[test]
    fn button_style_aliases_resolve() {
        assert!(button_style(&json!({"style":"primary"})) == ModalButtonStyle::Primary);
        assert!(button_style(&json!({"style":"danger"})) == ModalButtonStyle::Danger);
        assert!(button_style(&json!({"style":"whatever"})) == ModalButtonStyle::Secondary);
        assert!(button_style(&json!({})) == ModalButtonStyle::Secondary);
    }

    #[test]
    fn options_parse_objects_and_plain_strings() {
        let node = json!({"options":[{"value":"a","label":"Alpha"},"beta",{"value":3}]});
        let options = parse_options(&node);
        assert_eq!(
            options,
            vec![
                ("a".to_string(), "Alpha".to_string()),
                ("beta".to_string(), "beta".to_string()),
                ("3".to_string(), "3".to_string()),
            ]
        );
    }

    #[test]
    fn every_node_type_renders_headlessly() {
        let ctx = egui::Context::default();
        crate::editor::theme::apply(&ctx);
        let nodes = json!([
            {"type":"heading","text":"Heading"},
            {"type":"text","text":"Body"},
            {"type":"caption","text":"Caption"},
            {"type":"note","text":"Note"},
            {"type":"hint","text":"Hint"},
            {"type":"tiny","text":"Tiny"},
            {"type":"error","text":"Error"},
            {"type":"label_value","label":"Key","value":"Value"},
            {"type":"separator"},
            {"type":"space","amount":8},
            {"type":"row","children":[{"type":"text","text":"A"},{"type":"caption","text":"B"}]},
            {"type":"grid","columns":2,"children":[
                {"type":"label_value","label":"K1","value":"V1"},
                {"type":"label_value","label":"K2","value":"V2"}
            ]},
            {"type":"accordion","id":"acc","title":"Section","open":true,"children":[
                {"type":"text","text":"Inside"}
            ]},
            {"type":"button","id":"b1","label":"Save","style":"primary","icon":"save"},
            {"type":"button","id":"b2","label":"Wide","variant":"wide","style":"danger"},
            {"type":"button","id":"b3","label":"Solid","variant":"solid","style":"primary"},
            {"type":"button","id":"b4","label":"Icon","variant":"icon","icon":"trash"},
            {"type":"input_text","id":"name","label":"Name","value":"abc","placeholder":"Name"},
            {"type":"toggle","id":"tg","label":"Enabled","value":true},
            {"type":"switch","id":"sw","label":"Switch","value":false},
            {"type":"checkbox","id":"cb","label":"Check","value":true},
            {"type":"slider","id":"sl","label":"Amount","value":5.0,"min":0.0,"max":10.0,"step":1.0},
            {"type":"number","id":"num","label":"Legacy","value":2.0,"min":0.0,"max":10.0},
            {"type":"number_input","id":"ni","label":"Count","value":3.0,"min":0.0,"max":10.0,"step":1.0},
            {"type":"combo","id":"co","label":"Pick","value":"a","options":[{"value":"a","label":"Alpha"},{"value":"b","label":"Beta"}]},
            {"type":"select","id":"sel","label":"Select","value":"a","options":["a","b"]},
            {"type":"pills","id":"pi","label":"Tier","value":"low","options":[{"value":"low","label":"Low"},{"value":"high","label":"High"}]},
            {"type":"tabs","id":"tb","active":"one","tabs":[{"id":"one","label":"One","icon":"gear"},{"id":"two","label":"Two"}]},
            {"type":"icon_toggle","id":"it","icon":"eye","value":true,"hint":"Toggle"},
            {"type":"color","id":"col","label":"Color","value":[0.2,0.4,0.6,1.0]}
        ]);
        let footer = json!([
            {"id":"cancel","label":"Cancel","style":"secondary","icon":"x"},
            {"id":"apply","label":"Apply","style":"primary","icon":"check"}
        ]);
        let mut drafts = HashMap::new();
        let mut action = None;
        for frame in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                time: Some(f64::from(frame)),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui_kit::modal_panel(ui, |ui| {
                        ui.set_width(480.0);
                        let mut render = RenderCtx {
                            drafts: &mut drafts,
                            action: &mut action,
                        };
                        render_nodes(ui, nodes.as_array().unwrap(), "", &mut render, 0);
                        render_footer(ui, footer.as_array().unwrap(), "", &mut action);
                    });
                });
            })
            .drop_without_applying_deltas();
        }
        assert!(drafts.contains_key("/ni"));
        assert!(action.is_none());
    }
}
