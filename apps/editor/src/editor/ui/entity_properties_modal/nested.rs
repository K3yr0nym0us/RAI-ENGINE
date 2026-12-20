use egui::{Align2, Stroke, Vec2};
use egui_code_editor::CodeEditor;
use egui_phosphor::regular as icons;
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::cli::Locale;
use crate::editor::entity_properties::{ConfirmAction, EntityPropertiesState, NativeNested};
use crate::editor::theme;

use super::super::scene_script_modal::{RAI_THEME, rhai_syntax};
use super::super::widgets;
use super::common::*;

/// Abre un submodal nativo desde la pestaña correspondiente.
pub(super) fn open_nested(
    kind: &str,
    state: &mut EntityPropertiesState,
    _commands: &mut Vec<Value>,
) {
    state.nested = Some(match kind {
        "scriptEditor" => NativeNested::ScriptEditor {
            name: String::new(),
            source: DEFAULT_ENTITY_SCRIPT.to_string(),
        },
        "createAnimation" => NativeNested::Animation {
            index: None,
            name: String::new(),
            sprite: String::new(),
            fps: 12,
            loop_: true,
            columns: 4,
            rows: 1,
        },
        "editAnimation" => {
            let (index, name, fps, loop_, columns) = state
                .entity
                .as_ref()
                .and_then(|entity| {
                    entity
                        .animations
                        .iter()
                        .enumerate()
                        .find(|(_, animation)| !animation.embedded_in_model)
                        .map(|(index, animation)| {
                            (
                                index,
                                animation.name.clone(),
                                animation.frame_count.max(1) as u32 * 4,
                                animation.loop_,
                                4u32,
                            )
                        })
                })
                .unwrap_or((0, String::new(), 12, true, 4));
            NativeNested::Animation {
                index: Some(index),
                name,
                sprite: String::new(),
                fps,
                loop_,
                columns,
                rows: 1,
            }
        }
        "visualScripting" => NativeNested::VisualScript,
        _ => return,
    });
}

pub(super) const DEFAULT_ENTITY_SCRIPT: &str = "\
// Script de entidad — se ejecuta cada frame sobre la entidad seleccionada\n\
// API: engine.log(msg), entity.x / entity.y\n\
\n\
pub(super) fn on_keep(entity) {\n\
    // Tu lógica aquí\n\
}\n";

