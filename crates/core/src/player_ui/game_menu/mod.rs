//! The game menu: an ordinary UI Menu screen whose button keys have a built-in
//! meaning (tabs, setting rows, actions). Authors restyle, move or delete the
//! elements in the UI editor; the engine only supplies behaviour and values.

mod messages;
mod settings;
mod template;

pub use messages::{GAME_MENU_MESSAGES, NAMESPACE, game_text, message_source};
pub use settings::{
    KeyAction, MenuSetting, MenuTab, PlayerSettings, ValueText, bind_key, bound_key, remap_key,
    step_choice,
};
pub use template::default_game_menu;

pub const TAB_PREFIX: &str = "menu_tab_";
pub const OPTION_PREFIX: &str = "opt_";
pub const RESUME_KEY: &str = "menu_resume";
pub const RESTART_KEY: &str = "menu_restart";
pub const QUIT_KEY: &str = "menu_quit";
/// Dims the game; always covers the whole viewport.
pub const BACKDROP_KEY: &str = "menu_backdrop";
pub const PANEL_KEY: &str = "menu_panel";
pub const TITLE_KEY: &str = "menu_title";
pub const HINT_KEY: &str = "menu_hint";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuRole {
    Tab(MenuTab),
    Option(MenuSetting),
    Resume,
    Restart,
    Quit,
    /// Panel, title, backdrop and hint: drawn, never focused or clicked.
    Decoration,
}

#[must_use]
pub fn menu_role(key: &str) -> Option<MenuRole> {
    if let Some(tab) = key.strip_prefix(TAB_PREFIX) {
        return MenuTab::parse(tab).map(MenuRole::Tab);
    }
    if let Some(setting) = key.strip_prefix(OPTION_PREFIX) {
        return MenuSetting::parse(setting).map(MenuRole::Option);
    }
    match key {
        RESUME_KEY => Some(MenuRole::Resume),
        RESTART_KEY => Some(MenuRole::Restart),
        QUIT_KEY => Some(MenuRole::Quit),
        BACKDROP_KEY | PANEL_KEY | TITLE_KEY | HINT_KEY => Some(MenuRole::Decoration),
        _ => None,
    }
}

/// What the running platform and project can really do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MenuPlatform {
    /// Play inside the editor: the window and the frame pacing are the editor's.
    pub embedded: bool,
    /// Phone or tablet: no keyboard, no window modes, no process to quit.
    pub mobile: bool,
    pub ray_tracing: bool,
    pub languages: usize,
}

#[must_use]
pub fn role_available(role: MenuRole, platform: MenuPlatform) -> bool {
    match role {
        MenuRole::Option(setting) => setting.available(platform),
        MenuRole::Quit => !platform.mobile,
        _ => true,
    }
}

/// Per-element render state of the open game menu.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuItemView {
    pub hidden: bool,
    /// Current value of a setting row.
    pub value: Option<String>,
    pub selected_tab: bool,
    /// Replaces the authored position so hidden rows leave no gap.
    pub center_y: Option<f32>,
    /// `0..=1` entrance progress of the rows after a tab change.
    pub appear: f32,
}

impl Default for MenuItemView {
    fn default() -> Self {
        Self {
            hidden: false,
            value: None,
            selected_tab: false,
            center_y: None,
            appear: 1.0,
        }
    }
}

/// Reassigns the authored row positions (top first) to the visible rows.
/// `rows` is `(authored center_y, visible)`; the result is parallel to it.
#[must_use]
pub fn compact_rows(rows: &[(f32, bool)]) -> Vec<Option<f32>> {
    let mut slots: Vec<f32> = rows.iter().map(|(y, _)| *y).collect();
    slots.sort_by(|a, b| b.total_cmp(a));
    let mut order: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].1).collect();
    order.sort_by(|&a, &b| rows[b].0.total_cmp(&rows[a].0));
    let mut result = vec![None; rows.len()];
    for (slot, row) in slots.into_iter().zip(order) {
        result[row] = Some(slot);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_map_to_roles() {
        assert_eq!(
            menu_role("menu_tab_audio"),
            Some(MenuRole::Tab(MenuTab::Audio))
        );
        assert_eq!(
            menu_role("opt_vsync"),
            Some(MenuRole::Option(MenuSetting::Vsync))
        );
        assert_eq!(menu_role("menu_panel"), Some(MenuRole::Decoration));
        assert_eq!(menu_role("opt_nothing"), None);
        assert_eq!(menu_role("slot_1"), None);
    }

    #[test]
    fn unsupported_rows_are_unavailable() {
        let preview = MenuPlatform {
            embedded: true,
            ..MenuPlatform::default()
        };
        let mobile = MenuPlatform {
            mobile: true,
            ..MenuPlatform::default()
        };
        let option = MenuRole::Option;
        assert!(!role_available(option(MenuSetting::Fullscreen), preview));
        assert!(!role_available(option(MenuSetting::FpsLimit), preview));
        assert!(!role_available(option(MenuSetting::BindForward), mobile));
        assert!(!role_available(option(MenuSetting::Language), preview));
        assert!(!role_available(MenuRole::Quit, mobile));
        assert!(role_available(MenuRole::Quit, preview));
    }

    #[test]
    fn hidden_rows_leave_no_gap() {
        let rows = [(0.4, true), (0.2, false), (0.0, true)];
        assert_eq!(compact_rows(&rows), [Some(0.4), None, Some(0.2)]);
    }
}
