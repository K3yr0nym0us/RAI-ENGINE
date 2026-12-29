//! The one native confirmation window: every [`ConfirmSource`] is a title, a few
//! lines of text and its buttons.

use egui_phosphor::regular as icons;
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::hud_editor::HudNested;
use crate::editor::i18n::tr;
use crate::editor::modal_window::ConfirmSource;
use crate::editor::ui::components::{self as ui_kit, ModalButtonStyle};
use crate::editor::ui::sidebar_left::{GlobalizeModelDraft, SceneSwitchDraft};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Choice {
    Accept,
    /// Second action of a three-way question.
    Alternative,
    Cancel,
}

pub(super) enum Line {
    Body(String),
    /// Name of the thing the question is about.
    Subject(String),
    Note(String),
}

pub(super) struct Button {
    pub(super) choice: Choice,
    pub(super) icon: &'static str,
    pub(super) label: String,
    pub(super) style: ModalButtonStyle,
    pub(super) enabled: bool,
}

/// Buttons go in primary-first order: in a row the first one lands rightmost.
pub(super) struct Content {
    pub(super) title: String,
    pub(super) lines: Vec<Line>,
    pub(super) buttons: Vec<Button>,
}

fn button(
    choice: Choice,
    icon: &'static str,
    label: impl Into<String>,
    style: ModalButtonStyle,
) -> Button {
    Button {
        choice,
        icon,
        label: label.into(),
        style,
        enabled: true,
    }
}

pub(super) fn pending(app: &EditorApp) -> Option<ConfirmSource> {
    let sidebar = &app.left_sidebar;
    let inspector = &app.entity_properties;
    let hud_open = app.hud_editor.open || app.hud_editor.mini_element.is_some();
    if app.vulkan_restart_notice {
        Some(ConfirmSource::VulkanRestart)
    } else if app.script_guard.pending.is_some() {
        Some(ConfirmSource::CloseScript)
    } else if app.scenes.switch_blocked_notice {
        Some(ConfirmSource::SwitchBlocked)
    } else if sidebar.pending_scene_switch.is_some() {
        Some(ConfirmSource::SwitchScene)
    } else if sidebar.pending_clear_scene {
        Some(ConfirmSource::ClearScene)
    } else if app.play_reset_confirm {
        Some(ConfirmSource::PlayReset)
    } else if sidebar.globalize_model.is_some() {
        Some(ConfirmSource::GlobalizeModel)
    } else if sidebar.ui_scope.is_some() {
        Some(ConfirmSource::UiScope)
    } else if app.viewport_menu.confirm().is_some() {
        Some(ConfirmSource::ViewportDelete)
    } else if inspector.open && inspector.confirm.is_some() {
        Some(ConfirmSource::EntityAction)
    } else if inspector.open && inspector.tooltip_delete_pending.is_some() {
        Some(ConfirmSource::TooltipDelete)
    } else if app.worldgen.open && app.worldgen.biome_texture_choice.is_some() {
        Some(ConfirmSource::BiomeTexture)
    } else if app.worldgen.open && app.worldgen.scatter_remove_confirm.is_some() {
        Some(ConfirmSource::ScatterModel)
    } else if hud_open && matches!(app.hud_editor.nested, Some(HudNested::ConfirmDelete(..))) {
        Some(ConfirmSource::HudElement)
    } else if sidebar.quick_build_open
        && sidebar
            .blueprint_script
            .as_ref()
            .is_some_and(|draft| draft.confirm_delete)
    {
        Some(ConfirmSource::BlueprintScript)
    } else if sidebar.pending_remove_item.is_some() {
        Some(ConfirmSource::RemoveItem)
    } else if sidebar.quick_build_open && sidebar.quick_build_delete.is_some() {
        Some(ConfirmSource::Blueprint)
    } else {
        None
    }
}

