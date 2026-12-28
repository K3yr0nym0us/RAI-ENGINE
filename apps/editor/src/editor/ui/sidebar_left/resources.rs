use std::collections::BTreeMap;
use std::path::Path;

use super::*;

/// Project data the resource lists show besides the engine's libraries.
#[derive(Clone, Copy)]
pub(super) struct ProjectResources<'a> {
    pub menu_sounds: &'a BTreeMap<String, String>,
    pub extract_dir: Option<&'a Path>,
    pub biome_images: &'a [Option<String>],
}

pub(super) fn resources_body(
    ui: &mut egui::Ui,
    state: &mut SidebarLeftState,
    assets: &AssetLists,
    entity_refs: &[crate::editor::assets::EntityAssetRef],
    project: ProjectResources<'_>,
    context: ProjectContext,
    locale: Locale,
    active_scene_id: u64,
    actions: &mut Vec<LeftAction>,
) {
    if context.is_3d() {
        asset_section(
            ui,
            state,
            AssetKind::Model,
            icons::CUBE,
            crate::editor::i18n::tr(locale, "Models"),
            assets,
            entity_refs,
            project,
            locale,
            active_scene_id,
            actions,
        );
    } else {
        asset_section(
            ui,
            state,
            AssetKind::Sprite,
            icons::SPARKLE,
            crate::editor::i18n::tr(locale, "Sprites"),
            assets,
            entity_refs,
            project,
            locale,
            active_scene_id,
            actions,
        );
    }

    asset_section(
        ui,
        state,
        AssetKind::Sound,
        icons::SPEAKER_HIGH,
        crate::editor::i18n::tr(locale, "Sounds"),
        assets,
        entity_refs,
        project,
        locale,
        active_scene_id,
        actions,
    );
    asset_section(
        ui,
        state,
        AssetKind::Font,
        icons::TEXT_AA,
        crate::editor::i18n::tr(locale, "Fonts"),
        assets,
        entity_refs,
        project,
        locale,
        active_scene_id,
        actions,
    );
    asset_section(
        ui,
        state,
        AssetKind::HudImage,
        icons::IMAGE,
        crate::editor::i18n::tr(locale, "Images"),
        assets,
        entity_refs,
        project,
        locale,
        active_scene_id,
        actions,
    );

    if context.is_3d() {
        let textures = &mut state.textures;
        let figure_texture = state.box_shape_tool.texture_path.clone();
        sub_at(
            ui,
            &mut state.open_sub,
            "res_textures",
            icons::CHECKERBOARD,
            crate::editor::i18n::tr(locale, "Textures"),
            |ui| {
                super::textures::textures_body(
                    ui,
                    textures,
                    super::textures::ProjectTextures {
                        dir: project.extract_dir,
                        biome_images: project.biome_images,
                        figure_texture: &figure_texture,
                    },
                    locale,
                    actions,
                );
            },
        );
    }

    if !context.is_3d() {
        asset_section(
            ui,
            state,
            AssetKind::Background,
            icons::IMAGE_SQUARE,
            crate::editor::i18n::tr(locale, "Backgrounds"),
            assets,
            entity_refs,
            project,
            locale,
            active_scene_id,
            actions,
        );
    }
}

pub(super) fn asset_section(
    ui: &mut egui::Ui,
    state: &mut SidebarLeftState,
    kind: AssetKind,
    icon: &str,
    title: &str,
    assets: &AssetLists,
    entity_refs: &[crate::editor::assets::EntityAssetRef],
    project: ProjectResources<'_>,
    locale: Locale,
    active_scene_id: u64,
    actions: &mut Vec<LeftAction>,
) {
    sub_at(ui, &mut state.open_sub, kind.id(), icon, title, |ui| {
        let width = ui.available_width();

        if kind == AssetKind::Model {
            // Single entry point: the model library modal holds the category
            // tabs, the imported-model grid and the import action.
            if widgets::wide_button_click_sized(
                ui,
                width,
                icons::PLUS,
                crate::editor::i18n::tr(locale, "Manage models"),
                "",
                crate::editor::theme::ACCENT,
            ) {
                actions.push(LeftAction::OpenModelLibrary);
            }
            return;
        }

        if widgets::wide_button_click_sized(
            ui,
            width,
            icons::PLUS,
            import_label(kind, locale),
            "",
            crate::editor::theme::ACCENT,
        ) {
            actions.push(LeftAction::ImportAsset(kind));
        }

        // Solo modelos globales o de la escena activa: los de otras escenas se
        // traen desde «Cargar desde otra escena» (los globaliza).
        let list: Vec<&crate::editor::assets::AssetEntry> = assets
            .assets(kind)
            .iter()
            .filter(|asset| asset.is_visible_in_scene(active_scene_id))
            .collect();
        if kind == AssetKind::Sound {
            ui.add_space(8.0);
            super::sounds::menu_sounds(ui, project.menu_sounds, &list, locale, actions);
            widgets::caption(ui, crate::editor::i18n::tr(locale, "Project sounds"));
            ui.add_space(4.0);
        }
        asset_rows(
            ui,
            list,
            kind,
            entity_refs,
            project.menu_sounds,
            locale,
            active_scene_id,
            actions,
        );
    });
}

