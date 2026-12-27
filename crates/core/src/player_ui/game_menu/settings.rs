//! Player settings: what each row offers and how the choices are stored.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use super::MenuPlatform;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuTab {
    #[default]
    Graphics,
    Audio,
    Controls,
    Game,
}

impl MenuTab {
    pub const ALL: [Self; 4] = [Self::Graphics, Self::Audio, Self::Controls, Self::Game];

    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Graphics => "graphics",
            Self::Audio => "audio",
            Self::Controls => "controls",
            Self::Game => "game",
        }
    }

    #[must_use]
    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.id() == id)
    }
}

/// How a value is shown: a built-in message or text that needs no translation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValueText {
    Message(&'static str),
    Plain(String),
}

/// Movement actions of the play character that can be rebound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Forward,
    Back,
    Left,
    Right,
    Sprint,
    Jump,
    Crouch,
    Aim,
    Interact,
}

impl KeyAction {
    pub const ALL: [Self; 9] = [
        Self::Forward,
        Self::Back,
        Self::Left,
        Self::Right,
        Self::Sprint,
        Self::Jump,
        Self::Crouch,
        Self::Aim,
        Self::Interact,
    ];

    /// The key the game logic expects, and the default binding.
    #[must_use]
    pub const fn game_key(self) -> &'static str {
        match self {
            Self::Forward => "W",
            Self::Back => "S",
            Self::Left => "A",
            Self::Right => "D",
            Self::Sprint => "SHIFT",
            Self::Jump => "SPACE",
            Self::Crouch => "CTRL",
            Self::Aim => "MOUSE_RIGHT",
            Self::Interact => "E",
        }
    }

    #[must_use]
    pub const fn setting(self) -> MenuSetting {
        match self {
            Self::Forward => MenuSetting::BindForward,
            Self::Back => MenuSetting::BindBack,
            Self::Left => MenuSetting::BindLeft,
            Self::Right => MenuSetting::BindRight,
            Self::Sprint => MenuSetting::BindSprint,
            Self::Jump => MenuSetting::BindJump,
            Self::Crouch => MenuSetting::BindCrouch,
            Self::Aim => MenuSetting::BindAim,
            Self::Interact => MenuSetting::BindInteract,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuSetting {
    Quality,
    Textures,
    Shadows,
    Reflections,
    Antialiasing,
    FpsLimit,
    Vsync,
    Fullscreen,
    MasterVolume,
    UiVolume,
    Sensitivity,
    InvertY,
    BindForward,
    BindBack,
    BindLeft,
    BindRight,
    BindSprint,
    BindJump,
    BindCrouch,
    BindAim,
    BindInteract,
    Language,
    Hud,
    Fov,
    UiMotion,
}

const TIERS: &[&str] = &["low", "medium", "high", "ultra"];
const ON_OFF: &[&str] = &["off", "on"];
const VOLUMES: &[&str] = &[
    "0", "10", "20", "30", "40", "50", "60", "70", "80", "90", "100",
];
const SENSITIVITIES: &[&str] = &[
    "25", "50", "75", "100", "125", "150", "175", "200", "250", "300",
];
const FPS_LIMITS: &[&str] = &["30", "60", "90", "120", "144", "240", "0"];
/// Vertical field of view in degrees.
const FOVS: &[&str] = &["40", "45", "50", "55", "60", "65", "70", "75", "80", "85"];

impl MenuSetting {
    pub const ALL: [Self; 25] = [
        Self::Quality,
        Self::Textures,
        Self::Shadows,
        Self::Reflections,
        Self::Antialiasing,
        Self::FpsLimit,
        Self::Vsync,
        Self::Fullscreen,
        Self::MasterVolume,
        Self::UiVolume,
        Self::Sensitivity,
        Self::InvertY,
        Self::BindForward,
        Self::BindBack,
        Self::BindLeft,
        Self::BindRight,
        Self::BindSprint,
        Self::BindJump,
        Self::BindCrouch,
        Self::BindAim,
        Self::BindInteract,
        Self::Language,
        Self::Hud,
        Self::Fov,
        Self::UiMotion,
    ];

    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Quality => "quality",
            Self::Textures => "textures",
            Self::Shadows => "shadows",
            Self::Reflections => "reflections",
            Self::Antialiasing => "antialiasing",
            Self::FpsLimit => "fps_limit",
            Self::Vsync => "vsync",
            Self::Fullscreen => "fullscreen",
            Self::MasterVolume => "master_volume",
            Self::UiVolume => "ui_volume",
            Self::Sensitivity => "sensitivity",
            Self::InvertY => "invert_y",
            Self::BindForward => "bind_forward",
            Self::BindBack => "bind_back",
            Self::BindLeft => "bind_left",
            Self::BindRight => "bind_right",
            Self::BindSprint => "bind_sprint",
            Self::BindJump => "bind_jump",
            Self::BindCrouch => "bind_crouch",
            Self::BindAim => "bind_aim",
            Self::BindInteract => "bind_interact",
            Self::Language => "language",
            Self::Hud => "hud",
            Self::Fov => "fov",
            Self::UiMotion => "ui_motion",
        }
    }

    #[must_use]
    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|setting| setting.id() == id)
    }

    #[must_use]
    pub const fn tab(self) -> MenuTab {
        match self {
            Self::Quality
            | Self::Textures
            | Self::Shadows
            | Self::Reflections
            | Self::Antialiasing
            | Self::FpsLimit
            | Self::Vsync
            | Self::Fullscreen => MenuTab::Graphics,
            Self::MasterVolume | Self::UiVolume => MenuTab::Audio,
            Self::Sensitivity
            | Self::InvertY
            | Self::BindForward
            | Self::BindBack
            | Self::BindLeft
            | Self::BindRight
            | Self::BindSprint
            | Self::BindJump
            | Self::BindCrouch
            | Self::BindAim
            | Self::BindInteract => MenuTab::Controls,
            Self::Language | Self::Hud | Self::Fov | Self::UiMotion => MenuTab::Game,
        }
    }

    #[must_use]
    pub fn key_action(self) -> Option<KeyAction> {
        KeyAction::ALL
            .into_iter()
            .find(|action| action.setting() == self)
    }

    #[must_use]
    pub fn available(self, platform: MenuPlatform) -> bool {
        if platform.flat && !self.flat_supported() {
            return false;
        }
        match self {
            // The editor owns the window, its pacing and its swapchain.
            Self::Fullscreen | Self::FpsLimit => !platform.embedded && !platform.mobile,
            Self::Vsync => !platform.embedded,
            Self::Language => platform.languages > 1,
            setting => setting.key_action().is_none_or(|action| {
                !platform.mobile && platform.unused_keys & (1 << action as u8) == 0
            }),
        }
    }

    /// Whether the 2D engine has anything behind this row.
    #[must_use]
    pub const fn flat_supported(self) -> bool {
        !matches!(
            self,
            Self::Quality
                | Self::Textures
                | Self::Shadows
                | Self::Reflections
                | Self::Antialiasing
                | Self::Fov
                | Self::Sensitivity
                | Self::InvertY
                | Self::BindCrouch
                | Self::BindAim
                | Self::BindInteract
        )
    }

    /// Selectable values. Languages and key bindings are not a fixed list.
    #[must_use]
    pub fn choices(self, platform: MenuPlatform) -> &'static [&'static str] {
        match self {
            Self::Quality | Self::Textures | Self::Shadows => TIERS,
            Self::Reflections if platform.ray_tracing => &["off", "ssr", "rt"],
            Self::Reflections => &["off", "ssr"],
            Self::Antialiasing | Self::Vsync | Self::Fullscreen | Self::InvertY | Self::Hud => {
                ON_OFF
            }
            Self::FpsLimit => FPS_LIMITS,
            Self::MasterVolume | Self::UiVolume => VOLUMES,
            Self::Sensitivity => SENSITIVITIES,
            Self::Fov => FOVS,
            Self::UiMotion => &["full", "reduced"],
            _ => &[],
        }
    }

    /// Sliders stop at their ends; the other rows go round.
    #[must_use]
    pub const fn wraps(self) -> bool {
        !matches!(
            self,
            Self::MasterVolume | Self::UiVolume | Self::Sensitivity | Self::Fov
        )
    }

    #[must_use]
    pub fn value_text(self, value: &str) -> ValueText {
        let message = match (self, value) {
            (Self::Antialiasing, "on") => "menu.value.taa",
            (_, "on") => "menu.value.on",
            (_, "off") => "menu.value.off",
            (_, "low") => "menu.value.low",
            (_, "medium") => "menu.value.medium",
            (_, "high") => "menu.value.high",
            (_, "ultra") => "menu.value.ultra",
            (_, "custom") => "menu.value.custom",
            (_, "ssr") => "menu.value.ssr",
            (_, "rt") => "menu.value.rt",
            (_, "full") => "menu.value.full",
            (_, "reduced") => "menu.value.reduced",
            (Self::FpsLimit, "0") => "menu.value.unlimited",
            _ => {
                return ValueText::Plain(match self {
                    Self::MasterVolume | Self::UiVolume | Self::Sensitivity => format!("{value} %"),
                    Self::Fov => format!("{value}°"),
                    _ => value.to_string(),
                });
            }
        };
        ValueText::Message(message)
    }
}

