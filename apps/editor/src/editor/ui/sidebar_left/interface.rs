use super::helpers::belt_removal_ids;
use super::scope_actions;
use super::*;
use crate::editor::ui_scope::UiTarget;
use rai_engine_core::i18n::LocaleId;

/// Default language of the game, independent of the editor's own language.
pub(super) fn game_language_field(
    ui: &mut egui::Ui,
    current: &LocaleId,
    locale: Locale,
    actions: &mut Vec<LeftAction>,
) {
    let mut codes: Vec<String> = Locale::all()
        .map(|item| item.as_str().to_string())
        .collect();
    let mut names: Vec<String> = Locale::all()
        .map(|item| item.native_name().to_string())
        .collect();
    let code = current.to_string();
    // A project may use a language the editor has no translation for.
    let mut selected = codes
        .iter()
        .position(|item| *item == code)
        .unwrap_or_else(|| {
            codes.push(code.clone());
            names.push(code.clone());
            codes.len() - 1
        });
    widgets::caption(ui, crate::editor::i18n::tr(locale, "Game language"));
    ui.add_space(4.0);
    let width = ui.available_width();
    if widgets::select_index(ui, "game_language", width, &names, &mut selected) {
        actions.push(LeftAction::SetGameLanguage(codes[selected].clone()));
    }
    ui.add_space(4.0);
    widgets::hint(
        ui,
        crate::editor::i18n::tr(
            locale,
            "Language the game starts in. The editor language is chosen in the sidebar footer.",
        ),
    );
    ui.add_space(8.0);
}

/// Upper bound of the maximum life input.
const MAX_LIFE_LIMIT: f32 = 1_000_000_000.0;

