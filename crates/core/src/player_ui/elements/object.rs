/// Genera la l�gica compartida de objetos HUD poligonales.
///
/// El motor provee `$build_overlay(&mut State, Vec<GizmoVertex>)` porque la
/// construcci�n del buffer difiere (2D: sin GPU, 3D: con `&self.vulkan`).
/// `append_object_hud_glyphs` queda en cada motor por diferencias de firma/tipos.
#[macro_export]
macro_rules! impl_player_ui_object {
    ($state:path, $ipc:path, $gizmo_vertex:path, $handle_radius:expr, $build_overlay:path) => {
        use $ipc::{EngineEvent, PlayerUiObjectListItem, SavePlayerUiObjectSnapshot, send_event};

        const HANDLE_RADIUS: f32 = $handle_radius;

        use rai_engine_core::platform::query_shift_held_os;

        use super::config::PlayerUiObject;
        use super::config::UiHudRect;
        use super::edit::{player_ui_grid_steps, snap_ndc_point_to_grid};
        use super::hud_layers;
        use super::ndc_draw::{push_handle_disc, push_line_segment, push_quad};

        /// Distancia NDC (con aspecto) para cerrar el polígono al clicar el primer punto.
        const CLOSE_THRESHOLD: f32 = 0.028;
        const DRAW_CROSS_ARM: f32 = 0.018;
        pub const DEFAULT_OBJECT_FILL: [f32; 4] = [0.28, 0.55, 0.92, 0.72];

        #[derive(Clone, Debug)]
        pub struct PlayerUiObjectDrawSession {
            pub points_ndc: Vec<[f32; 2]>,
            pub cursor_ndc: Option<[f32; 2]>,
        }

        impl $state {
            fn player_ui_snap_ndc_from_pixel(&self, px: f32, py: f32) -> [f32; 2] {
                // Authored space (see `State::pixel_to_ndc`): snap steps are the
                // reference-viewport steps.
                let mut ndc = self.pixel_to_ndc(px, py);
                if self.shift_held || query_shift_held_os() {
                    let (step_x, step_y) = player_ui_grid_steps(
                        super::config::HUD_REFERENCE_WIDTH_PX,
                        super::config::HUD_REFERENCE_HEIGHT_PX,
                    );
                    ndc = snap_ndc_point_to_grid(ndc[0], ndc[1], step_x, step_y);
                }
                ndc
            }

            pub fn player_ui_object_draw_active(&self) -> bool {
                self.player_ui_object_draw.is_some()
            }

            pub fn set_player_ui_object_draw(&mut self, active: bool) {
                if !self.player_ui_edit_active {
                    return;
                }
                if active {
                    self.player_ui_object_draw = Some(PlayerUiObjectDrawSession {
                        points_ndc: Vec::new(),
                        cursor_ndc: None,
                    });
                    self.clear_player_ui_hud_selection();
                    self.player_ui_text_editing_id = None;
                    self.rebuild_player_ui_object_draw_overlay();
                    log::info!("[player-ui] modo dibujo de objeto HUD activado");
                } else {
                    self.cancel_player_ui_object_draw();
                }
            }

            pub fn cancel_player_ui_object_draw(&mut self) {
                let had_points = self
                    .player_ui_object_draw
                    .as_ref()
                    .is_some_and(|s| !s.points_ndc.is_empty());
                if self.player_ui_object_draw.is_none() {
                    return;
                }
                if had_points {
                    self.push_undo_player_ui_hud();
                }
                self.player_ui_object_draw = None;
                $build_overlay(self, Vec::new());
                send_event(&EngineEvent::PlayerUiObjectDrawEnded);
                log::info!("[player-ui] dibujo de objeto HUD cancelado");
            }

            pub fn update_player_ui_object_draw_cursor(&mut self, px: f32, py: f32) {
                if self.player_ui_object_draw.is_none() {
                    return;
                }
                let cursor = self.player_ui_snap_ndc_from_pixel(px, py);
                if let Some(session) = self.player_ui_object_draw.as_mut() {
                    session.cursor_ndc = Some(cursor);
                }
                self.rebuild_player_ui_object_draw_overlay();
            }

            /// Devuelve `true` si el click fue consumido por el modo dibujo.
            pub fn handle_player_ui_object_draw_click(&mut self, px: f32, py: f32) -> bool {
                if self.player_ui_object_draw.is_none() {
                    return false;
                }
                self.push_undo_player_ui_hud();
                let ndc = self.player_ui_snap_ndc_from_pixel(px, py);
                // Authored-space distance weighting (reference aspect).
                let vw = super::config::HUD_REFERENCE_WIDTH_PX;
                let vh = super::config::HUD_REFERENCE_HEIGHT_PX;

                let close_polygon = self.player_ui_object_draw.as_ref().is_some_and(|s| {
                    s.points_ndc.len() >= 3 && ndc_near(s.points_ndc[0], ndc, vw, vh)
                });

                if close_polygon {
                    let vertices = self
                        .player_ui_object_draw
                        .as_ref()
                        .map(|s| s.points_ndc.clone())
                        .unwrap_or_default();
                    self.player_ui_object_draw = None;
                    $build_overlay(self, Vec::new());
                    self.create_player_ui_object_from_vertices(&vertices);
                    return true;
                }

                if let Some(session) = self.player_ui_object_draw.as_mut() {
                    session.points_ndc.push(ndc);
                    session.cursor_ndc = Some(ndc);
                    self.rebuild_player_ui_object_draw_overlay();
                }
                true
            }

            fn create_player_ui_object_from_vertices(&mut self, vertices: &[[f32; 2]]) {
                if vertices.len() < 3 {
                    return;
                }
                let Some(key) = self.player_ui_screen_key() else {
                    return;
                };

                let id = self.player_ui_text_next_id;
                self.player_ui_text_next_id = self.player_ui_text_next_id.saturating_add(1);

                let texts = self.player_ui_text_boxes.get(&key).map(|v| v.as_slice());
                let buttons = self.player_ui_buttons.get(&key).map(|v| v.as_slice());
                let images = self.player_ui_images.get(&key).map(|v| v.as_slice());
                let objects = self.player_ui_objects.get(&key).map(|v| v.as_slice());
                let z_index = hud_layers::next_z_index_for_screen(texts, buttons, images, objects);

                let entry = PlayerUiObject {
                    id,
                    vertices: vertices.to_vec(),
                    // Born from the drawn bbox in authored (reference) space, so
                    // rendering preserves exactly the polygon just drawn.
                    source_aspect: PlayerUiObject::source_aspect_for_vertices(
                        vertices,
                        super::config::HUD_REFERENCE_WIDTH_PX,
                        super::config::HUD_REFERENCE_HEIGHT_PX,
                    ),
                    fill_color: DEFAULT_OBJECT_FILL,
                    texture_path: None,
                    z_index,
                    locked: false,
                    animation: rai_engine_core::player_ui::HudElementAnimation::None,
                    animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                    animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
                    animation_loop: false,
                    exit_animation: rai_engine_core::player_ui::HudElementAnimation::None,
                    exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                    exit_animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
                    exit_animation_loop: false,
                };

                self.player_ui_objects.entry(key).or_default().push(entry);
                self.player_ui_selected_object_id = Some(id);
                self.player_ui_marked_elements = vec![
                    rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget::Object(id),
                ];
                self.player_ui_selected_text_id = None;
                self.player_ui_selected_button_id = None;
                self.player_ui_selected_image_id = None;
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_boxes_list();
                send_event(&EngineEvent::PlayerUiObjectAdded {
                    id,
                    vertex_count: vertices.len() as u32,
                });
                log::info!(
                    "[player-ui] objeto HUD creado: id={} vértices={}",
                    id,
                    vertices.len()
                );
            }

            pub fn remove_player_ui_object(&mut self, id: u32) -> bool {
                let Some(key) = self.player_ui_screen_key() else {
                    return false;
                };
                if !self
                    .player_ui_objects
                    .get(&key)
                    .is_some_and(|list| list.iter().any(|o| o.id == id))
                {
                    return false;
                }
                self.push_undo_player_ui_hud();
                let Some(list) = self.player_ui_objects.get_mut(&key) else {
                    return false;
                };
                list.retain(|o| o.id != id);
                if self.player_ui_selected_object_id == Some(id) {
                    self.player_ui_selected_object_id = None;
                }
                self.player_ui_text_drag = None;
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_boxes_list();
                send_event(&EngineEvent::PlayerUiObjectRemoved { id });
                log::info!("[player-ui] objeto HUD eliminado: id={id}");
                true
            }

            pub fn import_player_ui_objects_from_save(
                &mut self,
                objects: &[SavePlayerUiObjectSnapshot],
            ) {
                self.player_ui_objects.clear();
                let mut max_id = 0u32;
                for snap in objects {
                    if snap.vertices.len() < 3 {
                        continue;
                    }
                    max_id = max_id.max(snap.id);
                    let key = format!("{}:{}", snap.scope, snap.screen_id);
                    self.player_ui_objects
                        .entry(key)
                        .or_default()
                        .push(PlayerUiObject {
                            id: snap.id,
                            vertices: snap.vertices.clone(),
                            source_aspect: snap.source_aspect.max(0.01),
                            fill_color: snap.fill_color,
                            texture_path: snap.texture_path.clone(),
                            z_index: snap.z_index,
                            locked: snap.locked,
                            animation: snap.animations.animation,
                            animation_duration: snap.animations.animation_duration,
                            animation_delay: snap.animations.animation_delay,
                            animation_loop: snap.animations.animation_loop,
                            exit_animation: snap.animations.exit_animation,
                            exit_animation_duration: snap.animations.exit_animation_duration,
                            exit_animation_delay: snap.animations.exit_animation_delay,
                            exit_animation_loop: snap.animations.exit_animation_loop,
                        });
                }
                if max_id > 0 {
                    self.player_ui_text_next_id =
                        self.player_ui_text_next_id.max(max_id.saturating_add(1));
                }
                if self.player_ui_edit_active {
                    self.rebuild_player_ui_overlay();
                }
            }

            pub fn rebuild_player_ui_object_draw_overlay(&mut self) {
                // Session points are authored; display them through the same
                // render-time Y transform as finished elements.
                let (fx, fy) = super::config::hud_layout_factors(
                    self.size.width.max(1) as f32,
                    self.size.height.max(1) as f32,
                );
                let verts = self
                    .player_ui_object_draw
                    .as_ref()
                    .map(|s| {
                        let points: Vec<[f32; 2]> = s
                            .points_ndc
                            .iter()
                            .map(|p| [p[0] * fx, p[1] * fy])
                            .collect();
                        let cursor = s.cursor_ndc.map(|p| [p[0] * fx, p[1] * fy]);
                        build_object_draw_overlay_verts(&points, cursor)
                    })
                    .unwrap_or_default();
                $build_overlay(self, verts);
            }
        }

        pub fn list_objects_for_event(state: &$state, key: &str) -> Vec<PlayerUiObjectListItem> {
            state
                .player_ui_objects
                .get(key)
                .map(|list| {
                    list.iter()
                        .map(|o| {
                            let texture_name = o
                                .texture_path
                                .as_ref()
                                .and_then(|p| state.hud_image_store.values().find(|m| &m.path == p))
                                .map(|meta| meta.name.clone())
                                .unwrap_or_default();
                            PlayerUiObjectListItem {
                                id: o.id,
                                vertex_count: o.vertices.len() as u32,
                                fill_color: o.fill_color,
                                texture_path: o.texture_path.clone(),
                                texture_name,
                                z_index: o.z_index,
                                locked: o.locked,
                                animations: o.animation_fields(),
                            }
                        })
                        .collect()
                })
                .unwrap_or_default()
        }

        fn ndc_near(a: [f32; 2], b: [f32; 2], vw: f32, vh: f32) -> bool {
            let aspect = (vw.max(1.0)) / vh.max(1.0);
            let dx = (a[0] - b[0]) * aspect;
            let dy = a[1] - b[1];
            dx * dx + dy * dy <= CLOSE_THRESHOLD * CLOSE_THRESHOLD
        }

        fn push_point_cross(verts: &mut Vec<$gizmo_vertex>, x: f32, y: f32, color: [f32; 4]) {
            let z = 0.0_f32;
            push_line_segment(
                verts,
                [x - DRAW_CROSS_ARM, y, z],
                [x + DRAW_CROSS_ARM, y, z],
                color,
            );
            push_line_segment(
                verts,
                [x, y - DRAW_CROSS_ARM, z],
                [x, y + DRAW_CROSS_ARM, z],
                color,
            );
        }

        fn build_object_draw_overlay_verts(
            pts: &[[f32; 2]],
            cursor: Option<[f32; 2]>,
        ) -> Vec<$gizmo_vertex> {
            let cross_color = [1.0_f32, 1.0, 1.0, 1.0];
            let line_color = [1.0_f32, 0.75, 0.0, 1.0];
            let handle_color = [1.0_f32, 0.85, 0.2, 0.95];
            let z = 0.0_f32;
            let mut verts = Vec::new();

            for (i, p) in pts.iter().enumerate() {
                let [x, y] = *p;
                if i == 0 {
                    push_handle_disc(&mut verts, x, y, HANDLE_RADIUS, handle_color);
                } else {
                    push_point_cross(&mut verts, x, y, cross_color);
                }
            }

            for i in 0..pts.len().saturating_sub(1) {
                let [ax, ay] = pts[i];
                let [bx, by] = pts[i + 1];
                push_line_segment(&mut verts, [ax, ay, z], [bx, by, z], line_color);
            }

            if let (Some(last), Some(cur)) = (pts.last().copied(), cursor) {
                push_line_segment(
                    &mut verts,
                    [last[0], last[1], z],
                    [cur[0], cur[1], z],
                    line_color,
                );
                if pts.len() >= 2 {
                    let first = pts[0];
                    push_line_segment(
                        &mut verts,
                        [first[0], first[1], z],
                        [cur[0], cur[1], z],
                        line_color,
                    );
                }
            }

            if let Some([cx, cy]) = cursor {
                push_point_cross(&mut verts, cx, cy, cross_color);
            }

            verts
        }

        pub fn append_polygon_fill(
            verts: &mut Vec<$gizmo_vertex>,
            points: &[[f32; 2]],
            color: [f32; 4],
        ) {
            if points.len() < 3 {
                return;
            }
            let z = 0.0_f32;
            let p0 = points[0];
            for i in 1..points.len().saturating_sub(1) {
                let p1 = points[i];
                let p2 = points[i + 1];
                push_quad(
                    verts,
                    [p0[0], p0[1], z],
                    [p1[0], p1[1], z],
                    [p2[0], p2[1], z],
                    [p0[0], p0[1], z],
                    color,
                );
            }
        }

        pub fn ui_hud_rect_from_vertices(vertices: &[[f32; 2]]) -> UiHudRect {
            if vertices.is_empty() {
                return UiHudRect {
                    center_x: 0.0,
                    center_y: 0.0,
                    width: 0.0,
                    height: 0.0,
                };
            }
            let mut min_x = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            for [x, y] in vertices {
                min_x = min_x.min(*x);
                max_x = max_x.max(*x);
                min_y = min_y.min(*y);
                max_y = max_y.max(*y);
            }
            UiHudRect {
                center_x: (min_x + max_x) * 0.5,
                center_y: (min_y + max_y) * 0.5,
                width: (max_x - min_x).max(1e-6),
                height: (max_y - min_y).max(1e-6),
            }
        }

        pub fn append_object_gizmo_verts(
            verts: &mut Vec<$gizmo_vertex>,
            objects: &[PlayerUiObject],
            selected: Option<u32>,
        ) {
            for obj in objects {
                if obj
                    .texture_path
                    .as_deref()
                    .is_none_or(|p| p.trim().is_empty())
                {
                    append_polygon_fill(verts, &obj.vertices, obj.fill_color);
                }
                if selected == Some(obj.id) {
                    let outline = [1.0_f32, 0.85, 0.2, 0.95];
                    let n = obj.vertices.len();
                    if n >= 2 {
                        for i in 0..n {
                            let a = obj.vertices[i];
                            let b = obj.vertices[(i + 1) % n];
                            push_line_segment(verts, [a[0], a[1], 0.0], [b[0], b[1], 0.0], outline);
                        }
                    }
                }
            }
        }
    };
}
