//! Right-click menu of the 3D viewport (merge, properties, copy, paste, delete)
//! and the editor metadata that follows copied or merged entities.

use std::collections::HashMap;

use egui::RichText;
use egui_phosphor::regular as icons;
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::entity_properties::ConfirmDialog;
use crate::editor::i18n::tr;
use crate::editor::theme;
use rai_engine_3d::engine3d::merge::MERGED_MARKER;

use super::entity_delete::{DeleteTarget, delete_command, group_dialog, protection_reason};
use super::widgets::{self, ModalButtonStyle};

const MENU_WIDTH: f32 = 190.0;

/// Meta keys that describe the geometry of a source entity, not of the merged one.
const GEOMETRY_KEYS: [&str; 5] = [
    "box_shape",
    "merged_mesh",
    "path",
    "visualModelPath",
    "mergedEntityIds",
];

#[derive(Debug, Clone)]
struct Target {
    entity: DeleteTarget,
    can_copy: bool,
    can_fuse: bool,
}

#[derive(Debug, Clone)]
struct OpenMenu {
    /// Physical pixels relative to the viewport, as the engine reports them.
    point: [f32; 2],
    targets: Vec<Target>,
    can_paste: bool,
}

#[derive(Default)]
pub(crate) struct ViewportMenuState {
    open: Option<OpenMenu>,
    confirm: Option<ConfirmDialog>,
    clipboard_meta: HashMap<u64, Value>,
}

fn ids(value: Option<&Value>) -> Vec<u64> {
    value
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_u64).collect())
        .unwrap_or_default()
}

pub(crate) fn on_context_menu(app: &mut EditorApp, event: &Value) {
    let number = |key: &str| event.get(key).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let targets = event
        .get("targets")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|target| {
                    Some(Target {
                        entity: DeleteTarget {
                            id: target.get("id")?.as_u64()?,
                            name: target.get("name")?.as_str()?.to_string(),
                            blocked: target
                                .get("protection")
                                .and_then(Value::as_str)
                                .map(protection_reason),
                        },
                        can_copy: target.get("can_copy")?.as_bool()?,
                        can_fuse: target.get("can_fuse")?.as_bool()?,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    app.viewport_menu.open = Some(OpenMenu {
        point: [number("x"), number("y")],
        targets,
        can_paste: event.get("can_paste").and_then(Value::as_bool) == Some(true),
    });
}

pub(crate) fn on_entities_copied(app: &mut EditorApp, event: &Value) {
    app.viewport_menu.clipboard_meta = ids(event.get("ids"))
        .into_iter()
        .filter_map(|id| {
            let meta = app.project_state.entity_meta_for(id)?;
            Some((id, meta.clone()))
        })
        .collect();
}

/// Gives each new entity the metadata (scripts, controls, visual graph...) of
/// the one it was made from.
pub(crate) fn on_entities_pasted(app: &mut EditorApp, event: &Value) {
    let from_clipboard = event.get("from_clipboard").and_then(Value::as_bool) == Some(true);
    let pairs = event.get("pairs").and_then(Value::as_array);
    for pair in pairs.into_iter().flatten() {
        let pair = ids(Some(pair));
        let [source, new] = pair[..] else {
            continue;
        };
        let meta = if from_clipboard {
            app.viewport_menu.clipboard_meta.get(&source).cloned()
        } else {
            // A merge removes its sources first, so their meta is archived.
            let inherited = app
                .project_state
                .entity_meta_for(source)
                .or_else(|| app.removed_entity_meta.get(&source));
            Some(merged_meta(inherited))
        };
        let Some(meta) = meta else {
            continue;
        };
        app.project_state.entity_meta.insert(new.to_string(), meta);
    }
    app.request_world_sync();
}

/// Metadata of a merged entity: the first source's, minus its geometry, plus the
/// marker the properties window reads.
fn merged_meta(source: Option<&Value>) -> Value {
    let mut meta = source
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    meta.retain(|key, _| !GEOMETRY_KEYS.contains(&key.as_str()));
    meta.entry("kind").or_insert_with(|| json!("model"));
    meta.insert("path".to_string(), json!(MERGED_MARKER));
    Value::Object(meta)
}

/// One menu row; returns whether it was clicked.
fn row(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    style: ModalButtonStyle,
    disabled_reason: Option<&str>,
) -> bool {
    let mut clicked = false;
    let response = ui
        .scope(|ui| {
            clicked = widgets::modal_button(
                ui,
                icon,
                label,
                style,
                MENU_WIDTH,
                disabled_reason.is_none(),
            );
        })
        .response;
    if let Some(reason) = disabled_reason {
        response.on_hover_text(reason);
    }
    clicked
}

pub(crate) fn show(ctx: &egui::Context, app: &mut EditorApp) {
    show_menu(ctx, app);
    show_confirm(ctx, app);
}

fn show_menu(ctx: &egui::Context, app: &mut EditorApp) {
    let Some(menu) = app.viewport_menu.open.clone() else {
        return;
    };
    let Some(viewport) = app.viewport_rect else {
        app.viewport_menu.open = None;
        return;
    };
    let locale = app.cli.locale;
    let scale = ctx.pixels_per_point();
    let position = viewport.min + egui::vec2(menu.point[0], menu.point[1]) / scale;
    let ids: Vec<u64> = menu.targets.iter().map(|t| t.entity.id).collect();
    let mut command = None;
    let mut delete = false;
    let mut properties = None;
    let mut close = false;
    let can_copy = menu.targets.iter().any(|t| t.can_copy);
    let can_delete = menu.targets.iter().any(|t| t.entity.blocked.is_none());

    let area = egui::Area::new(egui::Id::new("editor_viewport_menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(position)
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(theme::SIDEBAR_BG)
                .stroke(egui::Stroke::new(1.0, theme::BORDER))
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    ui.set_width(MENU_WIDTH);
                    ui.spacing_mut().item_spacing.y = 4.0;
                    if menu.targets.len() >= 2 {
                        let reason = (!menu.targets.iter().all(|t| t.can_fuse))
                            .then(|| tr(locale, "Only figures and merged entities can be merged"));
                        if row(
                            ui,
                            icons::LINK,
                            tr(locale, "Merge entities"),
                            ModalButtonStyle::Secondary,
                            reason,
                        ) {
                            command = Some(json!({ "cmd": "fuse_entities", "ids": ids }));
                        }
                    }
                    if let [target] = menu.targets.as_slice()
                        && row(
                            ui,
                            icons::SLIDERS_HORIZONTAL,
                            tr(locale, "Properties"),
                            ModalButtonStyle::Secondary,
                            None,
                        )
                    {
                        properties = Some(target.entity.id);
                    }
                    if can_copy
                        && row(
                            ui,
                            icons::COPY,
                            tr(locale, "Copy"),
                            ModalButtonStyle::Secondary,
                            None,
                        )
                    {
                        command = Some(json!({ "cmd": "copy_entities", "ids": ids }));
                    }
                    if menu.can_paste
                        && row(
                            ui,
                            icons::CLIPBOARD,
                            tr(locale, "Paste"),
                            ModalButtonStyle::Secondary,
                            None,
                        )
                    {
                        command = Some(json!({ "cmd": "paste_entities", "screen": menu.point }));
                    }
                    if can_delete {
                        ui.separator();
                        delete = row(
                            ui,
                            icons::TRASH,
                            tr(locale, "Delete"),
                            ModalButtonStyle::Danger,
                            None,
                        );
                    }
                });
        });

    let pressed_outside = ctx.input(|input| {
        input.pointer.any_pressed()
            && input
                .pointer
                .interact_pos()
                .is_some_and(|pos| !area.response.rect.contains(pos))
    });
    if pressed_outside || ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
        close = true;
    }
    if delete {
        let targets: Vec<DeleteTarget> = menu.targets.into_iter().map(|t| t.entity).collect();
        app.viewport_menu.confirm = Some(group_dialog(locale, &targets));
        close = true;
    }
    if let Some(id) = properties {
        app.open_entity_properties(id);
        close = true;
    }
    if let Some(command) = command {
        app.send_engine(command);
        close = true;
    }
    if close {
        app.viewport_menu.open = None;
    }
}

