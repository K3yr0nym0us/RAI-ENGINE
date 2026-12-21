use glam::Vec3;

/// Dirección por defecto (hacia la luz, mismo sentido que el shader histórico).
pub const DEFAULT_LIGHT_DIR: Vec3 = Vec3::new(0.6, 1.0, 0.4);
/// Color de la luz direccional (intensidad ~1; evita saturar el framebuffer sRGB).
pub const DEFAULT_LIGHT_COLOR: Vec3 = Vec3::new(1.0, 0.96, 0.88);
/// Factor de ambiente (0–1). Bajo = caras no iluminadas más oscuras.
pub const DEFAULT_LIGHT_AMBIENT: f32 = 0.06;
/// Multiplicador de color de luz direccional.
pub const DEFAULT_LIGHT_INTENSITY: f32 = 1.0;
/// Factor de oscuridad en zona de sombra (0–1). Alto = sombras más oscuras.
pub const DEFAULT_SHADOW_DARKNESS: f32 = 0.9;
/// Mínimo del rango de oscuridad de sombra en la UI.
pub const SHADOW_DARKNESS_MIN: f32 = 0.9;
/// Máximo del rango de oscuridad de sombra en la UI.
pub const SHADOW_DARKNESS_MAX: f32 = 1.0;
/// Desplazamiento mínimo hacia la luz al comparar sombras (metros).
/// Restaurado tras a125635: con 0.0 la comparación oscilaba con cada
/// micro-movimiento del sol (saltos rápidos con desplazamiento casi nulo).
pub const SHADOW_NORMAL_BIAS_MIN: f32 = 0.004;
/// Desplazamiento máximo en superficies casi paralelas a los rayos del sol.
pub const SHADOW_NORMAL_BIAS_MAX: f32 = 0.028;
/// Offset constante en profundidad del comparador de sombras (NDC).
pub const SHADOW_DEPTH_BIAS_CONST: f32 = 0.0008;
/// Escala de bias por pendiente (1 - N·L).
pub const SHADOW_DEPTH_BIAS_SLOPE: f32 = 0.002;
/// Margen mínimo (m) para buscar casters fuera del frustum de la cámara.
pub const SHADOW_CASTER_MARGIN_MIN_M: f32 = 8.0;
pub(super) fn shadow_ortho_extent_m(world_radius: f32) -> f32 {
    let diagonal = (world_radius * 2.0) * 3.0_f32.sqrt();
    diagonal.max(48.0) * 0.55
}

/// Metros por texel de una ortho de lado `extent_m` con un mapa de `map_size`.
pub(super) fn shadow_world_texel_from(extent_m: f32, map_size: u32) -> f32 {
    2.0 * extent_m / map_size.max(1) as f32
}

/// Con el sol bajo, las sombras se alargan: ampliar la ortho evita que se
/// recorten en el borde del mapa (que el shader interpreta como "sin sombra").
pub(super) fn shadow_grazing_scale(dir_y: f32) -> f32 {
    let grazing = 1.0 - dir_y.clamp(0.0, 1.0);
    1.0 + 0.35 * grazing * grazing
}

/// Distancia «aguas arriba del sol» que se añade al AABB de cada caster durante
/// el culling. Crece con el ángulo rasante: con el sol bajo las sombras se
/// alargan y objetos lejos de la vista pueden proyectar dentro de ella.
pub(super) fn shadow_caster_margin_from(
    world_radius: f32,
    dir_y: f32,
    override_m: Option<f32>,
    enabled: bool,
) -> f32 {
    if !enabled {
        return 0.0;
    }
    if let Some(margin) = override_m {
        return margin.max(0.0);
    }
    let grazing = shadow_grazing_scale(dir_y);
    let extent = shadow_ortho_extent_m(world_radius) * grazing;
    (world_radius * grazing).clamp(SHADOW_CASTER_MARGIN_MIN_M, extent * 2.0)
}
