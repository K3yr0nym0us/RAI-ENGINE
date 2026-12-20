use super::*;

#[test]
fn repair_restores_legacy_flattened_templates_and_is_idempotent() {
    let (mut belt, mut belt_texts) = belt_hud_elements(100);
    // El inventario guardado con el bug isotrópico era el de 56 px: se
    // reproduce desde la plantilla anterior para conservar la firma.
    let (mut inventory, mut inv_texts) = previous_inventory_hud_elements(500);
    legacyfy(&mut belt, &mut belt_texts);
    legacyfy(&mut inventory, &mut inv_texts);
    // La firma aplastada previa (ancha y baja, ~3.16:1 a 1920×1080).
    assert!(width_px(&belt[0]) > 90.0 && height_px(&belt[0]) < 32.0);

    let belt_ids_before: Vec<u32> = belt.iter().map(|b| b.id).collect();
    assert!(repair_legacy_template_geometry(&mut belt, &mut belt_texts));
    assert!(repair_legacy_template_geometry(
        &mut inventory,
        &mut inv_texts
    ));
    assert_eq!(
        belt.iter().map(|b| b.id).collect::<Vec<_>>(),
        belt_ids_before,
        "la reparación conserva ids"
    );
    for slot in &belt {
        assert_slot_square_px(slot, TEMPLATE_SLOT_PX);
    }
    for (slot, text) in belt.iter().zip(&belt_texts) {
        assert_label_inside_slot(text, slot, &slot.key);
    }
    for (number, text) in inv_texts.iter().enumerate().skip(1) {
        let slot = inventory
            .iter()
            .find(|b| b.key == format!("slot_{number}"))
            .unwrap();
        // Reparado el bug isotrópico, el inventario queda en la geometría
        // vigente (72 px cuadrados, cantidades dentro de cada casilla).
        assert_slot_square_px(slot, INVENTORY_SLOT_PX);
        assert_label_inside_slot(text, slot, &slot.key);
    }
    let panel = inventory
        .iter()
        .find(|b| b.key == "inventory_panel")
        .unwrap();
    assert!((width_px(panel) - 456.0).abs() < 1e-4);
    assert!((height_px(panel) - 452.0).abs() < 1e-4);
    assert!((inv_texts[0].width * HUD_REFERENCE_WIDTH_PX * 0.5 - 240.0).abs() < 1e-4);

    // Idempotente: sin firma antigua ya no cambia nada.
    assert!(!repair_legacy_template_geometry(&mut belt, &mut belt_texts));
    assert!(!repair_legacy_template_geometry(
        &mut inventory,
        &mut inv_texts
    ));
}

#[test]
fn repair_leaves_hand_resized_slots_untouched() {
    let (mut belt, mut belt_texts) = belt_hud_elements(1);
    belt[0].width = 0.20;
    belt[0].height = 0.10;
    belt[0].source_aspect = 2.0;
    belt[0].center_x = 0.33;
    assert!(!repair_legacy_template_geometry(&mut belt, &mut belt_texts));
    assert_eq!(belt[0].width, 0.20);
    assert_eq!(belt[0].height, 0.10);
    assert_eq!(belt[0].center_x, 0.33);
}

