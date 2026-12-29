//! Texturas de detalle de la cobertura del suelo, generadas aquí: piedra
//! (grano, motas y grietas) y los mapas de normales de piedra y briznas. Todas
//! se repiten sin costura.

use super::ground_cover::hash01;

/// Lado de las texturas de detalle, en texels.
pub(super) const DETAIL_SIDE: u32 = 256;
/// Media lineal del albedo de piedra: el color de cada pieza la compensa.
pub(super) const STONE_MEAN: f32 = 0.78;

pub(super) fn encode_srgb(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let srgb = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (srgb * 255.0).round() as u8
}

/// Ruido de valor en `[0, 1]` que se repite cada `period` nodos a lo ancho de
/// la textura.
fn tiled_noise(x: usize, y: usize, period: usize, salt: u32) -> f32 {
    let step = DETAIL_SIDE as usize / period;
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    let (fx, fy) = (
        smooth((x % step) as f32 / step as f32),
        smooth((y % step) as f32 / step as f32),
    );
    let at = |dx: usize, dy: usize| {
        let node = (
            ((x / step + dx) % period) as i32,
            ((y / step + dy) % period) as i32,
        );
        hash01(node, period, salt)
    };
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * fx;
    let bottom = at(0, 1) + (at(1, 1) - at(0, 1)) * fx;
    top + (bottom - top) * fy
}

/// Mapa de normales (convención OpenGL) de un campo de alturas repetible.
fn normal_map(height: &[f32], strength: f32) -> Vec<u8> {
    let side = DETAIL_SIDE as usize;
    let at = |x: usize, y: usize| height[(y % side) * side + x % side];
    let mut rgba = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            let dx = (at(x + 1, y) - at(x + side - 1, y)) * strength;
            // La fila crece hacia abajo y la normal apunta +Y hacia arriba.
            let dy = (at(x, y + 1) - at(x, y + side - 1)) * strength;
            let length = (dx * dx + dy * dy + 1.0).sqrt();
            let pack = |v: f32| ((v / length * 0.5 + 0.5) * 255.0).round() as u8;
            rgba.extend([pack(-dx), pack(dy), pack(1.0), 255]);
        }
    }
    rgba
}

/// Albedo y normales de la piedra.
pub(super) fn stone_textures() -> [Vec<u8>; 2] {
    let side = DETAIL_SIDE as usize;
    let mut albedo = Vec::with_capacity(side * side * 4);
    let mut height = Vec::with_capacity(side * side);
    for y in 0..side {
        for x in 0..side {
            let body = 0.5 * tiled_noise(x, y, 8, 31)
                + 0.3 * tiled_noise(x, y, 32, 32)
                + 0.2 * tiled_noise(x, y, 128, 33);
            // Las curvas de nivel de un ruido dibujan grietas finas.
            let crack = 1.0 - ((tiled_noise(x, y, 8, 34) - 0.5).abs() / 0.025).min(1.0);
            let speck = hash01(((x / 3) as i32, (y / 3) as i32), 0, 35);
            let tone = if speck > 0.93 {
                -0.3
            } else if speck < 0.04 {
                0.18
            } else {
                0.0
            };
            let value = STONE_MEAN + 0.45 * (body - 0.5) + tone - 0.28 * crack;
            let value = value.clamp(0.2, 1.0);
            albedo.extend([encode_srgb(value); 3]);
            albedo.push(255);
            height.push(body - 0.4 * crack + 0.25 * tone);
        }
    }
    [albedo, normal_map(&height, 5.0)]
}

/// Normales de las briznas: en cada una de las `tones` columnas, un nervio
/// central, venas a los lados y fibras a lo largo.
pub(super) fn blade_normals(tones: usize) -> Vec<u8> {
    let side = DETAIL_SIDE as usize;
    let column = side / tones;
    let mut height = Vec::with_capacity(side * side);
    for y in 0..side {
        for x in 0..side {
            let across = ((x % column) as f32 + 0.5) / column as f32;
            let rib = (1.0 - (across - 0.5).abs() * 6.0).max(0.0);
            let veins = (across * std::f32::consts::TAU * 4.0).cos();
            let fibre = tiled_noise(x, y, 64, 36);
            height.push(0.6 * rib + 0.25 * veins + 0.2 * fibre);
        }
    }
    normal_map(&height, 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detail_textures_have_relief_and_keep_the_mean_tone() {
        let [albedo, normal] = stone_textures();
        let bytes = (DETAIL_SIDE * DETAIL_SIDE * 4) as usize;
        assert_eq!((albedo.len(), normal.len()), (bytes, bytes));
        assert_eq!(blade_normals(8).len(), bytes);
        let linear = |v: u8| {
            let c = f32::from(v) / 255.0;
            ((c + 0.055) / 1.055).powf(2.4)
        };
        let mean = albedo.chunks(4).map(|p| linear(p[0])).sum::<f32>() / (bytes / 4) as f32;
        assert!((mean - STONE_MEAN).abs() < 0.08, "{mean}");
        assert!(normal.chunks(4).any(|p| p[0].abs_diff(128) > 30));
    }
}