/// `None` once the state that asked for the dialog is gone.
pub(super) fn content(app: &EditorApp, source: ConfirmSource) -> Option<Content> {
    let locale = app.cli.locale;
    let t = |text: &'static str| tr(locale, text).to_string();
    let cancel = || {
        button(
            Choice::Cancel,
            icons::X,
            t("Cancel"),
            ModalButtonStyle::Secondary,
        )
    };
    let accept = |icon, label: &'static str, style| button(Choice::Accept, icon, t(label), style);
    let content = |title: String, lines, buttons| Content {
        title,
        lines,
        buttons,
    };
    Some(match source {
        ConfirmSource::CloseScript => {
            app.script_guard.pending?;
            content(
                t("Unsaved script"),
                vec![Line::Body(t(
                    "Save the changes to this script before closing?",
                ))],
                vec![
                    accept(icons::FLOPPY_DISK, "Save script", ModalButtonStyle::Primary),
                    button(
                        Choice::Alternative,
                        icons::TRASH,
                        t("Don't save"),
                        ModalButtonStyle::Danger,
                    ),
                    cancel(),
                ],
            )
        }
        ConfirmSource::VulkanRestart => content(
            t("Restart required"),
            vec![
                Line::Body(t(
                    "This change will only take effect after restarting the engine.",
                )),
                Line::Note(t(
                    "Vulkan picks the validation layer when it creates the VkInstance: changing it live would require recreating the graphics device and swapchain. The setting is saved and applied on the next start.",
                )),
            ],
            vec![accept(icons::CHECK, "Got it", ModalButtonStyle::Primary)],
        ),
        ConfirmSource::SwitchBlocked => {
            let mut lines = vec![Line::Body(t(
                "You have unsaved changes. Save the project before switching scenes.",
            ))];
            // A disabled button without a reason reads as a broken dialog.
            if app.preview_playing {
                lines.push(Line::Note(t("Stop play mode to save the project.")));
            } else if app.saving {
                lines.push(Line::Note(t("A save is already in progress.")));
            } else if !app.can_save() {
                lines.push(Line::Note(t(
                    "The engine is not ready, so the project cannot be saved.",
                )));
            }
            let mut save = accept(
                icons::FLOPPY_DISK,
                "Save project",
                ModalButtonStyle::Primary,
            );
            save.enabled = app.can_save();
            let mut buttons = vec![save];
            if app.scenes.switch_blocked_target.is_some() {
                lines.push(Line::Note(t(
                    "Don't save switches scenes and discards the changes of the current one.",
                )));
                let mut discard = button(
                    Choice::Alternative,
                    icons::ARROW_RIGHT,
                    t("Don't save"),
                    ModalButtonStyle::Danger,
                );
                discard.enabled = !app.preview_playing && !app.saving;
                buttons.push(discard);
            }
            buttons.push(cancel());
            content(t("Cannot switch scene"), lines, buttons)
        }
        ConfirmSource::SwitchScene => {
            let draft = app.left_sidebar.pending_scene_switch.as_ref()?;
            content(
                t("Switch scene"),
                vec![
                    Line::Body(t(
                        "The current scene state is kept and the target scene is loaded.",
                    )),
                    Line::Subject(draft.name.clone()),
                ],
                vec![
                    accept(icons::ARROW_RIGHT, "Switch", ModalButtonStyle::Primary),
                    cancel(),
                ],
            )
        }
        ConfirmSource::PlayReset => content(
            t("Reset scene"),
            vec![
                Line::Body(t(
                    "The player, the world and removed objects go back to how they were before playing.",
                )),
                Line::Note(t(
                    "Changes made in the editor since then are discarded too, and the undo history is cleared.",
                )),
            ],
            vec![
                accept(
                    icons::ARROW_COUNTER_CLOCKWISE,
                    "Reset scene",
                    ModalButtonStyle::Danger,
                ),
                cancel(),
            ],
        ),
        ConfirmSource::ClearScene => content(
            t("Clear scene"),
            vec![
                Line::Body(t(
                    "All DEMO elements in the scene will be removed (walls, cubes, physics ball, probes, the material tests, the particle row with its labels, the interaction row with its tooltips and the weapon table with its items). The ground, sun, player and cameras are kept.",
                )),
                Line::Note(t("Undo with Ctrl+Z restores the entities one by one.")),
            ],
            vec![
                accept(icons::TRASH, "Clear", ModalButtonStyle::Danger),
                cancel(),
            ],
        ),
        ConfirmSource::GlobalizeModel => {
            let draft = app.left_sidebar.globalize_model.as_ref()?;
            content(
                t("Globalize model"),
                vec![
                    Line::Body(t(
                        "The model moves to the global library: it will no longer belong to this scene and will appear in the matching category in every scene.",
                    )),
                    Line::Subject(draft.name.clone()),
                ],
                vec![
                    accept(icons::GLOBE, "Globalize", ModalButtonStyle::Primary),
                    cancel(),
                ],
            )
        }
        ConfirmSource::UiScope => {
            let draft = app.left_sidebar.ui_scope.as_ref()?;
            let (title, body, icon, label) = if draft.global {
                (
                    "Globalize",
                    "It will no longer belong to this scene: it is stored once in the project, appears in every scene and changes everywhere when edited.",
                    icons::GLOBE,
                    "Globalize",
                )
            } else {
                (
                    "Make local",
                    "It will stay only in this scene and disappear from the others, together with anything those scenes added to it.",
                    icons::GLOBE_X,
                    "Make local",
                )
            };
            content(
                t(title),
                vec![Line::Body(t(body)), Line::Subject(draft.name.clone())],
                vec![accept(icon, label, ModalButtonStyle::Primary), cancel()],
            )
        }
        ConfirmSource::ViewportDelete => entity_content(app.viewport_menu.confirm()?, cancel()),
        ConfirmSource::EntityAction => {
            entity_content(app.entity_properties.confirm.as_ref()?, cancel())
        }
        ConfirmSource::TooltipDelete => {
            let id = app.entity_properties.tooltip_delete_pending.as_deref()?;
            content(
                t("Confirm deletion"),
                vec![
                    Line::Body(t("Are you sure you want to delete the tooltip")),
                    Line::Subject(crate::editor::ui::entity_properties_modal::tooltip_name(
                        app, id,
                    )),
                ],
                vec![
                    accept(icons::TRASH, "Delete", ModalButtonStyle::Danger),
                    cancel(),
                ],
            )
        }
        ConfirmSource::BiomeTexture => {
            let index = app.worldgen.biome_texture_choice?;
            content(
                t("Change texture"),
                vec![
                    Line::Body(t("Choose another image or go back to the library texture.")),
                    Line::Subject(
                        crate::editor::ui::worldgen_modal::biome_texture_name_for_host(
                            index, locale,
                        ),
                    ),
                ],
                vec![
                    accept(icons::IMAGE, "Choose image", ModalButtonStyle::Primary),
                    button(
                        Choice::Alternative,
                        icons::ARROW_COUNTER_CLOCKWISE,
                        t("Use default texture"),
                        ModalButtonStyle::Secondary,
                    ),
                    cancel(),
                ],
            )
        }
        ConfirmSource::ScatterModel => {
            let (biome, index) = app.worldgen.scatter_remove_confirm?;
            let entry = app
                .worldgen
                .panel
                .biome_scatter_entries
                .get(biome)?
                .get(index)?;
            let name = crate::editor::worldgen::worldgen_env_model(&entry.model_id)
                .map_or_else(|| entry.model_id.clone(), |model| t(model.name));
            content(
                t("Remove model"),
                vec![
                    Line::Body(t("Remove this model from the biome?")),
                    Line::Subject(name),
                ],
                vec![
                    accept(icons::TRASH, "Remove", ModalButtonStyle::Danger),
                    cancel(),
                ],
            )
        }
        ConfirmSource::HudElement => {
            let Some(HudNested::ConfirmDelete(_, _, label)) = &app.hud_editor.nested else {
                return None;
            };
            content(
                format!("{}: {label}", t("Confirm deletion")),
                vec![Line::Body(t("Delete this element?"))],
                vec![
                    accept(icons::TRASH, "Delete", ModalButtonStyle::Danger),
                    cancel(),
                ],
            )
        }
        ConfirmSource::BlueprintScript => {
            let draft = app.left_sidebar.blueprint_script.as_ref()?;
            content(
                t("Confirm deletion"),
                vec![
                    Line::Body(t("Delete script confirm")),
                    Line::Subject(if draft.name.is_empty() {
                        draft.stored_id.clone()
                    } else {
                        draft.name.clone()
                    }),
                ],
                vec![
                    accept(icons::TRASH, "Delete", ModalButtonStyle::Danger),
                    cancel(),
                ],
            )
        }
        ConfirmSource::RemoveItem => {
            let (_, name) = app.left_sidebar.pending_remove_item.as_ref()?;
            content(
                t("Delete item"),
                vec![
                    Line::Body(t("Remove this item from the project?")),
                    Line::Subject(name.clone()),
                ],
                vec![
                    accept(icons::TRASH, "Delete", ModalButtonStyle::Danger),
                    cancel(),
                ],
            )
        }
        ConfirmSource::Blueprint => {
            let draft = app.left_sidebar.quick_build_delete.as_ref()?;
            let name = draft
                .blueprint
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string();
            let count = draft.linked_count;
            let mut lines = vec![
                Line::Body(t("This action will delete the blueprint")),
                Line::Subject(name),
            ];
            let buttons = if count > 0 {
                lines.push(Line::Body(format!(
                    "{} {count} {}",
                    t("There are"),
                    t("entities based on this blueprint. What do you want to do with them?"),
                )));
                vec![
                    button(
                        Choice::Accept,
                        icons::TRASH,
                        format!("{} ({count})", t("Delete all entities")),
                        ModalButtonStyle::Danger,
                    ),
                    button(
                        Choice::Alternative,
                        icons::ARROW_RIGHT,
                        t("Convert to standalone entities"),
                        ModalButtonStyle::Primary,
                    ),
                    cancel(),
                ]
            } else {
                lines.push(Line::Note(t("Cannot be undone.")));
                vec![
                    accept(icons::TRASH, "Delete", ModalButtonStyle::Danger),
                    cancel(),
                ]
            };
            content(t("Delete blueprint"), lines, buttons)
        }
    })
}