#[test]
fn repair_upgrades_previous_inventory_geometry_and_is_idempotent() {
    let (mut buttons, mut texts) = previous_inventory_hud_elements(500);
    let button_ids_before: Vec<u32> = buttons.iter().map(|b| b.id).collect();
    let text_ids_before: Vec<u32> = texts.iter().map(|t| t.id).collect();
    let keys_before: Vec<String> = buttons.iter().map(|b| b.key.clone()).collect();
    // Campos no geométricos editados por el usuario: deben sobrevivir.
    let panel_pos = buttons
        .iter()
        .position(|b| b.key == "inventory_panel")
        .unwrap();
    buttons[panel_pos].background_color = [0.2, 0.3, 0.4, 1.0];
    let slot2_pos = buttons.iter().position(|b| b.key == "slot_2").unwrap();
    buttons[slot2_pos].script_rhai = "fn on_click() {}".to_string();
    let slot3_pos = buttons.iter().position(|b| b.key == "slot_3").unwrap();
    buttons[slot3_pos].visible = false;
    let slot4_pos = buttons.iter().position(|b| b.key == "slot_4").unwrap();
    buttons[slot4_pos].background_color = [0.9, 0.1, 0.1, 1.0];
    texts[0].text = crate::i18n::TextValue::literal("Mi inventario");
    texts[2].text = crate::i18n::TextValue::literal("7");

    assert!(repair_legacy_template_geometry(&mut buttons, &mut texts));

    assert_eq!(
        buttons.iter().map(|b| b.id).collect::<Vec<_>>(),
        button_ids_before,
        "el upgrade conserva ids"
    );
    assert_eq!(
        texts.iter().map(|t| t.id).collect::<Vec<_>>(),
        text_ids_before,
        "el upgrade conserva ids de texto"
    );
    assert_eq!(
        buttons.iter().map(|b| b.key.clone()).collect::<Vec<_>>(),
        keys_before,
        "el upgrade conserva claves"
    );
    assert_eq!(buttons[panel_pos].background_color, [0.2, 0.3, 0.4, 1.0]);
    assert_eq!(buttons[slot2_pos].script_rhai, "fn on_click() {}");
    assert!(!buttons[slot3_pos].visible);
    assert_eq!(buttons[slot4_pos].background_color, [0.9, 0.1, 0.1, 1.0]);
    assert_eq!(texts[0].text.source_text(), "Mi inventario");
    assert_eq!(texts[2].text.source_text(), "7");

    let panel = buttons.iter().find(|b| b.key == "inventory_panel").unwrap();
    assert!((width_px(panel) - 456.0).abs() < 1e-4);
    assert!((height_px(panel) - 452.0).abs() < 1e-4);
    for (number, text) in texts.iter().enumerate().skip(1) {
        let slot = buttons
            .iter()
            .find(|b| b.key == format!("slot_{number}"))
            .unwrap();
        assert_slot_square_px(slot, INVENTORY_SLOT_PX);
        assert_label_inside_slot(text, slot, &slot.key);
    }

    // Idempotente: ya en la geometría vigente no cambia nada más.
    assert!(!repair_legacy_template_geometry(&mut buttons, &mut texts));
    let panel = buttons.iter().find(|b| b.key == "inventory_panel").unwrap();
    assert!((width_px(panel) - 456.0).abs() < 1e-4);
}

#[test]
fn repair_upgrades_previous_but_leaves_hand_moved_or_resized_slots_untouched() {
    let (mut buttons, mut texts) = previous_inventory_hud_elements(500);
    let slot1_pos = buttons.iter().position(|b| b.key == "slot_1").unwrap();
    buttons[slot1_pos].width = 0.20;
    buttons[slot1_pos].height = 0.10;
    buttons[slot1_pos].source_aspect = 2.0;
    buttons[slot1_pos].center_x = 0.33;
    buttons[slot1_pos].center_y = 0.33;
    let slot2_pos = buttons.iter().position(|b| b.key == "slot_2").unwrap();
    let slot2_center_x = buttons[slot2_pos].center_x + 0.1;
    buttons[slot2_pos].center_x = slot2_center_x;
    let quantity1_before = (texts[1].center_x, texts[1].center_y, texts[1].width);
    let quantity2_before = (texts[2].center_x, texts[2].center_y, texts[2].width);

    assert!(repair_legacy_template_geometry(&mut buttons, &mut texts));

    // Manuales: intactos (geometría y cantidad asociada).
    assert_eq!(buttons[slot1_pos].width, 0.20);
    assert_eq!(buttons[slot1_pos].height, 0.10);
    assert_eq!(buttons[slot1_pos].center_x, 0.33);
    assert_eq!(
        (texts[1].center_x, texts[1].center_y, texts[1].width),
        quantity1_before
    );
    assert_eq!(buttons[slot2_pos].center_x, slot2_center_x);
    assert_slot_square_px(&buttons[slot2_pos], PREVIOUS_INVENTORY_SLOT_PX);
    assert_eq!(
        (texts[2].center_x, texts[2].center_y, texts[2].width),
        quantity2_before
    );
    // El resto sí migra a la geometría vigente.
    let slot3 = buttons.iter().find(|b| b.key == "slot_3").unwrap();
    assert_slot_square_px(slot3, INVENTORY_SLOT_PX);
    let panel = buttons.iter().find(|b| b.key == "inventory_panel").unwrap();
    assert!((width_px(panel) - 456.0).abs() < 1e-4);
    assert!((height_px(panel) - 452.0).abs() < 1e-4);

    // Idempotente también con manuales presentes.
    assert!(!repair_legacy_template_geometry(&mut buttons, &mut texts));
}