/// Fila de recurso compartida por el listado plano y por los acordeones de
/// categoría de modelos: nombre, estado de carga, globalizar y borrar.
fn asset_rows(
    ui: &mut egui::Ui,
    list: Vec<&crate::editor::assets::AssetEntry>,
    kind: AssetKind,
    entity_refs: &[crate::editor::assets::EntityAssetRef],
    menu_sounds: &BTreeMap<String, String>,
    locale: Locale,
    active_scene_id: u64,
    actions: &mut Vec<LeftAction>,
) {
    if list.is_empty() {
        widgets::tiny(ui, crate::editor::i18n::tr(locale, "No assets loaded"));
        return;
    }

    for asset in list {
        let loading = asset.state.as_deref() == Some("importing");
        // «Globalizar»: modelo de la escena activa que aún está atado a ella.
        let can_globalize = !loading
            && kind == AssetKind::Model
            && asset.model_id.is_some()
            && asset
                .scene_id
                .is_some_and(|scene_id| u64::from(scene_id) == active_scene_id);
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(8, 6))
            .corner_radius(4)
            .stroke(egui::Stroke::new(1.0, crate::editor::theme::BORDER))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let trailing = if loading {
                        46.0
                    } else if can_globalize || kind == AssetKind::Sound {
                        48.0
                    } else {
                        30.0
                    };
                    let name_width = (ui.available_width() - trailing).max(0.0);
                    let name = RichText::new(&asset.name)
                        .size(12.0)
                        .color(crate::editor::theme::TEXT);
                    let response = if kind == AssetKind::Font && !loading {
                        ui.add_sized(
                            [name_width, 18.0],
                            egui::Button::new(name)
                                .fill(egui::Color32::TRANSPARENT)
                                .stroke(egui::Stroke::NONE)
                                .truncate(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(crate::editor::i18n::tr(locale, "View font details"))
                    } else {
                        ui.add_sized([name_width, 18.0], egui::Label::new(name).truncate())
                    };
                    if kind == AssetKind::Font && !loading && response.clicked() {
                        actions.push(LeftAction::OpenFontDetails(asset.clone()));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if loading {
                            let _ = ui.add(egui::Spinner::new().size(14.0)).on_hover_text(
                                crate::editor::i18n::tr(
                                    locale,
                                    "Loading model… wait before using it",
                                ),
                            );
                            // Botón deshabilitado: el recurso todavía no está listo.
                            ui.add_enabled_ui(false, |ui| {
                                let _ = widgets::icon_action(
                                    ui,
                                    icons::TRASH,
                                    18.0,
                                    crate::editor::theme::DANGER,
                                    crate::editor::i18n::tr(
                                        locale,
                                        "Wait until the model finishes loading",
                                    ),
                                );
                            });
                        } else {
                            // En uso por una entidad del mundo: papelera
                            // deshabilitada con el tooltip que la nombra.
                            let usage =
                                crate::editor::assets::entities_using_asset(entity_refs, asset);
                            let in_menu = kind == AssetKind::Sound
                                && menu_sounds.values().any(|path| *path == asset.path);
                            if in_menu {
                                ui.add_enabled_ui(false, |ui| {
                                    widgets::icon_action_response(
                                        ui,
                                        icons::TRASH,
                                        18.0,
                                        crate::editor::theme::DANGER,
                                    )
                                    .on_disabled_hover_text(
                                        crate::editor::i18n::tr(locale, "Used by the game menu"),
                                    );
                                });
                            } else if usage.is_empty() {
                                if widgets::icon_action(
                                    ui,
                                    icons::TRASH,
                                    18.0,
                                    crate::editor::theme::DANGER,
                                    crate::editor::i18n::tr(locale, "Remove asset"),
                                ) {
                                    actions.push(LeftAction::OpenRemoveAsset {
                                        kind,
                                        path: asset.path.clone(),
                                        name: asset.name.clone(),
                                    });
                                }
                            } else {
                                ui.add_enabled_ui(false, |ui| {
                                    let response = widgets::icon_action_response(
                                        ui,
                                        icons::TRASH,
                                        18.0,
                                        crate::editor::theme::DANGER,
                                    );
                                    response.on_disabled_hover_text(
                                        crate::editor::ui::model_library_modal::in_use_tooltip(
                                            locale, &usage,
                                        ),
                                    );
                                });
                            }
                            if kind == AssetKind::Sound
                                && widgets::icon_action(
                                    ui,
                                    icons::PLAY,
                                    18.0,
                                    crate::editor::theme::INFO,
                                    crate::editor::i18n::tr(locale, "Play sound"),
                                )
                            {
                                actions.push(LeftAction::PreviewSound(asset.path.clone()));
                            }
                            if can_globalize
                                && widgets::icon_action(
                                    ui,
                                    icons::GLOBE,
                                    18.0,
                                    crate::editor::theme::INFO,
                                    crate::editor::i18n::tr(locale, "Globalize model"),
                                )
                            {
                                actions.push(LeftAction::GlobalizeModel {
                                    path: asset
                                        .model_id
                                        .clone()
                                        .unwrap_or_else(|| asset.path.clone()),
                                    name: asset.name.clone(),
                                });
                            }
                        }
                    });
                });
            });
        ui.add_space(4.0);
    }
}

pub(super) fn import_label(kind: AssetKind, locale: Locale) -> &'static str {
    match kind {
        AssetKind::Model => crate::editor::i18n::tr(locale, "Load model"),
        AssetKind::Sprite => crate::editor::i18n::tr(locale, "Load sprite"),
        AssetKind::Sound => crate::editor::i18n::tr(locale, "Load sound"),
        AssetKind::Font => crate::editor::i18n::tr(locale, "Load font"),
        AssetKind::HudImage => crate::editor::i18n::tr(locale, "Load image"),
        AssetKind::Background => crate::editor::i18n::tr(locale, "Load background"),
    }
}
