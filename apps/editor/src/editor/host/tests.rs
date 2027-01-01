use super::*;

#[cfg(test)]
mod autosave_defer_tests {
    use std::time::{Duration, Instant};

    use super::super::app::autosave_still_deferred;

    #[test]
    fn autosave_deferral_waits_only_while_flying_and_is_bounded() {
        let now = Instant::now();
        let deadline = now + Duration::from_millis(750);
        assert!(autosave_still_deferred(true, deadline, now));
        assert!(!autosave_still_deferred(false, deadline, now));
        assert!(!autosave_still_deferred(
            true,
            deadline,
            deadline + Duration::from_millis(1)
        ));
        assert!(!autosave_still_deferred(true, deadline, deadline));
    }
}

#[cfg(test)]
mod window_size_tests {
    use super::window_size_from_monitor;

    #[test]
    fn editor_uses_eighty_percent_of_monitor_width_and_height() {
        assert_eq!(window_size_from_monitor(1920.0, 1080.0), (1536.0, 864.0));
        assert_eq!(window_size_from_monitor(2560.0, 1440.0), (2048.0, 1152.0));
    }

    #[test]
    fn editor_never_starts_below_the_minimum_size() {
        assert_eq!(window_size_from_monitor(800.0, 640.0), (900.0, 600.0));
    }
}

#[cfg(test)]
mod window_title_tests {
    use std::path::Path;

    use super::main_window_title;

    #[test]
    fn title_names_the_engine_and_the_saved_project() {
        assert_eq!(main_window_title(true, None), "RAI Engine 3D");
        assert_eq!(
            main_window_title(false, Some(Path::new("projects/My Game v1.2"))),
            "RAI Engine 2D — My Game v1.2"
        );
    }
}

#[cfg(test)]
mod minimized_gate_tests {
    use winit::dpi::PhysicalSize;

    use super::main_can_present;

    fn size(width: u32, height: u32) -> PhysicalSize<u32> {
        PhysicalSize { width, height }
    }

    #[test]
    fn visible_window_with_size_can_present() {
        assert!(main_can_present(false, false, size(800, 600)));
    }

    #[test]
    fn minimized_or_occluded_or_zero_size_cannot_present() {
        // Minimizada: tamaño 0×0 en Windows, y `is_minimized` manda aunque la
        // plataforma conserve el último tamaño (Linux).
        assert!(!main_can_present(false, true, size(0, 0)));
        assert!(!main_can_present(false, true, size(800, 600)));
        assert!(!main_can_present(true, false, size(800, 600)));
        assert!(!main_can_present(false, false, size(0, 0)));
        assert!(!main_can_present(false, false, size(800, 0)));
    }

    #[test]
    fn restored_window_can_present_again() {
        // Transición minimizada (0×0) → restaurada (tamaño real): vuelve a
        // presentar y a repintar en el mismo gesto de restauración.
        assert!(!main_can_present(true, true, size(0, 0)));
        assert!(main_can_present(false, false, size(800, 600)));
    }
}

#[cfg(test)]
mod forward_gate_tests {
    use winit::keyboard::KeyCode;

    use super::{
        ForwardEventKind, PlayMenuKeyContext, PlayMenuKeyRoute,
        mouse_bypasses_egui_gate_in_preview, play_menu_key_route,
    };

    fn preview_ctx() -> PlayMenuKeyContext {
        PlayMenuKeyContext {
            preview: true,
            ..Default::default()
        }
    }

    #[test]
    fn preview_mouse_events_bypass_the_egui_gate() {
        // En play el ratón es de la superficie del juego (down + arrastre de
        // la UI del juego): ningún evento de ratón pasa por el gate de egui.
        for kind in [
            ForwardEventKind::CursorMoved,
            ForwardEventKind::MouseInput,
            ForwardEventKind::MouseWheel,
        ] {
            assert!(
                mouse_bypasses_egui_gate_in_preview(true, kind),
                "preview + {kind:?} debe saltarse el gate"
            );
        }
        // El resto de eventos (teclado, foco, resize…) sigue gated en preview.
        assert!(!mouse_bypasses_egui_gate_in_preview(
            true,
            ForwardEventKind::Other
        ));
    }

    #[test]
    fn preview_tab_intercepts_to_the_engine_with_or_without_menu() {
        // El bug: el primer TAB abría el inventario y el segundo no llegaba
        // (egui retenía el foco). En play TAB siempre va directo al motor y
        // no alimenta el traversal de foco del editor, haya menú o no.
        assert_eq!(
            play_menu_key_route(KeyCode::Tab, preview_ctx(), &[]),
            PlayMenuKeyRoute::Intercept
        );
        assert_eq!(
            play_menu_key_route(
                KeyCode::Tab,
                PlayMenuKeyContext {
                    menu_open: true,
                    ..preview_ctx()
                },
                &[]
            ),
            PlayMenuKeyRoute::Intercept
        );
        assert_eq!(
            play_menu_key_route(KeyCode::Escape, preview_ctx(), &[]),
            PlayMenuKeyRoute::Intercept
        );
    }

    #[test]
    fn preview_configured_open_keys_intercept_only_when_configured() {
        let open_keys = vec!["I".to_string(), "TAB".to_string()];
        assert_eq!(
            play_menu_key_route(KeyCode::KeyI, preview_ctx(), &open_keys),
            PlayMenuKeyRoute::Intercept
        );
        // Sin pantalla con esa tecla, una letra normal no es del menú.
        assert_eq!(
            play_menu_key_route(KeyCode::KeyI, preview_ctx(), &[]),
            PlayMenuKeyRoute::Normal
        );
        assert_eq!(
            play_menu_key_route(KeyCode::KeyW, preview_ctx(), &open_keys),
            PlayMenuKeyRoute::Normal
        );
    }

