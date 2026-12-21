//! Objetos HUD poligonales (dibujo por clicks en NDC, relleno en overlay).

fn build_object_draw_overlay(
    state: &mut crate::engine2d::engine::State,
    verts: Vec<crate::engine2d::gizmo::GizmoVertex>,
) {
    state.player_ui_object_draw_overlay = crate::engine2d::gizmo::build_from_vertices(&verts);
}

rai_engine_core::impl_player_ui_object!(
    crate::engine2d::engine::State,
    crate::engine2d::ipc,
    crate::engine2d::gizmo::GizmoVertex,
    0.008_f32,
    build_object_draw_overlay
);

pub fn append_object_hud_glyphs(
    objects: &[super::config::PlayerUiObject],
    atlas: &mut crate::engine2d::screen_hud_image::ScreenHudAtlas,
    instances: &mut Vec<crate::engine2d::mesh::InstanceData>,
    viewport_w: f32,
    viewport_h: f32,
    texture_cache: &mut std::collections::HashMap<
        String,
        crate::engine2d::screen_hud_image::ScreenHudPackedImage,
    >,
) {
    for obj in objects {
        let Some(path) = obj.texture_path.as_deref() else {
            continue;
        };
        if path.trim().is_empty() {
            continue;
        }
        let rect = ui_hud_rect_from_vertices(&obj.vertices);
        let opacity = obj.fill_color[3].clamp(0.0, 1.0);
        super::font::build_hud_texture_quad_cached(
            path,
            rect,
            viewport_w,
            viewport_h,
            texture_cache,
            atlas,
            instances,
            opacity,
        );
    }
}
