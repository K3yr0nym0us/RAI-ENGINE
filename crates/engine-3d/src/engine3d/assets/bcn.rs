//! BC7/BC5 para texturas horneadas: compresión en el bake y subida directa a GPU.
//!
//! El `.raiasset` guarda los bloques tal cual: si la cadena es válida para un
//! array de bloques, el loader la conserva codificada (`EncodedMipChain`) y los
//! arrays BC7/BC5 suben los bloques sin decodificar; solo el nivel que pide el
//! tier se decodifica a RGBA para el array estándar. El albedo y los mapas de
//! material van a BC7 (RGBA); los normal maps tangentes verificados van a BC5,
//! que guarda solo `x`/`y` con más precisión por bit y reconstruye la `z` al
//! muestrear en el shader. BC1 solo lo lee el loader (vía core) para assets de
//! build/legados: el bake nunca lo escribe.
//! El cook de build de core (`assets::transcode`) es independiente y trabaja
//! sobre copias en staging, nunca sobre los `.raiasset` del proyecto.

use rai_engine_core::assets::{RtexData, TextureFormat};

/// Qué ajustes BC7 usar. El canal alfa solo importa en el albedo (un material
/// puede ser transparente); MR, AO y emisivo son opacos y se comprimen con 3
/// canales, que deja más bits efectivos al color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bc7AlphaMode {
    /// Albedo: conserva el alfa (`alpha_basic_settings`).
    Alpha,
    /// MR, AO y emisivo: sin alfa (`opaque_basic_settings`).
    Opaque,
}

/// Comprime una cadena de mips RGBA8 a BC7. Devuelve `None` si algún mip no
/// tiene los bytes que le corresponden (el llamador conserva el RGBA).
pub fn encode_bc7_chain(
    mips: &[Vec<u8>],
    width: u32,
    height: u32,
    alpha: Bc7AlphaMode,
) -> Option<Vec<Vec<u8>>> {
    let settings = match alpha {
        Bc7AlphaMode::Alpha => intel_tex_2::bc7::alpha_basic_settings(),
        Bc7AlphaMode::Opaque => intel_tex_2::bc7::opaque_basic_settings(),
    };
    encode_chain(mips, width, height, |surface| {
        intel_tex_2::bc7::compress_blocks(&settings, surface)
    })
}

