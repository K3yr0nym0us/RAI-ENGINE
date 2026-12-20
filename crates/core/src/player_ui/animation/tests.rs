use super::*;
use crate::player_ui::HudLayerKind;

fn cfg(animation: HudElementAnimation) -> HudAnimationConfig {
    HudAnimationConfig {
        animation,
        duration: 1.0,
        delay: 0.0,
        looping: false,
    }
}

fn close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 1e-5,
        "esperado {expected}, obtenido {actual}"
    );
}

#[test]
fn none_and_zero_duration_are_identity() {
    for anim in HudElementAnimation::ALL {
        let zero = HudAnimationConfig {
            duration: 0.0,
            ..cfg(anim)
        };
        assert!(animation_transform(zero, 0.5).is_identity(), "{anim:?}");
        let negative = HudAnimationConfig {
            duration: -1.0,
            ..cfg(anim)
        };
        assert!(animation_transform(negative, 0.5).is_identity(), "{anim:?}");
    }
    assert!(animation_transform(cfg(HudElementAnimation::None), 0.5).is_identity());
}

#[test]
fn fade_in_out_endpoints_and_midpoint() {
    let fade_in = cfg(HudElementAnimation::FadeIn);
    close(animation_transform(fade_in, 0.0).alpha, 0.0);
    close(animation_transform(fade_in, 0.5).alpha, 0.5);
    close(animation_transform(fade_in, 1.0).alpha, 1.0);
    close(animation_transform(fade_in, 2.0).alpha, 1.0);

    let fade_out = cfg(HudElementAnimation::FadeOut);
    close(animation_transform(fade_out, 0.0).alpha, 1.0);
    close(animation_transform(fade_out, 0.5).alpha, 0.5);
    close(animation_transform(fade_out, 1.0).alpha, 0.0);
    close(animation_transform(fade_out, 2.0).alpha, 0.0);
}

#[test]
fn slide_and_scale_midpoints() {
    let slide = cfg(HudElementAnimation::SlideInFromBottom);
    let start = animation_transform(slide, 0.0);
    close(start.offset_y_px, 48.0);
    close(start.alpha, 0.0);
    let mid = animation_transform(slide, 0.5);
    close(mid.offset_y_px, 24.0);
    close(mid.alpha, 0.5);
    let end = animation_transform(slide, 1.0);
    close(end.offset_y_px, 0.0);
    close(end.alpha, 1.0);

    let scale = cfg(HudElementAnimation::ScaleIn);
    close(animation_transform(scale, 0.0).scale, 0.6);
    close(animation_transform(scale, 0.5).scale, 0.8);
    close(animation_transform(scale, 1.0).scale, 1.0);
    close(animation_transform(scale, 0.5).alpha, 0.5);
}

#[test]
fn delay_freezes_the_initial_state() {
    let delayed = HudAnimationConfig {
        delay: 0.5,
        ..cfg(HudElementAnimation::FadeIn)
    };
    close(animation_transform(delayed, 0.0).alpha, 0.0);
    close(animation_transform(delayed, 0.5).alpha, 0.0);
    close(animation_transform(delayed, 1.0).alpha, 0.5);
    close(animation_transform(delayed, 1.5).alpha, 1.0);
}

#[test]
fn loop_wraps_the_phase() {
    let looping = HudAnimationConfig {
        delay: 0.5,
        looping: true,
        ..cfg(HudElementAnimation::FadeIn)
    };
    // t = delay + duración + mitad → mitad del segundo ciclo.
    close(animation_transform(looping, 2.0).alpha, 0.5);
    close(animation_transform(looping, 1.5).alpha, 0.0);
    let once = cfg(HudElementAnimation::FadeIn);
    close(animation_transform(once, 2.0).alpha, 1.0);
}

#[test]
fn pulse_and_float_are_periodic() {
    let pulse = cfg(HudElementAnimation::Pulse);
    close(animation_transform(pulse, 0.0).scale, 1.0);
    close(animation_transform(pulse, 0.0).alpha, 1.0);
    close(animation_transform(pulse, 0.25).scale, 1.08);
    close(animation_transform(pulse, 0.5).alpha, 0.8);
    close(animation_transform(pulse, 0.5).scale, 1.0);
    assert!(animation_transform(pulse, 1.0).is_identity());

    let float = cfg(HudElementAnimation::Float);
    close(animation_transform(float, 0.0).offset_y_px, 0.0);
    close(animation_transform(float, 0.25).offset_y_px, 8.0);
    close(animation_transform(float, 0.5).offset_y_px, 0.0);
    close(animation_transform(float, 0.75).offset_y_px, -8.0);
    assert!(animation_transform(float, 1.0).is_identity());

    let looping = HudAnimationConfig {
        looping: true,
        ..cfg(HudElementAnimation::Float)
    };
    close(animation_transform(looping, 1.25).offset_y_px, 8.0);
    close(animation_transform(looping, 2.75).offset_y_px, -8.0);
}

