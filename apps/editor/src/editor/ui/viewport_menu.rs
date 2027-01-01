//! Right-click menu of the 3D viewport (fuse, properties, copy, paste, delete)
//! and the editor metadata that follows copied or fused entities.

use std::collections::HashMap;

use egui_phosphor::regular as icons;
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::entity_properties::ConfirmDialog;
use crate::editor::i18n::tr;
use crate::editor::theme;
use rai_engine_3d::engine3d::merge::MERGED_MARKER;

use super::entity_delete::{DeleteTarget, group_dialog, protection_reason};
use super::widgets;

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

impl ViewportMenuState {
    /// Delete question waiting for its native confirmation window.
    pub(crate) fn confirm(&self) -> Option<&ConfirmDialog> {
        self.confirm.as_ref()
    }

    pub(crate) fn take_confirm(&mut self) -> Option<ConfirmDialog> {
        self.confirm.take()
    }
}

fn ids(value: Option<&Value>) -> Vec<u64> {
    value
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_u64).collect())
        .unwrap_or_default()
}

pub(crate) fn on_context_menu(app: &mut EditorApp, event: &Value) {
    let number = |key: &str| event.get(key).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let targets: Vec<Target> = event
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
    // Opening on an entity recentres the camera on it, so the cursor follows it
    // to the middle of the viewport and the menu unfolds from there.
    app.left_sidebar.viewport_cursor_warp |= !targets.is_empty();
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
            // A fusion removes its sources first, so their meta is archived.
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

/// A cut produces a new mesh (in place or under another id): the entity keeps
/// its scripts and tooltips but loses the primitive geometry and becomes merged.
pub(crate) fn on_entity_cut(app: &mut EditorApp, event: &Value) {
    let Some(source) = event.get("source_id").and_then(Value::as_u64) else {
        return;
    };
    let result = event
        .get("result_id")
        .and_then(Value::as_u64)
        .unwrap_or(source);
    let source_key = source.to_string();
    if source == result {
        if let Some(updated) = app
            .project_state
            .entity_meta
            .get(&source_key)
            .map(|meta| merged_meta(Some(meta)))
        {
            app.project_state.entity_meta.insert(source_key, updated);
        }
    } else {
        let inherited = app
            .project_state
            .entity_meta
            .remove(&source_key)
            .or_else(|| app.removed_entity_meta.remove(&source));
        app.removed_entity_meta.remove(&source);
        app.project_state
            .entity_meta
            .insert(result.to_string(), merged_meta(inherited.as_ref()));
    }
    let scene_id = app.active_scene_id();
    app.coordination.bump_entity(scene_id, result);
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

pub(crate) fn show(ctx: &egui::Context, app: &mut EditorApp) {
    let Some(menu) = app.viewport_menu.open.clone() else {
        return;
    };
    let Some(viewport) = app.viewport_rect else {
        app.viewport_menu.open = None;
        return;
    };
    let locale = app.cli.locale;
    let scale = ctx.pixels_per_point();
    let ids: Vec<u64> = menu.targets.iter().map(|t| t.entity.id).collect();
    let names: Vec<String> = menu.targets.iter().map(|t| t.entity.name.clone()).collect();
    let mut command = None;
    let mut delete = false;
    let mut properties = None;
    let mut export_glb = false;
    let mut export_fused_glb = false;
    let mut open_timeline = false;
    let mut convert_group: Option<(Vec<u64>, Vec<String>)> = None;
    let mut close = false;
    let can_copy = menu.targets.iter().any(|t| t.can_copy);
    let can_delete = menu.targets.iter().any(|t| t.entity.blocked.is_none());
    let can_fuse = menu.targets.iter().all(|t| t.can_fuse);

    // Like an OS menu, it unfolds right and down from the cursor: at the click
    // over empty space, at the viewport centre (where the cursor went) otherwise.
    let position = if menu.targets.is_empty() {
        viewport.min + egui::vec2(menu.point[0], menu.point[1]) / scale
    } else {
        viewport.center()
    };
    let area = egui::Area::new(egui::Id::new("editor_viewport_menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(position)
        // A phone screen can be narrower than the menu.
        .constrain_to(app.central_rect.unwrap_or(viewport))
        .show(ctx, |ui| {
            widgets::menu_frame().show(ui, |ui| {
                ui.set_width(MENU_WIDTH);
                ui.spacing_mut().item_spacing.y = 2.0;
                if menu.targets.len() >= 2 {
                    if widgets::menu_row(
                        ui,
                        icons::BLUEPRINT,
                        tr(locale, "Convert to Blueprint"),
                        theme::ACCENT,
                        true,
                    )
                    .clicked()
                    {
                        convert_group = Some((
                            ids.clone(),
                            menu.targets
                                .iter()
                                .map(|target| target.entity.name.clone())
                                .collect(),
                        ));
                    }
                    widgets::menu_divider(ui);
                    let row = widgets::menu_row(
                        ui,
                        icons::LINK,
                        tr(locale, "Fuse entities"),
                        theme::WARNING,
                        can_fuse,
                    );
                    if row.clicked() {
                        command = Some(json!({ "cmd": "fuse_entities", "ids": ids }));
                    }
                    if !can_fuse {
                        row.on_hover_text(tr(
                            locale,
                            "Only figures and merged entities can be fused",
                        ));
                    }
                }
                if let [target] = menu.targets.as_slice()
                    && widgets::menu_row(
                        ui,
                        icons::SLIDERS_HORIZONTAL,
                        tr(locale, "Properties"),
                        theme::TEXT,
                        true,
                    )
                    .clicked()
                {
                    properties = Some(target.entity.id);
                }
                if app.cli.context.is_3d() && !menu.targets.is_empty() {
                    if widgets::menu_row(
                        ui,
                        icons::DOWNLOAD_SIMPLE,
                        tr(locale, "Export as .glb"),
                        theme::INFO,
                        true,
                    )
                    .clicked()
                    {
                        export_glb = true;
                        close = true;
                    }
                    if menu.targets.len() >= 2 {
                        let row = widgets::menu_row(
                            ui,
                            icons::DOWNLOAD_SIMPLE,
                            tr(locale, "Export fused as .glb"),
                            theme::SUCCESS,
                            can_fuse,
                        );
                        if row.clicked() {
                            export_fused_glb = true;
                            close = true;
                        }
                        if !can_fuse {
                            row.on_hover_text(tr(
                                locale,
                                "Only figures and merged entities can be fused",
                            ));
                        } else {
                            row.on_hover_text(tr(
                                locale,
                                "Fuses a temporary copy for the export only; the scene is not modified",
                            ));
                        }
                    }
                }
                if app.cli.context.is_3d() {
                    widgets::menu_divider(ui);
                    if widgets::menu_row(
                        ui,
                        icons::FILM_STRIP,
                        tr(locale, "Piece animation timeline"),
                        theme::ACCENT,
                        true,
                    )
                    .clicked()
                    {
                        open_timeline = true;
                        close = true;
                    }
                }
                if !menu.targets.is_empty() && (can_copy || menu.can_paste) {
                    widgets::menu_divider(ui);
                }
                if can_copy
                    && widgets::menu_row(ui, icons::COPY, tr(locale, "Copy"), theme::INFO, true)
                        .clicked()
                {
                    command = Some(json!({ "cmd": "copy_entities", "ids": ids }));
                }
                if menu.can_paste
                    && widgets::menu_row(
                        ui,
                        icons::CLIPBOARD,
                        tr(locale, "Paste"),
                        theme::SUCCESS,
                        true,
                    )
                    .clicked()
                {
                    command = Some(json!({ "cmd": "paste_entities", "screen": menu.point }));
                }
                if can_delete {
                    widgets::menu_divider(ui);
                    delete = widgets::menu_row(
                        ui,
                        icons::TRASH,
                        tr(locale, "Delete"),
                        theme::DANGER,
                        true,
                    )
                    .clicked();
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
        let targets: Vec<DeleteTarget> = menu.targets.iter().map(|t| t.entity.clone()).collect();
        app.viewport_menu.confirm = Some(group_dialog(locale, &targets));
        close = true;
    }
    if let Some(id) = properties {
        app.open_entity_properties(id);
        close = true;
    }
    if let Some((entity_ids, entity_names)) = convert_group {
        app.entity_properties.convert_blueprint =
            Some(crate::editor::entity_properties::ConvertBlueprintDraft {
                entity_ids,
                entity_names,
                from_inspector: false,
            });
        close = true;
    }
    if let Some(command) = command {
        app.send_engine(command);
        close = true;
    }
    if open_timeline {
        app.timeline.open = true;
        if let Some(target) = menu.targets.first()
            && let Some(clip) = crate::editor::piece_animation::load_clips(app)
                .into_iter()
                .find(|clip| {
                    clip.tracks
                        .iter()
                        .any(|t| t.entity_id == target.entity.id as u32)
                })
        {
            app.timeline.selected_clip = Some(clip.id);
            app.timeline.selected_track = Some(target.entity.id as u32);
        }
        close = true;
    }
    if close {
        app.viewport_menu.open = None;
    }
    if export_glb {
        crate::editor::glb_export::export_selection(app, &ids, &names);
    }
    if export_fused_glb {
        crate::editor::glb_export::export_fused_selection(app, &ids, &names);
    }
}