#[test]
fn migration_deletes_close_and_enlarges_intermediate_panel_idempotently() {
    // Estado guardado intermedio: plantilla de 72 px con el panel corto
    // y el antiguo cerrar ficticio presente.
    let (mut buttons, mut texts) = intermediate_inventory_hud_elements(500);
    buttons.push(template_button(
        9000,
        "inventory_close",
        "X",
        0.15,
        0.2,
        INVENTORY_CLOSE_PX,
        INVENTORY_CLOSE_PX,
        2,
    ));
    let panel_pos = buttons
        .iter()
        .position(|b| b.key == "inventory_panel")
        .unwrap();
    buttons[panel_pos].background_color = [0.2, 0.3, 0.4, 1.0];
    let slot2_pos = buttons.iter().position(|b| b.key == "slot_2").unwrap();
    buttons[slot2_pos].script_rhai = "fn on_click() {}".to_string();
    texts[0].text = crate::i18n::TextValue::literal("Mi inventario");

    // Secuencia del `ensure`: primero borrar el cerrar, luego reparar.
    assert!(remove_inventory_close_button(&mut buttons));
    assert!(!buttons.iter().any(|b| b.key == "inventory_close"));
    assert!(repair_legacy_template_geometry(&mut buttons, &mut texts));

    assert_eq!(buttons[panel_pos].background_color, [0.2, 0.3, 0.4, 1.0]);
    assert_eq!(buttons[slot2_pos].script_rhai, "fn on_click() {}");
    assert_eq!(texts[0].text.source_text(), "Mi inventario");
    let panel = buttons.iter().find(|b| b.key == "inventory_panel").unwrap();
    assert!((width_px(panel) - 456.0).abs() < 1e-4);
    assert!((height_px(panel) - 452.0).abs() < 1e-4);
    for slot in buttons.iter().filter(|b| b.key.starts_with("slot_")) {
        assert_slot_square_px(slot, INVENTORY_SLOT_PX);
    }

    // Idempotente: ni borrado ni reparación cambian nada más.
    assert!(!remove_inventory_close_button(&mut buttons));
    assert!(!repair_legacy_template_geometry(&mut buttons, &mut texts));
}

