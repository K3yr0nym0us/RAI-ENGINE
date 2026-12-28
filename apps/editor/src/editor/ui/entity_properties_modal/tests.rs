use super::super::convert_blueprint_modal::CONVERT_BLUEPRINT_ICON;
use super::animations::*;
use super::common::*;
use super::model_picker::*;
use super::scripting_tooltips::*;
use super::tab_views::*;
use crate::editor::assets::AssetEntry;
use crate::editor::entity_properties::{EntityPropertiesState, PropTab};
use crate::editor::theme;
use crate::editor::ui::entity_delete::delete_button;
use egui_phosphor::regular as icons;
use serde_json::{Value, json};

fn model(path: &str, name: &str, category: Option<&str>, scene_id: Option<u32>) -> AssetEntry {
    AssetEntry {
        id: None,
        name: name.to_string(),
        path: path.to_string(),
        model_id: Some(path.to_string()),
        asset: None,
        category: category.map(str::to_string),
        state: Some("ready".to_string()),
        scene_id,
    }
}

fn model_with_state(path: &str, name: &str, category: Option<&str>, state: &str) -> AssetEntry {
    let mut entry = model(path, name, category, None);
    entry.state = Some(state.to_string());
    entry
}

fn paths(picker: &crate::editor::entity_properties::ModelPicker) -> Vec<&str> {
    picker.choices.iter().map(|c| c.model_id.as_str()).collect()
}

#[test]
fn models_sharing_a_name_or_renamed_are_picked_by_id() {
    let models = vec![
        model("model_a", "Hero", Some("character"), None),
        model("model_b", "Hero", Some("character"), None),
    ];
    let picker = model_picker_for(&models, 1, "character", "model_a");
    assert_eq!(paths(&picker), ["model_b"]);

    let mut renamed = models.clone();
    renamed[0].name = "Villain".to_string();
    let picker = model_picker_for(&renamed, 1, "character", "model_a");
    assert_eq!(paths(&picker), ["model_b"]);
    assert_eq!(picker.current_label, "Villain");
}

#[test]
fn replacing_player_model_lists_only_character_models() {
    let models = vec![
        model("model_hero", "Hero", Some("character"), None),
        model("model_rock", "Rock", Some("object"), None),
        model("model_old", "Legacy", None, None),
    ];

    let for_player = model_picker_for(&models, 1, "character", "");
    assert_eq!(paths(&for_player), ["model_hero"]);
    assert_eq!(for_player.selected, None);

    let for_object = model_picker_for(&models, 1, "object", "");
    assert_eq!(paths(&for_object), ["model_old", "model_rock"]);
}

#[test]
fn current_model_is_excluded_and_shown_above_the_select() {
    let models = vec![
        model("model_hero", "Hero", Some("character"), None),
        model("model_other", "Other", Some("character"), Some(7)),
        model("model_old_hero", "Old Hero", Some("character"), None),
    ];

    let picker = model_picker_for(&models, 1, "character", "model_old_hero");
    // El actual se excluye y se muestra arriba; el de otra escena se oculta.
    assert_eq!(paths(&picker), ["model_hero"]);
    assert_eq!(picker.current_label, "Old Hero");
    assert_eq!(picker.selected, None);
}

#[test]
fn weapons_and_projectiles_only_list_their_own_category() {
    let models = vec![
        model("model_sword", "Sword", Some("weapon"), None),
        model("model_bullet", "Bullet", Some("projectile"), None),
        model("model_hero", "Hero", Some("character"), None),
    ];

    let weapon = model_picker_for(&models, 1, "weapon", "");
    assert_eq!(paths(&weapon), ["model_sword"]);
    let projectile = model_picker_for(&models, 1, "projectile", "");
    assert_eq!(paths(&projectile), ["model_bullet"]);
}

#[test]
fn animals_and_creatures_only_list_their_own_category() {
    let models = vec![
        model("model_wolf", "Wolf", Some("animal"), None),
        model("model_dragon", "Dragon", Some("creature"), None),
        model("model_hero", "Hero", Some("character"), None),
    ];

    let animal = model_picker_for(&models, 1, "animal", "");
    assert_eq!(paths(&animal), ["model_wolf"]);
    let creature = model_picker_for(&models, 1, "creature", "");
    assert_eq!(paths(&creature), ["model_dragon"]);
}