/// Next value of a row. A value outside the list jumps to the nearest end in
/// the direction of travel (or the closest number).
#[must_use]
pub fn step_choice(choices: &[&str], current: &str, direction: i32, wraps: bool) -> Option<String> {
    if choices.is_empty() {
        return None;
    }
    let len = choices.len() as i32;
    let next = match choices.iter().position(|choice| *choice == current) {
        Some(index) if wraps => (index as i32 + direction).rem_euclid(len),
        Some(index) => (index as i32 + direction).clamp(0, len - 1),
        None => match current.parse::<f32>() {
            Ok(number) => {
                let values = choices.iter().enumerate().filter_map(|(index, choice)| {
                    choice
                        .parse::<f32>()
                        .ok()
                        .map(|value| (index as i32, value))
                });
                let mut ahead: Vec<(i32, f32)> = values
                    .filter(|(_, value)| (*value - number) * direction as f32 > 0.0)
                    .collect();
                ahead.sort_by(|a, b| (a.1 - number).abs().total_cmp(&(b.1 - number).abs()));
                ahead
                    .first()
                    .map_or(if direction > 0 { len - 1 } else { 0 }, |v| v.0)
            }
            Err(_) if direction > 0 => 0,
            Err(_) => len - 1,
        },
    };
    Some(choices[next as usize].to_string())
}