#[test]
fn catalog_keys_roundtrip() {
    for anim in HudElementAnimation::ALL {
        assert_eq!(HudElementAnimation::parse(anim.as_str()), Some(anim));
    }
    assert_eq!(HudElementAnimation::ALL.len(), 7);
    assert_eq!(HudElementAnimation::parse("desconocida"), None);
}

#[test]
fn clamped_config_respects_ranges() {
    let fixed = HudAnimationConfig {
        animation: HudElementAnimation::Pulse,
        duration: 100.0,
        delay: -3.0,
        looping: true,
    }
    .clamped();
    close(fixed.duration, ANIMATION_DURATION_RANGE.1);
    close(fixed.delay, ANIMATION_DELAY_RANGE.0);
    let nan = HudAnimationConfig {
        duration: f32::NAN,
        delay: f32::INFINITY,
        ..HudAnimationConfig::default()
    }
    .clamped();
    close(nan.duration, DEFAULT_ANIMATION_DURATION);
    close(nan.delay, DEFAULT_ANIMATION_DELAY);
}

fn enter_cfg(animation: HudElementAnimation, duration: f32) -> HudAnimationConfig {
    HudAnimationConfig {
        animation,
        duration,
        delay: 0.0,
        looping: false,
    }
}

fn exit_cfg(animation: HudElementAnimation, duration: f32) -> HudAnimationConfig {
    HudAnimationConfig {
        animation,
        duration,
        delay: 0.0,
        looping: false,
    }
}

#[test]
fn state_enters_then_settles_and_exits_before_hiding() {
    let enter = enter_cfg(HudElementAnimation::FadeIn, 1.0);
    let exit = exit_cfg(HudElementAnimation::FadeOut, 0.5);
    let mut s = HudElementAnimState::default();
    assert_eq!(s.phase, HudAnimationPhase::Hidden);
    assert!(!s.is_drawn());

    s.advance(true, enter, exit, 0.0);
    assert_eq!(s.phase, HudAnimationPhase::Entering);
    assert!(s.is_drawn() && s.is_interactive());
    close(s.transform(enter, exit).alpha, 0.0);

    s.advance(true, enter, exit, 0.5);
    assert_eq!(s.phase, HudAnimationPhase::Entering);
    close(s.transform(enter, exit).alpha, 0.5);

    s.advance(true, enter, exit, 0.5);
    assert_eq!(s.phase, HudAnimationPhase::Shown);
    assert!(s.transform(enter, exit).is_identity());

    // Ocultar: la salida se dibuja hasta completar duración+retraso.
    s.advance(false, enter, exit, 0.0);
    assert_eq!(s.phase, HudAnimationPhase::Exiting);
    assert!(s.is_drawn() && !s.is_interactive());
    close(s.transform(enter, exit).alpha, 1.0);
    s.advance(false, enter, exit, 0.25);
    assert_eq!(s.phase, HudAnimationPhase::Exiting);
    close(s.transform(enter, exit).alpha, 0.5);
    s.advance(false, enter, exit, 0.25);
    assert_eq!(s.phase, HudAnimationPhase::Hidden);
    assert!(!s.is_drawn());
}

#[test]
fn no_exit_animation_hides_immediately_without_blocking() {
    let enter = enter_cfg(HudElementAnimation::None, 1.0);
    let exit = exit_cfg(HudElementAnimation::None, 1.0);
    let mut s = HudElementAnimState::default();
    s.advance(true, enter, exit, 0.0);
    assert_eq!(s.phase, HudAnimationPhase::Shown);
    s.advance(false, enter, exit, 0.0);
    assert_eq!(s.phase, HudAnimationPhase::Hidden);
    assert!(!s.is_drawn());
    // Reaparecer vuelve a mostrarlo.
    s.advance(true, enter, exit, 0.0);
    assert_eq!(s.phase, HudAnimationPhase::Shown);
}

#[test]
fn invalid_duration_or_none_skips_enter() {
    for cfg in [
        enter_cfg(HudElementAnimation::None, 1.0),
        enter_cfg(HudElementAnimation::FadeIn, 0.0),
        enter_cfg(HudElementAnimation::FadeIn, f32::NAN),
    ] {
        let mut s = HudElementAnimState::default();
        s.advance(true, cfg, HudAnimationConfig::default(), 0.016);
        assert_eq!(s.phase, HudAnimationPhase::Shown, "{cfg:?}");
    }
}

