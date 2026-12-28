use egui::RichText;
use egui_phosphor::regular as icons;

use crate::editor::app::{EditorApp, EditorStatus};
use crate::editor::ui::widgets;

use super::actions::apply_action;
use super::camera::*;
use super::controls::*;
use super::git::git_body;
use super::helpers::{footer, section};
use super::interface::*;
use super::resources::*;
use super::scenes::*;
use super::state::Section;
use super::tools::*;

pub fn show(ui: &mut egui::Ui, app: &mut EditorApp) {
    let mut actions = Vec::new();
    let mut next_locale = None;
    {
        let EditorApp {
            cli,
            status,
            scenes,
            world,
            play_view,
            assets,
            project_state,
            selected_entity,
            ui_screens,
            quick_build_active,
            player_controls,
            player_max_life,
            footstep_settings,
            preview_playing,
            git,
            left_sidebar: state,
            saving,
            project_dir,
            ..
        } = app;
        let locale = cli.locale;
        let context = cli.context;
        let scenes: &crate::editor::scenes::SceneList = scenes;
        let camera = world.camera2d;
        let play_view = *play_view;
        let enabled = *status == EditorStatus::Ready;
        let assets: &crate::editor::assets::AssetLists = assets;
        let project_state: &crate::editor::project_state::ProjectState = project_state;
        let ui_screens: &crate::editor::ui_screens::UiScreenLists = ui_screens;
        let selected_entity = selected_entity.as_ref();
        let game_language = &project_state.i18n.default_language;
        let ui_scope = u32::try_from(scenes.active_scene_id)
            .ok()
            .filter(|id| *id != 0);
        let ui_scene = ui_scope.unwrap_or(1);
        let quick_build_active = quick_build_active.as_deref();
        let controls = player_controls.as_ref();
        let player_max_life = *player_max_life;
        let footstep_settings = &*footstep_settings;
        let preview_playing = *preview_playing;
        // Also collects finished work while the accordion is closed.
        git.sync(project_dir.as_deref());
        let saving = *saving;

        egui::Panel::bottom("editor_left_sidebar_footer")
            // Una sola fila de botón común (30 px) + márgenes verticales del frame (8+8).
            .exact_size(widgets::SMALL_ICON_BUTTON_SIZE + 16.0)
            .show_separator_line(true)
            .frame(
                egui::Frame::new()
                    .fill(crate::editor::theme::SIDEBAR_BG)
                    .inner_margin(egui::Margin::symmetric(4, 8)),
            )
            .show(ui, |ui| {
                ui.add_enabled_ui(enabled, |ui| {
                    next_locale = footer(ui, locale, &mut actions);
                });
            });

        {
            crate::editor_profile_scope!("ui/sidebar_left/sections");
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(4, 8))
                        .show(ui, |ui| {
                            ui.add_space(6.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(crate::editor::i18n::tr(
                                        locale,
                                        "PROJECT CONTENT",
                                    ))
                                    .size(14.0)
                                    .strong()
                                    .color(crate::editor::theme::TEXT_MUTED),
                                );
                            });
                            ui.add_space(6.0);

                            section(
                                ui,
                                state,
                                Section::Scenes,
                                icons::STACK,
                                crate::editor::i18n::tr(locale, "Scenes"),
                                enabled,
                                |ui, state| {
                                    scenes_body(ui, state, scenes, context, locale, &mut actions)
                                },
                            );
                            section(
                                ui,
                                state,
                                Section::Camera,
                                icons::VIDEO_CAMERA,
                                crate::editor::i18n::tr(locale, "Camera"),
                                enabled,
                                |ui, state| {
                                    camera_body(
                                        ui,
                                        state,
                                        context,
                                        camera,
                                        play_view,
                                        enabled,
                                        locale,
                                        &mut actions,
                                    )
                                },
                            );
                            section(
                                ui,
                                state,
                                Section::Resources,
                                icons::PACKAGE,
                                crate::editor::i18n::tr(locale, "Resources"),
                                enabled,
                                |ui, state| {
                                    // Espejo de entidades para bloquear el borrado de assets
                                    // en uso: solo hace falta con el acordeón abierto.
                                    let entity_refs = {
                                        crate::editor_profile_scope!("ui/sidebar_left/entity_refs");
                                        crate::editor::assets::collect_entity_asset_refs(
                                            project_state,
                                            selected_entity,
                                        )
                                    };
                                    resources_body(
                                        ui,
                                        state,
                                        assets,
                                        &entity_refs,
                                        &project_state.items,
                                        context,
                                        locale,
                                        scenes.active_scene_id,
                                        footstep_settings,
                                        &mut actions,
                                    );
                                },
                            );
                            section(
                                ui,
                                state,
                                Section::UserInterface,
                                icons::BROWSER,
                                crate::editor::i18n::tr(locale, "User interface"),
                                enabled,
                                |ui, state| {
                                    game_language_field(ui, game_language, locale, &mut actions);
                                    let shown = ui_screens.shown_in(ui_scope);
                                    ui_body(
                                        ui,
                                        state,
                                        &shown,
                                        ui_scene,
                                        locale,
                                        &mut actions,
                                        (player_max_life, preview_playing),
                                    );
                                },
                            );
                            section(
                                ui,
                                state,
                                Section::Tools,
                                icons::WRENCH,
                                crate::editor::i18n::tr(locale, "Tools"),
                                enabled,
                                |ui, state| {
                                    tools_body(
                                        ui,
                                        state,
                                        context.is_3d(),
                                        enabled,
                                        locale,
                                        quick_build_active,
                                        &mut actions,
                                    )
                                },
                            );
                            section(
                                ui,
                                state,
                                Section::Controls,
                                icons::GAME_CONTROLLER,
                                crate::editor::i18n::tr(locale, "Controls"),
                                enabled,
                                |ui, _state| controls_body(ui, locale, controls, &mut actions),
                            );
                            section(
                                ui,
                                state,
                                Section::Git,
                                icons::GIT_BRANCH,
                                crate::editor::i18n::tr(locale, "Git status"),
                                enabled,
                                |ui, _state| git_body(ui, git, saving, locale),
                            );
                        });
                });
        }
    }
    if let Some(next) = next_locale {
        app.cli.locale = next;
        crate::editor::cli::save_locale(next);
        crate::editor::theme::set_font_language(ui.ctx(), next);
    }
    for action in actions {
        apply_action(app, action);
    }
}
