use super::rect::{
    UiHudRect, hud_layout_factors, ndc_height_for_width, source_aspect_from_ndc_rect, vertices_bbox,
};
use crate::player_ui::animation::HudElementAnimation;

#[derive(Clone, Debug)]
pub struct PlayerUiImage {
    pub id: u32,
    pub image_path: String,
    pub image_name: String,
    pub center_x: f32,
    pub center_y: f32,
    /// Ancho en NDC; el alto se deriva de `source_aspect` y el viewport.
    pub width: f32,
    pub height: f32,
    /// Relación ancho/alto en píxeles del archivo fuente.
    pub source_aspect: f32,
    pub z_index: i32,
    pub locked: bool,
    /// Animación de entrada del elemento (ver `player_ui::animation`).
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
    /// Animación de salida del elemento.
    pub exit_animation: HudElementAnimation,
    pub exit_animation_duration: f32,
    pub exit_animation_delay: f32,
    pub exit_animation_loop: bool,
}

impl PlayerUiImage {
    pub fn sync_height_for_viewport(&mut self, viewport_w: f32, viewport_h: f32) {
        super::rect::sync_height_for_viewport(
            &mut self.height,
            self.width,
            self.source_aspect,
            viewport_w,
            viewport_h,
        );
    }

    pub fn ui_hud_rect(&self) -> UiHudRect {
        super::rect::ui_hud_rect_fields(self.center_x, self.center_y, self.width, self.height)
    }
}

/// Polígono relleno en NDC (objeto visual HUD).
#[derive(Clone, Debug)]
pub struct PlayerUiObject {
    pub id: u32,
    pub vertices: Vec<[f32; 2]>,
    /// Physical width/height ratio (px) of the vertices' bounding box,
    /// preserved across viewports by `sync_height_for_viewport` (only the
    /// Y offsets from the bbox centre scale; X stays untouched). Always
    /// present; births set it from the initial bbox.
    pub source_aspect: f32,
    pub fill_color: [f32; 4],
    pub texture_path: Option<String>,
    pub z_index: i32,
    pub locked: bool,
    /// Animación de entrada del elemento (ver `player_ui::animation`).
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
    /// Animación de salida del elemento.
    pub exit_animation: HudElementAnimation,
    pub exit_animation_duration: f32,
    pub exit_animation_delay: f32,
    pub exit_animation_loop: bool,
}

impl PlayerUiObject {
    /// Bounding box of the vertices as an NDC rect (`None` when empty).
    pub fn vertices_bbox(&self) -> Option<UiHudRect> {
        vertices_bbox(&self.vertices)
    }

    /// Physical aspect of a vertex set's bbox at the given viewport.
    pub fn source_aspect_for_vertices(
        vertices: &[[f32; 2]],
        viewport_w: f32,
        viewport_h: f32,
    ) -> f32 {
        match vertices_bbox(vertices) {
            Some(rect) => {
                source_aspect_from_ndc_rect(rect.width, rect.height, viewport_w, viewport_h)
            }
            None => 1.0,
        }
    }

    /// Recomputes `source_aspect` from the current bbox at the given
    /// viewport (after creation or a geometry edit; pure moves keep it).
    pub fn refresh_source_aspect(&mut self, viewport_w: f32, viewport_h: f32) {
        if let Some(rect) = self.vertices_bbox() {
            self.source_aspect =
                source_aspect_from_ndc_rect(rect.width, rect.height, viewport_w, viewport_h);
        }
    }

    /// Scales only the Y offsets from the bbox centre so the bbox keeps
    /// its stored physical aspect at this viewport. Idempotent at a fixed
    /// viewport (the desired height derives from width + aspect, never
    /// from the already-synced height) and restores the reference height
    /// when the viewport returns to the reference aspect.
    pub fn sync_height_for_viewport(&mut self, viewport_w: f32, viewport_h: f32) {
        let Some(rect) = self.vertices_bbox() else {
            return;
        };
        if rect.width <= 0.0 || rect.height <= 0.0 || self.source_aspect <= 0.0 {
            return;
        }
        let desired_height =
            ndc_height_for_width(rect.width, self.source_aspect, viewport_w, viewport_h);
        let factor = desired_height / rect.height;
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        for vertex in &mut self.vertices {
            vertex[1] = rect.center_y + (vertex[1] - rect.center_y) * factor;
        }
    }

    /// Vertices rendered at a viewport: the uniform layout transform
    /// about the screen centre, preserving the bbox's physical aspect
    /// and moving it with the layout (authored vertices never mutate).
    pub fn effective_vertices(&self, viewport_w: f32, viewport_h: f32) -> Vec<[f32; 2]> {
        let (fx, fy) = hud_layout_factors(viewport_w, viewport_h);
        self.vertices
            .iter()
            .map(|vertex| [vertex[0] * fx, vertex[1] * fy])
            .collect()
    }
}

/// Physical aspect of a vertex set's bbox at the given viewport.
pub fn source_aspect_from_vertices(vertices: &[[f32; 2]], viewport_w: f32, viewport_h: f32) -> f32 {
    PlayerUiObject::source_aspect_for_vertices(vertices, viewport_w, viewport_h)
}