#[test]
fn exit_animation_always_completes_even_if_loop_flag_set() {
    let enter = enter_cfg(HudElementAnimation::None, 1.0);
    let exit = HudAnimationConfig {
        looping: true,
        ..exit_cfg(HudElementAnimation::FadeOut, 0.5)
    };
    let mut s = HudElementAnimState {
        phase: HudAnimationPhase::Shown,
        elapsed: 0.0,
    };
    s.advance(false, enter, exit, 0.0);
    assert_eq!(s.phase, HudAnimationPhase::Exiting);
    // A mitad de la salida el loop se ignora: transform de un solo pase.
    s.advance(false, enter, exit, 0.25);
    close(s.transform(enter, exit).alpha, 0.5);
    s.advance(false, enter, exit, 0.25);
    assert_eq!(s.phase, HudAnimationPhase::Hidden);
}

#[test]
fn exit_delay_keeps_initial_state_then_completes() {
    let enter = enter_cfg(HudElementAnimation::None, 1.0);
    let exit = HudAnimationConfig {
        delay: 0.5,
        ..exit_cfg(HudElementAnimation::FadeOut, 0.5)
    };
    let mut s = HudElementAnimState {
        phase: HudAnimationPhase::Shown,
        elapsed: 0.0,
    };
    s.advance(false, enter, exit, 0.0);
    close(s.transform(enter, exit).alpha, 1.0);
    s.advance(false, enter, exit, 0.5);
    assert_eq!(s.phase, HudAnimationPhase::Exiting);
    close(s.transform(enter, exit).alpha, 1.0);
    s.advance(false, enter, exit, 0.25);
    close(s.transform(enter, exit).alpha, 0.5);
    s.advance(false, enter, exit, 0.25);
    assert_eq!(s.phase, HudAnimationPhase::Hidden);
}

#[test]
fn looping_enter_stays_animating_until_hidden_and_can_be_interrupted() {
    let enter = HudAnimationConfig {
        looping: true,
        ..enter_cfg(HudElementAnimation::Float, 1.0)
    };
    let exit = exit_cfg(HudElementAnimation::FadeOut, 0.5);
    let mut s = HudElementAnimState::default();
    s.advance(true, enter, exit, 0.0);
    for _ in 0..20 {
        s.advance(true, enter, exit, 0.1);
    }
    assert_eq!(s.phase, HudAnimationPhase::Entering);
    assert!(s.is_animating());
    // Interrumpir a mitad de entrada arranca la salida.
    s.advance(false, enter, exit, 0.0);
    assert_eq!(s.phase, HudAnimationPhase::Exiting);
    // Reaparecer durante la salida reinicia la entrada.
    s.advance(true, enter, exit, 0.0);
    assert_eq!(s.phase, HudAnimationPhase::Entering);
}

#[test]
fn animation_fields_deserialize_legacy_single_animation_as_enter() {
    let legacy: HudElementAnimationFields = serde_json::from_value(serde_json::json!({
        "animation": "fade_in",
        "animation_duration": 1.2,
        "animation_delay": 0.2,
        "animation_loop": true
    }))
    .expect("legacy fields must deserialize");
    assert_eq!(legacy.animation, HudElementAnimation::FadeIn);
    close(legacy.animation_duration, 1.2);
    close(legacy.animation_delay, 0.2);
    assert!(legacy.animation_loop);
    assert_eq!(legacy.exit_animation, HudElementAnimation::None);
    close(legacy.exit_animation_duration, DEFAULT_ANIMATION_DURATION);

    let both: HudElementAnimationFields = serde_json::from_value(serde_json::json!({
        "animation": "slide_in_from_bottom",
        "exit_animation": "fade_out",
        "exit_animation_duration": 0.3
    }))
    .expect("enter/exit fields must deserialize");
    assert_eq!(both.animation, HudElementAnimation::SlideInFromBottom);
    assert_eq!(both.exit_animation, HudElementAnimation::FadeOut);
    close(both.exit_animation_duration, 0.3);
}