const MAX_SETTINGS_BYTES: u64 = 16 * 1024;

/// Only what the player changed; everything else follows the project.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerSettings {
    pub values: BTreeMap<String, String>,
}

impl PlayerSettings {
    #[must_use]
    pub fn get(&self, setting: MenuSetting) -> Option<&str> {
        self.values.get(setting.id()).map(String::as_str)
    }

    pub fn set(&mut self, setting: MenuSetting, value: impl Into<String>) {
        self.values.insert(setting.id().to_string(), value.into());
    }

    /// Unreadable, oversized or malformed files mean "nothing changed yet".
    #[must_use]
    pub fn load(path: &Path) -> Self {
        let mut text = String::new();
        let read = std::fs::File::open(path)
            .and_then(|file| file.take(MAX_SETTINGS_BYTES).read_to_string(&mut text));
        if read.is_err() {
            return Self::default();
        }
        let values = serde_json::from_str::<BTreeMap<String, String>>(&text)
            .unwrap_or_default()
            .into_iter()
            .filter(|(key, value)| MenuSetting::parse(key).is_some() && value.len() <= 64)
            .collect();
        Self { values }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let text = serde_json::to_string_pretty(&self.values).map_err(|error| error.to_string())?;
        std::fs::write(path, text).map_err(|error| error.to_string())
    }
}

