use super::*;

#[test]
fn inventory_grid_is_5x4_inside_the_panel_with_ordered_z() {
    let (buttons, texts) = inventory_hud_elements(500);
    assert_consecutive_unique(&all_ids(&buttons, &texts), 500);
    assert_editable(&buttons, &texts);

    let panel = buttons
        .iter()
        .find(|b| b.role == "inventory_panel")
        .unwrap();
    // Sin botón de cerrar ficticio: el cierre real es TAB/ESC del menú.
    assert!(!buttons.iter().any(|b| b.role == "inventory_close"));
    assert_eq!(buttons.len(), 1 + INVENTORY_COLUMNS * INVENTORY_ROWS);
    assert_eq!(texts.len(), 1 + INVENTORY_COLUMNS * INVENTORY_ROWS);
    assert_eq!(panel.z_index, 0);

    let slots: Vec<&PlayerUiButton> = buttons
        .iter()
        .filter(|b| b.role.starts_with("slot_"))
        .collect();
    assert_eq!(slots.len(), INVENTORY_COLUMNS * INVENTORY_ROWS);
    let slot_keys: HashSet<&str> = slots.iter().map(|b| b.role.as_str()).collect();
    assert_eq!(slot_keys.len(), slots.len());
    for number in 1..=(INVENTORY_COLUMNS * INVENTORY_ROWS) {
        assert!(slot_keys.contains(format!("slot_{number}").as_str()));
    }
    assert_eq!(
        distinct_sorted(&slots.iter().map(|b| b.center_x).collect::<Vec<_>>()).len(),
        INVENTORY_COLUMNS
    );
    assert_eq!(
        distinct_sorted(&slots.iter().map(|b| b.center_y).collect::<Vec<_>>()).len(),
        INVENTORY_ROWS
    );

    let (px0, py0) = (
        panel.center_x - panel.width * 0.5,
        panel.center_y - panel.height * 0.5,
    );
    let (px1, py1) = (
        panel.center_x + panel.width * 0.5,
        panel.center_y + panel.height * 0.5,
    );
    for slot in &slots {
        assert_eq!(slot.z_index, 1);
        assert!(slot.center_x - slot.width * 0.5 >= px0);
        assert!(slot.center_x + slot.width * 0.5 <= px1);
        assert!(slot.center_y - slot.height * 0.5 >= py0);
        assert!(slot.center_y + slot.height * 0.5 <= py1);
    }
    // Título y cantidades por encima de los slots, dentro del panel.
    assert!(texts.iter().all(|t| t.z_index == 2));
    let title = &texts[0];
    assert!(title.center_x - title.width * 0.5 >= px0);
    assert!(title.center_x + title.width * 0.5 <= px1);
    assert!(title.center_y - title.height * 0.5 >= py0);
    assert!(title.center_y + title.height * 0.5 <= py1);
    assert_eq!(texts[0].text.source_text(), "Inventory");
    assert!(texts[1..].iter().all(|t| t.text.source_text() == ""));
}