/// Submodales nativos: editor Rhai, editor de animación y editor de nodos.
pub(super) fn nested_dialog(
    ctx: &egui::Context,
    app: &mut EditorApp,
    locale: Locale,
    commands: &mut Vec<Value>,
) {
    let Some(nested) = app.entity_properties.nested.clone() else {
        return;
    };

    // El editor de nodos es una ventana nativa aparte: solo hay que configurarla.
    if let NativeNested::VisualScript = nested {
        let id = app
            .entity_properties
            .entity
            .as_ref()
            .map(|entity| entity.id);
        let name = app
            .entity_properties
            .entity
            .as_ref()
            .map(|entity| entity.name.clone())
            .unwrap_or_default();
        app.visual_script.open = true;
        app.visual_script.context = crate::editor::visual_script::GraphContext::Entity;
        app.visual_script.entity_id = id;
        app.visual_script.entity_name = name;
        app.visual_script.scene_id = None;
        app.visual_script.loaded = false;
        app.visual_script.error = None;
        app.entity_properties.nested = None;
        return;
    }

    let (modal_id, title) = match &nested {
        NativeNested::ScriptEditor { name, .. } => (
            "entity_props_script_editor",
            if name.is_empty() {
                t(locale, "New script (Rhai)")
            } else {
                format!("{}: {name}", t(locale, "Edit script"))
            },
        ),
        NativeNested::Animation { index, .. } => (
            "entity_props_animation_editor",
            if index.is_some() {
                t(locale, "Edit animation")
            } else {
                t(locale, "New animation")
            },
        ),
        NativeNested::VisualScript => unreachable!(),
    };

    let mut save = false;
    let mut cancel = false;
    let syntax = rhai_syntax();
    let sprites: Vec<(String, String)> = app
        .assets
        .sprites
        .iter()
        .map(|sprite| (sprite.path.clone(), sprite.name.clone()))
        .collect();

    let modal = egui::Modal::new(egui::Id::new(modal_id))
        .frame(
            egui::Frame::popup(&ctx.style_of(egui::Theme::Dark))
                .fill(theme::PANEL_BG)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .inner_margin(egui::Margin::same(12)),
        )
        .show(ctx, |ui| {
            ui.set_width(440.0);
            ui.label(body(&title, 14.0));
            ui.add_space(8.0);
            match &mut app.entity_properties.nested {
                Some(NativeNested::ScriptEditor { name, source }) => {
                    ui.add(
                        egui::TextEdit::singleline(name)
                            .desired_width(f32::INFINITY)
                            .hint_text(t(locale, "Script name")),
                    );
                    ui.add_space(6.0);
                    CodeEditor::default()
                        .id_source("entity_props_rhai")
                        .with_rows(16)
                        .with_fontsize(13.0)
                        .with_theme(RAI_THEME)
                        .with_numlines(true)
                        .desired_width(ui.available_width())
                        .show(ui, source, &syntax);
                    save = !name.trim().is_empty();
                }
                Some(NativeNested::Animation {
                    name,
                    sprite,
                    fps,
                    loop_,
                    columns,
                    rows,
                    ..
                }) => {
                    egui::ComboBox::from_id_salt("entity_props_anim_sprite")
                        .selected_text(
                            sprites
                                .iter()
                                .find(|(path, _)| path == sprite)
                                .map(|(_, name)| name.clone())
                                .unwrap_or_else(|| sprite.clone()),
                        )
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            for (path, label) in &sprites {
                                ui.selectable_value(sprite, path.clone(), label);
                            }
                        });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(muted(&t(locale, "Name"), 12.0));
                        ui.add(egui::TextEdit::singleline(name).desired_width(180.0));
                    });
                    ui.horizontal(|ui| {
                        ui.label(muted(&t(locale, "FPS"), 12.0));
                        u32_number_stepper(
                            ui,
                            ANIMATION_STEPPER_WIDTH,
                            fps,
                            1.0,
                            60.0,
                            "entity_props_anim_fps",
                        );
                        ui.toggle_value(loop_, t(locale, "Loop"));
                    });
                    ui.horizontal(|ui| {
                        ui.label(muted(&t(locale, "Columns"), 12.0));
                        u32_number_stepper(
                            ui,
                            ANIMATION_STEPPER_WIDTH,
                            columns,
                            1.0,
                            32.0,
                            "entity_props_anim_columns",
                        );
                        ui.label(muted(&t(locale, "Rows"), 12.0));
                        u32_number_stepper(
                            ui,
                            ANIMATION_STEPPER_WIDTH,
                            rows,
                            1.0,
                            32.0,
                            "entity_props_anim_rows",
                        );
                    });
                    save = !name.trim().is_empty() && !sprite.is_empty();
                }
                _ => {}
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::modal_button(
                        ui,
                        icons::FLOPPY_DISK,
                        &t(locale, "Save"),
                        widgets::ModalButtonStyle::Primary,
                        100.0,
                        save,
                    ) {
                        save = true;
                    }
                    ui.add_space(6.0);
                    if widgets::modal_button(
                        ui,
                        icons::X,
                        &t(locale, "Cancel"),
                        widgets::ModalButtonStyle::Secondary,
                        100.0,
                        true,
                    ) {
                        cancel = true;
                    }
                });
            });
        });

    if modal.should_close() {
        cancel = true;
    }
    if cancel {
        app.entity_properties.nested = None;
        return;
    }
    if !save {
        return;
    }

    match nested {
        NativeNested::ScriptEditor { name, source } => {
            if let Some(entity) = app.entity_properties.entity.clone() {
                let key = entity.id.to_string();
                let mut scripts: Vec<Value> = app
                    .project_state
                    .entity_meta
                    .get(&key)
                    .and_then(|meta| meta.get("scripts"))
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                if let Some(existing) = scripts
                    .iter_mut()
                    .find(|script| script.get("name").and_then(Value::as_str) == Some(name.trim()))
                {
                    existing["source"] = json!(source);
                } else {
                    scripts.push(json!({ "name": name.trim(), "source": source }));
                }
                // Las entidades creadas en la sesión aún no tienen meta: si no
                // se inserta, el script no queda en el editor y el blueprint
                // convertido no puede heredarlo.
                let kind = if app.entity_properties.is_character {
                    "character"
                } else if app.entity_properties.is_environment {
                    "scenario"
                } else {
                    "model"
                };
                let path = app
                    .entity_properties
                    .current_model_path
                    .clone()
                    .unwrap_or_default();
                let meta = app.project_state.entity_meta.entry(key).or_insert_with(|| {
                    json!({
                        "kind": kind,
                        "path": path,
                        "name": entity.name,
                    })
                });
                meta["scripts"] = json!(scripts);
                app.send_engine(json!({
                    "cmd": "load_script",
                    "id": entity.id,
                    "path": name.trim(),
                    "source": source,
                }));
            }
        }
        NativeNested::Animation {
            name,
            sprite,
            fps,
            loop_,
            columns,
            rows,
            ..
        } => {
            if let Some(entity) = app.entity_properties.entity.clone() {
                let cell_w = 64u32;
                let cell_h = 64u32;
                let frames: Vec<Value> = (0..columns.saturating_mul(rows))
                    .map(|index| {
                        json!({
                            "path": sprite,
                            "src_x": (index % columns) * cell_w,
                            "src_y": (index / columns) * cell_h,
                            "src_w": cell_w,
                            "src_h": cell_h,
                        })
                    })
                    .collect();
                commands.push(json!({
                    "cmd": "set_animation",
                    "id": entity.id,
                    "name": name.trim(),
                    "frames": frames,
                    "fps": fps,
                    "loop_": loop_,
                    "flip_horizontal": false,
                    "audio_path": Value::Null,
                    "logical_w": columns * cell_w,
                    "logical_h": rows * cell_h,
                    "scripts": [],
                    "is_cancelable": true,
                }));
            }
        }
        NativeNested::VisualScript => {}
    }
    app.entity_properties.nested = None;
}

