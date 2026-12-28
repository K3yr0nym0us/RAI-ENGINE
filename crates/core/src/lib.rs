pub mod assets;
pub mod backend_policy;
pub mod built_in_sounds;
pub mod bundled_models;
pub mod camera_filters;
pub mod editor_defaults;
pub mod embedded_fonts;
pub mod footsteps;
pub mod gizmo;
pub mod ground_blend;
pub mod i18n;
pub mod i18n_runtime;
pub mod ipc;
pub mod logging;
pub mod platform;
pub mod player_ui;
pub mod preferences;
pub mod process_metrics;
pub mod project_folder;
pub mod projectile_hardness;
pub mod resource_id;
pub mod save_format;
pub mod scripting;
pub mod sculpt;
pub mod startup_config;
pub mod surface;
pub mod template_content;
pub mod terraform;
pub mod text;
pub mod texture_library;
pub mod texture_refs;

/// Magnitud de gravedad por defecto del mundo (m/s², positiva = hacia abajo).
pub const DEFAULT_GRAVITY_MAGNITUDE: f32 = 15.0;

pub fn point_to_segment_2d(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let dx = bx - ax;
    let dy = by - ay;
    let len_sq = dx * dx + dy * dy;
    if len_sq < 1e-6 {
        return ((px - ax).powi(2) + (py - ay).powi(2)).sqrt();
    }
    let t = ((px - ax) * dx + (py - ay) * dy) / len_sq;
    let t = t.clamp(0.0, 1.0);
    let cx = ax + t * dx;
    let cy = ay + t * dy;
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}
