use egui::{RichText, Stroke};
use egui_phosphor::regular as icons;
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::cli::Locale;
use crate::editor::entity_properties::{ConfirmAction, EntityPropertiesState, NativeNested};
use crate::editor::theme;

use super::super::widgets;
use super::common::*;
use super::nested::open_nested;

pub(super) fn scripting_tab(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    locale: Locale,
    commands: &mut Vec<Value>,
) {
    let id = state.entity.as_ref().map(|e| e.id).unwrap_or(0);
    ui.add_space(4.0);
    let label = format!("{} {}", icons::NETWORK, t(locale, "Entity logic (nodes)"));
    if outline_button(
        ui,
        "",
        &label,
        theme::INFO,
        true,
        Some(ui.available_width()),
    ) {
        open_nested("visualScripting", state, commands);
    }
    ui.add_space(6.0);
    let label = format!("{} {}", icons::FILE_CODE, t(locale, "New script (Rhai)"));
    if outline_button(
        ui,
        "",
        &label,
        theme::WARNING,
        true,
        Some(ui.available_width()),
    ) {
        open_nested("scriptEditor", state, commands);
    }
    ui.add_space(8.0);

    if state.scripts.is_empty() {
        ui.label(muted(&t(locale, "No scripts attached."), 12.0));
        return;
    }
    for script in state.scripts.clone() {
        let frame = egui::Frame::new()
            .fill(theme::ACCORDION_BG)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(egui::CornerRadius::same(5))
            .inner_margin(egui::Margin::same(6));
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(icons::FILE_CODE)
                        .size(14.0)
                        .color(theme::WARNING),
                );
                let name = ui
                    .label(body(&script.name, 12.0))
                    .on_hover_text(&script.source);
                let _ = name;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(
                        ui,
                        icons::TRASH,
                        theme::DANGER,
                        &t(locale, "Remove script"),
                        true,
                    ) {
                        state.confirm = Some(crate::editor::entity_properties::ConfirmDialog {
                            title: t(locale, "Confirm action"),
                            message: format!(
                                "{} {}?",
                                t(locale, "Delete script confirm"),
                                script.name
                            ),
                            confirm_label: t(locale, "Yes, delete"),
                            action: ConfirmAction::DeleteScript(script.name.clone()),
                        });
                    }
                    if icon_button(
                        ui,
                        icons::PENCIL,
                        theme::INFO,
                        &t(locale, "Edit script"),
                        true,
                    ) {
                        state.nested = Some(NativeNested::ScriptEditor {
                            name: script.name.clone(),
                            source: script.source.clone(),
                        });
                    }
                });
            });
        });
        ui.add_space(4.0);
    }
    let _ = id;
}

pub(super) fn bones_tab(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    locale: Locale,
    commands: &mut Vec<Value>,
) {
    let id = state.entity.as_ref().map(|e| e.id).unwrap_or(0);
    ui.add_space(4.0);
    if outline_button(
        ui,
        icons::CROSSHAIR,
        &t(locale, "Select bone"),
        theme::INFO,
        true,
        Some(ui.available_width()),
    ) {
        commands
            .push(json!({ "cmd": "set_bone_physics_pick_mode", "entity_id": id, "active": true }));
    }
    ui.add_space(6.0);
    ui.label(muted(
        &t(
            locale,
            "Click a bone in the viewport to assign bone physics.",
        ),
        12.0,
    ));
}

pub(super) fn tooltip_def_id(definition: &Value) -> Option<&str> {
    definition.get("id").and_then(Value::as_str)
}

/// Propietario grabado en la definición (`owner_entity_id`); `None` = legado
/// (sin propietario: definiciones demo o anteriores a este modelo).
pub(super) fn tooltip_owner_id(definition: &Value) -> Option<u64> {
    definition.get("owner_entity_id").and_then(Value::as_u64)
}

/// Definiciones que ESTA entidad lista como suyas: las de su propiedad más
/// la asignada legada sin propietario (adoptarla la pasa a su propiedad). El
/// runtime del motor solo admite un tooltip activo por entidad (el de su
/// `tooltip_id`), así que la «lista» vive en el editor y el check marca cuál.
pub(super) fn own_tooltip_ids(
    tooltips: &[Value],
    entity_id: u64,
    assigned: Option<&str>,
) -> Vec<String> {
    tooltips
        .iter()
        .filter_map(|definition| {
            let id = tooltip_def_id(definition)?;
            let owner = tooltip_owner_id(definition);
            (owner == Some(entity_id) || (owner.is_none() && assigned == Some(id)))
                .then(|| id.to_string())
        })
        .collect()
}

