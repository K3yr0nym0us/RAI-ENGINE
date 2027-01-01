use egui::{RichText, Stroke};
use egui_phosphor::regular as icons;
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::cli::Locale;
use crate::editor::entity_properties::EntityPropertiesState;
use crate::editor::theme;
use crate::editor::ui::entity_delete::{
    DeleteTarget, delete_button, emitter_dialog, group_dialog, single_dialog,
};

use super::common::*;
use super::model_picker::model_actions;
use super::nested::redirect_visual_script;
use super::tab_views::tabs;

/// Dibuja la ventana completa.
pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    {
        let mut props = std::mem::take(&mut app.entity_properties);
        props.refresh(app);
        app.entity_properties = props;
    }

    let locale = app.cli.locale;
    let mut commands: Vec<Value> = Vec::new();
    let mut export_fused: Option<Vec<u64>> = None;
    // La modal debe usar la biblioteca viva del motor (`models_list` /
    // `model_asset_loaded`), no el snapshot del manifest: `project_state.models`
    // nunca se actualiza tras importar un modelo y guarda `category: object`.
    // Se clona antes de tomar `&mut app.entity_properties` más abajo.
    let models = app.assets.models.clone();
    let active_scene_id = app.scenes.active_scene_id;
    let tooltip_modal_open = app.left_sidebar.tooltip_modal_open;

    let frame = egui::Frame::new()
        .fill(theme::PANEL_BG)
        .inner_margin(egui::Margin::same(12));
    let mut measured_content_height = 0.0;
    egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        let scroll = egui::ScrollArea::vertical()
            .id_salt("entity_properties_scroll")
            .show(ui, |ui| {
                app.entity_properties.user_textures =
                    crate::editor::user_textures::list(&app.project_state);
                let state = &mut app.entity_properties;
                if state.multi_ids.len() > 1 {
                    multi_selection(ui, state, locale, &mut commands, &mut export_fused);
                } else if state.entity.is_some() || state.particle_draft.is_some() {
                    toolbar(ui, state, locale, &mut commands);
                    ui.add_space(6.0);
                    model_actions(ui, state, &models, active_scene_id, locale);
                    ui.add_space(8.0);
                    tabs(
                        ui,
                        state,
                        locale,
                        &mut commands,
                        &models,
                        &app.project_state.interaction_tooltips,
                        &mut app.left_sidebar,
                        tooltip_modal_open,
                    );
                } else {
                    ui.label(
                        RichText::new(t(locale, "Click on an object to view it"))
                            .size(12.0)
                            .italics()
                            .color(theme::TEXT_MUTED),
                    );
                }
            });
        measured_content_height = scroll.content_size.y;
    });

    // Alto real del contenido (scroll) + márgenes del frame (12 px × 2): la
    // ventana nativa se reajusta a él en cada frame. No usar
    // `ui.min_rect()`: el ScrollArea ocupa el alto de la ventana y eso fijaba
    // el alto inicial aunque la vista activa fuera corta.
    app.entity_properties.content_height = measured_content_height + 24.0;

    redirect_visual_script(app);
    dispatch_commands(app, commands);
    if let Some(ids) = export_fused {
        crate::editor::glb_export::export_fused_selection(app, &ids, &[]);
    }
}