#[test]
fn loading_models_are_listed_with_their_state() {
    let models = vec![
        model("model_hero", "Hero", Some("character"), None),
        model_with_state("model_loading", "Loading", Some("character"), "importing"),
        model_with_state("model_failed", "Failed", Some("character"), "failed"),
    ];

    let picker = model_picker_for(&models, 1, "character", "");
    // Siguen en la lista (el combo los pinta con spinner / deshabilitados).
    assert_eq!(
        paths(&picker),
        ["model_failed", "model_hero", "model_loading"]
    );
    let states: Vec<&str> = picker
        .choices
        .iter()
        .map(|choice| choice.state.as_str())
        .collect();
    assert_eq!(states, ["failed", "ready", "importing"]);
}

#[test]
fn baking_tiers_selection_survives_the_next_frame() {
    let models = vec![
        model("model_hero", "Hero", Some("character"), None),
        model_with_state("model_rock", "Rock", Some("character"), "baking_tiers"),
    ];

    // Frame del clic: la opción está habilitada y queda seleccionada.
    let mut picker = model_picker_for(&models, 1, "character", "model_hero");
    let rock = picker
        .choices
        .iter()
        .find(|choice| choice.model_id == "model_rock")
        .expect("el modelo en baking_tiers debe estar en el combo");
    assert!(choice_is_selectable(rock));
    picker.selected = Some("model_rock".to_string());

    // Frame siguiente: la lista se reconstruye y la selección se conserva.
    let mut next = model_picker_for(&models, 1, "character", "model_hero");
    carry_selection(&mut next, picker.selected.as_deref());
    assert_eq!(next.selected.as_deref(), Some("model_rock"));
}

#[test]
fn tooltips_view_only_for_3d_non_collider_single_selection() {
    // (is_particle, is_collider, is_execution_area, is_multi, is_3d,
    // has_embedded, can_have_bone_physics, is_projectile, is_editor_camera, is_player)
    let base = visible_views(
        false, false, false, false, true, false, false, false, false, false, false,
    );
    assert!(base.contains(&PropTab::Tooltips), "3D normal: {base:?}");

    let collider = visible_views(
        false, true, false, false, true, false, false, false, false, false, false,
    );
    assert!(
        !collider.contains(&PropTab::Tooltips),
        "collider: {collider:?}"
    );

    let multi = visible_views(
        false, false, false, true, true, false, false, false, false, false, false,
    );
    assert!(!multi.contains(&PropTab::Tooltips), "multi: {multi:?}");

    let flat_2d = visible_views(
        false, false, false, false, false, false, false, false, false, false, false,
    );
    assert!(!flat_2d.contains(&PropTab::Tooltips), "2D: {flat_2d:?}");

    let shape = visible_views(
        false, false, false, false, true, false, false, false, false, false, true,
    );
    assert!(shape.contains(&PropTab::Shape), "shape: {shape:?}");
    assert!(!base.contains(&PropTab::Shape), "non-shape: {base:?}");

    let particle = visible_views(
        true, false, false, false, true, false, false, false, false, false, false,
    );
    assert_eq!(
        particle,
        vec![PropTab::Transform, PropTab::Particles, PropTab::Scripting]
    );
}

#[test]
fn active_tab_falls_back_when_it_leaves_the_visible_list() {
    // La entidad cambia (p. ej. de 3D normal a collider): la vista
    // Tooltips desaparece y la activa cae a la primera de la lista.
    let collider_views = visible_views(
        false, true, false, false, true, false, false, false, false, false, false,
    );
    assert_eq!(
        resolve_active_tab(&collider_views, PropTab::Tooltips),
        PropTab::Transform
    );
    // Si sigue visible, se conserva tal cual.
    let normal_views = visible_views(
        false, false, false, false, true, false, false, false, false, false, false,
    );
    assert_eq!(
        resolve_active_tab(&normal_views, PropTab::Tooltips),
        PropTab::Tooltips
    );
    assert_eq!(
        resolve_active_tab(&[], PropTab::Tooltips),
        PropTab::Transform
    );
}