#[test]
fn migration_compacts_tall_548_panel_to_452_idempotently_without_close() {
    // Estado guardado alto: plantilla de 72 px con el panel holgado de
    // 456×548 px (aires de 88 px), ya pasado por el sync de alto de una
    // sesión panorámica (el alto guardado no forma parte de la firma).
    let (mut buttons, mut texts) = tall_inventory_hud_elements(500);
    let panel_before = buttons
        .iter()
        .find(|b| b.key == "inventory_panel")
        .unwrap()
        .clone();
    assert!((width_px(&panel_before) - 456.0).abs() < 1e-4);
    assert!((height_px(&panel_before) - 548.0).abs() < 1e-4);
    for button in &mut buttons {
        button.sync_height_for_viewport(2560.0, 1080.0);
    }
    // Casilla recolocada a mano fuera de firma: debe quedar intacta,
    // junto con su cantidad, mientras el resto se compacta.
    let slot1_pos = buttons.iter().position(|b| b.key == "slot_1").unwrap();
    buttons[slot1_pos].center_x += 0.1;
    let manual_geometry = {
        let slot = &buttons[slot1_pos];
        (
            slot.center_x,
            slot.center_y,
            slot.width,
            slot.height,
            slot.source_aspect,
        )
    };
    let quantity1_before = (texts[1].center_x, texts[1].center_y, texts[1].width);
    // Campos no geométricos editados por el usuario: deben sobrevivir.
    let panel_pos = buttons
        .iter()
        .position(|b| b.key == "inventory_panel")
        .unwrap();
    buttons[panel_pos].background_color = [0.2, 0.3, 0.4, 1.0];
    let slot2_pos = buttons.iter().position(|b| b.key == "slot_2").unwrap();
    buttons[slot2_pos].script_rhai = "fn on_click() {}".to_string();
    texts[0].text = crate::i18n::TextValue::literal("Mi inventario");
    texts[2].text = crate::i18n::TextValue::literal("7");
    let button_ids_before: Vec<u32> = buttons.iter().map(|b| b.id).collect();
    let text_ids_before: Vec<u32> = texts.iter().map(|t| t.id).collect();
    let keys_before: Vec<String> = buttons.iter().map(|b| b.key.clone()).collect();
    buttons.push(template_button(
        9000,
        "inventory_close",
        "X",
        0.15,
        0.2,
        INVENTORY_CLOSE_PX,
        INVENTORY_CLOSE_PX,
        2,
    ));

    // Secuencia del `ensure` de ambos motores: borrar cerrar, reparar.
    assert!(remove_inventory_close_button(&mut buttons));
    assert!(repair_legacy_template_geometry(&mut buttons, &mut texts));

    // Sin cerrar reintroducido, con ids/claves y campos editados intactos.
    assert!(!buttons.iter().any(|b| b.key == "inventory_close"));
    assert_eq!(
        buttons.iter().map(|b| b.id).collect::<Vec<_>>(),
        button_ids_before,
        "la compactación conserva ids"
    );
    assert_eq!(
        texts.iter().map(|t| t.id).collect::<Vec<_>>(),
        text_ids_before,
        "la compactación conserva ids de texto"
    );
    assert_eq!(
        buttons.iter().map(|b| b.key.clone()).collect::<Vec<_>>(),
        keys_before,
        "la compactación conserva claves"
    );
    assert_eq!(buttons[panel_pos].background_color, [0.2, 0.3, 0.4, 1.0]);
    assert_eq!(buttons[slot2_pos].script_rhai, "fn on_click() {}");
    assert_eq!(texts[0].text.source_text(), "Mi inventario");
    assert_eq!(texts[2].text.source_text(), "7");
    // Manual intacto (casilla y cantidad asociada).
    let manual_after = &buttons[slot1_pos];
    assert_eq!(
        (
            manual_after.center_x,
            manual_after.center_y,
            manual_after.width,
            manual_after.height,
            manual_after.source_aspect,
        ),
        manual_geometry
    );
    assert_eq!(
        (texts[1].center_x, texts[1].center_y, texts[1].width),
        quantity1_before
    );

    // Panel compacto recolocado desde la firma alta: 456×452 px con
    // aires de 40 px arriba (título) y abajo (última fila).
    let panel = buttons.iter().find(|b| b.key == "inventory_panel").unwrap();
    assert!((width_px(panel) - 456.0).abs() < 1e-4);
    assert!((height_px(panel) - 452.0).abs() < 1e-4);
    let expected_aspect = source_aspect_from_ndc_rect(
        panel.width,
        panel.height,
        HUD_REFERENCE_WIDTH_PX,
        HUD_REFERENCE_HEIGHT_PX,
    );
    assert!(
        (panel.source_aspect - expected_aspect).abs() < 1e-6,
        "aspecto del panel {} != {expected_aspect}",
        panel.source_aspect
    );
    for (number, text) in texts.iter().enumerate().skip(1) {
        if number == 1 {
            continue; // cantidad de la casilla manual, intacta arriba
        }
        let slot = buttons
            .iter()
            .find(|b| b.key == format!("slot_{number}"))
            .unwrap();
        assert_slot_square_px(slot, INVENTORY_SLOT_PX);
        assert_label_inside_slot(text, slot, &slot.key);
    }
    let to_px_y = |ndc: f32| ndc * HUD_REFERENCE_HEIGHT_PX * 0.5;
    let (py0, py1) = (
        panel.center_y - panel.height * 0.5,
        panel.center_y + panel.height * 0.5,
    );
    let title = &texts[0];
    let title_air_px = to_px_y(py1 - (title.center_y + title.height * 0.5));
    assert!(
        (title_air_px - INVENTORY_PANEL_TOP_PX).abs() < 1e-3,
        "aire superior {title_air_px} px"
    );
    let last_row_bottom = buttons
        .iter()
        .filter(|b| b.key.starts_with("slot_"))
        .map(|s| s.center_y - s.height * 0.5)
        .fold(f32::INFINITY, f32::min);
    let bottom_air_px = to_px_y(last_row_bottom - py0);
    assert!(
        (bottom_air_px - INVENTORY_PANEL_PADDING_BOTTOM_PX).abs() < 1e-3,
        "aire inferior {bottom_air_px} px"
    );

    // Idempotente: sin cerrar que borrar ni firma que migrar.
    assert!(!remove_inventory_close_button(&mut buttons));
    assert!(!repair_legacy_template_geometry(&mut buttons, &mut texts));
    let panel = buttons.iter().find(|b| b.key == "inventory_panel").unwrap();
    assert!((height_px(panel) - 452.0).abs() < 1e-4);
    assert!(!buttons.iter().any(|b| b.key == "inventory_close"));
}

