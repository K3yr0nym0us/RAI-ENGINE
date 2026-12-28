//! The game menu a new project starts with. Plain buttons: every colour, text,
//! position and animation is edited in the UI editor, and deleting one removes
//! that option from the menu.

use crate::player_ui::{
    HUD_REFERENCE_HEIGHT_PX, HUD_REFERENCE_WIDTH_PX, HudElementAnimation as Animation,
    PlayerUiButton, source_aspect_from_ndc_rect,
};

use super::{
    BACKDROP_KEY, HINT_KEY, MenuSetting, MenuTab, OPTION_PREFIX, PANEL_KEY, QUIT_KEY, RESTART_KEY,
    RESUME_KEY, TAB_PREFIX, TITLE_KEY, game_text,
};

const ACCENT: [f32; 4] = [0.30, 0.66, 1.0, 1.0];
const ROW_TOP: f32 = 0.37;
const ROW_STEP: f32 = 0.114;
/// Lowest row centre; a long tab tightens its rows to stay above it.
const ROW_BOTTOM: f32 = -0.54;

struct Look {
    fill: [f32; 4],
    hover: Option<[f32; 4]>,
    pressed: Option<[f32; 4]>,
    text: [f32; 4],
    border: f32,
    round: f32,
    font: f32,
    enter: (Animation, f32, f32),
}

const PLAIN: Look = Look {
    fill: [0.0, 0.0, 0.0, 0.0],
    hover: None,
    pressed: None,
    text: [0.95, 0.97, 1.0, 1.0],
    border: 0.0,
    round: 14.0,
    font: 28.0,
    enter: (Animation::FadeIn, 0.22, 0.0),
};

const ROW: Look = Look {
    fill: [1.0, 1.0, 1.0, 0.045],
    hover: Some([0.30, 0.66, 1.0, 0.20]),
    pressed: Some([0.30, 0.66, 1.0, 0.34]),
    ..PLAIN
};

fn button(
    id: u32,
    role: String,
    text: &'static str,
    rect: [f32; 4],
    z: i32,
    look: Look,
) -> PlayerUiButton {
    let [center_x, center_y, width, height] = rect;
    let (animation, animation_duration, animation_delay) = look.enter;
    PlayerUiButton {
        id,
        label: String::new(),
        role,
        visible: true,
        script_rhai: String::new(),
        shape_type: "rect".to_string(),
        round: look.round,
        background_color: look.fill,
        texture_path: None,
        transparency_background: 1.0,
        text: if text.is_empty() {
            crate::i18n::TextValue::literal("")
        } else {
            game_text(text)
        },
        text_color: look.text,
        transparency_text: 1.0,
        hover_background_color: look.hover,
        pressed_background_color: look.pressed,
        hover_text_color: None,
        pressed_text_color: None,
        hover_sound: String::new(),
        select_sound: String::new(),
        font_path: String::new(),
        font_name: String::new(),
        font_size: look.font,
        padding_x: 16.0,
        padding_y: 8.0,
        border_color: [ACCENT[0], ACCENT[1], ACCENT[2], 0.35],
        border_weight: look.border,
        center_x,
        center_y,
        width,
        height,
        source_aspect: source_aspect_from_ndc_rect(
            width,
            height,
            HUD_REFERENCE_WIDTH_PX,
            HUD_REFERENCE_HEIGHT_PX,
        ),
        z_index: z,
        locked: false,
        animation,
        animation_duration,
        animation_delay,
        animation_loop: false,
        exit_animation: Animation::FadeOut,
        exit_animation_duration: 0.16,
        exit_animation_delay: 0.0,
        exit_animation_loop: false,
    }
}

const fn setting_text(setting: MenuSetting) -> &'static str {
    match setting {
        MenuSetting::Quality => "menu.quality",
        MenuSetting::Textures => "menu.textures",
        MenuSetting::Shadows => "menu.shadows",
        MenuSetting::Reflections => "menu.reflections",
        MenuSetting::Antialiasing => "menu.antialiasing",
        MenuSetting::FpsLimit => "menu.fps_limit",
        MenuSetting::Vsync => "menu.vsync",
        MenuSetting::Fullscreen => "menu.fullscreen",
        MenuSetting::MasterVolume => "menu.master_volume",
        MenuSetting::UiVolume => "menu.ui_volume",
        MenuSetting::Sensitivity => "menu.sensitivity",
        MenuSetting::InvertY => "menu.invert_y",
        MenuSetting::BindForward => "menu.bind_forward",
        MenuSetting::BindBack => "menu.bind_back",
        MenuSetting::BindLeft => "menu.bind_left",
        MenuSetting::BindRight => "menu.bind_right",
        MenuSetting::BindSprint => "menu.bind_sprint",
        MenuSetting::BindJump => "menu.bind_jump",
        MenuSetting::BindCrouch => "menu.bind_crouch",
        MenuSetting::BindAim => "menu.bind_aim",
        MenuSetting::BindInteract => "menu.bind_interact",
        MenuSetting::Language => "menu.language",
        MenuSetting::Hud => "menu.hud",
        MenuSetting::Fov => "menu.fov",
        MenuSetting::UiMotion => "menu.ui_motion",
    }
}