#[test]
fn npc_view_only_for_3d_non_editor_camera_non_particle() {
    // (is_particle, is_collider, is_execution_area, is_multi, is_3d,
    // has_embedded, can_have_bone_physics, is_projectile, is_editor_camera, is_player)
    let base = visible_views(
        false, false, false, false, true, false, false, false, false, false, false,
    );
    assert!(base.contains(&PropTab::Npc), "3D normal: {base:?}");

    let editor_camera = visible_views(
        false, false, false, false, true, false, false, false, true, false, false,
    );
    assert!(
        !editor_camera.contains(&PropTab::Npc),
        "editor camera: {editor_camera:?}"
    );

    let player = visible_views(
        false, false, false, false, true, false, false, false, false, true, false,
    );
    assert!(
        !player.contains(&PropTab::Npc),
        "player must never be NPC: {player:?}"
    );

    let particle = visible_views(
        true, false, false, false, true, false, false, false, false, false, false,
    );
    assert!(!particle.contains(&PropTab::Npc), "particle: {particle:?}");

    let flat_2d = visible_views(
        false, false, false, false, false, false, false, false, false, false, false,
    );
    assert!(!flat_2d.contains(&PropTab::Npc), "2D: {flat_2d:?}");
}

#[test]
fn npc_tab_falls_back_when_entity_no_longer_supports_it() {
    let with_npc = visible_views(
        false, false, false, false, true, false, false, false, false, false, false,
    );
    assert_eq!(resolve_active_tab(&with_npc, PropTab::Npc), PropTab::Npc);

    let without_npc = visible_views(
        false, false, false, false, false, false, false, false, false, false, false,
    );
    assert_eq!(
        resolve_active_tab(&without_npc, PropTab::Npc),
        PropTab::Transform
    );

    let player = visible_views(
        false, false, false, false, true, false, false, false, false, true, false,
    );
    assert_eq!(
        resolve_active_tab(&player, PropTab::Npc),
        PropTab::Transform
    );
}

fn tooltip_def(id: &str, owner: Option<u64>) -> Value {
    let mut def = json!({ "id": id, "name": id });
    if let Some(owner) = owner {
        def["owner_entity_id"] = json!(owner);
    }
    def
}

#[test]
fn own_tooltips_are_own_plus_assigned_legacy() {
    let defs = vec![
        tooltip_def("mine", Some(7)),
        tooltip_def("theirs", Some(9)),
        tooltip_def("demo_move", None),
        tooltip_def("orphan_legacy", None),
    ];
    // Entidad 7 con la demo sin propietario asignada: ve la suya y la
    // asignada, ni la ajena ni la demo sin asignar.
    assert_eq!(
        own_tooltip_ids(&defs, 7, Some("demo_move")),
        vec!["mine".to_string(), "demo_move".to_string()]
    );
    // La misma demo asignada no aparece en otra entidad.
    assert_eq!(own_tooltip_ids(&defs, 9, None), vec!["theirs".to_string()]);
    // Una definición recién creada con owner aparece en su entidad.
    assert!(own_tooltip_ids(&defs, 7, None).contains(&"mine".to_string()));
}

#[test]
fn tooltip_check_is_radio_and_stale_assignment_is_cleared() {
    // Marcar B la activa; desmarcarla deja la entidad sin asignado.
    assert_eq!(assignment_after_check(true, "b"), Some("b".to_string()));
    assert_eq!(assignment_after_check(false, "b"), None);
    // Borrar la activa: fuera de la lista propia → limpieza pendiente.
    let own = vec!["a".to_string()];
    assert!(assignment_is_stale(Some("b"), &own));
    // Borrar otra no toca la asignación vigente.
    assert!(!assignment_is_stale(Some("a"), &own));
    assert!(!assignment_is_stale(None, &own));
}

#[test]
fn tooltip_management_only_when_interactable() {
    assert!(!tooltip_management_visible(false));
    assert!(tooltip_management_visible(true));
    // Recién marcada y sin tooltips: la lista propia queda vacía (solo
    // se pinta el botón de crear, nada más).
    assert!(own_tooltip_ids(&[], 7, None).is_empty());
}

