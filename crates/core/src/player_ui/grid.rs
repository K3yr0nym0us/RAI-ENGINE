use super::config::UiHudRect;

/// Divisiones fijas de la regla en pantalla (NDC): m�ximo = celdas m�s peque�as.
pub const PLAYER_UI_GRID_DIVISIONS: u32 = 48;

/// Uniformes NDC (view_proj + model identidad), mismo layout que crosshair / grid 2D.
pub const NDC_SCREEN_UNIFORM: [[f32; 4]; 9] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
    [-1.0, -1.0, 0.0, 0.0],
];

/// Pasos NDC de la cuadr�cula UI con celdas cuadradas en p�xeles de pantalla.
pub fn player_ui_grid_steps(viewport_w: f32, viewport_h: f32) -> (f32, f32) {
    let aspect = (viewport_w.max(1.0)) / viewport_h.max(1.0);
    let divisions = PLAYER_UI_GRID_DIVISIONS as f32;
    let step_y = 2.0 / divisions;
    let step_x = step_y / aspect;
    (step_x, step_y)
}

/// Alinea un punto NDC al cruce de cuadr�cula m�s cercano.
pub fn snap_ndc_point_to_grid(x: f32, y: f32, step_x: f32, step_y: f32) -> [f32; 2] {
    if step_x <= 1e-6 || step_y <= 1e-6 {
        return [x, y];
    }
    [(x / step_x).round() * step_x, (y / step_y).round() * step_y]
}

/// Alinea el borde m�s cercano del rect�ngulo HUD a la l�nea de cuadr�cula m�s pr�xima.
pub fn snap_ui_hud_rect_to_grid(rect: &mut UiHudRect, step_x: f32, step_y: f32) {
    if step_x <= 1e-6 || step_y <= 1e-6 {
        return;
    }
    let hw = rect.width * 0.5;
    let left = rect.center_x - hw;
    let right = rect.center_x + hw;
    let left_snap = (left / step_x).round() * step_x;
    let right_snap = (right / step_x).round() * step_x;
    if (left - left_snap).abs() <= (right - right_snap).abs() {
        rect.center_x = left_snap + hw;
    } else {
        rect.center_x = right_snap - hw;
    }

    let hh = rect.height * 0.5;
    let bottom = rect.center_y - hh;
    let top = rect.center_y + hh;
    let bottom_snap = (bottom / step_y).round() * step_y;
    let top_snap = (top / step_y).round() * step_y;
    if (bottom - bottom_snap).abs() <= (top - top_snap).abs() {
        rect.center_y = bottom_snap + hh;
    } else {
        rect.center_y = top_snap - hh;
    }
}

/// Line positions of the editing grid in *effective* viewport NDC:
/// effective steps are the authored snap steps scaled by the layout
/// factors, and lines sit at multiples of the effective step from the
/// centre covering `[-1, 1]` on both axes. A line therefore coincides
/// exactly with the transformed authored snap position it belongs to,
/// while the grid always reaches the viewport edges (unlike scaling an
/// authored `[-1, 1]` grid, which insets it by the letterbox factors).
pub fn player_ui_grid_line_positions(viewport_w: f32, viewport_h: f32) -> (Vec<f32>, Vec<f32>) {
    let (step_x_auth, step_y_auth) = player_ui_grid_steps(
        super::config::HUD_REFERENCE_WIDTH_PX,
        super::config::HUD_REFERENCE_HEIGHT_PX,
    );
    let (fx, fy) = super::config::hud_layout_factors(viewport_w, viewport_h);
    let axis = |step_eff: f32| {
        let max_k = (1.0 / step_eff.max(1e-6)).floor() as i32;
        (-max_k..=max_k).map(|k| k as f32 * step_eff).collect()
    };
    (axis(step_x_auth * fx), axis(step_y_auth * fy))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_lines_cover_viewport_and_match_transformed_snap_at_any_aspect() {
        let (step_x_auth, step_y_auth) = player_ui_grid_steps(
            super::super::config::HUD_REFERENCE_WIDTH_PX,
            super::super::config::HUD_REFERENCE_HEIGHT_PX,
        );
        let (ref_xs, ref_ys) = player_ui_grid_line_positions(1920.0, 1080.0);
        for (vw, vh) in [
            (1920.0_f32, 1080.0_f32),
            (2560.0, 1080.0),
            (1890.0, 888.0),
            (800.0, 1000.0),
        ] {
            let (fx, fy) = super::super::config::hud_layout_factors(vw, vh);
            let (step_x, step_y) = (step_x_auth * fx, step_y_auth * fy);
            let (xs, ys) = player_ui_grid_line_positions(vw, vh);
            // (a) Coverage: first/last lines within one step of each edge.
            assert!(
                xs[0] >= -1.0 && xs[0] <= -1.0 + step_x + 1e-6,
                "{vw}x{vh}: primera vertical {} lejos del borde",
                xs[0]
            );
            assert!(
                *xs.last().unwrap() >= 1.0 - step_x - 1e-6 && *xs.last().unwrap() <= 1.0,
                "{vw}x{vh}: �ltima vertical lejos del borde"
            );
            assert!(ys[0] >= -1.0 && ys[0] <= -1.0 + step_y + 1e-6);
            assert!(*ys.last().unwrap() >= 1.0 - step_y - 1e-6 && *ys.last().unwrap() <= 1.0);
            // (b) Every line is a multiple of the effective step and maps
            // back to an authored snap multiple.
            for x in &xs {
                let k = x / step_x;
                assert!((k - k.round()).abs() < 1e-4, "{vw}x{vh}: x={x} no m�ltiplo");
                let authored_k = (x / fx) / step_x_auth;
                assert!(
                    (authored_k - authored_k.round()).abs() < 1e-4,
                    "{vw}x{vh}: x={x} sin correspondencia de snap"
                );
            }
            for y in &ys {
                let k = y / step_y;
                assert!((k - k.round()).abs() < 1e-4, "{vw}x{vh}: y={y} no m�ltiplo");
            }
            // (c) Density follows the effective step: on the axis whose
            // factor is 1 the count matches the reference exactly.
            if fy == 1.0 {
                assert_eq!(ys.len(), ref_ys.len(), "{vw}x{vh}: conteo horizontal");
            }
            if fx == 1.0 {
                assert_eq!(xs.len(), ref_xs.len(), "{vw}x{vh}: conteo vertical");
            }
            assert!(
                xs.len() <= ref_xs.len() * 3 / 2 + 2,
                "{vw}x{vh}: demasiadas verticales"
            );
        }
    }
}
