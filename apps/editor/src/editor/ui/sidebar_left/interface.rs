use super::*;

pub(super) fn ui_body(
    ui: &mut egui::Ui,
    state: &mut SidebarLeftState,
    ui_screens: &crate::editor::ui_screens::UiScreenLists,
    locale: Locale,
    actions: &mut Vec<LeftAction>,
    hud_elements: &crate::editor::hud_editor::HudElements,
) {
    sub(
        ui,
        state,
        "ui_player",
        icons::CURSOR_CLICK,
        crate::editor::i18n::tr(locale, "Player UI"),
        |ui| {
            let width = ui.available_width();

            if widgets::wide_button_click_sized(
                ui,
                width,
                icons::PLUS,
                crate::editor::i18n::tr(locale, "New HUD"),
                crate::editor::i18n::tr(locale, "Create a new HUD screen"),
                crate::editor::theme::SUCCESS,
            ) {
                actions.push(LeftAction::CreateUiScreen("player"));
            }
            ui.add_space(2.0);
            if widgets::wide_button_click_sized(
                ui,
                width,
                icons::PLUS,
                crate::editor::i18n::tr(locale, "New belt HUD"),
                crate::editor::i18n::tr(locale, "Add a 9-slot belt HUD to the active HUD screen"),
                crate::editor::theme::SUCCESS,
            ) {
                actions.push(LeftAction::CreateBeltHud);
            }
            ui.add_space(2.0);

            for screen in &ui_screens.player {
                screen_row(ui, screen, "player", locale, actions);
            }
        },
    );

    sub(
        ui,
        state,
        "ui_menu",
        icons::LIST,
        crate::editor::i18n::tr(locale, "UI Menu"),
        |ui| {
            let width = ui.available_width();
            if widgets::wide_button_click_sized(
                ui,
                width,
                icons::PLUS,
                crate::editor::i18n::tr(locale, "New UI"),
                crate::editor::i18n::tr(locale, "Create a new UI menu"),
                crate::editor::theme::SUCCESS,
            ) {
                actions.push(LeftAction::CreateUiScreen("menu"));
            }
            ui.add_space(2.0);
            if widgets::wide_button_click_sized(
                ui,
                width,
                icons::PLUS,
                crate::editor::i18n::tr(locale, "New inventory HUD"),
                crate::editor::i18n::tr(
                    locale,
                    "Create a new inventory menu with a 5x4 grid of slots",
                ),
                crate::editor::theme::SUCCESS,
            ) {
                actions.push(LeftAction::CreateInventoryHud);
            }
            ui.add_space(2.0);

            for screen in &ui_screens.menu {
                screen_row(ui, screen, "menu", locale, actions);
            }
        },
    );

    // Barras de vida de la pantalla Player UI activa: alta por defecto y
    // montos editables en número. Los borradores salen del estado del
    // sidebar durante el dibujo y vuelven al terminar (el `sub` también
    // retiene `state` para el acordeón).
    let active_screen_id = ui_screens
        .player
        .iter()
        .find(|screen| screen.active)
        .map(|screen| screen.id.clone());
    let mut life_drafts = std::mem::take(&mut state.life_drafts);
    sub(
        ui,
        state,
        "ui_life",
        icons::HEART,
        crate::editor::i18n::tr(locale, "Life"),
        |ui| {
            let width = ui.available_width();
            if widgets::wide_button_click_sized(
                ui,
                width,
                icons::PLUS,
                crate::editor::i18n::tr(locale, "New life bar"),
                crate::editor::i18n::tr(locale, "Add a life bar to the active HUD screen"),
                crate::editor::theme::SUCCESS,
            ) {
                actions.push(LeftAction::CreateLifeBar);
            }
            ui.add_space(2.0);

            let list_matches_active = active_screen_id.is_some()
                && hud_elements.scope == "player"
                && Some(hud_elements.screen_id.as_str()) == active_screen_id.as_deref();
            if !list_matches_active {
                if active_screen_id.is_some() {
                    widgets::caption(
                        ui,
                        crate::editor::i18n::tr(
                            locale,
                            "Open the active HUD to list its life bars",
                        ),
                    );
                }
                return;
            }
            let mut any = false;
            for element in &hud_elements.items {
                if element.kind != crate::editor::hud_editor::HudElementKind::LifeBar {
                    continue;
                }
                any = true;
                life_bar_row(ui, element, locale, actions, &mut life_drafts);
            }
            if !any {
                widgets::caption(ui, crate::editor::i18n::tr(locale, "No life bars yet"));
            }
        },
    );
    state.life_drafts = life_drafts;
}