#[test]
fn animation_row_name_width_reserves_every_action() {
    // 3D con check: copiar 26 + play 26 + check 22 + 3 huecos de 6 = 92.
    assert_eq!(
        animation_row_name_width(300.0, true, false, false, true),
        208.0
    );
    // 3D sin check (no embebida): 52 + 2 huecos = 64.
    assert_eq!(
        animation_row_name_width(300.0, false, false, false, true),
        236.0
    );
    // 2D: copiar+play+editar+papelera = 104 + 4 huecos = 128.
    assert_eq!(
        animation_row_name_width(300.0, false, false, false, false),
        172.0
    );
    // Estrecho: el nombre es lo único que se encoge (a 0, sin negativo).
    assert_eq!(
        animation_row_name_width(50.0, true, false, false, true),
        0.0
    );
    // Con botón de envío (personaje): 26 más y un hueco más que con check.
    assert_eq!(
        animation_row_name_width(300.0, true, true, false, true),
        176.0
    );
    // Con botón de quitar transferencia: 26 más y un hueco más.
    assert_eq!(
        animation_row_name_width(300.0, true, false, true, true),
        176.0
    );
    assert_eq!(
        animation_row_name_width(300.0, true, true, true, true),
        144.0
    );
}

#[test]
fn source_model_gate_only_opens_for_character_models() {
    let character = AssetEntry {
        id: None,
        name: "Hero".to_string(),
        path: "C:/models/hero.glb".to_string(),
        model_id: Some("model_hero".to_string()),
        asset: None,
        category: Some("character".to_string()),
        state: Some("ready".to_string()),
        scene_id: None,
    };
    let object = AssetEntry {
        id: None,
        name: "Rock".to_string(),
        path: "C:/models/rock.glb".to_string(),
        model_id: Some("model_object".to_string()),
        asset: None,
        category: Some("object".to_string()),
        state: Some("ready".to_string()),
        scene_id: None,
    };
    let models = vec![character, object];
    // Por model_id y por ruta fuente: personaje sí, objeto no.
    assert!(source_model_is_character(&models, Some("model_hero")));
    assert!(source_model_is_character(
        &models,
        Some("C:/models/hero.glb")
    ));
    assert!(!source_model_is_character(&models, Some("model_object")));
    // Sin ruta o sin entrada en la biblioteca: sin botón.
    assert!(!source_model_is_character(&models, None));
    assert!(!source_model_is_character(&models, Some("missing.glb")));
    assert_eq!(
        source_model_key(&models, Some("C:/models/hero.glb")).as_deref(),
        Some("model_hero")
    );
}

#[test]
fn animation_row_icon_glyph_matches_row_text_size() {
    // La caja clicable es de 26 px; el glifo va a la par del nombre
    // (~12 px), lejos de los ~23 px de `size * 0.78` a caja de 30.
    assert!((14.0..=16.0).contains(&ANIMATION_ROW_ICON_GLYPH));
    assert_eq!(ANIMATION_ROW_BUTTON, 26.0);
}

