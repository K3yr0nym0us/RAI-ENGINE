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
    let locale = app.cli.locale;
    let context = app.cli.context;
    let scenes = app.scenes.clone();
    let camera = app.world.camera2d;
    let play_view = app.play_view;
    let enabled = app.status == EditorStatus::Ready;
    let assets = app.assets.clone();
    // Espejo de entidades para bloquear el borrado de assets en uso.
    let entity_refs = crate::editor::assets::collect_entity_asset_refs(
        &app.project_state,
        app.selected_entity.as_ref(),
    );
    let ui_screens = app.shown_ui_screens();
    let game_language = app.project_state.i18n.default_language.clone();
    let ui_scene = app.ui_scene().unwrap_or(1);
    let quick_build_active = app.quick_build_active.clone();
    let controls = app.player_controls.clone();
    let player_max_life = app.player_max_life;
    let preview_playing = app.preview_playing;
    let menu_sounds = app.project_state.menu_sounds.clone();
    let biome_images = app.project_state.worldgen_biome_textures.clone();
    let extract_dir = app.extract_dir.clone();
    let mut actions = Vec::new();
    // Also collects finished work while the accordion is closed.
    app.git.sync(app.project_dir.as_deref());
    let saving = app.saving;

    let mut next_locale = None;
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
    if let Some(next) = next_locale {
        app.cli.locale = next;
        crate::editor::cli::save_locale(next);
        crate::editor::theme::set_font_language(ui.ctx(), next);
    }

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(4, 8))
                .show(ui, |ui| {
                    ui.add_space(6.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(crate::editor::i18n::tr(locale, "PROJECT CONTENT"))
                                .size(14.0)
                                .strong()
                                .color(crate::editor::theme::TEXT_MUTED),
                        );
                    });
                    ui.add_space(6.0);

                    let state = &mut app.left_sidebar;

                    section(
                        ui,
                        state,
                        Section::Scenes,
                        icons::STACK,
                        crate::editor::i18n::tr(locale, "Scenes"),
                        enabled,
                        |ui, state| scenes_body(ui, state, &scenes, context, locale, &mut actions),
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
                            resources_body(
                                ui,
                                state,
                                &assets,
                                &entity_refs,
                                super::resources::ProjectResources {
                                    menu_sounds: &menu_sounds,
                                    extract_dir: extract_dir.as_deref(),
                                    biome_images: &biome_images,
                                },
                                context,
                                locale,
                                scenes.active_scene_id,
                                &mut actions,
                            )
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
                            game_language_field(ui, &game_language, locale, &mut actions);
                            ui_body(
                                ui,
                                state,
                                &ui_screens,
                                ui_scene,
                                locale,
                                &mut actions,
                                (player_max_life, preview_playing),
                            )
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
                                quick_build_active.as_deref(),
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
                        |ui, _state| controls_body(ui, locale, controls.as_ref(), &mut actions),
                    );
                    let git = &mut app.git;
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

    for action in actions {
        apply_action(app, action);
    }
}