#[test]
fn belt_slots_measure_56px_and_inventory_slots_72px_square_and_survive_viewport_sync() {
    let (belt, _belt_texts) = belt_hud_elements(1);
    let (inventory, inv_texts) = inventory_hud_elements(500);
    let inventory_slots: Vec<&PlayerUiButton> = inventory
        .iter()
        .filter(|b| b.role.starts_with("slot_"))
        .collect();
    assert_eq!(inventory_slots.len(), INVENTORY_COLUMNS * INVENTORY_ROWS);

    // El cinturón conserva sus 56 px cuadrados (no se agranda de rebote).
    for slot in &belt {
        assert_slot_square_px(slot, TEMPLATE_SLOT_PX);
    }
    let mut belt_centers: Vec<f32> = belt.iter().map(|b| b.center_x).collect();
    belt_centers.sort_by(|a, b| a.total_cmp(b));
    for pair in belt_centers.windows(2) {
        let gap_px = ((pair[1] - pair[0]) - belt[0].width) * HUD_REFERENCE_WIDTH_PX * 0.5;
        assert!(
            (gap_px - TEMPLATE_SLOT_GAP_PX).abs() < 1e-3,
            "hueco del cinturón {gap_px} px"
        );
    }

    // El inventario usa slots de 72 px cuadrados con gap de 12 px medido
    // por centros, y sobreviven al sync de viewport a la referencia.
    for slot in &inventory_slots {
        assert_slot_square_px(slot, INVENTORY_SLOT_PX);
        let mut synced = (*slot).clone();
        let height_before = synced.height;
        synced.sync_height_for_viewport(HUD_REFERENCE_WIDTH_PX, HUD_REFERENCE_HEIGHT_PX);
        assert!(
            (synced.height - height_before).abs() < 1e-6,
            "{}: sync cambió el alto {height_before} -> {}",
            slot.role,
            synced.height
        );
        assert_slot_square_px(&synced, INVENTORY_SLOT_PX);
    }
    let mut column_centers = distinct_sorted(
        &inventory_slots
            .iter()
            .map(|b| b.center_x)
            .collect::<Vec<_>>(),
    );
    column_centers.sort_by(|a, b| a.total_cmp(b));
    for pair in column_centers.windows(2) {
        let gap_px =
            ((pair[1] - pair[0]) - inventory_slots[0].width) * HUD_REFERENCE_WIDTH_PX * 0.5;
        assert!(
            (gap_px - INVENTORY_SLOT_GAP_PX).abs() < 1e-3,
            "hueco del inventario {gap_px} px"
        );
    }

    // Panel compacto calculado desde la rejilla: rejilla 408×324 px,
    // panel 456×452 px (padding lateral 24 px/lado, aire superior de
    // 40 px hasta el título, cabecera de 88 px desde el borde superior
    // a la primera fila y padding inferior de 40 px tras la última
    // fila; la transformación Y de render escala centros y altos a la
    // vez, así que ese aire se conserva a cualquier aspecto).
    let panel = inventory
        .iter()
        .find(|b| b.role == "inventory_panel")
        .unwrap();
    assert!((width_px(panel) - 456.0).abs() < 1e-4);
    assert!((height_px(panel) - 452.0).abs() < 1e-4);
    let (px0, py0) = (
        panel.center_x - panel.width * 0.5,
        panel.center_y - panel.height * 0.5,
    );
    let (px1, py1) = (
        panel.center_x + panel.width * 0.5,
        panel.center_y + panel.height * 0.5,
    );
    let grid_min_x = inventory_slots
        .iter()
        .map(|s| s.center_x - s.width * 0.5)
        .fold(f32::INFINITY, f32::min);
    let grid_max_x = inventory_slots
        .iter()
        .map(|s| s.center_x + s.width * 0.5)
        .fold(f32::NEG_INFINITY, f32::max);
    let grid_min_y = inventory_slots
        .iter()
        .map(|s| s.center_y - s.height * 0.5)
        .fold(f32::INFINITY, f32::min);
    let grid_max_y = inventory_slots
        .iter()
        .map(|s| s.center_y + s.height * 0.5)
        .fold(f32::NEG_INFINITY, f32::max);
    let to_px_x = |ndc: f32| ndc * HUD_REFERENCE_WIDTH_PX * 0.5;
    let to_px_y = |ndc: f32| ndc * HUD_REFERENCE_HEIGHT_PX * 0.5;
    assert!(
        (to_px_x(grid_min_x - px0) - INVENTORY_PANEL_PADDING_X_PX).abs() < 1e-3,
        "padding izquierdo {} px",
        to_px_x(grid_min_x - px0)
    );
    assert!(
        (to_px_x(px1 - grid_max_x) - INVENTORY_PANEL_PADDING_X_PX).abs() < 1e-3,
        "padding derecho {} px",
        to_px_x(px1 - grid_max_x)
    );
    assert!(
        (to_px_y(grid_min_y - py0) - INVENTORY_PANEL_PADDING_BOTTOM_PX).abs() < 1e-3,
        "padding inferior {} px",
        to_px_y(grid_min_y - py0)
    );
    // Cabecera libre: del borde superior del panel a la primera fila hay
    // 88 px (40 de aire superior + 32 de título + 16 de hueco) y el
    // título no solapa la primera fila.
    let header_px = to_px_y(py1 - grid_max_y);
    assert!((header_px - 88.0).abs() < 1e-3, "cabecera {header_px} px");
    assert!(to_px_x(grid_min_x - px0) >= 16.0);
    assert!(to_px_x(px1 - grid_max_x) >= 16.0);
    assert!(to_px_y(grid_min_y - py0) >= 16.0);
    let title = &inv_texts[0];
    assert!(title.center_y - title.height * 0.5 >= grid_max_y);
    // Aire superior entre el borde del panel y el del título: 40 px.
    let title_air_px = to_px_y(py1 - (title.center_y + title.height * 0.5));
    assert!(
        (title_air_px - INVENTORY_PANEL_TOP_PX).abs() < 1e-3,
        "aire superior del título {title_air_px} px"
    );
}

