use glam::{Mat4, Vec3};

use crate::engine3d::config_3d::world_bounds::WorldBounds3D;

use super::shadow::{shadow_grazing_scale, shadow_ortho_extent_m};
use super::sun::{SunRiseCardinal, sun_orbit_center};

/// Matriz vista-proyección de la luz. Separada de [`State`] para poder comprobar
/// que cambia con la dirección del sol sin necesidad de un `State` con Vulkan.
///
/// `up` debe ser la normal del plano de órbita del sol (constante para un cardinal),
/// nunca un valor que cambie con `dir.y`: el antiguo umbral `|dir.y| > 0.99`
/// conmutaba entre X e Y y giraba la base de la luz 180°, reflejando el shadow map
/// cada vez que el sol cruzaba el cenit.
pub fn light_view_proj_from(
    center: Vec3,
    dir: Vec3,
    extent: f32,
    map_size: u32,
    up: Vec3,
) -> [[f32; 4]; 4] {
    let dir = dir.normalize();
    let eye = center + dir * extent * 2.5;
    let view = Mat4::look_at_rh(eye, center, up);
    let proj = Mat4::orthographic_rh(-extent, extent, -extent, extent, 0.5, extent * 8.0);
    let mut m = (proj * view).to_cols_array_2d();

    // Texel snapping: anclar el centro del SUELO (donde se ven las sombras) a un
    // centro de texel del shadow map. Sin esto, la matriz de luz rota cada frame
    // con el sol y el punto se desliza subpíxel -> el comparador de profundidad
    // oscila (temblor). Con round(), la rejilla salta en pasos enteros de texel
    // y el depth de cada texel deja de recalcularse en cada micro-movimiento.
    let half = map_size.max(1) as f32 * 0.5;
    let anchor = glam::Vec4::new(center.x, 0.0, center.z, 1.0);
    let clip_x = m[0][0] * anchor.x + m[1][0] * anchor.y + m[2][0] * anchor.z + m[3][0] * anchor.w;
    let clip_y = m[0][1] * anchor.x + m[1][1] * anchor.y + m[2][1] * anchor.z + m[3][1] * anchor.w;
    let clip_w = m[0][3] * anchor.x + m[1][3] * anchor.y + m[2][3] * anchor.z + m[3][3] * anchor.w;
    let px = (clip_x / clip_w) * half;
    let py = (clip_y / clip_w) * half;
    let shift_x = (px.round() - px) / half;
    let shift_y = (py.round() - py) / half;
    // columna 3 = traslación NDC de la ortho; m[col][fila].
    m[3][0] += shift_x;
    m[3][1] += shift_y;
    m
}

/// Semi-lado mínimo de la ortho para que, con el ancla en el suelo, la cámara
/// de luz llegue desde el centro del terreno hasta las 8 esquinas de la caja.
pub(super) fn shadow_ground_corner_extent_m(bounds: &WorldBounds3D) -> f32 {
    let ground = sun_orbit_center(bounds);
    let min = bounds.min_corner();
    let max = bounds.max_corner();
    let mut needed = 0.0_f32;
    for x in [min.x, max.x] {
        for y in [min.y, max.y] {
            for z in [min.z, max.z] {
                needed = needed.max(ground.distance(Vec3::new(x, y, z)));
            }
        }
    }
    needed
}

/// Semi-lado de la ortho de la luz para unos límites y una altura del sol.
pub(super) fn light_shadow_extent_for(bounds: &WorldBounds3D, dir_y: f32) -> f32 {
    shadow_ortho_extent_m(bounds.radius()).max(shadow_ground_corner_extent_m(bounds))
        * shadow_grazing_scale(dir_y)
}

/// Eje `up` de la cámara de luz para un cardinal de salida del sol: la normal
/// del plano de su órbita. Es FIJO por cardinal, nunca depende de `dir.y`: el
/// antiguo `if dir.y.abs() > 0.95 { X } else { Y }` giraba la base 180° al
/// cruzar el cenit y reflejaba el shadow map.
pub fn light_up_for_cardinal(cardinal: SunRiseCardinal) -> Vec3 {
    match cardinal {
        SunRiseCardinal::East | SunRiseCardinal::West => Vec3::Z,
        SunRiseCardinal::North | SunRiseCardinal::South => Vec3::X,
    }
}

/// Matriz de luz para unos límites: usa siempre el suelo como centro, igual que
/// `State::build_light_view_proj`. Separada de `State` para probarla sin Vulkan.
pub(super) fn light_view_proj_for_bounds(
    bounds: &WorldBounds3D,
    dir: Vec3,
    extent: f32,
    map_size: u32,
    cardinal: SunRiseCardinal,
) -> [[f32; 4]; 4] {
    let up = light_up_for_cardinal(cardinal);
    light_view_proj_from(sun_orbit_center(bounds), dir, extent, map_size, up)
}