pub(super) fn ui_body(
    ui: &mut egui::Ui,
    state: &mut SidebarLeftState,
    ui_screens: &crate::editor::ui_screens::UiScreenLists,
    locale: Locale,
    actions: &mut Vec<LeftAction>,
    hud_elements: &crate::editor::hud_editor::HudElements,
    hud_elements_by_screen: &crate::editor::hud_editor::HudElementsByScreen,
    (player_max_life, preview_playing): (f32, bool),
    local_elements: &std::collections::HashSet<u32>,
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

            for screen in &ui_screens.menu {
                // Las pantallas de inventario viven SOLO en el sub
                // «Inventory» (con su tecla TAB visible); aquí fuera.
                if !ui_menu_screen_listed(&screen.id, &screen.name) {
                    continue;
                }
                screen_row(ui, screen, "menu", locale, actions);
            }
        },
    );

    let active_screen_id = ui_screens
        .player
        .iter()
        .find(|screen| screen.active)
        .map(|screen| screen.id.clone());

    // Belt/Life leen la lista CACHEADA de la pantalla Player activa (no
    // la última emisión): editar otra pantalla (menú) emite su lista y
    // sobrescribe `hud_elements`, pero no este slot; sin slot para la
    // activa se conserva el caption de mismatch honesto.
    let active_hud_elements = crate::editor::hud_editor::resolve_active_player_hud_elements(
        ui_screens,
        hud_elements,
        hud_elements_by_screen,
    );

    // Cinturón de la pantalla Player UI activa: alta de plantilla y UNA
    // sola fila para todo el cinturón (nombre + editar + eliminar), como
    // «Life»; editar abre la primera casilla y eliminar borra el grupo.
    sub(
        ui,
        state,
        "ui_belt",
        icons::GRID_NINE,
        crate::editor::i18n::tr(locale, "Belt"),
        |ui| {
            let width = ui.available_width();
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

            let Some(active_elements) = active_hud_elements else {
                if active_screen_id.is_some() {
                    widgets::caption(
                        ui,
                        crate::editor::i18n::tr(
                            locale,
                            "Open the active HUD to list its belt slots",
                        ),
                    );
                }
                return;
            };
            let has_belt = active_elements.items.iter().any(|element| {
                element.kind == crate::editor::hud_editor::HudElementKind::Button
                    && is_belt_slot_key(&element.key)
            });
            if has_belt {
                let global = belt_removal_ids(&active_elements.items)
                    .iter()
                    .all(|(_, id)| !local_elements.contains(id));
                belt_row(ui, &active_elements.items, global, locale, actions);
            } else {
                widgets::caption(ui, crate::editor::i18n::tr(locale, "No belt yet"));
            }
        },
    );

    // Pantallas de menú de inventario (`Inventory*`): alta de plantilla
    // (nace con `open_key` TAB) y lista de pantallas.
    sub(
        ui,
        state,
        "ui_inventory",
        icons::GRID_FOUR,
        crate::editor::i18n::tr(locale, "Inventory"),
        |ui| {
            let width = ui.available_width();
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

            let mut any = false;
            for screen in &ui_screens.menu {
                if screen.id
                    != rai_engine_core::editor_defaults::player_ui::DEFAULT_INVENTORY_MENU_SCREEN_ID
                    && !rai_engine_core::editor_defaults::player_ui::is_inventory_screen_name(
                        &screen.name,
                    )
                {
                    continue;
                }
                any = true;
                inventory_screen_row(ui, screen, locale, actions);
            }
            if !any {
                widgets::caption(
                    ui,
                    crate::editor::i18n::tr(locale, "No inventory screens yet"),
                );
            }
        },
    );

    // Vida: el máximo es global (existe aunque no haya barras). Las barras de
    // la pantalla Player UI activa son solo aspecto: alta por defecto y una
    // fila por barra (nombre + editar + eliminar), con su mini-modal (clic
    // derecho en el viewport o el lápiz de su fila).
    let mut max_unlocked = state.life_max_unlocked;
    let mut max_draft = std::mem::take(&mut state.life_max_draft);
    sub(
        ui,
        state,
        "ui_life",
        icons::HEART,
        crate::editor::i18n::tr(locale, "Life"),
        |ui| {
            widgets::caption(ui, crate::editor::i18n::tr(locale, "Maximum life"));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let input_width = (ui.available_width()
                    - widgets::SMALL_ICON_BUTTON_SIZE
                    - ui.spacing().item_spacing.x)
                    .max(0.0);
                ui.add_enabled_ui(max_unlocked && !preview_playing, |ui| {
                    if let Some(value) = widgets::number_input_stepper(
                        ui,
                        input_width,
                        &mut max_draft,
                        player_max_life,
                        1.0,
                        MAX_LIFE_LIMIT,
                        1.0,
                        "player_max_life",
                    ) {
                        actions.push(LeftAction::SetPlayerMaxLife(value));
                    }
                });
                let (icon, hint) = if max_unlocked {
                    (icons::LOCK_OPEN, "Lock the maximum life")
                } else {
                    (icons::LOCK, "Unlock to edit the maximum life")
                };
                if widgets::small_icon_button_click(ui, icon, crate::editor::i18n::tr(locale, hint))
                {
                    max_unlocked = !max_unlocked;
                }
            });
            ui.add_space(8.0);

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

            let Some(active_elements) = active_hud_elements else {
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
            };
            let mut any = false;
            for element in &active_elements.items {
                if element.kind != crate::editor::hud_editor::HudElementKind::LifeBar {
                    continue;
                }
                any = true;
                let global = !local_elements.contains(&element.id);
                life_bar_row(ui, element, global, locale, actions);
            }
            if !any {
                widgets::caption(ui, crate::editor::i18n::tr(locale, "No life bars yet"));
            }
        },
    );
    state.life_max_unlocked = max_unlocked;
    state.life_max_draft = max_draft;
}