#[test]
fn labels_measure_22px_and_stay_inside_their_slot() {
    let (belt, belt_texts) = belt_hud_elements(1);
    for (slot, text) in belt.iter().zip(&belt_texts) {
        assert_label_inside_slot(text, slot, &slot.role);
    }
    let (inventory, inv_texts) = inventory_hud_elements(500);
    // texts[0] es el título; la cantidad de slot_n está en texts[n].
    for (number, text) in inv_texts.iter().enumerate().skip(1) {
        let slot = inventory
            .iter()
            .find(|b| b.role == format!("slot_{number}"))
            .unwrap();
        assert_label_inside_slot(text, slot, &slot.role);
    }
}

#[test]
fn empty_slots_keep_height_through_props_guard_and_import_sync() {
    // Roundtrip construcción → props → import para un slot vacío: en
    // `hud_props` el ajuste al contenido se salta cuando el texto
    // resuelto está vacío, y la única mutación restante al importar/
    // reconstruir es `sync_height_for_viewport`, que con el aspecto
    // emparejado a la referencia no toca el alto explícito (56 px).
    let (mut belt, _texts) = belt_hud_elements(1);
    let (mut inventory, _inv_texts) = inventory_hud_elements(500);
    for button in belt.iter_mut().chain(inventory.iter_mut()) {
        assert!(
            button.text.source_text().trim().is_empty(),
            "{} debería nacer con texto vacío",
            button.role
        );
        let (width_before, height_before) = (button.width, button.height);
        button.sync_height_for_viewport(HUD_REFERENCE_WIDTH_PX, HUD_REFERENCE_HEIGHT_PX);
        assert_eq!(button.width, width_before, "{}", button.role);
        assert!(
            (button.height - height_before).abs() < 1e-6,
            "{}: {} -> {}",
            button.role,
            height_before,
            button.height
        );
    }
}