#[test]
fn migration_normalizes_panel_with_unpaired_saved_aspect() {
    // Estado real tras rondas de guardado/sync en el editor: altos ya
    // sincronizados a un viewport panorámico y aspecto del panel ya no
    // emparejado con la plantilla (recalculado en otra sesión). La firma
    // centro+ancho+aspecto sola no emparejaba el panel y lo dejaba corto
    // con título y última fila fuera; la normalización debe cubrirlo
    // cuando la plantilla está detectada por sus casillas.
    let (mut buttons, mut texts) = previous_inventory_hud_elements(500);
    buttons.push(template_button(
        9000,
        "inventory_close",
        "X",
        0.15,
        0.2,
        INVENTORY_CLOSE_PX,
        INVENTORY_CLOSE_PX,
        2,
    ));
    for button in &mut buttons {
        button.sync_height_for_viewport(2560.0, 1080.0);
    }
    let panel_pos = buttons
        .iter()
        .position(|b| b.key == "inventory_panel")
        .unwrap();
    buttons[panel_pos].source_aspect =
        buttons[panel_pos].width / buttons[panel_pos].height.max(0.01);

    assert!(remove_inventory_close_button(&mut buttons));
    assert!(repair_legacy_template_geometry(&mut buttons, &mut texts));

    let panel = buttons.iter().find(|b| b.key == "inventory_panel").unwrap();
    assert!((width_px(panel) - 456.0).abs() < 1e-4);
    assert!((height_px(panel) - 452.0).abs() < 1e-4);
    let expected_aspect = source_aspect_from_ndc_rect(
        panel.width,
        panel.height,
        HUD_REFERENCE_WIDTH_PX,
        HUD_REFERENCE_HEIGHT_PX,
    );
    assert!(
        (panel.source_aspect - expected_aspect).abs() < 1e-6,
        "aspecto del panel {} != {expected_aspect}",
        panel.source_aspect
    );
    for slot in buttons.iter().filter(|b| b.key.starts_with("slot_")) {
        assert_slot_square_px(slot, INVENTORY_SLOT_PX);
    }
    // Idempotente.
    assert!(!remove_inventory_close_button(&mut buttons));
    assert!(!repair_legacy_template_geometry(&mut buttons, &mut texts));
}
