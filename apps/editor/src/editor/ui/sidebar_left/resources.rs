use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn resources_body(
    ui: &mut egui::Ui,
    state: &mut SidebarLeftState,
    assets: &AssetLists,
    entity_refs: &[crate::editor::assets::EntityAssetRef],
    items: &[serde_json::Value],
    context: ProjectContext,
    locale: Locale,
    active_scene_id: u64,
    footstep_settings: &rai_engine_core::footsteps::FootstepSettings,
    actions: &mut Vec<LeftAction>,
) {
    items_section(ui, state, items, locale, actions);
    if context.is_3d() {
        asset_section(
            ui,
            state,
            AssetKind::Model,
            icons::CUBE,
            crate::editor::i18n::tr(locale, "Models"),
            assets,
            entity_refs,
            locale,
            active_scene_id,
            None,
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
            locale,
            active_scene_id,
            None,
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
        locale,
        active_scene_id,
        context.is_3d().then_some(footstep_settings),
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
        locale,
        active_scene_id,
        None,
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
        locale,
        active_scene_id,
        None,
        actions,
    );

    sub_at(
        ui,
        &mut state.open_sub,
        "res_textures",
        icons::CHECKERBOARD,
        crate::editor::i18n::tr(locale, "Textures"),
        |ui| {
            if widgets::wide_button_click_sized(
                ui,
                ui.available_width(),
                icons::PLUS,
                crate::editor::i18n::tr(locale, "Manage textures"),
                "",
                crate::editor::theme::ACCENT,
            ) {
                actions.push(LeftAction::OpenTextureLibrary);
            }
        },
    );

    if !context.is_3d() {
        asset_section(
            ui,
            state,
            AssetKind::Background,
            icons::IMAGE_SQUARE,
            crate::editor::i18n::tr(locale, "Backgrounds"),
            assets,
            entity_refs,
            locale,
            active_scene_id,
            None,
            actions,
        );
    }
}

/// Project items: stable ids with display names, copies and script autocomplete.
fn items_section(
    ui: &mut egui::Ui,
    state: &mut SidebarLeftState,
    items: &[serde_json::Value],
    locale: Locale,
    actions: &mut Vec<LeftAction>,
) {
    sub_at(
        ui,
        &mut state.open_sub,
        "res_items",
        icons::TAG,
        crate::editor::i18n::tr(locale, "Items"),
        |ui| {
            let width = ui.available_width();
            if state.item_form_open {
                widgets::caption(ui, crate::editor::i18n::tr(locale, "Item name"));
                ui.add_space(4.0);
                widgets::text_field(
                    ui,
                    &mut state.item_name_draft,
                    crate::editor::i18n::tr(locale, "Item name"),
                );
                ui.add_space(8.0);
                let editing = state.item_edit_id.clone();
                let draft = state.item_name_draft.clone();
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::modal_button(
                            ui,
                            icons::FLOPPY_DISK,
                            crate::editor::i18n::tr(locale, "Save"),
                            widgets::ModalButtonStyle::Primary,
                            100.0,
                            !draft.trim().is_empty(),
                        ) {
                            actions.push(LeftAction::SaveItem {
                                id: editing.clone(),
                                name: draft.clone(),
                            });
                            state.item_form_open = false;
                            state.item_edit_id = None;
                            state.item_name_draft.clear();
                        }
                        if widgets::modal_button(
                            ui,
                            icons::X,
                            crate::editor::i18n::tr(locale, "Cancel"),
                            widgets::ModalButtonStyle::Secondary,
                            100.0,
                            true,
                        ) {
                            state.item_form_open = false;
                            state.item_edit_id = None;
                            state.item_name_draft.clear();
                        }
                    });
                });
            } else if widgets::wide_button_click_sized(
                ui,
                width,
                icons::PLUS,
                crate::editor::i18n::tr(locale, "New item"),
                "",
                crate::editor::theme::ACCENT,
            ) {
                state.item_form_open = true;
                state.item_edit_id = None;
                state.item_name_draft.clear();
            }
            ui.add_space(6.0);
            if items.is_empty() {
                widgets::tiny(ui, crate::editor::i18n::tr(locale, "No items yet"));
                return;
            }
            for item in items {
                let id = item
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                let name = item
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(id);
                widgets::list_row(ui, name, 84.0, |ui| {
                    if widgets::small_icon_button_click(
                        ui,
                        icons::TRASH,
                        crate::editor::i18n::tr(locale, "Delete item"),
                    ) {
                        actions.push(LeftAction::RemoveItem {
                            id: id.to_string(),
                            name: name.to_string(),
                        });
                    }
                    if widgets::small_icon_button_click(
                        ui,
                        icons::PENCIL,
                        crate::editor::i18n::tr(locale, "Edit item"),
                    ) {
                        state.item_form_open = true;
                        state.item_edit_id = Some(id.to_string());
                        state.item_name_draft = name.to_string();
                    }
                    if widgets::small_icon_button_click(
                        ui,
                        icons::COPY,
                        crate::editor::i18n::tr(locale, "Copy item ID"),
                    ) {
                        ui.ctx().copy_text(id.to_string());
                    }
                });
                widgets::hint(ui, id);
                ui.add_space(4.0);
            }
        },
    );
}

pub(super) fn asset_section(
    ui: &mut egui::Ui,
    state: &mut SidebarLeftState,
    kind: AssetKind,
    icon: &str,
    title: &str,
    assets: &AssetLists,
    entity_refs: &[crate::editor::assets::EntityAssetRef],
    locale: Locale,
    active_scene_id: u64,
    footstep_settings: Option<&rai_engine_core::footsteps::FootstepSettings>,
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
            super::sounds::built_in_rows(ui, locale, actions);
            if let Some(settings) = footstep_settings {
                ui.add_space(8.0);
                super::sounds::footstep_controls(ui, locale, settings, actions);
            }
        }
        asset_rows(
            ui,
            list,
            kind,
            entity_refs,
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
    locale: Locale,
    active_scene_id: u64,
    actions: &mut Vec<LeftAction>,
) {
    if list.is_empty() && kind != AssetKind::Sound {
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
                    } else if kind == AssetKind::Sound {
                        68.0
                    } else if can_globalize {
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
                            if usage.is_empty() {
                                if widgets::icon_action(
                                    ui,
                                    icons::TRASH,
                                    18.0,
                                    crate::editor::theme::DANGER,
                                    crate::editor::i18n::tr(locale, "Remove asset"),
                                ) {
                                    actions.push(LeftAction::OpenRemoveAsset {
                                        kind,
                                        id: asset.resource_id().to_string(),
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
                            if let Some(id) = &asset.id
                                && widgets::icon_action(
                                    ui,
                                    icons::COPY,
                                    18.0,
                                    crate::editor::theme::TEXT_MUTED,
                                    crate::editor::i18n::tr(locale, "Copy id"),
                                )
                            {
                                ui.ctx().copy_text(id.clone());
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
                                    model_id: asset.resource_id().to_string(),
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