#[test]
fn panel_contains_title_and_grid_after_effective_rect_at_various_aspects() {
    // Maquinaria vigente de render: `effective_hud_rect` aplica la
    // escala uniforme del layout autorado (nunca muta el modelo), así
    // que los aires declarados se conservan proporcionalmente a
    // cualquier aspecto: en px de referencia el aire renderizado es
    // `declarado × fy` y en px del viewport es `declarado × s`, siempre
    // > 0 para el aire compacto de 40 px (a 16:9, s = 1 y los aires
    // son exactamente los declarados).
    use crate::player_ui::config::{
        HasUiHudRect, effective_hud_rect, hud_layout_factors, hud_layout_scale,
    };
    let (buttons, texts) = inventory_hud_elements(500);
    assert!(!buttons.iter().any(|b| b.role == "inventory_close"));
    let panel_authored = buttons
        .iter()
        .find(|b| b.role == "inventory_panel")
        .unwrap()
        .ui_hud_rect();
    let title_authored = texts[0].ui_hud_rect();
    let to_ref_px_y = |ndc: f32| ndc * HUD_REFERENCE_HEIGHT_PX * 0.5;
    for (vw, vh) in [
        (1920.0, 1080.0), // 16:9 de referencia
        (2560.0, 1080.0), // panorámico 21:9
        (1280.0, 960.0),  // 4:3
        (1080.0, 1920.0), // retrato 9:16
        (800.0, 1000.0),  // retrato estrecho
    ] {
        let (_fx, fy) = hud_layout_factors(vw, vh);
        let s = hud_layout_scale(vw, vh);
        let panel = effective_hud_rect(panel_authored, vw, vh);
        let (py0, py1) = (
            panel.center_y - panel.height * 0.5,
            panel.center_y + panel.height * 0.5,
        );
        let title = effective_hud_rect(title_authored, vw, vh);
        let title_top = title.center_y + title.height * 0.5;
        let title_bottom = title.center_y - title.height * 0.5;
        assert!(
            title_top < py1 && title_bottom > py0,
            "{vw}x{vh}: título ({title_bottom}..{title_top}) fuera del panel ({py0}..{py1})"
        );
        let mut last_row_bottom = f32::INFINITY;
        for slot in buttons.iter().filter(|b| b.role.starts_with("slot_")) {
            let eff = effective_hud_rect(slot.ui_hud_rect(), vw, vh);
            let (slot_bottom, slot_top) = (
                eff.center_y - eff.height * 0.5,
                eff.center_y + eff.height * 0.5,
            );
            assert!(
                slot_top < py1 && slot_bottom > py0,
                "{vw}x{vh}: {} fuera del panel",
                slot.role
            );
            last_row_bottom = last_row_bottom.min(slot_bottom);
        }
        let top_air_ndc = py1 - title_top;
        let bottom_air_ndc = last_row_bottom - py0;
        assert!(
            top_air_ndc > 0.0,
            "{vw}x{vh}: aire superior {top_air_ndc} NDC"
        );
        assert!(
            bottom_air_ndc > 0.0,
            "{vw}x{vh}: aire inferior {bottom_air_ndc} NDC"
        );
        // Aires en px de referencia tras la transformación: declarados
        // × fy, estrictamente menores que los anteriores 88 px × fy.
        let top_air_ref_px = to_ref_px_y(top_air_ndc);
        let bottom_air_ref_px = to_ref_px_y(bottom_air_ndc);
        assert!(
            (top_air_ref_px - INVENTORY_PANEL_TOP_PX * fy).abs() < 1e-3,
            "{vw}x{vh}: aire superior {top_air_ref_px} px ref"
        );
        assert!(
            (bottom_air_ref_px - INVENTORY_PANEL_PADDING_BOTTOM_PX * fy).abs() < 1e-3,
            "{vw}x{vh}: aire inferior {bottom_air_ref_px} px ref"
        );
        assert!(
            top_air_ref_px < 88.0 * fy && bottom_air_ref_px < 88.0 * fy,
            "{vw}x{vh}: aires no menores que los anteriores de 88 px"
        );
        // Aires en px del viewport actual: declarados × s > 0 también
        // en el aspecto más estrecho (no raspa el borde).
        let top_air_viewport_px = top_air_ndc * vh * 0.5;
        let bottom_air_viewport_px = bottom_air_ndc * vh * 0.5;
        let expected_top_px = INVENTORY_PANEL_TOP_PX * s;
        let expected_bottom_px = INVENTORY_PANEL_PADDING_BOTTOM_PX * s;
        assert!(
            top_air_viewport_px > 0.0 && (top_air_viewport_px - expected_top_px).abs() < 1e-3,
            "{vw}x{vh}: aire superior {top_air_viewport_px} px viewport"
        );
        assert!(
            bottom_air_viewport_px > 0.0
                && (bottom_air_viewport_px - expected_bottom_px).abs() < 1e-3,
            "{vw}x{vh}: aire inferior {bottom_air_viewport_px} px viewport"
        );
        // El modelo autorado no se muta al renderizar a otro aspecto.
        assert_eq!(
            buttons
                .iter()
                .find(|b| b.role == "inventory_panel")
                .unwrap()
                .height,
            panel_authored.height
        );
    }
}

#[test]
fn unknown_template_kind_is_none() {
    assert!(template_elements("nope", 1).is_none());
    assert!(template_elements("belt", 7).is_some());
    assert!(template_elements("inventory", 7).is_some());
}