/// La gestión (botón crear + lista) solo existe con la entidad interactuable.
pub(super) fn tooltip_management_visible(enabled: bool) -> bool {
    enabled
}

/// Asignación tras alternar el check de una fila: marcada = esa es la activa;
/// desmarcada = la entidad queda interactuable sin tooltip asignado.
pub(super) fn assignment_after_check(checked: bool, id: &str) -> Option<String> {
    checked.then(|| id.to_string())
}

/// La asignación vigente apunta fuera de la lista propia (borrada o de otro
/// propietario): hay que limpiarla con su commit, sin ids colgantes.
pub(super) fn assignment_is_stale(assigned: Option<&str>, own_ids: &[String]) -> bool {
    assigned.is_some_and(|id| !own_ids.iter().any(|own| own == id))
}

pub(super) fn tooltip_exists(tooltips: &[Value], id: &str) -> bool {
    tooltips.iter().any(|def| tooltip_def_id(def) == Some(id))
}

pub(super) fn tooltips_tab(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    locale: Locale,
    commands: &mut Vec<Value>,
    tooltips: &[Value],
    sidebar: &mut crate::editor::ui::sidebar_left::SidebarLeftState,
    tooltip_modal_open: bool,
) {
    let id = state.entity.as_ref().map(|e| e.id).unwrap_or(0);

    // Alta recién guardada en la ventana nativa coexistente: al aparecer la
    // definición queda asignada a esta entidad (y activada) con su commit.
    // Si la ventana se cerró sin guardar, el pendiente se descarta.
    if let Some(pending) = state.tooltip_create_pending.clone() {
        if tooltip_exists(tooltips, &pending) {
            state.tooltip_create_pending = None;
            state.interaction_enabled_draft = true;
            state.interaction_tooltip_id_draft = Some(pending);
            commit_interaction(state, id, commands);
        } else if !tooltip_modal_open {
            state.tooltip_create_pending = None;
        }
    }

    // Asignación fuera de la lista propia (definición borrada o adoptada por
    // otra entidad): se limpia con su commit, sin dejar ids colgantes.
    let own_ids = own_tooltip_ids(tooltips, id, state.interaction_tooltip_id_draft.as_deref());
    if assignment_is_stale(state.interaction_tooltip_id_draft.as_deref(), &own_ids) {
        state.interaction_tooltip_id_draft = None;
        commit_interaction(state, id, commands);
    }

    let mut enabled = state.interaction_enabled_draft;
    if widgets::check_value(ui, &mut enabled, t(locale, "Interactable"), "").changed() {
        state.interaction_enabled_draft = enabled;
        commit_interaction(state, id, commands);
    }
    // Sin interactuable no hay gestión: ni botón ni lista.
    if !tooltip_management_visible(enabled) {
        return;
    }
    ui.add_space(8.0);

    // Alta de un tooltip propio: abre la ventana nativa coexistente del
    // editor (slot propio del host); esta ventana no se cierra ni se recrea.
    if outline_button(
        ui,
        icons::PLUS,
        &t(locale, "Create tooltip"),
        theme::SUCCESS,
        true,
        Some(ui.available_width()),
    ) {
        use crate::editor::ui::sidebar_left::TooltipDraft;
        // Mismo esquema de id que el guardado de la definición sin id: se
        // fija aquí para activar la nueva al volver del overlay.
        let new_id = format!(
            "tt_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or_default()
        );
        sidebar.tooltip_draft = TooltipDraft {
            id: new_id.clone(),
            owner_entity_id: Some(id),
            ..Default::default()
        };
        sidebar.tooltip_modal_open = true;
        state.tooltip_create_pending = Some(new_id);
    }
    // Sus tooltips (propios + asignada legada): fila del antiguo accordion
    // con check de activar (la única marcada es la activa), lápiz y papelera.
    // Recalcular tras el check: su asignación puede haber cambiado la lista.
    let own_ids = own_tooltip_ids(tooltips, id, state.interaction_tooltip_id_draft.as_deref());
    for tid in own_ids {
        let Some(definition) = tooltips
            .iter()
            .find(|tooltip| tooltip_def_id(tooltip) == Some(tid.as_str()))
        else {
            continue;
        };
        let name = definition
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Tooltip")
            .to_string();
        ui.add_space(6.0);
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(8, 6))
            .corner_radius(4)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let name_width = (ui.available_width() - 72.0).max(0.0);
                    ui.add_sized(
                        [name_width, 18.0],
                        egui::Label::new(body(&name, 12.0)).truncate(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if widgets::icon_action(
                            ui,
                            icons::TRASH,
                            18.0,
                            theme::DANGER,
                            &t(locale, "Delete tooltip"),
                        ) {
                            state.tooltip_delete_pending = Some(tid.clone());
                        }
                        if widgets::icon_action(
                            ui,
                            icons::PENCIL,
                            18.0,
                            theme::INFO,
                            &t(locale, "Edit tooltip"),
                        ) {
                            use crate::editor::ui::sidebar_left::TooltipDraft;
                            let mut draft = TooltipDraft::from_value(definition);
                            // Editar desde aquí adopta la definición (si era
                            // legada sin propietario, pasa a ser de esta entidad).
                            draft.owner_entity_id = Some(id);
                            sidebar.tooltip_draft = draft;
                            sidebar.tooltip_modal_open = true;
                        }
                        let mut active =
                            state.interaction_tooltip_id_draft.as_deref() == Some(tid.as_str());
                        if widgets::check_value(ui, &mut active, "", "").changed() {
                            state.interaction_tooltip_id_draft =
                                assignment_after_check(active, &tid);
                            commit_interaction(state, id, commands);
                        }
                    });
                });
            });
    }
}