fn life_bar_row(
    ui: &mut egui::Ui,
    element: &crate::editor::hud_editor::HudElement,
    locale: Locale,
    actions: &mut Vec<LeftAction>,
    life_drafts: &mut std::collections::HashMap<(u32, &'static str), NumberDraft>,
) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(8, 6))
        .corner_radius(4)
        .stroke(egui::Stroke::new(1.0, crate::editor::theme::BORDER))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let name_width = (ui.available_width() - 24.0).max(0.0);
                ui.add_sized(
                    [name_width, 18.0],
                    egui::Label::new(
                        RichText::new(&element.key)
                            .size(13.0)
                            .color(crate::editor::theme::TEXT),
                    )
                    .truncate(),
                );
                if widgets::icon_action(
                    ui,
                    icons::TRASH,
                    18.0,
                    crate::editor::theme::DANGER,
                    crate::editor::i18n::tr(locale, "Delete life bar"),
                ) {
                    actions.push(LeftAction::RemoveLifeBar(element.id));
                }
            });
            ui.add_space(4.0);
            widgets::caption(ui, crate::editor::i18n::tr(locale, "Max health"));
            ui.add_space(2.0);
            let width = ui.available_width();
            let draft = life_drafts
                .entry((element.id, "life_max_health"))
                .or_default();
            let salt = format!("hud_life_max_{}", element.id);
            if let Some(value) = widgets::number_input_stepper(
                ui,
                width,
                draft,
                element.life_max_health.max(1.0),
                1.0,
                1_000_000_000.0,
                1.0,
                &salt,
            ) && value != element.life_max_health
            {
                actions.push(LeftAction::SetLifeBarMaxHealth {
                    id: element.id,
                    value,
                });
            }
            ui.add_space(4.0);
            widgets::caption(ui, crate::editor::i18n::tr(locale, "Current health"));
            ui.add_space(2.0);
            let width = ui.available_width();
            let max_health = element.life_max_health.max(1.0);
            let draft = life_drafts
                .entry((element.id, "life_current_health"))
                .or_default();
            let salt = format!("hud_life_current_{}", element.id);
            if let Some(value) = widgets::number_input_stepper(
                ui,
                width,
                draft,
                element.life_current_health.clamp(0.0, max_health),
                0.0,
                max_health,
                1.0,
                &salt,
            ) && value != element.life_current_health
            {
                actions.push(LeftAction::SetLifeBarCurrentHealth {
                    id: element.id,
                    value,
                });
            }
        });
    ui.add_space(2.0);
}

fn screen_row(
    ui: &mut egui::Ui,
    screen: &crate::editor::ui_screens::UiScreenEntry,
    scope: &'static str,
    locale: Locale,
    actions: &mut Vec<LeftAction>,
) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(8, 6))
        .corner_radius(4)
        .stroke(egui::Stroke::new(1.0, crate::editor::theme::BORDER))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let name_width = (ui.available_width() - 70.0).max(0.0);
                ui.add_sized(
                    [name_width, 18.0],
                    egui::Label::new(
                        RichText::new(&screen.name)
                            .size(13.0)
                            .color(crate::editor::theme::TEXT),
                    )
                    .truncate(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if widgets::icon_action(
                        ui,
                        icons::TRASH,
                        18.0,
                        crate::editor::theme::DANGER,
                        crate::editor::i18n::tr(locale, "Delete screen"),
                    ) {
                        actions.push(LeftAction::DeleteUiScreen {
                            scope,
                            id: screen.id.clone(),
                            name: screen.name.clone(),
                        });
                    }
                    if scope == "menu"
                        && widgets::icon_action(
                            ui,
                            icons::CODE,
                            18.0,
                            crate::editor::theme::TEXT_MUTED,
                            crate::editor::i18n::tr(locale, "Edit UI script"),
                        )
                    {
                        actions.push(LeftAction::OpenUiScreenScript {
                            scope,
                            screen_id: screen.id.clone(),
                        });
                    }
                    if widgets::icon_action(
                        ui,
                        icons::PENCIL,
                        18.0,
                        crate::editor::theme::WARNING,
                        if scope == "player" {
                            crate::editor::i18n::tr(locale, "Edit HUD")
                        } else {
                            crate::editor::i18n::tr(locale, "Edit UI")
                        },
                    ) {
                        actions.push(LeftAction::OpenUiEditor {
                            scope,
                            screen_id: screen.id.clone(),
                        });
                    }
                    if scope == "player" {
                        let mut active = screen.active;
                        if widgets::switch_value(
                            ui,
                            &mut active,
                            crate::editor::i18n::tr(locale, "Active in play"),
                        ) {
                            actions.push(LeftAction::SetActiveUiScreen(if active {
                                Some(screen.id.clone())
                            } else {
                                None
                            }));
                        }
                    }
                });
            });
        });
    ui.add_space(2.0);
}