fn show_confirm(ctx: &egui::Context, app: &mut EditorApp) {
    let Some(dialog) = app.viewport_menu.confirm.clone() else {
        return;
    };
    let locale = app.cli.locale;
    let mut confirm = false;
    let mut cancel = false;
    let modal = egui::Modal::new(egui::Id::new("editor_viewport_delete_modal"))
        .frame(
            egui::Frame::popup(&ctx.style_of(egui::Theme::Dark))
                .fill(theme::SIDEBAR_BG)
                .stroke(egui::Stroke::new(1.0, theme::BORDER))
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(
                RichText::new(&dialog.title)
                    .size(15.0)
                    .strong()
                    .color(theme::TEXT),
            );
            ui.add_space(8.0);
            ui.label(RichText::new(&dialog.message).size(13.0).color(theme::TEXT));
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !dialog.confirm_label.is_empty()
                        && widgets::modal_button(
                            ui,
                            icons::TRASH,
                            &dialog.confirm_label,
                            ModalButtonStyle::Danger,
                            130.0,
                            true,
                        )
                    {
                        confirm = true;
                    }
                    if widgets::modal_button(
                        ui,
                        icons::X,
                        tr(locale, "Cancel"),
                        ModalButtonStyle::Secondary,
                        100.0,
                        true,
                    ) {
                        cancel = true;
                    }
                });
            });
        });
    if confirm && let Some(command) = delete_command(&dialog.action) {
        app.send_engine(command);
    }
    if confirm || cancel || modal.should_close() {
        app.viewport_menu.confirm = None;
    }
}