/// Ancho del overlay de confirmación de borrado de tooltip.
pub(super) const TOOLTIP_DELETE_WIDTH: f32 = 360.0;

/// Confirmación de borrado de un tooltip propio, en overlay (patrón local de
/// confirmación de la ventana). Al confirmar sale del registro + sync, y si
/// era el activo de esta entidad su asignación se limpia con su commit.
pub(super) fn tooltip_delete_overlay(
    ctx: &egui::Context,
    app: &mut EditorApp,
    commands: &mut Vec<Value>,
) {
    let Some(definition_id) = app.entity_properties.tooltip_delete_pending.clone() else {
        return;
    };
    let locale = app.cli.locale;
    let entity_id = app
        .entity_properties
        .entity
        .as_ref()
        .map(|entity| entity.id)
        .unwrap_or(0);
    let name = app
        .project_state
        .interaction_tooltips
        .iter()
        .find(|tooltip| tooltip_def_id(tooltip) == Some(definition_id.as_str()))
        .and_then(|tooltip| tooltip.get("name").and_then(Value::as_str))
        .unwrap_or("Tooltip")
        .to_string();
    let mut confirm = false;
    let mut cancel = false;
    let modal = egui::Modal::new(egui::Id::new("entity_props_tooltip_delete"))
        .frame(
            egui::Frame::popup(&ctx.style_of(egui::Theme::Dark))
                .fill(theme::PANEL_BG)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.set_width(TOOLTIP_DELETE_WIDTH);
            ui.horizontal_wrapped(|ui| {
                ui.label(body(
                    &t(locale, "Are you sure you want to delete the tooltip"),
                    13.0,
                ));
                ui.label(RichText::new(&name).size(13.0).strong().color(theme::TEXT));
            });
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::modal_button(
                        ui,
                        icons::TRASH,
                        &t(locale, "Delete"),
                        widgets::ModalButtonStyle::Danger,
                        110.0,
                        true,
                    ) {
                        confirm = true;
                    }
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

    if modal.should_close() || cancel {
        app.entity_properties.tooltip_delete_pending = None;
        return;
    }
    if confirm {
        app.project_state
            .interaction_tooltips
            .retain(|item| tooltip_def_id(item) != Some(definition_id.as_str()));
        app.send_engine(crate::editor::ui::sidebar_left::sync_command(app));
        app.entity_properties.tooltip_delete_pending = None;
        app.push_log("[Tooltip] Eliminado", false);
        if app
            .entity_properties
            .interaction_tooltip_id_draft
            .as_deref()
            == Some(definition_id.as_str())
        {
            app.entity_properties.interaction_tooltip_id_draft = None;
            commit_interaction(&app.entity_properties, entity_id, commands);
        }
    }
}

pub(super) fn commit_interaction(
    state: &EntityPropertiesState,
    id: u64,
    commands: &mut Vec<Value>,
) {
    commands.push(json!({
        "cmd": "set_interactable",
        "id": id,
        "enabled": state.interaction_enabled_draft,
        "tooltip_id": state.interaction_tooltip_id_draft,
    }));
}
