use egui_code_editor::CodeEditor;
use egui_phosphor::regular as icons;
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::entity_properties::{ConfirmAction, EntityPropertiesState, NativeNested};
use crate::editor::script_editors::{self, ScriptKind};

use super::super::components as ui_kit;
use super::super::scene_script_modal::{RAI_THEME, rhai_syntax};
use super::super::widgets;
use super::common::*;

/// Abre un submodal nativo desde la pestaña correspondiente.
pub(super) fn open_nested(
    kind: &str,
    state: &mut EntityPropertiesState,
    _commands: &mut Vec<Value>,
    locale: crate::editor::cli::Locale,
) {
    state.nested = Some(match kind {
        "scriptEditor" => NativeNested::ScriptEditor {
            id: String::new(),
            name: String::new(),
            source: default_entity_script(locale).to_string(),
        },
        "createAnimation" => NativeNested::Animation {
            index: None,
            id: rai_engine_core::resource_id::new_resource_id("anim"),
            name: String::new(),
            sprite: String::new(),
            fps: 12,
            loop_: true,
            columns: 4,
            rows: 1,
        },
        "editAnimation" => {
            let (index, id, name, fps, loop_, columns) = state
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
                                animation.id.clone(),
                                animation.name.clone(),
                                animation.frame_count.max(1) as u32 * 4,
                                animation.loop_,
                                4u32,
                            )
                        })
                })
                .unwrap_or((
                    0,
                    rai_engine_core::resource_id::new_resource_id("anim"),
                    String::new(),
                    12,
                    true,
                    4,
                ));
            NativeNested::Animation {
                index: Some(index),
                id,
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

/// Template of a new entity script, commented in the editor language.
pub(super) fn default_entity_script(locale: crate::editor::cli::Locale) -> &'static str {
    match locale.as_str() {
        "es" => {
            "\
// Script de entidad - se ejecuta cada frame sobre la entidad seleccionada\n\
// API: engine.log(msg), entity.x / entity.y\n\
\n\
fn on_keep(entity) {\n\
    // Tu lógica aquí\n\
}\n"
        }
        _ => {
            "\
// Entity script - runs each frame on the selected entity\n\
// API: engine.log(msg), entity.x / entity.y\n\
\n\
fn on_keep(entity) {\n\
    // Your logic here\n\
}\n"
        }
    }
}

/// El editor de nodos es una ventana nativa aparte: solo hay que configurarla.
pub(super) fn redirect_visual_script(app: &mut EditorApp) {
    if let Some(NativeNested::VisualScript) = app.entity_properties.nested {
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
    }
}

/// Título de la ventana del editor de script o animación.
pub(crate) fn nested_editor_title(app: &EditorApp) -> String {
    let locale = app.cli.locale;
    match &app.entity_properties.nested {
        Some(NativeNested::ScriptEditor { name, .. }) if name.is_empty() => {
            t(locale, "New script (Rhai)")
        }
        Some(NativeNested::ScriptEditor { name, .. }) => {
            format!("{}: {name}", t(locale, "Edit script"))
        }
        Some(NativeNested::Animation { index, .. }) => {
            if index.is_some() {
                t(locale, "Edit animation")
            } else {
                t(locale, "New animation")
            }
        }
        Some(NativeNested::VisualScript) | None => String::new(),
    }
}