/// Comprime una cadena de mips RGBA8 a BC5 usando los dos primeros canales
/// (`x`, `y` del normal map). Mismo relleno a múltiplos de 4 y mismos bloques de
/// 16 B que BC7; el canal de la `z` no se guarda.
pub fn encode_bc5_chain(mips: &[Vec<u8>], width: u32, height: u32) -> Option<Vec<Vec<u8>>> {
    if mips.is_empty() || width == 0 || height == 0 {
        return None;
    }
    // Mismo criterio que BC7: por debajo de 64 px el bloque de 16 B no compensa.
    if width.max(height) < 64 {
        return None;
    }
    let mut encoded = Vec::with_capacity(mips.len());
    let (mut w, mut h) = (width, height);
    for mip in mips {
        let expected = TextureFormat::Rgba8UnormSrgb.mip_len(w, h);
        if mip.len() < expected {
            return None;
        }
        encoded.push(encode_bc5_level(&mip[..expected], w, h));
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    Some(encoded)
}

/// Comprime un único nivel RGBA8 a bloques BC5. Rellena a múltiplos de 4 texels
/// replicando el borde y toma R/G (x/y) como dos canales.
pub(crate) fn encode_bc5_level(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let width = width.max(1);
    let height = height.max(1);
    let (padded, padded_w, padded_h) = pad_to_blocks(rgba, width, height);
    // BC5 comprime dos canales: se extrae R/G (x/y) a un búfer RG apretado.
    let mut rg = vec![0u8; (padded_w * padded_h * 2) as usize];
    for (dst, src) in rg
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .zip(padded.as_chunks::<4>().0)
    {
        dst[0] = src[0];
        dst[1] = src[1];
    }
    let surface = intel_tex_2::RgSurface {
        data: &rg,
        width: padded_w,
        height: padded_h,
        stride: padded_w * 2,
    };
    intel_tex_2::bc5::compress_blocks(&surface)
}

/// Recorre la cadena rellenando cada mip a múltiplos de 4 texels y comprimiendo
/// con el codificador BCn indicado.
fn encode_chain(
    mips: &[Vec<u8>],
    width: u32,
    height: u32,
    compress: impl Fn(&intel_tex_2::RgbaSurface<'_>) -> Vec<u8>,
) -> Option<Vec<Vec<u8>>> {
    if mips.is_empty() || width == 0 || height == 0 {
        return None;
    }
    // Por debajo de 64 px BC7 no compensa: el bloque mínimo son 16 B y el
    // RGBA de un mip diminuto pesa menos (p. ej. el blanco 1×1 de un material
    // sin textura pasaría de 4 a 16 B).
    if width.max(height) < 64 {
        return None;
    }
    let mut encoded = Vec::with_capacity(mips.len());
    let (mut w, mut h) = (width, height);
    for mip in mips {
        let expected = TextureFormat::Rgba8UnormSrgb.mip_len(w, h);
        if mip.len() < expected {
            return None;
        }
        let (padded, padded_w, padded_h) = pad_to_blocks(&mip[..expected], w, h);
        let surface = intel_tex_2::RgbaSurface {
            data: &padded,
            width: padded_w,
            height: padded_h,
            stride: padded_w * 4,
        };
        encoded.push(compress(&surface));
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    Some(encoded)
}

/// Mips de un `.rtex` como RGBA8 (identidad si ya venían sin comprimir).
pub fn decode_rtex_mips(rtex: &RtexData) -> Vec<Vec<u8>> {
    let decode: fn(&[u8], u32, u32) -> Vec<u8> = match rtex.texture_format {
        TextureFormat::Bc7Unorm => decode_bc7,
        TextureFormat::Bc5Unorm => decode_bc5,
        // BC1 no tiene array GPU propio: siempre se decodifica a RGBA (core).
        TextureFormat::Bc1Unorm => decode_bc1,
        TextureFormat::Rgba8UnormSrgb => return rtex.mips.clone(),
    };
    let (mut w, mut h) = (rtex.width, rtex.height);
    let mut decoded = Vec::with_capacity(rtex.mips.len());
    for blocks in &rtex.mips {
        decoded.push(decode(blocks, w, h));
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    decoded
}

/// BC7 trabaja en bloques 4×4 y `intel_tex_2` exige dimensiones múltiplas de 4:
/// los mips menores se rellenan replicando el borde.
fn pad_to_blocks(rgba: &[u8], width: u32, height: u32) -> (Vec<u8>, u32, u32) {
    let padded_w = width.max(4).div_ceil(4) * 4;
    let padded_h = height.max(4).div_ceil(4) * 4;
    if padded_w == width && padded_h == height {
        return (rgba.to_vec(), width, height);
    }
    let mut out = vec![0u8; (padded_w * padded_h * 4) as usize];
    for y in 0..padded_h {
        let src_y = y.min(height - 1);
        for x in 0..padded_w {
            let src_x = x.min(width - 1);
            let src = ((src_y * width + src_x) * 4) as usize;
            let dst = ((y * padded_w + x) * 4) as usize;
            out[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
        }
    }
    (out, padded_w, padded_h)
}

/// Decodifica los bloques de un mip a RGBA8 exacto (`width`×`height`), recortando
/// el relleno de los mips menores de 4 px.
pub(crate) fn decode_bc7(blocks: &[u8], width: u32, height: u32) -> Vec<u8> {
    let width = width.max(1);
    let height = height.max(1);
    let blocks_x = (width as usize).div_ceil(4);
    let blocks_y = (height as usize).div_ceil(4);
    let mut out = vec![0u8; (width as usize) * (height as usize) * 4];
    let mut block = [0u8; 4 * 4 * 4];

    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            let start = (by * blocks_x + bx) * 16;
            let Some(compressed) = blocks.get(start..start + 16) else {
                continue;
            };
            bcdec_rs::bc7(compressed, &mut block, 4 * 4);
            for y in 0..4usize {
                let ty = by * 4 + y;
                if ty >= height as usize {
                    break;
                }
                for x in 0..4usize {
                    let tx = bx * 4 + x;
                    if tx >= width as usize {
                        break;
                    }
                    let src = (y * 4 + x) * 4;
                    let dst = (ty * width as usize + tx) * 4;
                    out[dst..dst + 4].copy_from_slice(&block[src..src + 4]);
                }
            }
        }
    }
    out
}

/// Decodifica los bloques de un mip BC1 a RGBA8 exacto (`width`×`height`).
/// BC1 solo lo produce el cook de build (perfil `Bc1` de core); aquí se
/// decodifica con el lector compartido de core, sin array BC1 en GPU.
pub(crate) fn decode_bc1(blocks: &[u8], width: u32, height: u32) -> Vec<u8> {
    rai_engine_core::assets::decode_bc1_level(blocks, width, height)
}

/// Decodifica los bloques de un mip BC5 a RGBA8 exacto (`width`×`height`).
/// `bcdec_rs` devuelve RG8; la `z` se reconstruye del vector unitario y el alfa
/// se rellena a opaco.
pub(crate) fn decode_bc5(blocks: &[u8], width: u32, height: u32) -> Vec<u8> {
    let width = width.max(1);
    let height = height.max(1);
    let blocks_x = (width as usize).div_ceil(4);
    let blocks_y = (height as usize).div_ceil(4);
    let mut out = vec![0u8; (width as usize) * (height as usize) * 4];
    let mut block = [0u8; 4 * 4 * 2];

    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            let start = (by * blocks_x + bx) * 16;
            let Some(compressed) = blocks.get(start..start + 16) else {
                continue;
            };
            // `destination_pitch` en bytes por fila: 4 texels de 2 canales.
            bcdec_rs::bc5(compressed, &mut block, 4 * 2, false);
            for y in 0..4usize {
                let ty = by * 4 + y;
                if ty >= height as usize {
                    break;
                }
                for x in 0..4usize {
                    let tx = bx * 4 + x;
                    if tx >= width as usize {
                        break;
                    }
                    let src = (y * 4 + x) * 2;
                    let dst = (ty * width as usize + tx) * 4;
                    let (x_byte, y_byte) = (block[src], block[src + 1]);
                    out[dst..dst + 4].copy_from_slice(&[
                        x_byte,
                        y_byte,
                        normal_z_byte(x_byte, y_byte),
                        255,
                    ]);
                }
            }
        }
    }
    out
}

/// ¿El canal trae un normal map en espacio tangente? Se comprueba en una muestra
/// de texels que `(x, y)` caen dentro del disco unitario y que el azul coincide
/// con la `z` reconstruida, que es justo el dato que BC5 no guarda. Un albedo,
/// una máscara o un MR no lo cumplen y se quedan en BC7.
pub fn is_tangent_space_normal_map(rgba: &[u8], width: u32, height: u32) -> bool {
    let total = (width as usize) * (height as usize);
    if total == 0 || rgba.len() < total * 4 {
        return false;
    }
    const MAX_SAMPLES: usize = 4096;
    let step = total.div_ceil(MAX_SAMPLES).max(1);
    let (mut samples, mut valid) = (0usize, 0usize);
    let mut index = 0usize;
    while index < total {
        let px = &rgba[index * 4..index * 4 + 4];
        samples += 1;
        // Coordenadas reales del normal y `z` esperada a partir de ellas.
        let nx = srgb_byte_to_normal(px[0]);
        let ny = srgb_byte_to_normal(px[1]);
        let squared = nx * nx + ny * ny;
        let z = (1.0 - squared).max(0.0).sqrt();
        let blue_as_normal = srgb_to_linear(px[2] as f32 / 255.0) * 2.0 - 1.0;
        // Tolerancia de 15/255: cubre ruido de compresión previa del PNG/JPEG.
        if squared <= 1.0 + 1e-3 && (blue_as_normal - z).abs() <= 15.0 / 255.0 {
            valid += 1;
        }
        index += step;
    }
    valid * 100 >= samples * 90
}

fn srgb_to_linear(x: f32) -> f32 {
    if x <= 0.040_45 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x <= 0.003_130_8 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    }
}