#[test]
fn state_map_advances_new_and_exiting_elements_and_drops_hidden() {
    use std::collections::HashSet;
    let mut states = HudAnimationStates::new();
    let mut visited = HashSet::new();
    let key = ("player:main".to_string(), HudLayerKind::Button, 1);
    let enter = enter_cfg(HudElementAnimation::FadeIn, 0.5);
    let exit = exit_cfg(HudElementAnimation::FadeOut, 0.5);

    // No activo y sin estado: no se crea entrada.
    advance_hud_element_animation(
        &mut states,
        &mut visited,
        key.clone(),
        false,
        enter,
        exit,
        0.1,
    );
    assert!(states.is_empty());
    assert!(!finish_hud_animation_pass(&mut states, &visited));

    // Activo: nace Entrando; un elemento no visitado se descarta.
    visited.clear();
    advance_hud_element_animation(
        &mut states,
        &mut visited,
        key.clone(),
        true,
        enter,
        exit,
        0.0,
    );
    assert_eq!(states[&key].phase, HudAnimationPhase::Entering);
    assert!(finish_hud_animation_pass(&mut states, &visited));

    // Deja de estar activo: pasa a Saliendo y sigue dibujándose hasta
    // completar; al terminar se elimina del mapa.
    visited.clear();
    advance_hud_element_animation(
        &mut states,
        &mut visited,
        key.clone(),
        false,
        enter,
        exit,
        0.0,
    );
    assert_eq!(states[&key].phase, HudAnimationPhase::Exiting);
    assert_eq!(states[&key].transform(enter, exit).alpha, 1.0);
    assert!(finish_hud_animation_pass(&mut states, &visited));

    visited.clear();
    advance_hud_element_animation(
        &mut states,
        &mut visited,
        key.clone(),
        false,
        enter,
        exit,
        0.5,
    );
    assert!(!finish_hud_animation_pass(&mut states, &visited));
    assert!(!states.contains_key(&key));
}

#[test]
fn edit_preview_runs_one_shot_and_expires_for_enter_and_exit() {
    let key = ("player:main".to_string(), HudLayerKind::Text, 7);
    let enter = HudAnimationConfig {
        animation: HudElementAnimation::FadeIn,
        duration: 0.4,
        delay: 0.1,
        looping: true,
    };
    let exit = HudAnimationConfig {
        animation: HudElementAnimation::FadeOut,
        duration: 0.3,
        delay: 0.0,
        looping: true,
    };

    let mut preview =
        HudEditAnimationPreview::new(key.clone(), HudAnimationDirection::Enter, enter, exit)
            .expect("preview de entrada válido");
    assert_eq!(preview.key, key);
    assert_eq!(preview.direction, HudAnimationDirection::Enter);
    close(preview.transform().alpha, 0.0);
    // Retraso: sigue activo con estado inicial.
    assert!(preview.advance(0.1));
    close(preview.transform().alpha, 0.0);
    // Mitad de la rampa (smoothstep 0.5).
    assert!(preview.advance(0.2));
    close(preview.transform().alpha, 0.5);
    // Termina en delay + duration aunque looping=true.
    assert!(!preview.advance(0.2));

    let mut preview =
        HudEditAnimationPreview::new(key.clone(), HudAnimationDirection::Exit, enter, exit)
            .expect("preview de salida válido");
    assert_eq!(preview.direction, HudAnimationDirection::Exit);
    close(preview.transform().alpha, 1.0);
    assert!(preview.advance(0.15));
    close(preview.transform().alpha, 0.5);
    assert!(!preview.advance(0.15));

    // Sin animación o duración inválida no hay preview (solo limpia).
    assert!(
        HudEditAnimationPreview::new(
            key.clone(),
            HudAnimationDirection::Enter,
            HudAnimationConfig::default(),
            exit,
        )
        .is_none()
    );
    assert!(
        HudEditAnimationPreview::new(
            key,
            HudAnimationDirection::Exit,
            enter,
            HudAnimationConfig {
                animation: HudElementAnimation::FadeOut,
                duration: 0.0,
                ..HudAnimationConfig::default()
            },
        )
        .is_none()
    );
    assert_eq!(
        HudAnimationDirection::parse("enter"),
        Some(HudAnimationDirection::Enter)
    );
    assert_eq!(
        HudAnimationDirection::parse("EXIT"),
        Some(HudAnimationDirection::Exit)
    );
    assert_eq!(HudAnimationDirection::parse("otra"), None);
}

#[test]
fn element_kind_maps_to_hud_layer_kind() {
    use crate::player_ui::HudLayerKind;
    let cases = [
        ("text", HudLayerKind::Text),
        ("button", HudLayerKind::Button),
        ("image", HudLayerKind::Image),
        ("object", HudLayerKind::Object),
        ("text_input", HudLayerKind::TextInput),
        ("range", HudLayerKind::Range),
        ("select", HudLayerKind::Select),
        ("radio", HudLayerKind::Radio),
        ("life_bar", HudLayerKind::LifeBar),
    ];
    for (key, kind) in cases {
        assert_eq!(HudLayerKind::from_element_kind(key), Some(kind), "{key}");
    }
    assert_eq!(HudLayerKind::from_element_kind("desconocido"), None);
}