/// Editor Rhai o de animación, en su ventana nativa.
pub(crate) fn show_nested_editor(ui: &mut egui::Ui, app: &mut EditorApp) {
    script_editors::observe(app, ScriptKind::Entity);
    let error = script_editors::error(app, ScriptKind::Entity);
    let Some(nested) = app.entity_properties.nested.clone() else {
        return;
    };
    let locale = app.cli.locale;
    let mut commands: Vec<Value> = Vec::new();
    let mut can_save = false;
    let is_script = matches!(nested, NativeNested::ScriptEditor { .. });
    let mut save = is_script && script_editors::save_shortcut(ui);
    let mut cancel = false;
    let syntax = rhai_syntax();
    let sprites: Vec<(String, String)> = app
        .assets
        .sprites
        .iter()
        .map(|sprite| (sprite.path.clone(), sprite.name.clone()))
        .collect();

    ui_kit::modal_panel(ui, |ui| {
        match &mut app.entity_properties.nested {
            Some(NativeNested::ScriptEditor { name, source, .. }) => {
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
                can_save = !name.trim().is_empty();
                script_editors::error_label(ui, error.as_deref());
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
                can_save = !name.trim().is_empty() && !sprite.is_empty();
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
                    can_save,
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

    if cancel {
        if is_script {
            script_editors::request_close(app, ScriptKind::Entity);
        } else {
            app.entity_properties.nested = None;
        }
        return;
    }
    if !save {
        return;
    }
    if is_script {
        script_editors::save(app, ScriptKind::Entity);
        return;
    }

    match nested {
        NativeNested::Animation {
            id,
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
                    "animation_id": id,
                    "name": name.trim(),
                    "frames": frames,
                    "fps": fps,
                    "loop_": loop_,
                    "flip_horizontal": false,
                    "audio_id": Value::Null,
                    "logical_w": columns * cell_w,
                    "logical_h": rows * cell_h,
                    "scripts": [],
                    "is_cancelable": true,
                }));
            }
        }
        NativeNested::ScriptEditor { .. } | NativeNested::VisualScript => {}
    }
    app.entity_properties.nested = None;
    super::window::dispatch_commands(app, commands);
}

/// Ejecuta el borrado confirmado desde el inspector.
pub(crate) fn run_confirm_action(app: &mut EditorApp, action: &ConfirmAction) {
    let mut commands: Vec<Value> = Vec::new();
    match action.clone() {
        ConfirmAction::RemoveEntity(_) | ConfirmAction::RemoveMultiple(_) => {
            commands.extend(crate::editor::ui::entity_delete::delete_command(action));
        }
        ConfirmAction::RemoveEmitter { id, .. } => {
            commands.extend(crate::editor::ui::entity_delete::delete_command(action));
            app.right_sidebar
                .particles
                .emitters
                .retain(|row| row.id != id);
            app.entity_properties.particle_draft = None;
            app.entity_properties.open = false;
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
                    "cmd": "remove_animation", "id": id, "animation_id": anim.id.clone()
                }));
            }
        }
        ConfirmAction::DeleteScript(script_id) => {
            let id = app.entity_properties.entity().map(|e| e.id).unwrap_or(0);
            let remaining: Vec<Value> = app
                .entity_properties
                .scripts
                .iter()
                .filter(|s| s.id != script_id)
                .map(|s| json!({ "id": s.id, "name": s.name, "source": s.source }))
                .collect();
            commands.push(json!({ "cmd": "unload_script", "id": id }));
            for script in &remaining {
                commands.push(json!({
                    "cmd": "load_script", "id": id,
                    "script_id": script["id"], "name": script["name"],
                    "source": script["source"]
                }));
            }
            if let Some(meta) = app.project_state.entity_meta.get_mut(&id.to_string()) {
                meta["scripts"] = json!(remaining);
            }
        }
        ConfirmAction::RemoveRetargetClip {
            entity_id,
            clip_id,
            source_model_id,
        } => {
            commands.push(crate::editor::retarget::remove_command(
                entity_id,
                &source_model_id,
                Some(&clip_id),
            ));
        }
        ConfirmAction::RemoveAllRetarget => {
            let id = app.entity_properties.entity().map(|e| e.id).unwrap_or(0);
            let source = app
                .project_state
                .entity_meta_for(id)
                .and_then(|meta| {
                    crate::editor::retarget::entries(meta)
                        .first()
                        .map(|entry| entry.source_model_id.clone())
                })
                .unwrap_or_default();
            commands.push(crate::editor::retarget::remove_command(id, &source, None));
        }
    }
    super::window::dispatch_commands(app, commands);
}