fn life_bar_row(
    ui: &mut egui::Ui,
    element: &crate::editor::hud_editor::HudElement,
    global: bool,
    locale: Locale,
    actions: &mut Vec<LeftAction>,
) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(8, 6))
        .corner_radius(4)
        .stroke(egui::Stroke::new(1.0, crate::editor::theme::BORDER))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let name_width = (ui.available_width() - 48.0 - scope_actions::WIDTH).max(0.0);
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
                    icons::PENCIL,
                    18.0,
                    crate::editor::theme::WARNING,
                    crate::editor::i18n::tr(locale, "Edit"),
                ) {
                    actions.push(LeftAction::EditLifeBar(element.id));
                }
                if widgets::icon_action(
                    ui,
                    icons::TRASH,
                    18.0,
                    crate::editor::theme::DANGER,
                    crate::editor::i18n::tr(locale, "Delete life bar"),
                ) {
                    actions.push(LeftAction::RemoveLifeBar(element.id));
                }
                if scope_actions::duplicate(ui, locale) {
                    actions.push(LeftAction::DuplicateLifeBar(element.id));
                }
                let target = UiTarget::LifeBar(element.id);
                scope_actions::globe(ui, target, &element.key, global, locale, actions);
            });
        });
    ui.add_space(2.0);
}

/// Fila única del cinturón completo (mismo esqueleto que `life_bar_row`):
/// el nombre fijo «Belt» + check de activación del grupo + editar (primera
/// casilla) + eliminar (grupo).
fn belt_row(
    ui: &mut egui::Ui,
    items: &[crate::editor::hud_editor::HudElement],
    global: bool,
    locale: Locale,
    actions: &mut Vec<LeftAction>,
) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(8, 6))
        .corner_radius(4)
        .stroke(egui::Stroke::new(1.0, crate::editor::theme::BORDER))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let name_width =
                    (ui.available_width() - 72.0 - scope_actions::WIDTH / 2.0).max(0.0);
                ui.add_sized(
                    [name_width, 18.0],
                    egui::Label::new(
                        RichText::new(crate::editor::i18n::tr(locale, "Belt"))
                            .size(13.0)
                            .color(crate::editor::theme::TEXT),
                    )
                    .truncate(),
                );
                let mut belt_active = belt_group_active(items);
                if widgets::check_value(
                    ui,
                    &mut belt_active,
                    "",
                    crate::editor::i18n::tr(locale, "Activate this element"),
                )
                .changed()
                {
                    actions.push(LeftAction::SetBeltActive(belt_active));
                }
                if widgets::icon_action(
                    ui,
                    icons::PENCIL,
                    18.0,
                    crate::editor::theme::WARNING,
                    crate::editor::i18n::tr(locale, "Edit"),
                ) {
                    actions.push(LeftAction::EditBelt);
                }
                if widgets::icon_action(
                    ui,
                    icons::TRASH,
                    18.0,
                    crate::editor::theme::DANGER,
                    crate::editor::i18n::tr(locale, "Delete belt"),
                ) {
                    actions.push(LeftAction::RemoveBelt);
                }
                let name = crate::editor::i18n::tr(locale, "Belt");
                scope_actions::globe(ui, UiTarget::Belt, name, global, locale, actions);
            });
        });
    ui.add_space(2.0);
}

/// Casilla del cinturón de plantilla (`belt_1`..`belt_9`).
fn is_belt_slot_key(key: &str) -> bool {
    belt_slot_number(key).is_some()
}

/// La pantalla se lista en el sub «UI Menu»: las de inventario
/// (`is_inventory_menu_screen`: id reservado o nombre `Inventory*`) viven
/// solo en el sub «Inventory».
fn ui_menu_screen_listed(screen_id: &str, screen_name: &str) -> bool {
    !rai_engine_core::editor_defaults::player_ui::is_inventory_menu_screen(screen_id, screen_name)
}