/// Arnés headless de la lista con 20 clips: el nombre nace pegado al
/// borde izquierdo interior del frame, ninguna acción sale del recto de
/// la ventana y la lista se acota a su tope con scroll interno (el alto
/// consumido no crece con el número de clips).
#[test]
fn animation_rows_fit_on_the_left_with_bounded_list_height() {
    use crate::editor::entity_properties::{PropAnimation, PropEntity};

    let ctx = egui::Context::default();
    rai_engine_ui::theme::apply(&ctx);
    let mut state = EntityPropertiesState::default();
    state.is_3d = true;
    state.entity = Some(PropEntity {
        id: 7,
        name: "Prueba".to_string(),
        position: [0.0; 3],
        rotation: [0.0; 4],
        scale: [1.0; 3],
        physics_enabled: false,
        physics_type: "static".to_string(),
        animations: (0..20)
            .map(|i| PropAnimation {
                name: format!("Clip número {i} con un nombre bastante largo"),
                loop_: true,
                embedded_in_model: true,
                ..Default::default()
            })
            .collect(),
    });
    state.playing_animation_id = Some("Clip número 1 con un nombre bastante largo".to_string());
    let locale = crate::editor::cli::Locale::parse("es");
    let mut commands: Vec<Value> = Vec::new();

    let mut first_name_rect: Option<egui::Rect> = None;
    let mut max_text_right = 0.0f32;
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(440.0, 800.0),
            )),
            ..Default::default()
        };
        let output = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    animations_tab(ui, &mut state, locale, &mut commands, &[], true);
                });
        });
        // Recto de cada texto pintado (pos + rect de la galley).
        fn collect_text_shapes(
            shapes: &[egui::epaint::ClippedShape],
            out: &mut Vec<(egui::Rect, String)>,
        ) {
            fn collect_shape(shape: &egui::Shape, out: &mut Vec<(egui::Rect, String)>) {
                match shape {
                    egui::Shape::Text(text_shape) => {
                        let text: String =
                            text_shape.galley.rows.iter().map(|r| r.text()).collect();
                        let rect = egui::Rect::from_min_size(
                            text_shape.pos,
                            text_shape.galley.rect.size(),
                        );
                        out.push((rect, text));
                    }
                    egui::Shape::Vec(inner) => {
                        for inner_shape in inner {
                            collect_shape(inner_shape, out);
                        }
                    }
                    _ => {}
                }
            }
            for clipped in shapes {
                collect_shape(&clipped.shape, out);
            }
        }
        let mut texts = Vec::new();
        collect_text_shapes(&output.shapes, &mut texts);
        first_name_rect = texts
            .iter()
            .find(|(_, text)| text.contains("Clip número 0"))
            .map(|(rect, _)| *rect);
        max_text_right = texts
            .iter()
            .map(|(rect, _)| rect.max.x)
            .fold(0.0f32, f32::max);
        // Filas cuyo nombre cae dentro del viewport acotado (tope 300):
        // el contenido total son 20 clips, pero solo caben unas pocas en
        // pantalla — el resto scrollea dentro en vez de hacer crecer la
        // ventana (el cursor del panel raíz es infinito en el arnés, por
        // eso se mide por las shapes visibles).
        let visible_clips = texts
            .iter()
            .filter(|(rect, text)| {
                text.contains("Clip número") && rect.min.y < ANIMATION_LIST_MAX_HEIGHT
            })
            .count();
        let total_clips = texts
            .iter()
            .filter(|(_, text)| text.contains("Clip número"))
            .count();
        println!("clips visibles={visible_clips} totales={total_clips}");
        output.drop_without_applying_deltas();
        // El ScrollArea solo pinta las filas del viewport (total ==
        // visibles): con 20 clips y tope de 300 solo caben unas pocas.
        assert!(
            (5..=8).contains(&visible_clips),
            "viewport no acotado a {ANIMATION_LIST_MAX_HEIGHT}px: visibles={visible_clips}"
        );
    }
    println!("nombre[0] rect={first_name_rect:?} max_text_right={max_text_right:?}");
    // (a) El nombre empieza pegado al borde izquierdo interior del frame.
    let name_rect = first_name_rect.expect("texto del primer clip pintado");
    assert!(
        name_rect.min.x < 24.0,
        "el nombre no está a la izquierda: {name_rect:?}"
    );
    // (b) Nada de lo pintado se sale de la ventana (440).
    assert!(
        max_text_right <= 440.0,
        "hay texto fuera de la ventana: max_x={max_text_right}"
    );
}