fn linear_to_srgb_byte(x: f32) -> u8 {
    (linear_to_srgb(x) * 255.0 + 0.5) as u8
}

/// Byte de un canal normal (sRGB de un dato lineal) → componente en [-1, 1].
fn srgb_byte_to_normal(byte: u8) -> f32 {
    srgb_to_linear(byte as f32 / 255.0) * 2.0 - 1.0
}

/// `z` (en [-1, 1]) → byte del canal azul con la codificación del pipeline.
fn normal_to_srgb_byte(nz: f32) -> u8 {
    linear_to_srgb_byte(nz * 0.5 + 0.5)
}

/// Reconstruye la `z` de un normal map BC5 a partir de los bytes crudos `x`/`y`.
///
/// Es la MISMA operación que `sample_normal_map` de `shaders/raster/forward.frag`:
/// deshace la curva sRGB de `x`/`y`, reconstruye la `z` del vector unitario y la
/// vuelve a codificar como byte, que es el espacio que consume el shader al
/// muestrear los normal maps RGBA. Los normales no se guardan lineales:
/// `encode_linear_data_rgba_as_srgb_bytes` deja el plano (128,128,255) en
/// (188,188,255), y por eso la curva se deshace y se re-aplica.
pub(crate) fn normal_z_byte(x: u8, y: u8) -> u8 {
    let nx = srgb_byte_to_normal(x);
    let ny = srgb_byte_to_normal(y);
    let nz = (1.0 - nx * nx - ny * ny).max(0.0).sqrt();
    normal_to_srgb_byte(nz)
}