/// Entity, animation, script or retarget removal. An empty label means nothing
/// can be removed (only protected entities).
fn entity_content(
    dialog: &crate::editor::entity_properties::ConfirmDialog,
    cancel: Button,
) -> Content {
    let mut buttons = Vec::new();
    if !dialog.confirm_label.is_empty() {
        buttons.push(button(
            Choice::Accept,
            icons::TRASH,
            dialog.confirm_label.clone(),
            ModalButtonStyle::Danger,
        ));
    }
    buttons.push(cancel);
    Content {
        title: dialog.title.clone(),
        lines: vec![Line::Body(dialog.message.clone())],
        buttons,
    }
}

/// Draws the question and returns the clicked button, if any.
pub(super) fn show(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    source: ConfirmSource,
) -> Option<Choice> {
    let content = content(app, source)?;
    let mut choice = None;
    ui_kit::modal_panel(ui, |ui| {
        ui_kit::modal_title(ui, &content.title);
        ui.add_space(8.0);
        for line in &content.lines {
            match line {
                Line::Body(text) => ui_kit::body_text(ui, text),
                Line::Subject(text) => ui_kit::caption(ui, text),
                Line::Note(text) => ui_kit::note(ui, text),
            }
            ui.add_space(6.0);
        }
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(8.0);
        buttons_row(ui, &content.buttons, &mut choice);
    });
    choice
}