/// Regresión: con nombres cortos la fila de animación ocupaba solo el
/// ancho del texto (egui encoge el `Frame` a su contenido); debe ocupar
/// todo el ancho disponible, como el header de la sección. Además el
/// grupo de acciones va a la derecha (check, copiar, play) con el alto
/// de fila reducido (caja 26 + relleno vertical 4 por lado).
#[test]
fn animation_rows_span_full_width_with_short_names() {
    use crate::editor::entity_properties::{PropAnimation, PropEntity};

    let ctx = egui::Context::default();
    rai_engine_ui::theme::apply(&ctx);
    let mut state = EntityPropertiesState::default();
    state.is_3d = true;
    state.entity = Some(PropEntity {
        id: 7,
        name: "Prueba".to_string(),
        position: [0.0; 3],
        rotation: [0.0; 4],
        scale: [1.0; 3],
        physics_enabled: false,
        physics_type: "static".to_string(),
        animations: ["Idle", "Walk"]
            .iter()
            .map(|name| PropAnimation {
                name: (*name).to_string(),
                loop_: true,
                embedded_in_model: true,
                root_motion: true,
                ..Default::default()
            })
            .collect(),
    });
    let locale = crate::editor::cli::Locale::parse("es");
    let mut commands: Vec<Value> = Vec::new();

    let mut row_rects = Vec::new();
    let mut texts: Vec<(egui::Rect, String)> = Vec::new();
    let mut check_rects: Vec<egui::Rect> = Vec::new();
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(440.0, 800.0),
            )),
            ..Default::default()
        };
        let output = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    animations_tab(ui, &mut state, locale, &mut commands, &[], true);
                });
        });
        fn collect_row_rects(shapes: &[egui::epaint::ClippedShape], out: &mut Vec<egui::Rect>) {
            fn collect(shape: &egui::Shape, out: &mut Vec<egui::Rect>) {
                match shape {
                    egui::Shape::Rect(rect_shape) if rect_shape.fill == theme::ACCORDION_BG => {
                        out.push(rect_shape.rect);
                    }
                    egui::Shape::Vec(inner) => {
                        for inner_shape in inner {
                            collect(inner_shape, out);
                        }
                    }
                    _ => {}
                }
            }
            for clipped in shapes {
                collect(&clipped.shape, out);
            }
        }
        row_rects.clear();
        collect_row_rects(&output.shapes, &mut row_rects);
        // Glifos de copiar/play (texto centrado en su caja de botón) y
        // caja del check (azul: root_motion=true en estas filas).
        fn collect_actions(
            shapes: &[egui::epaint::ClippedShape],
            out_texts: &mut Vec<(egui::Rect, String)>,
            out_checks: &mut Vec<egui::Rect>,
        ) {
            fn collect(
                shape: &egui::Shape,
                out_texts: &mut Vec<(egui::Rect, String)>,
                out_checks: &mut Vec<egui::Rect>,
            ) {
                match shape {
                    egui::Shape::Text(text_shape) => {
                        let text: String =
                            text_shape.galley.rows.iter().map(|r| r.text()).collect();
                        let rect = egui::Rect::from_min_size(
                            text_shape.pos,
                            text_shape.galley.rect.size(),
                        );
                        out_texts.push((rect, text));
                    }
                    egui::Shape::Rect(rect_shape) if rect_shape.fill == theme::CONTROL_BLUE => {
                        out_checks.push(rect_shape.rect);
                    }
                    egui::Shape::Vec(inner) => {
                        for inner_shape in inner {
                            collect(inner_shape, out_texts, out_checks);
                        }
                    }
                    _ => {}
                }
            }
            for clipped in shapes {
                collect(&clipped.shape, out_texts, out_checks);
            }
        }
        texts.clear();
        check_rects.clear();
        collect_actions(&output.shapes, &mut texts, &mut check_rects);
        output.drop_without_applying_deltas();
    }
    row_rects.sort_by(|a, b| a.min.y.partial_cmp(&b.min.y).unwrap());
    assert_eq!(row_rects.len(), 2, "filas pintadas: {row_rects:?}");
    // Alto reducido: caja de 26 + relleno vertical del frame + borde
    // (1 px por lado: 36).
    let expected_height = ANIMATION_ROW_BUTTON + 2.0 * ANIMATION_ROW_PAD_Y as f32 + 2.0;
    for rect in &row_rects {
        assert!(
            rect.max.x >= 435.0,
            "la fila no ocupa el ancho completo (440): {rect:?}"
        );
        assert!(rect.min.x < 2.0, "la fila no empieza en el borde: {rect:?}");
        assert!(
            (rect.height() - expected_height).abs() <= 1.0,
            "alto de fila no reducido como se espera ({expected_height}): {rect:?}"
        );
    }
    // Grupo de acciones a la derecha: orden visual check < copiar < play
    // y el play pegado al borde interior derecho de la fila.
    for rect in &row_rects {
        let in_row = |r: &egui::Rect| r.center().y >= rect.min.y && r.center().y <= rect.max.y;
        let copy_rect = texts
            .iter()
            .find(|(r, text)| text == icons::COPY && in_row(r))
            .map(|(r, _)| *r)
            .expect("glifo de copiar pintado");
        let play_rect = texts
            .iter()
            .find(|(r, text)| text == icons::PLAY && in_row(r))
            .map(|(r, _)| *r)
            .expect("glifo de play pintado");
        let check_rect = *check_rects
            .iter()
            .find(|r| in_row(r))
            .expect("caja del check pintada");
        println!("fila {rect:?} check={check_rect:?} copy={copy_rect:?} play={play_rect:?}");
        assert!(
            check_rect.center().x < copy_rect.center().x,
            "el check no va primero del grupo: check={check_rect:?} copy={copy_rect:?}"
        );
        assert!(
            copy_rect.center().x < play_rect.center().x,
            "copiar no va antes que play: copy={copy_rect:?} play={play_rect:?}"
        );
        let play_right = play_rect.center().x + ANIMATION_ROW_BUTTON * 0.5;
        let inner_right = rect.max.x - ANIMATION_ROW_PAD_X as f32 - 1.0;
        assert!(
            (play_right - inner_right).abs() <= 2.5,
            "play no está pegado al borde interior derecho ({inner_right}): {rect:?}"
        );
    }
}