pub(super) fn confirm_dialog(
    ctx: &egui::Context,
    app: &mut EditorApp,
    locale: Locale,
    commands: &mut Vec<Value>,
) {
    let Some(dialog) = app.entity_properties.confirm.clone() else {
        return;
    };
    let mut close = false;
    let mut confirmed = false;
    egui::Window::new(&dialog.title)
        .id(egui::Id::new("entity_properties_confirm"))
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_min_width(280.0);
            ui.label(body(&dialog.message, 13.0));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let cancel = t(locale, "Cancel");
                    let confirm = dialog.confirm_label.clone();
                    if outline_button(ui, "", &confirm, theme::DANGER, true, None) {
                        confirmed = true;
                    }
                    if outline_button(ui, "", &cancel, theme::OUTLINE_SECONDARY, true, None) {
                        close = true;
                    }
                });
            });
        });
    if confirmed {
        match dialog.action {
            ConfirmAction::RemoveEntity(id) => {
                commands.push(json!({ "cmd": "remove_entity", "id": id }));
            }
            ConfirmAction::RemoveMultiple(ids) => {
                for id in ids {
                    commands.push(json!({ "cmd": "remove_entity", "id": id }));
                }
            }
            ConfirmAction::DeleteAnimation(index) => {
                if let Some(anim) = app
                    .entity_properties
                    .entity()
                    .and_then(|e| e.animations.get(index))
                {
                    let id = app.entity_properties.entity().map(|e| e.id).unwrap_or(0);
                    commands.push(json!({ "cmd": "stop_animation", "id": id }));
                    commands.push(json!({
                        "cmd": "remove_animation", "id": id, "name": anim.name.clone()
                    }));
                }
            }
            ConfirmAction::DeleteScript(name) => {
                let id = app.entity_properties.entity().map(|e| e.id).unwrap_or(0);
                let remaining: Vec<Value> = app
                    .entity_properties
                    .scripts
                    .iter()
                    .filter(|s| s.name != name)
                    .map(|s| json!({ "name": s.name, "source": s.source }))
                    .collect();
                if remaining.is_empty() {
                    commands.push(json!({ "cmd": "unload_script", "id": id }));
                } else {
                    commands.push(json!({ "cmd": "unload_script", "id": id }));
                    for script in &remaining {
                        commands.push(json!({
                            "cmd": "load_script", "id": id,
                            "path": script["name"], "source": script["source"]
                        }));
                    }
                }
                if let Some(meta) = app.project_state.entity_meta.get_mut(&id.to_string()) {
                    meta["scripts"] = json!(remaining);
                }
            }
            ConfirmAction::RemoveRetargetClip {
                entity_id,
                clip_name,
                source_model_id,
            } => {
                commands.push(crate::editor::retarget::remove_command(
                    entity_id,
                    &source_model_id,
                    Some(&clip_name),
                ));
            }
            ConfirmAction::RemoveAllRetarget => {
                let id = app.entity_properties.entity().map(|e| e.id).unwrap_or(0);
                let source = app
                    .project_state
                    .entity_meta_for(id)
                    .and_then(|meta| {
                        meta.get("retarget_source_model_id")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .or_else(|| {
                                crate::editor::retarget::entries(meta)
                                    .first()
                                    .map(|entry| entry.source_model_id.clone())
                            })
                    })
                    .unwrap_or_default();
                commands.push(crate::editor::retarget::remove_command(id, &source, None));
            }
        }
    }
    if confirmed || close {
        app.entity_properties.confirm = None;
    }
}