const MIN_BUTTON_WIDTH: f32 = 100.0;
const BUTTON_PADDING: f32 = 28.0;

/// One right-aligned row sized from the translated labels; stacked full width
/// when there are three choices or they do not fit.
fn buttons_row(ui: &mut egui::Ui, buttons: &[Button], choice: &mut Option<Choice>) {
    let widths: Vec<f32> = buttons
        .iter()
        .map(|button| {
            let text = format!("{}  {}", button.icon, button.label);
            let font = egui::FontId::proportional(13.0);
            let galley = ui
                .painter()
                .layout_no_wrap(text, font, egui::Color32::WHITE);
            (galley.size().x + BUTTON_PADDING)
                .ceil()
                .max(MIN_BUTTON_WIDTH)
        })
        .collect();
    let spacing = ui.spacing().item_spacing.x * buttons.len().saturating_sub(1) as f32;
    let stacked = buttons.len() > 2 || widths.iter().sum::<f32>() + spacing > ui.available_width();
    let mut draw = |ui: &mut egui::Ui, button: &Button, width: f32| {
        if ui_kit::modal_button(
            ui,
            button.icon,
            &button.label,
            button.style,
            width,
            button.enabled,
        ) {
            *choice = Some(button.choice);
        }
    };
    if stacked {
        let width = ui.available_width();
        for button in buttons {
            draw(ui, button, width);
        }
    } else {
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (button, width) in buttons.iter().zip(widths) {
                    draw(ui, button, width);
                }
            });
        });
    }
}