/// Filas 2D: sin check, el grupo visual es copiar, play, editar, papelera
/// y la papelera queda pegada al borde interior derecho (en RTL se añade
/// la primera).
#[test]
fn animation_rows_2d_keep_edit_and_trash_after_play() {
    use crate::editor::entity_properties::{PropAnimation, PropEntity};

    let ctx = egui::Context::default();
    rai_engine_ui::theme::apply(&ctx);
    let mut state = EntityPropertiesState::default();
    state.is_3d = false;
    state.entity = Some(PropEntity {
        id: 7,
        name: "Prueba".to_string(),
        position: [0.0; 3],
        rotation: [0.0; 4],
        scale: [1.0; 3],
        physics_enabled: false,
        physics_type: "static".to_string(),
        animations: ["Idle", "Walk"]
            .iter()
            .map(|name| PropAnimation {
                name: (*name).to_string(),
                loop_: true,
                frame_count: 12,
                ..Default::default()
            })
            .collect(),
    });
    let locale = crate::editor::cli::Locale::parse("es");
    let mut commands: Vec<Value> = Vec::new();

    let mut row_rects = Vec::new();
    let mut texts: Vec<(egui::Rect, String)> = Vec::new();
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(440.0, 800.0),
            )),
            ..Default::default()
        };
        let output = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    animations_tab(ui, &mut state, locale, &mut commands, &[], false);
                });
        });
        fn collect(
            shapes: &[egui::epaint::ClippedShape],
            rows: &mut Vec<egui::Rect>,
            out_texts: &mut Vec<(egui::Rect, String)>,
        ) {
            fn walk(
                shape: &egui::Shape,
                rows: &mut Vec<egui::Rect>,
                out_texts: &mut Vec<(egui::Rect, String)>,
            ) {
                match shape {
                    egui::Shape::Rect(rect_shape) if rect_shape.fill == theme::ACCORDION_BG => {
                        rows.push(rect_shape.rect);
                    }
                    egui::Shape::Text(text_shape) => {
                        let text: String =
                            text_shape.galley.rows.iter().map(|r| r.text()).collect();
                        let rect = egui::Rect::from_min_size(
                            text_shape.pos,
                            text_shape.galley.rect.size(),
                        );
                        out_texts.push((rect, text));
                    }
                    egui::Shape::Vec(inner) => {
                        for inner_shape in inner {
                            walk(inner_shape, rows, out_texts);
                        }
                    }
                    _ => {}
                }
            }
            for clipped in shapes {
                walk(&clipped.shape, rows, out_texts);
            }
        }
        row_rects.clear();
        texts.clear();
        collect(&output.shapes, &mut row_rects, &mut texts);
        output.drop_without_applying_deltas();
    }
    row_rects.sort_by(|a, b| a.min.y.partial_cmp(&b.min.y).unwrap());
    assert_eq!(row_rects.len(), 2, "filas pintadas: {row_rects:?}");
    for rect in &row_rects {
        let in_row = |r: &egui::Rect| r.center().y >= rect.min.y && r.center().y <= rect.max.y;
        let glyph = |icon: &str| {
            texts
                .iter()
                .find(|(r, text)| text == icon && in_row(r))
                .map(|(r, _)| *r)
                .expect("glifo pintado")
        };
        let copy_rect = glyph(icons::COPY);
        let play_rect = glyph(icons::PLAY);
        let edit_rect = glyph(icons::PENCIL);
        let trash_rect = glyph(icons::TRASH);
        println!(
            "fila2d {rect:?} copy={copy_rect:?} play={play_rect:?} edit={edit_rect:?} trash={trash_rect:?}"
        );
        assert!(copy_rect.center().x < play_rect.center().x, "copiar < play");
        assert!(play_rect.center().x < edit_rect.center().x, "play < editar");
        assert!(
            edit_rect.center().x < trash_rect.center().x,
            "editar < papelera"
        );
        let trash_right = trash_rect.center().x + ANIMATION_ROW_BUTTON * 0.5;
        let inner_right = rect.max.x - ANIMATION_ROW_PAD_X as f32 - 1.0;
        assert!(
            (trash_right - inner_right).abs() <= 2.5,
            "la papelera no está pegada al borde interior derecho ({inner_right}): {rect:?}"
        );
    }
}