/// Normal map sintético con la misma codificación que el pipeline: el valor
/// lineal de cada componente se reescribe a sRGB (`encode_linear_data_rgba_as_srgb_bytes`).
#[cfg(test)]
fn synthetic_normal_map(side: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            // Frecuencia alta (detalle fino por bloque) + jitter determinista:
            // un mapa plano o casi plano no discrimina la calidad del codec.
            let u = (x as f32 + 0.5) / side as f32 * std::f32::consts::TAU * 8.0;
            let v = (y as f32 + 0.5) / side as f32 * std::f32::consts::TAU * 8.0;
            let hash = ((x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663)) >> 8) & 0xff;
            let jitter = (hash as f32 / 255.0 - 0.5) * 0.12;
            let nx = (0.45 * u.sin() * v.cos() + jitter).clamp(-0.95, 0.95);
            let ny = (0.45 * u.cos() * v.sin() - jitter).clamp(-0.95, 0.95);
            let nz = (1.0 - nx * nx - ny * ny).max(0.0).sqrt();
            out.push(linear_to_srgb_byte(nx * 0.5 + 0.5));
            out.push(linear_to_srgb_byte(ny * 0.5 + 0.5));
            out.push(linear_to_srgb_byte(nz * 0.5 + 0.5));
            out.push(255);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_rgba(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
        color.repeat((width * height) as usize)
    }

    #[test]
    fn bc7_chain_shrinks_four_to_one_and_roundtrips() {
        let width = 256;
        let height = 256;
        let mips = vec![
            solid_rgba(256, 256, [30, 120, 200, 255]),
            solid_rgba(128, 128, [30, 120, 200, 255]),
            solid_rgba(64, 64, [30, 120, 200, 255]),
        ];

        let encoded = encode_bc7_chain(&mips, width, height, Bc7AlphaMode::Alpha).expect("encode");
        assert_eq!(encoded.len(), mips.len());
        for (level, blocks) in encoded.iter().enumerate() {
            let side = (width >> level).max(1);
            assert_eq!(
                blocks.len(),
                TextureFormat::Bc7Unorm.mip_len(side, side),
                "tamaño de bloques del mip {level}"
            );
        }
        // 4:1 como mínimo en el mip 0.
        assert_eq!(encoded[0].len() * 4, mips[0].len());

        let rtex = RtexData {
            width,
            height,
            texture_format: TextureFormat::Bc7Unorm,
            compression_type: rai_engine_core::assets::CompressionType::None,
            mips: encoded,
        };
        let decoded = decode_rtex_mips(&rtex);
        assert_eq!(decoded.len(), 3);
        assert_eq!(decoded[0].len(), 256 * 256 * 4);
        // Un color plano debe volver casi igual (BC7 es con pérdida).
        for (channel, expected) in [30i32, 120, 200, 255].into_iter().enumerate() {
            let value = decoded[0][channel] as i32;
            assert!(
                (value - expected).abs() <= 4,
                "canal {channel}: {value} vs {expected}"
            );
        }
    }

    #[test]
    fn bc7_handles_mips_below_block_size() {
        // Cadena 64 → … → 2 → 1: los mips por debajo de 4 px no son múltiplo de 4.
        let mut mips = Vec::new();
        let mut side = 64u32;
        while side >= 1 {
            mips.push(solid_rgba(side, side, [200, 40, 40, 255]));
            if side == 1 {
                break;
            }
            side /= 2;
        }
        let encoded = encode_bc7_chain(&mips, 64, 64, Bc7AlphaMode::Alpha).expect("encode");
        let rtex = RtexData {
            width: 64,
            height: 64,
            texture_format: TextureFormat::Bc7Unorm,
            compression_type: rai_engine_core::assets::CompressionType::None,
            mips: encoded,
        };
        let decoded = decode_rtex_mips(&rtex);
        let last = decoded.last().expect("mip 1x1");
        assert_eq!(last.len(), 4);
        assert_eq!(decoded[decoded.len() - 2].len(), 2 * 2 * 4);
        assert!(last[0] > 150, "el rojo debe sobrevivir al mip 1x1");
    }

    #[test]
    fn bc7_rejects_incomplete_chains() {
        assert!(encode_bc7_chain(&[vec![0u8; 8]], 64, 64, Bc7AlphaMode::Alpha).is_none());
        assert!(encode_bc7_chain(&[], 64, 64, Bc7AlphaMode::Alpha).is_none());
    }

    /// Cadena de mips RGBA8 con mitades sucesivas a partir de `base`.
    fn mip_chain(base: &[u8], side: u32) -> Vec<Vec<u8>> {
        let mut chain = Vec::new();
        let mut current = base.to_vec();
        let mut s = side;
        loop {
            chain.push(current.clone());
            if s == 1 {
                break;
            }
            s /= 2;
            // Media de bloques 2×2 en RGBA (suficiente para el test).
            let src = (s * 2) as usize;
            let mut next = vec![0u8; (s * s * 4) as usize];
            for y in 0..s as usize {
                for x in 0..s as usize {
                    for c in 0..4 {
                        let mut sum = 0u32;
                        for dy in 0..2 {
                            for dx in 0..2 {
                                sum += current[((y * 2 + dy) * src + x * 2 + dx) * 4 + c] as u32;
                            }
                        }
                        next[(y * s as usize + x) * 4 + c] = (sum / 4) as u8;
                    }
                }
            }
            current = next;
        }
        chain
    }

    #[test]
    fn bc5_chain_uses_bc7_block_sizes() {
        let side = 256u32;
        let normal = synthetic_normal_map(side);
        let mips = mip_chain(&normal, side);
        assert_eq!(mips.len(), 9);

        let encoded = encode_bc5_chain(&mips, side, side).expect("encode");
        assert_eq!(encoded.len(), mips.len());
        for (level, blocks) in encoded.iter().enumerate() {
            let level_side = (side >> level).max(1);
            assert_eq!(
                blocks.len(),
                TextureFormat::Bc5Unorm.mip_len(level_side, level_side),
                "tamaño de bloques del mip {level}"
            );
            // BC5 y BC7 comparten bloque: misma huella en el contenedor.
            assert_eq!(
                blocks.len(),
                TextureFormat::Bc7Unorm.mip_len(level_side, level_side)
            );
        }
        // 8 bpp: el mip 0 ocupa un cuarto que el RGBA8.
        assert_eq!(encoded[0].len() * 4, mips[0].len());

        let rtex = RtexData {
            width: side,
            height: side,
            texture_format: TextureFormat::Bc5Unorm,
            compression_type: rai_engine_core::assets::CompressionType::None,
            mips: encoded,
        };
        let decoded = decode_rtex_mips(&rtex);
        assert_eq!(decoded.len(), mips.len());
        assert_eq!(decoded[0].len(), (side * side * 4) as usize);
        // Alfa opaco en todos los texels del mip 0.
        assert!(decoded[0].iter().skip(3).step_by(4).all(|&a| a == 255));
    }

    /// Error medio por canal y reconstrucción de `z` de un normal map sintético.
    #[test]
    fn bc5_normal_map_stays_close_to_the_source() {
        let side = 256u32;
        let normal = synthetic_normal_map(side);
        let mips = mip_chain(&normal, side);

        let encoded = encode_bc5_chain(&mips, side, side).expect("encode");
        let rtex = RtexData {
            width: side,
            height: side,
            texture_format: TextureFormat::Bc5Unorm,
            compression_type: rai_engine_core::assets::CompressionType::None,
            mips: encoded,
        };
        let decoded = decode_rtex_mips(&rtex);

        let mut sum = [0f64; 3];
        let mut worst_z = 0f64;
        let pixels = (side * side) as usize;
        for i in 0..pixels {
            for c in 0..2 {
                sum[c] += (decoded[0][i * 4 + c] as f64 - normal[i * 4 + c] as f64).abs();
            }
            // La `z` decodificada debe reproducir el azul original.
            let err = (decoded[0][i * 4 + 2] as f64 - normal[i * 4 + 2] as f64).abs();
            sum[2] += err;
            worst_z = worst_z.max(err);
        }
        let mean: Vec<f64> = sum.iter().map(|s| s / pixels as f64).collect();
        println!(
            "error medio por canal (x, y, z reconstruida): {:.3} {:.3} {:.3} (peor z {worst_z:.1})",
            mean[0], mean[1], mean[2]
        );
        // BC5 tiene 8 bpp repartidos en dos canales: el error es de ~1 nivel.
        assert!(mean[0] <= 3.0, "error medio en x: {:.3}", mean[0]);
        assert!(mean[1] <= 3.0, "error medio en y: {:.3}", mean[1]);
        assert!(mean[2] <= 4.0, "error medio en z: {:.3}", mean[2]);
        assert!(worst_z <= 16.0, "peor error en z: {worst_z:.1}");

        // BC5 conserva los dos canales mejor de lo que BC7 los destroza cuando
        // se comprime con el mismo presupuesto de bits.
        let bc7 = encode_bc7_chain(&mips, side, side, Bc7AlphaMode::Alpha).expect("encode bc7");
        let bc7_flat = decode_bc7(&bc7[0], side, side);
        let mut bc7_sum = [0f64; 3];
        for i in 0..pixels {
            for c in 0..3 {
                bc7_sum[c] += (bc7_flat[i * 4 + c] as f64 - normal[i * 4 + c] as f64).abs();
            }
        }
        let bc7_mean: Vec<f64> = bc7_sum.iter().map(|s| s / pixels as f64).collect();
        println!(
            "bc7 error medio (x, y, z): {:.3} {:.3} {:.3}",
            bc7_mean[0], bc7_mean[1], bc7_mean[2]
        );
        assert!(
            mean[0] + mean[1] < bc7_mean[0] + bc7_mean[1],
            "BC5 debe ganar en x/y: {:.3}+{:.3} vs {:.3}+{:.3}",
            mean[0],
            mean[1],
            bc7_mean[0],
            bc7_mean[1]
        );
    }

    #[test]
    fn bc5_z_reconstruction_matches_the_forward_shader_formula() {
        // Transcripción literal de `sample_normal_map` de
        // `shaders/raster/forward.frag`: la curva sRGB va aquí escrita a mano para
        // que el test falle si el decodificador de CPU y el shader se separan.
        fn shader_z(x: u8, y: u8) -> u8 {
            fn srgb_to_linear(c: f32) -> f32 {
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            }
            fn linear_to_srgb(c: f32) -> f32 {
                let c = c.clamp(0.0, 1.0);
                if c <= 0.0031308 {
                    c * 12.92
                } else {
                    1.055 * c.powf(1.0 / 2.4) - 0.055
                }
            }
            let nx = srgb_to_linear(x as f32 / 255.0) * 2.0 - 1.0;
            let ny = srgb_to_linear(y as f32 / 255.0) * 2.0 - 1.0;
            let nz = (1.0 - nx * nx - ny * ny).max(0.0).sqrt();
            (linear_to_srgb(nz * 0.5 + 0.5) * 255.0 + 0.5) as u8
        }
        for x in 0..=255u8 {
            for y in 0..=255u8 {
                assert_eq!(
                    normal_z_byte(x, y),
                    shader_z(x, y),
                    "la z reconstruida en CPU y en el shader diverge para ({x}, {y})"
                );
            }
        }

        // Y el decodificador completo usa esa misma fórmula: un normal plano
        // (188,188,255) debe recuperar una z casi máxima.
        let side = 64u32;
        let flat = solid_rgba(side, side, [188, 188, 255, 255]);
        let encoded = encode_bc5_chain(&[flat], side, side).expect("encode");
        let decoded = decode_bc5(&encoded[0], side, side);
        for px in decoded.as_chunks::<4>().0 {
            assert_eq!(px[3], 255, "alfa opaco");
            assert!(
                px[2] >= 250,
                "z de un normal plano: {} (x={}, y={})",
                px[2],
                px[0],
                px[1]
            );
        }
    }

    #[test]
    fn normal_map_detection_accepts_flat_and_rejects_albedo() {
        // Plano tipo normal map: (128,128,255) lineales reescritos a sRGB.
        let flat = solid_rgba(
            64,
            64,
            [
                linear_to_srgb_byte(128.0 / 255.0),
                linear_to_srgb_byte(128.0 / 255.0),
                255,
                255,
            ],
        );
        assert!(is_tangent_space_normal_map(&flat, 64, 64));
        assert!(is_tangent_space_normal_map(
            &synthetic_normal_map(128),
            128,
            128
        ));

        // Albedo con degradado: el azul no es la `z` de (r, g).
        let mut albedo = Vec::with_capacity(64 * 64 * 4);
        for y in 0..64u32 {
            for x in 0..64u32 {
                albedo.extend_from_slice(&[(x * 4) as u8, (y * 4) as u8, 80, 255]);
            }
        }
        assert!(!is_tangent_space_normal_map(&albedo, 64, 64));
        // Máscara blanca: (x, y) fuera del disco unitario.
        assert!(!is_tangent_space_normal_map(
            &solid_rgba(64, 64, [255, 255, 255, 255]),
            64,
            64
        ));
        assert!(!is_tangent_space_normal_map(&[], 64, 64));
    }

    #[test]
    fn bc5_rejects_incomplete_chains() {
        assert!(encode_bc5_chain(&[vec![0u8; 8]], 64, 64).is_none());
        assert!(encode_bc5_chain(&[], 64, 64).is_none());
    }

    #[test]
    fn bc1_rtex_decodes_to_rgba_via_core() {
        // BC1 lo produce el cook de build (`compress_rtex_image` de core); el
        // loader lo decodifica a RGBA porque no hay array BC1 en GPU.
        let solid = solid_rgba(8, 8, [255, 0, 0, 255]);
        let rtex = rai_engine_core::assets::compress_rtex_image(
            &solid,
            8,
            8,
            rai_engine_core::assets::TextureCompressionProfile::Bc1,
        )
        .expect("cook bc1");
        assert_eq!(rtex.texture_format, TextureFormat::Bc1Unorm);
        let decoded = decode_rtex_mips(&rtex);
        assert_eq!(decoded.len(), 4); // 8, 4, 2, 1
        assert_eq!(decoded[0].len(), 8 * 8 * 4);
        assert_eq!(decoded[3].len(), 4);
        for px in decoded[0].as_chunks::<4>().0 {
            assert!(px[0] > 240, "rojo: {px:?}");
            assert!(px[1] < 16 && px[2] < 16, "sin verde/azul: {px:?}");
            assert_eq!(px[3], 255, "alfa opaco");
        }
    }

    #[test]
    fn core_bc7_level_matches_engine_encoder_bytes() {
        // El encoder del bake y el del cook de core deben coincidir: mismos
        // ajustes *basic* y mismo relleno de borde ⇒ mismos bytes BC7, y el
        // decoder de este módulo (el del loader) lee los bloques del cook.
        let side = 64u32;
        let rgba = synthetic_normal_map(side);
        let cooked = rai_engine_core::assets::encode_bc7_level(
            &rgba,
            side,
            side,
            rai_engine_core::assets::Bc7AlphaMode::Alpha,
        );
        let reference = encode_bc7_chain(&[rgba], side, side, Bc7AlphaMode::Alpha).expect("encode");
        assert_eq!(cooked, reference[0]);
        let decoded = decode_bc7(&cooked, side, side);
        assert_eq!(decoded.len(), (side * side * 4) as usize);
    }
}
