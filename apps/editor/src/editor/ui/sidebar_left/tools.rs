use super::*;

/// Lado (px) de las tarjetas-herramienta; `tool_card_click` asigna exactamente ese cuadrado.
const TOOL_CARD_SIZE: f32 = 64.0;
/// Hueco nominal para el reparto equitativo de la rejilla (ver
/// `create_entity_modal::grid_gutters`): solo decide el número de columnas;
/// el hueco aplicado se reparte a partes iguales entre bordes y tarjetas.
const TOOL_GRID_NOMINAL_GAP: f32 = 8.0;

pub(super) fn tools_body(
    ui: &mut egui::Ui,
    state: &mut SidebarLeftState,
    is_3d: bool,
    enabled: bool,
    locale: Locale,
    quick_build_active: Option<&str>,
    actions: &mut Vec<LeftAction>,
) {
    // Tarjetas 64×64; la primera es «Create entity» y abre su ventana
    // nativa, igual que el resto abre/activa su herramienta.
    type ToolCard = (
        Option<&'static str>,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        egui::Color32,
        &'static str,
    );
    let mut cards: Vec<ToolCard> = vec![
        (
            Some("create_entity"),
            icons::USERS,
            crate::editor::i18n::tr(locale, "Create"),
            crate::editor::i18n::tr(locale, "Entity"),
            crate::editor::i18n::tr(locale, "Entity"),
            crate::editor::theme::ACCENT,
            crate::editor::i18n::tr(locale, "Create entity"),
        ),
        (
            Some("draw_collider"),
            icons::WALL,
            crate::editor::i18n::tr(locale, "Create"),
            crate::editor::i18n::tr(locale, "Wall"),
            crate::editor::i18n::tr(locale, "Collider"),
            crate::editor::theme::INFO,
            crate::editor::i18n::tr(locale, "Activate collider drawing tool"),
        ),
        (
            Some("draw_execution_area"),
            icons::CODE_BLOCK,
            crate::editor::i18n::tr(locale, "Create"),
            "Trigger",
            crate::editor::i18n::tr(locale, "Execution area"),
            crate::editor::theme::DANGER,
            crate::editor::i18n::tr(locale, "Activate execution area tool"),
        ),
        (
            Some("quick_build"),
            icons::BLUEPRINT,
            "Blueprints",
            crate::editor::i18n::tr(locale, "Management"),
            crate::editor::i18n::tr(locale, "Blueprints management"),
            crate::editor::theme::WARNING,
            crate::editor::i18n::tr(locale, "Quick build from blueprint"),
        ),
    ];

    if is_3d {
        cards.push((
            Some("place_box_shape"),
            icons::CUBE,
            crate::editor::i18n::tr(locale, "Create"),
            crate::editor::i18n::tr(locale, "Figures"),
            crate::editor::i18n::tr(locale, "Create figures"),
            crate::editor::theme::INFO,
            crate::editor::i18n::tr(locale, "Create figures"),
        ));
        cards.push((
            Some("terraform"),
            icons::MOUNTAINS,
            crate::editor::i18n::tr(locale, "Terrain"),
            crate::editor::i18n::tr(locale, "Sculpt"),
            crate::editor::i18n::tr(locale, "Terraforming tool"),
            crate::editor::theme::WARNING,
            crate::editor::i18n::tr(locale, "Open terraforming tool"),
        ));
        cards.push((
            Some("sculpt_object"),
            icons::HAND_POINTING,
            crate::editor::i18n::tr(locale, "Object"),
            crate::editor::i18n::tr(locale, "Sculpt"),
            crate::editor::i18n::tr(locale, "Object sculpt tool"),
            crate::editor::theme::WARNING,
            crate::editor::i18n::tr(locale, "Open object sculpt tool"),
        ));
        cards.push((
            Some("cut_tool"),
            icons::SCISSORS,
            crate::editor::i18n::tr(locale, "Cut"),
            crate::editor::i18n::tr(locale, "Shape"),
            crate::editor::i18n::tr(locale, "Cut tool"),
            crate::editor::theme::INFO,
            crate::editor::i18n::tr(locale, "Open cut tool"),
        ));
        cards.push((
            Some("socket_config"),
            icons::TREE_STRUCTURE,
            "Socket",
            "Config",
            crate::editor::i18n::tr(locale, "Sockets"),
            crate::editor::theme::ACCENT,
            crate::editor::i18n::tr(locale, "Open socket configuration"),
        ));
    }

    ui.add_enabled_ui(enabled, |ui| {
        let (cols, gap_x) = crate::editor::ui::create_entity_modal::grid_gutters(
            ui.available_width(),
            TOOL_CARD_SIZE,
            TOOL_GRID_NOMINAL_GAP,
        );
        // egui `Margin` es i8 px: truncar `gap_x` deja cada borde lateral a
        // menos de 1 px del hueco entre tarjetas y nunca desborda el ancho
        // interior (que haría saltar la fila antes de tiempo), como en el
        // modal «Create entity». El hueco vertical no cambia: sin márgenes
        // verticales propios y con el `item_spacing.y` del acordeón (6 px).
        let margin_x = gap_x as i8;
        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: margin_x,
                right: margin_x,
                top: 0,
                bottom: 0,
            })
            .show(ui, |ui| {
                for row in cards.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap_x;

                        for (tool, icon, top, bottom, label, color, tooltip) in row.iter() {
                            #[allow(clippy::collapsible_match)]
                            match tool {
                                Some("create_entity") => {
                                    if widgets::tool_card_click(
                                        ui, icon, top, bottom, label, *color, false, tooltip,
                                    ) {
                                        actions.push(LeftAction::OpenCreateEntity);
                                    }
                                }
                                Some("terraform") => {
                                    let active = state.active_tool == Some("terraform");
                                    if widgets::tool_card_click(
                                        ui, icon, top, bottom, label, *color, active, tooltip,
                                    ) {
                                        actions.push(LeftAction::OpenTerraformPicker);
                                    }
                                }
                                Some("sculpt_object") => {
                                    let active = state.active_tool == Some("sculpt_object");
                                    if widgets::tool_card_click(
                                        ui, icon, top, bottom, label, *color, active, tooltip,
                                    ) {
                                        actions.push(LeftAction::OpenSculptPicker);
                                    }
                                }
                                Some("cut_tool") => {
                                    let active = state.cut.active
                                        || state.active_tool
                                            == Some(crate::editor::ui::cut_modal::CUT_TOOL_ID);
                                    if widgets::tool_card_click(
                                        ui, icon, top, bottom, label, *color, active, tooltip,
                                    ) {
                                        actions.push(LeftAction::OpenCutPicker);
                                    }
                                }
                                Some("socket_config") => {
                                    if widgets::tool_card_click(
                                        ui, icon, top, bottom, label, *color, false, tooltip,
                                    ) {
                                        actions.push(LeftAction::OpenSockets);
                                    }
                                }
                                Some("place_box_shape") => {
                                    let active = state.shapes_window_open
                                        || state.active_tool == Some("place_box_shape");
                                    if widgets::tool_card_click(
                                        ui, icon, top, bottom, label, *color, active, tooltip,
                                    ) {
                                        actions.push(LeftAction::OpenShapesTool);
                                    }
                                }
                                Some(tool) if *tool != "quick_build" => {
                                    let active = state.active_tool == Some(*tool);
                                    if widgets::tool_card_click(
                                        ui, icon, top, bottom, label, *color, active, tooltip,
                                    ) {
                                        let next = if active { "" } else { *tool };
                                        actions.push(LeftAction::SetActiveTool(next));
                                    }
                                }
                                Some("quick_build") => {
                                    let active = quick_build_active.is_some();
                                    let card_hint = match quick_build_active {
                                        Some(name) => format!("{tooltip} · {name}"),
                                        None => (*tooltip).to_string(),
                                    };
                                    if widgets::tool_card_click(
                                        ui,
                                        icon,
                                        top,
                                        bottom,
                                        label,
                                        *color,
                                        active,
                                        card_hint.as_str(),
                                    ) {
                                        actions.push(LeftAction::QuickBuild { active });
                                    }
                                }
                                _ => {}
                            }
                        }
                    });
                }
            });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rects of every painted text shape containing `needle` (headless
    /// harness, as in `entity_properties_modal` tests).
    fn text_rects(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Vec<egui::Rect> {
        fn collect(shape: &egui::Shape, needle: &str, out: &mut Vec<egui::Rect>) {
            match shape {
                egui::Shape::Text(text_shape) => {
                    let text: String = text_shape.galley.rows.iter().map(|r| r.text()).collect();
                    if text.contains(needle) {
                        out.push(egui::Rect::from_min_size(
                            text_shape.pos,
                            text_shape.galley.rect.size(),
                        ));
                    }
                }
                egui::Shape::Vec(inner) => {
                    for child in inner {
                        collect(child, needle, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for clipped in shapes {
            collect(&clipped.shape, needle, &mut out);
        }
        out
    }

    #[test]
    fn create_entity_trigger_is_the_first_item_in_tools() {
        let ctx = egui::Context::default();
        crate::editor::theme::apply(&ctx);
        let mut state = SidebarLeftState::default();
        let mut actions: Vec<LeftAction> = Vec::new();
        let mut create_rect = None;
        // Painted bottom lines of the first three cards; each needle is
        // unique to its card (the «label» fields only appear in tooltips).
        let mut wall_rect = None;
        let mut trigger_rect = None;
        // Warm-up frames settle fonts/animation state, as in other UI tests.
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(260.0, 600.0),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ui, |ui| {
                        tools_body(
                            ui,
                            &mut state,
                            false,
                            true,
                            Locale::default(),
                            None,
                            &mut actions,
                        );
                    });
            });
            output.textures_delta.clear();
            create_rect = text_rects(&output.shapes, "Entity").into_iter().next();
            wall_rect = text_rects(&output.shapes, "Wall").into_iter().next();
            trigger_rect = text_rects(&output.shapes, "Trigger").into_iter().next();
        }

        let create_rect = create_rect.expect("«Create entity» card must be painted");
        let wall_rect = wall_rect.expect("«Wall» card must be painted");
        let trigger_rect = trigger_rect.expect("«Trigger» card must be painted");

        // First card in reading order: same row as Wall/Trigger …
        assert!(
            (create_rect.min.y - wall_rect.min.y).abs() < 1.0
                && (create_rect.min.y - trigger_rect.min.y).abs() < 1.0,
            "create entity card ({create_rect:?}) must share the first row with \
             Wall ({wall_rect:?}) and Trigger ({trigger_rect:?})"
        );
        // … and leftmost, with Wall then Trigger following it.
        assert!(
            create_rect.max.x < wall_rect.min.x && wall_rect.max.x < trigger_rect.min.x,
            "reading order must be Create Entity < Wall < Trigger: \
             {create_rect:?} {wall_rect:?} {trigger_rect:?}"
        );

        // Uniform gutters at the 260 px harness width: each bottom text is
        // centered on its 64 px card, so the text rects' centers recover the
        // card centers (and thus the edge/inter-card gaps) without depending
        // on the differing text widths.
        let center_x = |rect: egui::Rect| (rect.min.x + rect.max.x) * 0.5;
        let (create_cx, wall_cx, trigger_cx) = (
            center_x(create_rect),
            center_x(wall_rect),
            center_x(trigger_rect),
        );
        let half = TOOL_CARD_SIZE * 0.5;
        let left_gutter = create_cx - half;
        let gap_1 = wall_cx - create_cx - TOOL_CARD_SIZE;
        let gap_2 = trigger_cx - wall_cx - TOOL_CARD_SIZE;
        let right_gutter = 260.0 - (trigger_cx + half);
        assert!(
            (left_gutter - gap_1).abs() <= 1.0
                && (gap_1 - gap_2).abs() <= 1.0
                && (gap_2 - right_gutter).abs() <= 1.0,
            "gutters must be uniform (tol 1 px): left={left_gutter} \
             gap1={gap_1} gap2={gap_2} right={right_gutter}"
        );
    }

    #[test]
    fn tools_grid_keeps_three_columns_with_uniform_gutters_at_sidebar_width() {
        use crate::editor::ui::create_entity_modal::grid_gutters;

        // Production content width in the 268 px sidebar: 268 - 8 (sidebar
        // frame 4+4) - 12 (accordion body margin 6+6) - 2 (accordion
        // stroke) = 246 px. Still three columns, gap 13.5 px everywhere.
        let (cols, gap_x) = grid_gutters(246.0, TOOL_CARD_SIZE, TOOL_GRID_NOMINAL_GAP);
        assert_eq!(cols, 3, "sidebar width must keep 3 columns");
        assert!((gap_x - 13.5).abs() < 1e-4, "gap_x={gap_x}");

        // The headless harness width above: exact uniform 17 px gutters.
        let (cols, gap_x) = grid_gutters(260.0, TOOL_CARD_SIZE, TOOL_GRID_NOMINAL_GAP);
        assert_eq!(cols, 3);
        assert!((gap_x - 17.0).abs() < 1e-4, "gap_x={gap_x}");

        // Narrow width: two columns, leftover still spread space-evenly.
        let (cols, gap_x) = grid_gutters(180.0, TOOL_CARD_SIZE, TOOL_GRID_NOMINAL_GAP);
        assert_eq!(cols, 2);
        assert!((gap_x - 52.0 / 3.0).abs() < 1e-4, "gap_x={gap_x}");

        // Invariant: cards + (cols + 1) equal gutters fill the width exactly.
        for width in [180.0, 246.0, 260.0] {
            let (cols, gap_x) = grid_gutters(width, TOOL_CARD_SIZE, TOOL_GRID_NOMINAL_GAP);
            let total = cols as f32 * TOOL_CARD_SIZE + (cols as f32 + 1.0) * gap_x;
            assert!((total - width).abs() < 1e-3, "width={width} total={total}");
        }
    }
}