pub(super) fn apply(app: &mut EditorApp, source: ConfirmSource, choice: Choice) {
    let accepted = choice == Choice::Accept;
    match source {
        ConfirmSource::CloseScript => crate::editor::script_editors::answer_close(
            app,
            match choice {
                Choice::Accept => Some(true),
                Choice::Alternative => Some(false),
                Choice::Cancel => None,
            },
        ),
        ConfirmSource::VulkanRestart => app.vulkan_restart_notice = false,
        ConfirmSource::SwitchBlocked => {
            app.scenes.switch_blocked_notice = false;
            let target = app.scenes.switch_blocked_target.take();
            if accepted {
                app.begin_save(false);
            } else if choice == Choice::Alternative
                && let Some(id) = target
            {
                app.scenes.begin_switch(id);
                app.send_engine(json!({
                    "cmd": "switch_editor_scene",
                    "scene_id": id,
                    "discard_changes": true,
                }));
            }
        }
        ConfirmSource::SwitchScene => {
            if let Some(SceneSwitchDraft { id, name }) =
                app.left_sidebar.pending_scene_switch.take()
                && accepted
            {
                app.scenes.begin_switch(id);
                app.send_engine(json!({ "cmd": "switch_editor_scene", "scene_id": id }));
                app.push_log(format!("[Escenas] Cargando «{name}»…"), false);
            }
        }
        ConfirmSource::PlayReset => {
            app.play_reset_confirm = false;
            if accepted && app.play_reset_available && !app.preview_playing {
                // Reloads like a scene switch: controls wait for it.
                app.scenes.begin_switch(app.scenes.active_scene_id);
                app.send_engine(json!({ "cmd": "reset_played_scene" }));
            }
        }
        ConfirmSource::ClearScene => {
            app.left_sidebar.pending_clear_scene = false;
            if accepted {
                clear_scene(app);
            }
        }
        ConfirmSource::GlobalizeModel => {
            if let Some(GlobalizeModelDraft { model_id, name }) =
                app.left_sidebar.globalize_model.take()
                && accepted
            {
                app.send_engine(json!({ "cmd": "globalize_model", "model_id": model_id }));
                app.push_log(format!("[Recursos] Modelo globalizado: {name}"), false);
            }
        }
        ConfirmSource::UiScope => {
            if let Some(draft) = app.left_sidebar.ui_scope.take()
                && accepted
            {
                crate::editor::ui_scope::set_scope(app, &draft);
            }
        }
        ConfirmSource::ViewportDelete => {
            if let Some(dialog) = app.viewport_menu.take_confirm()
                && accepted
                && let Some(command) =
                    crate::editor::ui::entity_delete::delete_command(&dialog.action)
            {
                app.send_engine(command);
            }
        }
        ConfirmSource::EntityAction => {
            if let Some(dialog) = app.entity_properties.confirm.take()
                && accepted
            {
                crate::editor::ui::entity_properties_modal::run_confirm_action(app, &dialog.action);
            }
        }
        ConfirmSource::TooltipDelete => {
            if let Some(id) = app.entity_properties.tooltip_delete_pending.take()
                && accepted
            {
                crate::editor::ui::entity_properties_modal::delete_tooltip(app, &id);
            }
        }
        ConfirmSource::BiomeTexture => {
            if let Some(index) = app.worldgen.biome_texture_choice.take()
                && choice != Choice::Cancel
            {
                crate::editor::ui::worldgen_modal::apply_biome_texture_choice(
                    app,
                    index,
                    choice == Choice::Alternative,
                );
            }
        }
        ConfirmSource::ScatterModel => {
            if let Some((biome, index)) = app.worldgen.scatter_remove_confirm.take()
                && accepted
            {
                crate::editor::ui::worldgen_modal::remove_scatter_model(app, biome, index);
            }
        }
        ConfirmSource::HudElement => {
            if let Some(HudNested::ConfirmDelete(kind, id, _)) = app.hud_editor.nested.take()
                && accepted
            {
                crate::editor::ui::hud_editor_modal::delete_element(app, kind, id);
            }
        }
        ConfirmSource::BlueprintScript => {
            if let Some(draft) = app.left_sidebar.blueprint_script.as_mut() {
                draft.confirm_delete = false;
            }
            if accepted {
                crate::editor::ui::blueprint_scripts_modal::delete(app);
            }
        }
        ConfirmSource::RemoveItem => {
            if let Some((id, _)) = app.left_sidebar.pending_remove_item.take()
                && accepted
            {
                app.project_state.items.retain(|item| {
                    item.get("id").and_then(serde_json::Value::as_str) != Some(id.as_str())
                });
                app.sync_item_catalog();
            }
        }
        ConfirmSource::Blueprint => {
            if let Some(draft) = app.left_sidebar.quick_build_delete.take()
                && choice != Choice::Cancel
            {
                crate::editor::ui::quick_build_modal::delete_blueprint(app, &draft, accepted);
            }
        }
    }
}

/// Removes the DEMO elements of the scene and their tooltips.
fn clear_scene(app: &mut EditorApp) {
    use crate::editor::ui::sidebar_left::{DEMO_TOOLTIP_IDS, is_demo_tooltip, sync_command};

    app.right_sidebar.particles.remove_demo_showcase();
    // The engine removes the interaction demo row with `clear_scene_content`;
    // its tooltips live here.
    app.project_state
        .interaction_tooltips
        .retain(|tooltip| !is_demo_tooltip(tooltip));
    if DEMO_TOOLTIP_IDS.contains(&app.left_sidebar.tooltip_draft.id.as_str()) {
        app.left_sidebar.tooltip_draft = Default::default();
    }
    app.send_engine(sync_command(app));
    app.send_engine(json!({ "cmd": "clear_scene_content" }));
    app.push_log(
        "[Escenas] Limpiando elementos DEMO de la escena (incluida la fila de interacción)."
            .to_string(),
        false,
    );
}