    #[test]
    fn preview_menu_navigation_intercepts_only_when_menu_open() {
        for code in [
            KeyCode::ArrowDown,
            KeyCode::ArrowUp,
            KeyCode::Enter,
            KeyCode::Space,
        ] {
            assert_eq!(
                play_menu_key_route(
                    code,
                    PlayMenuKeyContext {
                        menu_open: true,
                        ..preview_ctx()
                    },
                    &[]
                ),
                PlayMenuKeyRoute::Intercept,
                "con menú abierto {code:?} debe ir al motor"
            );
            assert_eq!(
                play_menu_key_route(code, preview_ctx(), &[]),
                PlayMenuKeyRoute::Normal,
                "sin menú abierto {code:?} sigue el camino normal"
            );
        }
    }

    #[test]
    fn preview_editor_precedences_keep_tab_in_the_editor() {
        // Modal (egui o nativa), texto del editor enfocado, edición HUD y
        // atajo Ctrl/Cmd: TAB sigue siendo del editor aunque haya play detrás.
        for ctx in [
            PlayMenuKeyContext {
                top_modal: true,
                ..preview_ctx()
            },
            PlayMenuKeyContext {
                native_modal_open: true,
                ..preview_ctx()
            },
            PlayMenuKeyContext {
                text_edit_focused: true,
                ..preview_ctx()
            },
            PlayMenuKeyContext {
                hud_edit_active: true,
                ..preview_ctx()
            },
            PlayMenuKeyContext {
                editor_shortcut: true,
                ..preview_ctx()
            },
        ] {
            assert_eq!(
                play_menu_key_route(KeyCode::Tab, ctx, &[]),
                PlayMenuKeyRoute::EditorOwns,
                "precedencia del editor: TAB no se reenvía ({ctx:?})"
            );
        }
    }

    #[test]
    fn outside_preview_and_editor_shortcuts_stay_normal() {
        // Fuera de play el TAB del editor cicla su foco como siempre.
        assert_eq!(
            play_menu_key_route(KeyCode::Tab, PlayMenuKeyContext::default(), &[]),
            PlayMenuKeyRoute::Normal
        );
        // F2/F3/F5 no tienen nombre de control: nunca se interceptan y los
        // sigue resolviendo `top_bar::handle_shortcuts` desde egui.
        for code in [KeyCode::F2, KeyCode::F3, KeyCode::F5] {
            assert_eq!(
                play_menu_key_route(code, preview_ctx(), &[]),
                PlayMenuKeyRoute::Normal,
                "{code:?} no es tecla de menú"
            );
        }
    }

    #[test]
    fn edit_mode_mouse_events_keep_the_egui_gate() {
        // Fuera de play el cromo de egui manda como siempre.
        for kind in [
            ForwardEventKind::CursorMoved,
            ForwardEventKind::MouseInput,
            ForwardEventKind::MouseWheel,
            ForwardEventKind::Other,
        ] {
            assert!(
                !mouse_bypasses_egui_gate_in_preview(false, kind),
                "sin preview, {kind:?} no debe saltarse el gate"
            );
        }
    }
}

#[test]
fn viewport_centre_matches_the_scene_coordinates_of_forwarded_events() {
    let viewport = egui::Rect::from_min_max(egui::pos2(200.0, 40.0), egui::pos2(1000.0, 640.0));
    let (window, scene) = viewport_centre(viewport, 1.25);
    assert_eq!((window.x, window.y), (750.0, 425.0));
    assert_eq!((scene.x, scene.y), (500.0, 375.0));
}

#[test]
fn a_release_follows_the_press_the_engine_received() {
    use winit::event::{DeviceId, ElementState, MouseButton};

    let input = |state, button| WindowEvent::MouseInput {
        device_id: DeviceId::dummy(),
        state,
        button,
    };
    let release = input(ElementState::Released, MouseButton::Left);
    let mut held = std::collections::HashSet::from([MouseButton::Left]);

    let press = input(ElementState::Pressed, MouseButton::Left);
    assert!(!ends_engine_press(&mut held, &press));
    let other = input(ElementState::Released, MouseButton::Right);
    assert!(!ends_engine_press(&mut held, &other));
    assert!(ends_engine_press(&mut held, &release));
    assert!(!ends_engine_press(&mut held, &release));
}

#[test]
fn a_key_release_follows_the_press_the_engine_received() {
    use std::collections::HashSet;
    use winit::keyboard::KeyCode;

    let mut held = HashSet::new();
    let r = Some(KeyCode::KeyR);
    let g = Some(KeyCode::KeyG);

    // A key pressed while typing in text is never recorded; its release is dropped.
    assert!(!ends_engine_key(&mut held, r, true));
    record_engine_key(&mut held, KeyCode::KeyR, false);
    assert!(held.is_empty());

    record_engine_key(&mut held, KeyCode::KeyR, true);
    assert!(held.contains(&KeyCode::KeyR));
    assert!(!ends_engine_key(&mut held, g, true));
    assert!(!ends_engine_key(&mut held, r, false));
    assert!(ends_engine_key(&mut held, r, true));
    assert!(held.is_empty());
    assert!(!ends_engine_key(&mut held, r, true));
}
