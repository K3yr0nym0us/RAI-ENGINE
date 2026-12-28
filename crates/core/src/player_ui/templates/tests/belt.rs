use super::*;

#[test]
fn belt_has_nine_unique_stable_keys_and_consecutive_ids() {
    let (buttons, texts) = belt_hud_elements(100);
    assert_eq!(buttons.len(), BELT_SLOT_COUNT);
    assert_eq!(texts.len(), BELT_SLOT_COUNT);
    let keys: Vec<&str> = buttons.iter().map(|b| b.role.as_str()).collect();
    let expected: Vec<String> = (1..=BELT_SLOT_COUNT).map(|i| format!("belt_{i}")).collect();
    assert_eq!(
        keys,
        expected.iter().map(String::as_str).collect::<Vec<_>>()
    );
    assert_consecutive_unique(&all_ids(&buttons, &texts), 100);
    assert_editable(&buttons, &texts);
}

#[test]
fn belt_slots_form_a_single_bottom_row_inside_ndc() {
    let (buttons, _texts) = belt_hud_elements(1);
    let center_ys = distinct_sorted(&buttons.iter().map(|b| b.center_y).collect::<Vec<_>>());
    assert_eq!(center_ys.len(), 1, "el cinturón es una sola fila");
    let mut ordered: Vec<&PlayerUiButton> = buttons.iter().collect();
    ordered.sort_by(|a, b| a.center_x.total_cmp(&b.center_x));
    for pair in ordered.windows(2) {
        assert!(pair[0].center_x < pair[1].center_x);
    }
    for button in &buttons {
        assert!(button.center_x - button.width * 0.5 >= -1.0);
        assert!(button.center_x + button.width * 0.5 <= 1.0);
        assert!(button.center_y - button.height * 0.5 >= -1.0);
        assert!(button.center_y + button.height * 0.5 <= 1.0);
    }
    let first = &buttons[0];
    let bottom_margin = (first.center_y - first.height * 0.5) - (-1.0);
    assert!((bottom_margin - px_to_ndc_y(24.0)).abs() < 1e-6);
    // El número de cada slot cuelga de su esquina superior izquierda.
    let (_buttons, texts) = belt_hud_elements(1);
    for (index, text) in texts.iter().enumerate() {
        assert_eq!(text.text.source_text(), format!("{}", index + 1).as_str());
        let slot = &buttons[index];
        assert!(text.center_x < slot.center_x);
        assert!(text.center_y > slot.center_y);
    }
}

#[test]
fn belt_group_visibility_derives_from_slots_and_numbers() {
    let (mut buttons, mut texts) = belt_hud_elements(100);
    // Recién creado: todo visible ⇒ grupo activado.
    assert!(belt_group_visible(&buttons, &texts));

    // Ocultar el grupo entero: casillas invisibles y números con alfa 0.
    assert!(set_belt_group_visible(&mut buttons, &mut texts, false));
    assert!(buttons.iter().all(|b| !b.visible));
    assert!(texts.iter().all(|t| t.text_color[3] == 0.0));
    assert!(!belt_group_visible(&buttons, &texts));

    // Mixto (una casilla visible): el grupo se lee apagado.
    buttons[0].visible = true;
    assert!(!belt_group_visible(&buttons, &texts));

    // Reactivar pone todo visible en una sola operación.
    assert!(set_belt_group_visible(&mut buttons, &mut texts, true));
    assert!(belt_group_visible(&buttons, &texts));
    assert!(texts.iter().all(|t| t.text_color[3] == 1.0));
}