#[test]
fn animation_copy_text_uses_the_clip_name_or_disables() {
    // El identificador útil para comandos/scripts es el nombre del clip.
    assert_eq!(
        animation_copy_text("Armature|Walk"),
        Some("Armature|Walk".to_string())
    );
    assert_eq!(animation_copy_text("  Walk  "), Some("Walk".to_string()));
    // Sin nombre no hay nada que copiar: botón deshabilitado.
    assert_eq!(animation_copy_text(""), None);
    assert_eq!(animation_copy_text("   "), None);
}

#[test]
fn scale_lock_icon_matches_the_locked_state() {
    // Cerrado por defecto (ver `lock_proportions_defaults_to_locked`): el
    // glifo inicial es el candado cerrado y al desbloquear pasa al abierto.
    assert_eq!(scale_lock_icon(true), icons::LOCK);
    assert_eq!(scale_lock_icon(false), icons::LOCK_OPEN);
    assert!(EntityPropertiesState::default().lock_proportions);
    assert_eq!(
        scale_lock_icon(EntityPropertiesState::default().lock_proportions),
        icons::LOCK
    );
}

#[test]
fn convert_to_blueprint_button_uses_the_shared_blueprint_icon() {
    assert_eq!(CONVERT_BLUEPRINT_ICON, icons::BLUEPRINT);
    assert_ne!(CONVERT_BLUEPRINT_ICON, icons::SQUARE);
}

#[test]
fn player_delete_button_is_visible_but_disabled_with_its_tip() {
    assert_eq!(
        delete_button(true, false),
        (false, "The player cannot be deleted")
    );
    assert_eq!(delete_button(false, false), (true, "Delete"));
    assert!(!delete_button(false, true).0);
}

#[test]
fn selection_is_dropped_while_importing_or_failed() {
    for state in ["importing", "failed"] {
        let models = vec![
            model("model_hero", "Hero", Some("character"), None),
            model_with_state("model_rock", "Rock", Some("character"), state),
        ];
        let mut picker = model_picker_for(&models, 1, "character", "model_hero");
        picker.selected = Some("model_rock".to_string());
        carry_selection(&mut picker, Some("model_rock"));
        assert_eq!(picker.selected, None, "estado {state}");
    }
}
