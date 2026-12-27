use super::scope_actions;
use super::*;
use crate::editor::ui_screens::{UiScreenEntry, UiScreenLists};
use rai_engine_core::i18n::LocaleId;
use rai_engine_core::player_ui::scope::{UiSlot, selection_of};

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

/// One accordion sub-section: the create button and the rows of its entries.
struct Group {
    id: &'static str,
    icon: &'static str,
    title: &'static str,
    button: &'static str,
    hint: &'static str,
    empty: &'static str,
    kind: &'static str,
}

/// Active choices of the shown scene, to mark the rows.
struct Shown {
    scene: u32,
    screens: UiScreenLists,
}

impl Shown {
    fn is_active(&self, slot: UiSlot, id: &str) -> bool {
        selection_of(&self.screens.selections, self.scene).get(slot) == Some(id)
    }
}

fn group(
    ui: &mut egui::Ui,
    state: &mut SidebarLeftState,
    group: Group,
    shown: &Shown,
    locale: Locale,
    actions: &mut Vec<LeftAction>,
) {
    let tr = |text: &'static str| crate::editor::i18n::tr(locale, text);
    sub(ui, state, group.id, group.icon, tr(group.title), |ui| {
        let width = ui.available_width();
        if widgets::wide_button_click_sized(
            ui,
            width,
            icons::PLUS,
            tr(group.button),
            tr(group.hint),
            crate::editor::theme::SUCCESS,
        ) {
            actions.push(match group.id {
                "ui_belt" => LeftAction::CreateBeltHud,
                "ui_inventory" => LeftAction::CreateInventoryHud,
                "ui_life" => LeftAction::CreateLifeBar,
                _ => LeftAction::CreateUiScreen(group.kind),
            });
        }
        ui.add_space(2.0);

        let mut any = false;
        for screen in shown.screens.list(group.kind) {
            // Inventories live only in their own sub-section.
            if group.kind == "menu"
                && ui_menu_screen_listed(&screen.id, &screen.name) == (group.id == "ui_inventory")
            {
                continue;
            }
            any = true;
            entry_row(ui, screen, group.kind, shown, locale, actions);
        }
        if !any && !group.empty.is_empty() {
            widgets::caption(ui, tr(group.empty));
        }
    });
}

pub(super) fn ui_body(
    ui: &mut egui::Ui,
    state: &mut SidebarLeftState,
    ui_screens: &UiScreenLists,
    scene: u32,
    locale: Locale,
    actions: &mut Vec<LeftAction>,
    (player_max_life, preview_playing): (f32, bool),
) {
    let shown = Shown {
        scene,
        screens: ui_screens.clone(),
    };
    let groups = [
        Group {
            id: "ui_player",
            icon: icons::CURSOR_CLICK,
            title: "Player UI",
            button: "New HUD",
            hint: "Create a new HUD screen",
            empty: "",
            kind: "player",
        },
        Group {
            id: "ui_menu",
            icon: icons::LIST,
            title: "UI Menu",
            button: "New UI",
            hint: "Create a new UI menu",
            empty: "",
            kind: "menu",
        },
        Group {
            id: "ui_belt",
            icon: icons::GRID_NINE,
            title: "Belt",
            button: "New belt HUD",
            hint: "Create a new belt with 9 slots",
            empty: "No belt yet",
            kind: "belt",
        },
        Group {
            id: "ui_inventory",
            icon: icons::GRID_FOUR,
            title: "Inventory",
            button: "New inventory HUD",
            hint: "Create a new inventory menu with a 5x4 grid of slots",
            empty: "No inventory screens yet",
            kind: "menu",
        },
    ];
    for entry in groups {
        group(ui, state, entry, &shown, locale, actions);
    }

    // The maximum life is global; life bars are only its look.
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
                crate::editor::i18n::tr(locale, "Create a new life bar"),
                crate::editor::theme::SUCCESS,
            ) {
                actions.push(LeftAction::CreateLifeBar);
            }
            ui.add_space(2.0);

            for screen in &shown.screens.life {
                entry_row(ui, screen, "life", &shown, locale, actions);
            }
            if shown.screens.life.is_empty() {
                widgets::caption(ui, crate::editor::i18n::tr(locale, "No life bars yet"));
            }
        },
    );
    state.life_max_unlocked = max_unlocked;
    state.life_max_draft = max_draft;
}

/// La pantalla se lista en el sub �UI Menu�: las de inventario
/// (`is_inventory_menu_screen`: id reservado o nombre `Inventory*`) viven
/// solo en el sub �Inventory�.
fn ui_menu_screen_listed(screen_id: &str, screen_name: &str) -> bool {
    !rai_engine_core::editor_defaults::player_ui::is_inventory_menu_screen(screen_id, screen_name)
}

/// Row shared by HUDs, menus, inventories, belts and life bars.
fn entry_row(
    ui: &mut egui::Ui,
    screen: &UiScreenEntry,
    kind: &'static str,
    shown: &Shown,
    locale: Locale,
    actions: &mut Vec<LeftAction>,
) {
    let slot = UiSlot::of(kind, &screen.id, &screen.name);
    widgets::list_row(ui, &screen.name, 80.0 + scope_actions::WIDTH, |ui| {
        if widgets::icon_action(
            ui,
            icons::TRASH,
            18.0,
            crate::editor::theme::DANGER,
            crate::editor::i18n::tr(locale, "Delete screen"),
        ) {
            actions.push(LeftAction::DeleteUiScreen {
                scope: kind,
                id: screen.id.clone(),
                name: screen.name.clone(),
            });
        }
        if kind == "menu"
            && widgets::icon_action(
                ui,
                icons::CODE,
                18.0,
                crate::editor::theme::TEXT_MUTED,
                crate::editor::i18n::tr(locale, "Edit UI script"),
            )
        {
            actions.push(LeftAction::OpenUiScreenScript {
                scope: kind,
                screen_id: screen.id.clone(),
            });
        }
        if widgets::icon_action(
            ui,
            icons::PENCIL,
            18.0,
            crate::editor::theme::WARNING,
            crate::editor::i18n::tr(
                locale,
                if kind == "menu" {
                    "Edit UI"
                } else {
                    "Edit HUD"
                },
            ),
        ) {
            actions.push(LeftAction::OpenUiEditor {
                scope: kind,
                screen_id: screen.id.clone(),
            });
        }
        if let Some(slot) = slot {
            let mut active = shown.is_active(slot, &screen.id);
            if widgets::check_value(
                ui,
                &mut active,
                "",
                crate::editor::i18n::tr(locale, "Activate this element"),
            )
            .changed()
            {
                actions.push(LeftAction::ActivateUi {
                    slot,
                    id: active.then(|| screen.id.clone()),
                });
            }
        }
        if scope_actions::duplicate(ui, locale) {
            actions.push(LeftAction::DuplicateUiScreen(screen.id.clone()));
        }
        let global = screen.scene_id.is_none();
        scope_actions::globe(ui, &screen.id, &screen.name, global, locale, actions);
    });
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