/// Refleja en el proyecto lo que el motor no guarda y le envía los comandos.
/// Lo usan el inspector y sus ventanas de diálogo.
pub(super) fn dispatch_commands(app: &mut EditorApp, commands: Vec<Value>) {
    // El checkbox de root motion vive en `entityMeta[id].animations[]`; el motor
    // recibe el comando, y el editor actualiza la fuente de verdad del proyecto.
    for command in &commands {
        if command.get("cmd").and_then(Value::as_str) != Some("set_animation_root_motion") {
            continue;
        }
        let Some(id) = command.get("id").and_then(Value::as_u64) else {
            continue;
        };
        let Some(animation_id) = command.get("animation_id").and_then(Value::as_str) else {
            continue;
        };
        let enabled = command
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if let Some(meta) = app.project_state.entity_meta.get_mut(&id.to_string())
            && let Some(animations) = meta.get_mut("animations").and_then(Value::as_array_mut)
            && let Some(anim) = animations
                .iter_mut()
                .find(|a| a.get("id").and_then(Value::as_str) == Some(animation_id))
        {
            anim["root_motion"] = json!(enabled);
        }
    }

    for command in &commands {
        if command.get("cmd").and_then(Value::as_str) != Some("set_entity_npc") {
            continue;
        }
        let Some(id) = command.get("id").and_then(Value::as_u64) else {
            continue;
        };
        let Some(is_npc) = command.get("is_npc").and_then(Value::as_bool) else {
            continue;
        };
        let is_player = app.entity_properties.is_player
            && app.entity_properties.entity().is_some_and(|e| e.id == id);
        let effective = if is_player { false } else { is_npc };
        let key = id.to_string();
        let meta = app
            .project_state
            .entity_meta
            .entry(key)
            .or_insert_with(|| serde_json::json!({}));
        if let Some(obj) = meta.as_object_mut() {
            obj.insert("isNpc".to_string(), serde_json::json!(effective));
        }
        if let Some(selected) = app.selected_entity.as_mut().filter(|e| e.id == id) {
            selected.is_npc = effective;
        }
    }

    for command in &commands {
        if command.get("cmd").and_then(Value::as_str) != Some("set_npc_ai") {
            continue;
        }
        let (Some(id), Some(config)) = (
            command.get("id").and_then(Value::as_u64),
            command.get("config"),
        ) else {
            continue;
        };
        let meta = app
            .project_state
            .entity_meta
            .entry(id.to_string())
            .or_insert_with(|| serde_json::json!({}));
        if let Some(obj) = meta.as_object_mut() {
            obj.insert("npc_ai".to_string(), config.clone());
        }
        if let Some(selected) = app.selected_entity.as_mut().filter(|e| e.id == id) {
            selected.npc_ai = Some(config.clone());
        }
    }

    for command in &commands {
        if command.get("cmd").and_then(Value::as_str) != Some("set_box_shape") {
            continue;
        }
        let Some(id) = command.get("id").and_then(Value::as_u64) else {
            continue;
        };
        let Some(mut shape) = command.get("shape").cloned() else {
            continue;
        };
        let key = id.to_string();
        let existing_edge_radii = app
            .project_state
            .entity_meta
            .get(&key)
            .and_then(|meta| meta.get("box_shape"))
            .and_then(|shape| shape.get("edge_radii"))
            .cloned();
        if shape.get("edge_radii").is_none()
            && let Some(edge_radii) = existing_edge_radii
            && let Some(object) = shape.as_object_mut()
        {
            object.insert("edge_radii".to_string(), edge_radii);
        }
        let meta = app
            .project_state
            .entity_meta
            .entry(key)
            .or_insert_with(|| serde_json::json!({}));
        if let Some(obj) = meta.as_object_mut() {
            obj.insert("box_shape".to_string(), shape.clone());
            obj.insert("path".to_string(), Value::String("[Box]".to_string()));
            obj.insert("kind".to_string(), Value::String("model".to_string()));
        }
        if let Some(selected) = app
            .selected_entity
            .as_mut()
            .filter(|entity| entity.id == id)
        {
            selected.box_shape = Some(shape);
        }
    }
    for command in &commands {
        if command.get("cmd").and_then(Value::as_str) != Some("set_edge_radius") {
            continue;
        }
        let Some(id) = command.get("id").and_then(Value::as_u64) else {
            continue;
        };
        let edges: Vec<String> = command
            .get("edges")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let radius = command.get("radius").and_then(Value::as_f64).unwrap_or(0.0) as f32;
        let key = id.to_string();
        let mut shape = app
            .project_state
            .entity_meta
            .get(&key)
            .and_then(|meta| meta.get("box_shape"))
            .cloned()
            .or_else(|| {
                app.selected_entity
                    .as_ref()
                    .filter(|entity| entity.id == id)
                    .and_then(|entity| entity.box_shape.clone())
            })
            .unwrap_or_else(|| json!({}));
        if !shape.is_object() {
            shape = json!({});
        }
        crate::editor::shape_edges::apply_radius_to_shape(&mut shape, &edges, radius);
        let meta = app
            .project_state
            .entity_meta
            .entry(key)
            .or_insert_with(|| serde_json::json!({}));
        if let Some(obj) = meta.as_object_mut() {
            obj.insert("box_shape".to_string(), shape.clone());
            obj.insert("path".to_string(), Value::String("[Box]".to_string()));
            obj.insert("kind".to_string(), Value::String("model".to_string()));
        }
        if let Some(selected) = app
            .selected_entity
            .as_mut()
            .filter(|entity| entity.id == id)
        {
            selected.box_shape = Some(shape);
        }
    }
    for command in &commands {
        if command.get("cmd").and_then(Value::as_str) != Some("remove_retarget_source") {
            continue;
        }
        let Some(target_id) = command.get("target_id").and_then(Value::as_u64) else {
            continue;
        };
        let clip_id = command
            .get("clip_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|clip| !clip.is_empty())
            .map(str::to_string);
        let pending = crate::editor::retarget::PendingRetargetRemoval { target_id, clip_id };
        app.pending_retarget_removals.retain(|existing| {
            !(existing.target_id == pending.target_id && existing.clip_id == pending.clip_id)
        });
        app.pending_retarget_removals.push(pending);
    }

    for command in commands {
        app.send_engine(command);
    }

    // Tras «Aplicar» en la pestaña de partículas, la fila del sidebar (fuente de
    // los snapshots y del próximo click derecho) refleja los valores editados.
    if app.entity_properties.particle_applied {
        app.entity_properties.particle_applied = false;
        if let Some(draft) = app.entity_properties.particle_draft.clone()
            && let Some(row) = app
                .right_sidebar
                .particles
                .emitters
                .iter_mut()
                .find(|row| row.id == draft.id)
        {
            *row = draft;
        }
    }
}

pub(super) fn multi_selection(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    locale: Locale,
    commands: &mut Vec<Value>,
    export_fused: &mut Option<Vec<u64>>,
) {
    let count = state.multi_ids.len();
    ui.label(body(
        &format!("{} {}", count, t(locale, "entities selected")),
        12.0,
    ));
    ui.add_space(10.0);
    ui.separator();
    ui.add_space(8.0);

    if state.is_3d {
        let label = t(locale, "Fuse entities");
        if outline_button(
            ui,
            icons::LINK,
            &label,
            theme::INFO,
            true,
            Some(ui.available_width()),
        ) {
            commands.push(json!({ "cmd": "fuse_entities", "ids": state.multi_ids }));
        }
        ui.add_space(6.0);
        let fused_label = t(locale, "Export fused as .glb");
        if outline_button(
            ui,
            icons::DOWNLOAD_SIMPLE,
            &fused_label,
            theme::SUCCESS,
            true,
            Some(ui.available_width()),
        ) {
            *export_fused = Some(state.multi_ids.clone());
        }
        ui.add_space(4.0);
        ui.label(muted(
            &t(
                locale,
                "Fuses a temporary copy for the export only; the scene is not modified",
            ),
            12.0,
        ));
    }
    ui.add_space(6.0);
    let label = format!("{} ({})", t(locale, "Delete"), count);
    if outline_button(
        ui,
        icons::TRASH,
        &label,
        theme::DANGER,
        true,
        Some(ui.available_width()),
    ) {
        let targets: Vec<DeleteTarget> = state
            .multi_ids
            .iter()
            .map(|&id| DeleteTarget {
                id,
                name: format!("#{id}"),
                blocked: None,
            })
            .collect();
        state.confirm = Some(group_dialog(locale, &targets));
    }
}

pub(super) fn toolbar(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    locale: Locale,
    commands: &mut Vec<Value>,
) {
    let id = state
        .entity
        .as_ref()
        .map(|e| e.id)
        .or_else(|| state.particle_draft.as_ref().map(|d| d.id))
        .unwrap_or(0);
    // Emitters have no entity behind them: no name, and their own delete.
    let emitter = match (&state.entity, &state.particle_draft) {
        (None, Some(draft)) => Some(draft.material),
        _ => None,
    };
    let editing = state.editing_name && emitter.is_none();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        let name_width = (ui.available_width() - 112.0).max(60.0);
        let mut name = state.name_draft.clone();
        // El frame por defecto del TextEdit usa `PANEL_BG`, el mismo color que
        // el fondo de la modal, así que el campo casi no se ve. Le damos un
        // fondo y un borde propios (también cuando está deshabilitado, que es cuando
        // se muestra el nombre en modo lectura).
        let name_frame = egui::Frame::new()
            .fill(theme::INPUT_BG)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(6, 3));
        let name_resp = ui.add_enabled(
            editing,
            egui::TextEdit::singleline(&mut name)
                .frame(name_frame)
                .desired_width(name_width)
                .text_color(theme::TEXT),
        );
        state.name_draft = name;
        if editing && name_resp.lost_focus() {
            state.editing_name = false;
        }

        if editing {
            let trimmed = state.name_draft.trim().to_string();
            let can_save = !trimmed.is_empty();
            if icon_button(
                ui,
                icons::CHECK_SQUARE,
                theme::INFO,
                &t(locale, "Save changes"),
                can_save,
            ) {
                let old = state
                    .entity
                    .as_ref()
                    .map(|e| e.name.clone())
                    .unwrap_or_default();
                if trimmed != old {
                    commands.push(json!({ "cmd": "set_entity_name", "id": id, "name": trimmed }));
                }
                state.editing_name = false;
            }
        } else if icon_button(
            ui,
            icons::PENCIL,
            theme::WARNING,
            &t(locale, "Edit"),
            emitter.is_none(),
        ) {
            state.editing_name = true;
        }

        let copied = state
            .copied_until
            .is_some_and(|until| until > std::time::Instant::now());
        let copy_tip = if copied {
            t(locale, "Entity ID copied")
        } else {
            t(locale, "Copy entity ID")
        };
        if icon_button(
            ui,
            if copied { icons::CHECK } else { icons::COPY },
            if copied {
                theme::SUCCESS
            } else {
                theme::OUTLINE_SECONDARY
            },
            &copy_tip,
            true,
        ) {
            ui.ctx().copy_text(id.to_string());
            state.copied_until =
                Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
        }

        let (delete_enabled, delete_tip) = delete_button(state.is_player, state.is_editor_camera);
        if icon_button(
            ui,
            icons::TRASH,
            theme::DANGER,
            &t(locale, delete_tip),
            delete_enabled,
        ) {
            state.confirm = Some(match emitter {
                Some(material) => emitter_dialog(locale, id, material),
                None => single_dialog(locale, id, state.is_sun),
            });
        }
    });
}
