use super::style_props::{HudElementStyleProps, is_supported_button_shape_type};
use crate::player_ui::animation::HudElementAnimation;

#[test]
fn style_props_empty_only_when_no_field_is_set() {
    assert!(HudElementStyleProps::default().is_empty());
    assert!(
        !HudElementStyleProps {
            round: Some(4.0),
            ..Default::default()
        }
        .is_empty()
    );
    assert!(
        !HudElementStyleProps {
            font_path: Some(String::new()),
            ..Default::default()
        }
        .is_empty()
    );
}

#[test]
fn button_only_fields_exclude_font_path() {
    assert!(!HudElementStyleProps::default().has_button_only_fields());
    assert!(
        !HudElementStyleProps {
            font_path: Some("fonts/default.ttf".into()),
            ..Default::default()
        }
        .has_button_only_fields()
    );
    assert!(
        HudElementStyleProps {
            shape_type: Some("circle".into()),
            ..Default::default()
        }
        .has_button_only_fields()
    );
    assert!(
        HudElementStyleProps {
            texture_path: Some(String::new()),
            ..Default::default()
        }
        .has_button_only_fields()
    );
}

#[test]
fn state_color_fields_are_button_only_and_clearing_counts_as_change() {
    // Fijar un color de estado: cambio exclusivo de botón.
    let set_hover = HudElementStyleProps {
        hover_background_color: Some(Some([2.0, -1.0, 0.5, 1.0])),
        ..Default::default()
    };
    assert!(!set_hover.is_empty());
    assert!(set_hover.has_button_only_fields());

    // Limpiar un estado (`Some(None)`) también es un cambio de botón:
    // sin esto el macro lo rechazaría como "sin cambios" o en tipos no botón.
    let clear_pressed_text = HudElementStyleProps {
        pressed_text_color: Some(None),
        ..Default::default()
    };
    assert!(!clear_pressed_text.is_empty());
    assert!(clear_pressed_text.has_button_only_fields());

    for props in [
        HudElementStyleProps {
            pressed_background_color: Some(Some([0.0; 4])),
            ..Default::default()
        },
        HudElementStyleProps {
            hover_text_color: Some(None),
            ..Default::default()
        },
    ] {
        assert!(!props.is_empty());
        assert!(props.has_button_only_fields());
    }
}

#[test]
fn font_size_and_padding_are_font_metric_changes_not_button_only() {
    // Los comparten botón y elementos comunes con texto (text input,
    // select, radio): el macro los valida por tipo, no como solo-botón.
    let font_size = HudElementStyleProps {
        font_size: Some(42.0),
        ..Default::default()
    };
    assert!(!font_size.is_empty());
    assert!(!font_size.has_button_only_fields());
    assert!(font_size.has_font_metric_fields());
    let padding_y = HudElementStyleProps {
        padding_y: Some(8.0),
        ..Default::default()
    };
    assert!(!padding_y.is_empty());
    assert!(!padding_y.has_button_only_fields());
    assert!(padding_y.has_font_metric_fields());
    let padding_x = HudElementStyleProps {
        padding_x: Some(8.0),
        ..Default::default()
    };
    assert!(padding_x.has_font_metric_fields());

    let common = HudElementStyleProps {
        placeholder: Some("Nombre".into()),
        max_length: Some(20),
        read_only: Some(true),
        options: Some(vec!["A".into()]),
        selected_index: Some(0),
        ..Default::default()
    };
    assert!(!common.is_empty());
    assert!(!common.has_button_only_fields());
    assert!(!common.has_font_metric_fields());
}

#[test]
fn text_color_and_text_font_size_are_not_button_only() {
    // `text_color` lo comparten botón y caja de texto: no cuenta como
    // exclusivo de botón (el macro lo valida aparte para ambos tipos).
    let text_color = HudElementStyleProps {
        text_color: Some([0.25, 0.5, 0.75, 1.0]),
        ..Default::default()
    };
    assert!(!text_color.is_empty());
    assert!(!text_color.has_button_only_fields());
    assert!(!text_color.has_font_metric_fields());
    assert!(!text_color.has_padding_fields());

    // El padding sigue siendo ajeno a la caja de texto (el macro lo
    // rechaza para `text` aunque viaje con `font_size` válido).
    let padding = HudElementStyleProps {
        padding_x: Some(4.0),
        ..Default::default()
    };
    assert!(padding.has_padding_fields());
    assert!(padding.has_font_metric_fields());
}

#[test]
fn supported_button_shapes_match_render_branches() {
    for shape in ["rect", "circle", "diamond", "triangle"] {
        assert!(is_supported_button_shape_type(shape), "{shape}");
    }
    // "square" no tiene rama de render propia (caería al rect redondeado): fuera del catálogo.
    assert!(!is_supported_button_shape_type("square"));
    assert!(!is_supported_button_shape_type("hexagon"));
    assert!(!is_supported_button_shape_type(""));
}

#[test]
fn animation_fields_are_changes_without_being_button_only() {
    let props = HudElementStyleProps {
        animation: Some(HudElementAnimation::FadeIn),
        animation_duration: Some(0.6),
        animation_delay: Some(0.1),
        animation_loop: Some(true),
        ..Default::default()
    };
    assert!(!props.is_empty());
    assert!(props.has_animation_fields());
    assert!(!props.has_button_only_fields());
    assert!(!HudElementStyleProps::default().has_animation_fields());
}

#[test]
fn exit_animation_fields_are_changes_and_clamp_on_apply() {
    let props = HudElementStyleProps {
        exit_animation: Some(HudElementAnimation::FadeOut),
        exit_animation_duration: Some(100.0),
        exit_animation_delay: Some(-3.0),
        exit_animation_loop: Some(true),
        ..Default::default()
    };
    assert!(!props.is_empty());
    assert!(props.has_animation_fields());
    assert!(!props.has_button_only_fields());

    let mut animation = HudElementAnimation::None;
    let mut duration = crate::player_ui::DEFAULT_ANIMATION_DURATION;
    let mut delay = 0.0;
    let mut looping = false;
    let mut exit_animation = HudElementAnimation::None;
    let mut exit_duration = crate::player_ui::DEFAULT_ANIMATION_DURATION;
    let mut exit_delay = 0.0;
    let mut exit_looping = false;
    props.apply_animations_to(
        &mut animation,
        &mut duration,
        &mut delay,
        &mut looping,
        &mut exit_animation,
        &mut exit_duration,
        &mut exit_delay,
        &mut exit_looping,
    );
    assert_eq!(animation, HudElementAnimation::None);
    assert_eq!(exit_animation, HudElementAnimation::FadeOut);
    assert_eq!(exit_duration, crate::player_ui::ANIMATION_DURATION_RANGE.1);
    assert_eq!(exit_delay, crate::player_ui::ANIMATION_DELAY_RANGE.0);
    assert!(exit_looping);
}