fn inventory_screen_row(
    ui: &mut egui::Ui,
    screen: &crate::editor::ui_screens::UiScreenEntry,
    locale: Locale,
    actions: &mut Vec<LeftAction>,
) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(8, 6))
        .corner_radius(4)
        .stroke(egui::Stroke::new(1.0, crate::editor::theme::BORDER))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let name_width = (ui.available_width() - 96.0 - scope_actions::WIDTH).max(0.0);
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
                            scope: "menu",
                            id: screen.id.clone(),
                            name: screen.name.clone(),
                        });
                    }
                    if widgets::icon_action(
                        ui,
                        icons::CODE,
                        18.0,
                        crate::editor::theme::TEXT_MUTED,
                        crate::editor::i18n::tr(locale, "Edit UI script"),
                    ) {
                        actions.push(LeftAction::OpenUiScreenScript {
                            scope: "menu",
                            screen_id: screen.id.clone(),
                        });
                    }
                    if widgets::icon_action(
                        ui,
                        icons::PENCIL,
                        18.0,
                        crate::editor::theme::WARNING,
                        crate::editor::i18n::tr(locale, "Edit UI"),
                    ) {
                        actions.push(LeftAction::OpenUiEditor {
                            scope: "menu",
                            screen_id: screen.id.clone(),
                        });
                    }
                    let mut enabled = screen.enabled;
                    if widgets::check_value(
                        ui,
                        &mut enabled,
                        "",
                        crate::editor::i18n::tr(locale, "Activate this element"),
                    )
                    .changed()
                    {
                        actions.push(LeftAction::SetInventoryEnabled {
                            id: screen.id.clone(),
                            enabled,
                        });
                    }
                    screen_scope_actions(ui, screen, locale, actions);
                });
            });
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
    widgets::list_row(ui, &screen.name, 80.0 + scope_actions::WIDTH, |ui| {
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
            if widgets::check_value(
                ui,
                &mut active,
                "",
                crate::editor::i18n::tr(locale, "Activate this element"),
            )
            .changed()
            {
                actions.push(LeftAction::SetActiveUiScreen(if active {
                    Some(screen.id.clone())
                } else {
                    None
                }));
            }
        }
        screen_scope_actions(ui, screen, locale, actions);
    });
}

/// Copy and globe of a screen row.
fn screen_scope_actions(
    ui: &mut egui::Ui,
    screen: &crate::editor::ui_screens::UiScreenEntry,
    locale: Locale,
    actions: &mut Vec<LeftAction>,
) {
    if scope_actions::duplicate(ui, locale) {
        actions.push(LeftAction::DuplicateUiScreen(screen.id.clone()));
    }
    let target = UiTarget::Screen(screen.id.clone());
    let global = screen.scene_id.is_none();
    scope_actions::globe(ui, target, &screen.name, global, locale, actions);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_screens_are_excluded_from_the_ui_menu_sub() {
        use rai_engine_core::editor_defaults::player_ui as defaults;

        // Settings (y cualquier menú normal) sigue en «UI Menu».
        assert!(ui_menu_screen_listed(
            defaults::DEFAULT_3D_MENU_SCREEN_ID,
            defaults::DEFAULT_3D_MENU_SCREEN_NAME
        ));
        assert!(ui_menu_screen_listed("menu-pause", "Pause"));

        // La de inventario por defecto y las `Inventory*` viven solo en
        // el sub «Inventory»: fuera de «UI Menu» por id reservado o nombre.
        assert!(!ui_menu_screen_listed(
            defaults::DEFAULT_INVENTORY_MENU_SCREEN_ID,
            defaults::DEFAULT_INVENTORY_MENU_SCREEN_NAME
        ));
        assert!(!ui_menu_screen_listed(
            defaults::DEFAULT_INVENTORY_MENU_SCREEN_ID,
            "Renamed stock screen"
        ));
        assert!(!ui_menu_screen_listed("menu-custom", "Inventory 2"));
        assert!(!ui_menu_screen_listed("menu-custom", "inventory"));
    }
}