const fn tab_text(tab: MenuTab) -> &'static str {
    match tab {
        MenuTab::Graphics => "menu.tab.graphics",
        MenuTab::Audio => "menu.tab.audio",
        MenuTab::Controls => "menu.tab.controls",
        MenuTab::Game => "menu.tab.game",
    }
}

/// Elements in keyboard focus order: tabs, rows, actions.
#[must_use]
pub fn default_game_menu(first_id: u32, flat: bool) -> Vec<PlayerUiButton> {
    let mut buttons = Vec::new();
    let mut id = first_id;
    let mut push = |role: String, text, rect, z, look| {
        buttons.push(button(id, role, text, rect, z, look));
        id += 1;
    };

    push(
        BACKDROP_KEY.into(),
        "",
        [0.0, 0.0, 2.0, 2.0],
        0,
        Look {
            fill: [0.0, 0.01, 0.03, 0.62],
            round: 0.0,
            enter: (Animation::FadeIn, 0.2, 0.0),
            ..PLAIN
        },
    );
    push(
        PANEL_KEY.into(),
        "",
        [0.0, 0.0, 1.14, 1.72],
        1,
        Look {
            fill: [0.035, 0.05, 0.085, 0.96],
            border: 1.5,
            round: 26.0,
            enter: (Animation::ScaleIn, 0.24, 0.0),
            ..PLAIN
        },
    );
    push(
        TITLE_KEY.into(),
        "menu.title",
        [0.0, 0.73, 0.9, 0.11],
        2,
        Look {
            font: 46.0,
            enter: (Animation::SlideInFromBottom, 0.26, 0.03),
            ..PLAIN
        },
    );

    for (index, tab) in MenuTab::ALL.into_iter().enumerate() {
        push(
            format!("{TAB_PREFIX}{}", tab.id()),
            tab_text(tab),
            [-0.39 + 0.26 * index as f32, 0.565, 0.25, 0.10],
            3,
            Look {
                hover: ROW.hover,
                pressed: ROW.pressed,
                text: [0.72, 0.78, 0.90, 1.0],
                enter: (Animation::FadeIn, 0.2, 0.05 + 0.02 * index as f32),
                ..PLAIN
            },
        );
    }

    for tab in MenuTab::ALL {
        let rows: Vec<_> = MenuSetting::ALL
            .into_iter()
            .filter(|s| s.tab() == tab && (!flat || s.flat_supported()))
            .collect();
        let step =
            ROW_STEP.min((ROW_TOP - ROW_BOTTOM) / rows.len().saturating_sub(1).max(1) as f32);
        for (index, setting) in rows.into_iter().enumerate() {
            push(
                format!("{OPTION_PREFIX}{}", setting.id()),
                match setting {
                    // On a flat plane W and S move up and down.
                    MenuSetting::BindForward if flat => "menu.bind_up",
                    MenuSetting::BindBack if flat => "menu.bind_down",
                    _ => setting_text(setting),
                },
                [
                    0.0,
                    ROW_TOP - step * index as f32,
                    1.04,
                    0.098_f32.min(step - 0.012),
                ],
                4,
                Look {
                    enter: (
                        Animation::SlideInFromBottom,
                        0.24,
                        0.06 + 0.018 * index as f32,
                    ),
                    ..ROW
                },
            );
        }
    }

    let actions = [
        (RESUME_KEY, "menu.resume", -0.35, [0.30, 0.66, 1.0, 0.82]),
        (RESTART_KEY, "menu.restart", 0.0, [1.0, 1.0, 1.0, 0.09]),
        (QUIT_KEY, "menu.quit", 0.35, [0.82, 0.24, 0.30, 0.55]),
    ];
    for (key, text, x, fill) in actions {
        push(
            key.into(),
            text,
            [x, -0.66, 0.33, 0.11],
            5,
            Look {
                fill,
                hover: Some([fill[0], fill[1], fill[2], (fill[3] + 0.18).min(1.0)]),
                pressed: ROW.pressed,
                enter: (Animation::SlideInFromBottom, 0.26, 0.12),
                ..PLAIN
            },
        );
    }
    push(
        HINT_KEY.into(),
        "menu.hint",
        [0.0, -0.79, 1.08, 0.07],
        6,
        Look {
            text: [0.55, 0.62, 0.74, 1.0],
            font: 19.0,
            enter: (Animation::FadeIn, 0.3, 0.15),
            ..PLAIN
        },
    );
    buttons
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player_ui::game_menu::{MenuRole, menu_role};

    #[test]
    fn a_flat_game_gets_only_the_rows_it_can_honour() {
        for button in default_game_menu(1, true) {
            if let Some(MenuRole::Option(setting)) = menu_role(&button.role) {
                assert!(setting.flat_supported(), "{setting:?}");
            }
        }
    }

    #[test]
    fn every_setting_has_a_row_with_a_translated_label() {
        let buttons = default_game_menu(10, false);
        for setting in MenuSetting::ALL {
            assert!(
                buttons
                    .iter()
                    .any(|b| menu_role(&b.role) == Some(MenuRole::Option(setting))),
                "{setting:?}"
            );
        }
        let mut ids: Vec<u32> = buttons.iter().map(|b| b.id).collect();
        ids.dedup();
        assert_eq!(ids.len(), buttons.len());
        for button in &buttons {
            assert!(menu_role(&button.role).is_some(), "{}", button.role);
            assert!(!button.text.source_text().starts_with("menu."));
        }
    }
}