#[must_use]
pub fn bound_key(settings: &PlayerSettings, action: KeyAction) -> String {
    settings
        .get(action.setting())
        .unwrap_or_else(|| action.game_key())
        .to_string()
}

/// The key a player presses for what the game calls `key`.
#[must_use]
pub fn displayed_key(settings: &PlayerSettings, key: &str) -> String {
    KeyAction::ALL
        .into_iter()
        .find(|action| action.game_key().eq_ignore_ascii_case(key))
        .map_or_else(|| key.to_string(), |action| bound_key(settings, action))
}

/// Binds `key` to `action`; the action that held it takes the old key.
pub fn bind_key(settings: &mut PlayerSettings, action: KeyAction, key: &str) {
    let previous = bound_key(settings, action);
    for other in KeyAction::ALL {
        if other != action && bound_key(settings, other) == key {
            settings.set(other.setting(), previous.clone());
        }
    }
    settings.set(action.setting(), key);
}

/// The key the game should receive for a pressed key, `None` when the player
/// moved that action elsewhere.
#[must_use]
pub fn remap_key(settings: &PlayerSettings, pressed: &str) -> Option<String> {
    if let Some(action) = KeyAction::ALL
        .into_iter()
        .find(|action| bound_key(settings, *action) == pressed)
    {
        return Some(action.game_key().to_string());
    }
    let replaced = KeyAction::ALL
        .into_iter()
        .any(|action| action.game_key() == pressed);
    (!replaced).then(|| pressed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_cycle_and_sliders_stop_at_their_ends() {
        assert_eq!(step_choice(TIERS, "ultra", 1, true).as_deref(), Some("low"));
        assert_eq!(
            step_choice(VOLUMES, "100", 1, false).as_deref(),
            Some("100")
        );
        assert_eq!(step_choice(FOVS, "47", 1, false).as_deref(), Some("50"));
        assert_eq!(step_choice(FOVS, "47", -1, false).as_deref(), Some("45"));
        assert_eq!(
            step_choice(TIERS, "custom", 1, true).as_deref(),
            Some("low")
        );
    }

    #[test]
    fn rebinding_swaps_and_releases_the_old_key() {
        let mut settings = PlayerSettings::default();
        assert_eq!(remap_key(&settings, "W").as_deref(), Some("W"));
        bind_key(&mut settings, KeyAction::Forward, "UP");
        assert_eq!(remap_key(&settings, "UP").as_deref(), Some("W"));
        assert_eq!(remap_key(&settings, "W"), None);
        assert_eq!(remap_key(&settings, "F").as_deref(), Some("F"));
        bind_key(&mut settings, KeyAction::Jump, "UP");
        assert_eq!(bound_key(&settings, KeyAction::Forward), "SPACE");
        assert_eq!(remap_key(&settings, "UP").as_deref(), Some("SPACE"));
    }

    #[test]
    fn settings_survive_a_round_trip_and_ignore_garbage() {
        let dir = std::env::temp_dir().join(format!("rai-menu-settings-{}", std::process::id()));
        let path = dir.join("player_settings.json");
        let mut settings = PlayerSettings::default();
        settings.set(MenuSetting::Vsync, "off");
        settings.save(&path).expect("save");
        assert_eq!(PlayerSettings::load(&path), settings);
        std::fs::write(&path, r#"{"vsync":"on","unknown":"x"}"#).expect("write");
        assert_eq!(PlayerSettings::load(&path).values.len(), 1);
        std::fs::write(&path, "not json").expect("write");
        assert_eq!(PlayerSettings::load(&path), PlayerSettings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
