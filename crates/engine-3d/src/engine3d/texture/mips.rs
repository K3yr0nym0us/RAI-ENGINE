use std::collections::HashSet;

use ash::vk;

use rai_engine_core::assets::TextureFormat;

use super::array::TextureArray;
use super::types::*;

/// Cadena de mips para el bake/precarga. Cada nivel se reduce exactamente a la
/// mitad con un promedio 2×2 (`downsample_2x`), no con el remuestreador general.
pub(crate) fn generate_mip_chain_owned(base: Vec<u8>, base_w: u32, base_h: u32) -> Vec<Vec<u8>> {
    let level_count = mip_level_count(base_w.max(base_h)) as usize;
    let mut chain = Vec::with_capacity(level_count);
    let mut cw = base_w;
    let mut ch = base_h;
    let mut current = base;
    for _ in 0..level_count {
        if cw <= 1 && ch <= 1 {
            chain.push(current);
            break;
        }
        let nw = (cw / 2).max(1);
        let nh = (ch / 2).max(1);
        // El nivel siguiente se calcula desde el actual y se guarda el actual sin
        // clonarlo (antes se clonaba cada nivel entero solo para conservarlo).
        let next = downsample_2x(&current, cw, ch, nw, nh);
        chain.push(current);
        current = next;
        cw = nw;
        ch = nh;
    }
    chain
}

/// Reduce a la mitad con promedio 2×2: cuatro lecturas y tres sumas por canal.
/// Es el filtro correcto cuando el factor es exactamente 2 (mipmaps); el
/// remuestreador general de `imageops` (pesos en coma flotante + ventana de
/// soporte) solo hace falta para cambios de tamaño arbitrarios.
///
/// Los lados impares o de 1 píxel replican el último texel, igual que
/// `pad_to_blocks` al comprimir. Como `resize_rgba_vec_to_layer`, no corrige
/// gamma: los bytes se promedian tal cual.
pub(super) fn downsample_2x(rgba: &[u8], w: u32, h: u32, nw: u32, nh: u32) -> Vec<u8> {
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    if w == 0 || h == 0 || nw == 0 || nh == 0 || rgba.len() < (w * h * 4) as usize {
        out.fill(255);
        return out;
    }
    let stride = (w * 4) as usize;
    let last_x = (w as usize - 1) * 4;
    let last_y = h as usize - 1;
    for y in 0..nh as usize {
        let y0 = (y * 2).min(last_y) * stride;
        let y1 = (y * 2 + 1).min(last_y) * stride;
        let row0 = &rgba[y0..y0 + stride];
        let row1 = &rgba[y1..y1 + stride];
        for x in 0..nw as usize {
            let x0 = (x * 2 * 4).min(last_x);
            let x1 = (x * 2 * 4 + 4).min(last_x);
            let dst = (y * nw as usize + x) * 4;
            for c in 0..4 {
                let sum = u32::from(row0[x0 + c])
                    + u32::from(row0[x1 + c])
                    + u32::from(row1[x0 + c])
                    + u32::from(row1[x1 + c]);
                out[dst + c] = ((sum + 2) / 4) as u8;
            }
        }
    }
    out
}

/// Valida una cadena de mips cuadrada de cualquier lado (≤ `MODEL_TEXTURE_SIZE`)
/// y devuelve el lado de la base.
pub fn layer_mip_chain_base_side(mips: &[Vec<u8>]) -> Option<u32> {
    let mip0 = mips.first()?;
    let pixels = mip0.len() / 4;
    if pixels == 0 {
        return None;
    }
    let side = (pixels as f64).sqrt().round() as u32;
    if side == 0
        || (side as usize) * (side as usize) != pixels
        || side > MODEL_TEXTURE_SIZE
        || mips.len() != mip_level_count(side) as usize
    {
        return None;
    }
    let mut current = side;
    for mip in mips {
        if mip.len() != (current as usize) * (current as usize) * 4 {
            return None;
        }
        current = (current / 2).max(1);
    }
    Some(side)
}

pub fn layer_mip_chain_valid_for_array(mips: &[Vec<u8>]) -> bool {
    layer_mip_chain_base_side(mips).is_some()
}

/// Reduce un RGBA para que su lado mayor no supere `max_dim` (aspecto intacto).
pub fn clamp_rgba_to_max_source_dim(
    rgba: Vec<u8>,
    w: u32,
    h: u32,
    max_dim: u32,
) -> (Vec<u8>, u32, u32) {
    let max_dim = max_dim.max(1);
    let longest = w.max(h);
    if longest <= max_dim || w == 0 || h == 0 {
        return (rgba, w, h);
    }
    let scale = max_dim as f32 / longest as f32;
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    let out = image::RgbaImage::from_raw(w, h, rgba)
        .map(|img| {
            image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle).into_raw()
        })
        .unwrap_or_else(|| vec![255; (nw as usize * nh as usize * 4).max(4)]);
    (out, nw, nh)
}

/// Mip más grande cuya resolución no supera `cap`; el último si todos la superan.
pub(super) fn select_mip_for_cap(mips: &[Vec<u8>], cap: u32) -> Option<&Vec<u8>> {
    let mut fallback = None;
    for mip in mips {
        let (w, h) = infer_base_dimensions_from_mip0(mip);
        fallback = Some(mip);
        if w.max(h) <= cap.max(1) {
            return Some(mip);
        }
    }
    fallback
}

pub(super) fn infer_base_dimensions_from_mip0(mip0: &[u8]) -> (u32, u32) {
    let pixels = (mip0.len() / 4).max(1) as u32;
    let side = (pixels as f64).sqrt().round() as u32;
    if side * side * 4 == mip0.len() as u32 {
        (side, side)
    } else {
        (1, 1)
    }
}

pub(super) fn mip_level_count(size: u32) -> u32 {
    (u32::BITS - size.leading_zeros()).max(1)
}

/// Formato de bloque del `.raiasset` que corresponde a un `VkFormat` de array.
/// `None` si el array es RGBA8 (sin compresión).
pub fn block_format_for(format: vk::Format) -> Option<TextureFormat> {
    match format {
        TextureArray::BC7_FORMAT => Some(TextureFormat::Bc7Unorm),
        TextureArray::BC5_FORMAT => Some(TextureFormat::Bc5Unorm),
        TextureArray::ASTC6X6_SRGB_FORMAT => Some(TextureFormat::Astc6x6Unorm),
        TextureArray::ASTC6X6_UNORM_FORMAT => Some(TextureFormat::Astc6x6Unorm),
        _ => None,
    }
}

/// Block dimension in pixels for a compressed Vulkan format (4 for BC, 6 for ASTC 6x6).
pub(super) fn block_dim_for(format: vk::Format) -> u32 {
    match format {
        TextureArray::ASTC6X6_SRGB_FORMAT | TextureArray::ASTC6X6_UNORM_FORMAT => 6,
        _ => 4,
    }
}

/// Niveles de mip de un array de bloques de lado side: la cadena se corta en
/// el tamaño de bloque (4x4 BC, 6x6 ASTC). Debajo no hay bloque completo.
pub fn block_array_mip_levels(side: u32, block_dim: u32) -> u32 {
    let block_dim = block_dim.max(1);
    let mut levels = 0u32;
    let mut dim = side.max(block_dim);
    while dim >= block_dim {
        levels += 1;
        if dim == block_dim {
            break;
        }
        dim = (dim / 2).max(1);
    }
    levels.max(1)
}

/// Geometría pura (sin GPU) de un array cuadrado: extent y niveles de mip.
pub(super) fn array_geometry_for(size: u32, format: vk::Format) -> (vk::Extent2D, u32) {
    let levels = if block_format_for(format).is_some() {
        block_array_mip_levels(size, block_dim_for(format))
    } else {
        mip_level_count(size)
    };
    (
        vk::Extent2D {
            width: size,
            height: size,
        },
        levels,
    )
}

/// Bloque de relleno para el formato indicado.
pub(super) fn solid_white_block(format: Option<TextureFormat>) -> Vec<u8> {
    match format {
        Some(TextureFormat::Bc5Unorm) => crate::engine3d::assets::bcn::encode_bc5_level(
            &[128, 128, 255, 255].repeat(4 * 4),
            4,
            4,
        ),
        Some(TextureFormat::Astc6x6Unorm) => {
            // Bloque blanco (fallback genérico). Para normales la capa 0 es fallback;
            // el normal plano ideal sería (128,128,255) pero TextureFormat no distingue
            // color/normal en ASTC. Blanco es seguro para albedo.
            rai_engine_core::assets::encode_astc6x6_level(&[255, 255, 255, 255].repeat(6 * 6), 6, 6)
        }
        _ => {
            let rgba = [255u8; 4 * 4 * 4];
            let surface = intel_tex_2::RgbaSurface {
                data: &rgba,
                width: 4,
                height: 4,
                stride: 4 * 4,
            };
            intel_tex_2::bc7::compress_blocks(&intel_tex_2::bc7::alpha_basic_settings(), &surface)
        }
    }
}

/// Cadena de mips blanca (bloques del formato del array) para rellenar una capa.
pub(super) fn white_block_chain(
    format: Option<TextureFormat>,
    side: u32,
    levels: u32,
) -> Vec<(u32, u32, Vec<u8>)> {
    let block = solid_white_block(format);
    let block_dim = match format {
        Some(TextureFormat::Astc6x6Unorm) => 6u32,
        _ => 4u32,
    };
    let mut chain = Vec::with_capacity(levels as usize);
    let mut side = side;
    for _ in 0..levels {
        let dimension = side.max(block_dim);
        let blocks_w = dimension.div_ceil(block_dim) as usize;
        let blocks_h = dimension.div_ceil(block_dim) as usize;
        chain.push((dimension, dimension, block.repeat(blocks_w * blocks_h)));
        side = (side / 2).max(block_dim);
    }
    chain
}

/// Siguiente capacidad del array (potencias de 2, tope duro `MAX_LAYERS`).
/// Duplica siempre: el array 4K arranca en 4 capas y saltar directo a 256
/// reservaría ~20 GiB de VRAM.
pub(super) fn next_capacity(current: u32) -> u32 {
    let next = current.saturating_mul(2).max(2);
    next.min(TextureArray::MAX_LAYERS)
}

/// Capas que sobreviven a un `resize_side`: todas las empaquetadas, copiadas
/// 1:1. Fija el contrato de que `tex_idx`/`tex_layers` y el atlas de splats
/// siguen apuntando a la misma capa después del cambio de lado.
pub(super) fn resize_layer_pairs(packed_layers: u32) -> impl Iterator<Item = (u32, u32)> {
    (0..packed_layers).map(|layer| (layer, layer))
}

/// Capas de un array comprimido que se rellenan al recrear la imagen con otro
/// lado: solo la 0, que es el fallback blanco. Las demás las sube el repack del
/// tier sobre la imagen nueva mientras la anterior sigue enlazada; pintarlas de
/// blanco antes era trabajo tirado (una cadena de 21 MiB por capa en 4K, con su
/// submit y espera).
pub(super) fn resize_prefilled_layers(_packed_layers: u32) -> std::ops::Range<u32> {
    0..1
}

/// Capas de la imagen nueva que el repack no tocó y que hay que dejar en blanco
/// al enlazarla: son texturas vivas que el job del tier no re-sube (las
/// embebidas del glTF, que no tienen clave `{modelo}::matN`). La 0 ya es el
/// fallback y las capas que no referencia nadie no se pintan.
pub(super) fn staged_layers_to_fill(
    next_layer: u32,
    uploaded: &HashSet<TextureLayer>,
    live: &HashSet<TextureLayer>,
) -> Vec<TextureLayer> {
    (1..next_layer)
        .filter(|layer| !uploaded.contains(layer) && live.contains(layer))
        .collect()
}

/// `true` si `rgba_len` cubre los `w×h` texels RGBA que copia un tile, sin
/// desbordar el producto en dimensiones patológicas.
pub(super) fn tile_data_fits(rgba_len: usize, w: u32, h: u32) -> bool {
    if w == 0 || h == 0 {
        return false;
    }
    let Some(needed) = (w as usize)
        .checked_mul(h as usize)
        .and_then(|texels| texels.checked_mul(4))
    else {
        return false;
    };
    rgba_len >= needed
}

pub(super) fn resize_rgba_vec_to_layer(rgba: Vec<u8>, w: u32, h: u32, tw: u32, th: u32) -> Vec<u8> {
    let expected = (tw * th * 4) as usize;
    if w == tw && h == th && rgba.len() == expected {
        return rgba;
    }
    if let Some(img) = image::RgbaImage::from_raw(w, h, rgba) {
        let resized = image::imageops::resize(&img, tw, th, image::imageops::FilterType::Triangle);
        return resized.into_raw();
    }
    vec![255; expected]
}

/// Resize a la resolución de origen (cuadrada, hasta `MODEL_TEXTURE_SIZE`) + mips.
/// Conserva 2K/4K para que el tier global pueda elegir el mip al subir a GPU.
pub fn build_layer_mip_chain_timed(rgba: Vec<u8>, w: u32, h: u32) -> LayerMipChain {
    let started = std::time::Instant::now();
    let side = w.max(h).clamp(1, MODEL_TEXTURE_SIZE);
    let mut base = resize_rgba_vec_to_layer(rgba, w, h, side, side);
    super::bleed::bleed_transparent(&mut base, side, side);
    let mips = generate_mip_chain_owned(base, side, side);
    log::debug!(
        "[Textura] cadena de mips {side}×{side} ({} niveles) en {} ms",
        mips.len(),
        started.elapsed().as_millis()
    );
    LayerMipChain { mips, side }
}

/// Mip con lado ≤ 256 (o el último) para estimar el albedo medio sin recorrer 4K.
pub fn albedo_sample_mip(mips: &[Vec<u8>]) -> Option<&[u8]> {
    mips.iter()
        .find(|mip| (mip.len() / 4) <= 256 * 256)
        .or_else(|| mips.last())
        .map(Vec::as_slice)
}

/// Albedo medio (lineal aproximado) del mip de muestra de una cadena.
/// Con una cadena codificada se decodifica solo ese nivel (≤ 256²), no la textura.
pub fn chain_albedo_linear(source: TextureChainSource<'_>) -> Option<[f32; 3]> {
    match source {
        TextureChainSource::Rgba(mips) => albedo_sample_mip(mips).map(rgba_mip0_average_linear),
        TextureChainSource::Encoded(chain) => {
            let (level, side) = encoded_sample_level(chain, 256)?;
            let rgba = decode_block_level(chain.format, chain.mips.get(level)?, side);
            Some(rgba_mip0_average_linear(&rgba))
        }
    }
}

/// Ventana de mips de una cadena codificada que encaja en un array de lado
/// `array_side`: `(nivel inicial, niveles a subir)`.
///
/// Ambos lados son potencias de dos, así que el nivel que se convierte en mip 0
/// del array es `log2(chain_side / array_side)` y se suben los `array_mips`
/// niveles siguientes (hasta 4×4). `None` si la cadena es más pequeña que el
/// array (BC7 no se puede escalar) o no llega a 4×4.
pub fn encoded_window_for_array(
    chain_side: u32,
    chain_levels: u32,
    array_side: u32,
    array_mips: u32,
) -> Option<(usize, u32)> {
    if !chain_side.is_power_of_two() || !array_side.is_power_of_two() {
        return None;
    }
    if chain_side < array_side || chain_side < 4 || array_side < 4 {
        return None;
    }
    let start = (chain_side / array_side).trailing_zeros() as usize;
    let levels = array_mips.max(1) as usize;
    if start + levels > chain_levels as usize {
        return None;
    }
    Some((start, levels as u32))
}

/// Regiones que espera `SharedGpu::upload_block_mips` desde el nivel `start` de la
/// cadena: `(lado, lado, bloques)` bajando de lado en lado hasta 4×4. `None` si
/// algún nivel no tiene los bloques que le corresponden. Vale para BC7 y BC5: los
/// dos usan bloques 4×4 de 16 B.
pub(super) fn block_regions_for_window(
    chain: &EncodedMipChain,
    start: usize,
    levels: u32,
    array_side: u32,
) -> Option<Vec<(u32, u32, &[u8])>> {
    let block_dim = match chain.format {
        TextureFormat::Astc6x6Unorm => 6usize,
        _ => 4usize,
    };
    let mut regions = Vec::with_capacity(levels as usize);
    let mut side = array_side.max(block_dim as u32);
    for level in start..start + levels as usize {
        let blocks = chain.mips.get(level)?;
        let blocks_w = (side as usize).div_ceil(block_dim);
        let blocks_h = (side as usize).div_ceil(block_dim);
        let needed = blocks_w * blocks_h * 16;
        if blocks.len() < needed {
            return None;
        }
        regions.push((side, side, &blocks[..needed]));
        side = (side / 2).max(block_dim as u32);
    }
    Some(regions)
}

/// Nivel de la cadena codificada que corresponde al tope del tier: el mip más
/// grande cuyo lado no supere `cap` (el último si todos lo superan). Devuelve
/// `(nivel, lado)`. `None` en formatos que este módulo no sabe decodificar.
pub(super) fn encoded_sample_level(chain: &EncodedMipChain, cap: u32) -> Option<(usize, u32)> {
    if !matches!(
        chain.format,
        TextureFormat::Bc7Unorm | TextureFormat::Bc5Unorm | TextureFormat::Astc6x6Unorm
    ) || chain.mips.is_empty()
    {
        return None;
    }
    let cap = cap.max(1);
    let mut side = chain.side.max(1);
    let mut chosen = (0usize, side);
    for level in 0..chain.mips.len() {
        chosen = (level, side);
        if side <= cap || side == 1 {
            break;
        }
        side = (side / 2).max(1);
    }
    Some(chosen)
}

/// Decodifica un nivel comprimido a RGBA8 cuadrado. Solo lo usan los caminos de
/// fallback: array RGBA o cadena de otro formato/tamaño que el del array. BC5
/// reconstruye la `z` lineal igual que el shader (`normal_z_byte`).
pub(crate) fn decode_block_level(format: TextureFormat, blocks: &[u8], side: u32) -> Vec<u8> {
    if format == TextureFormat::Bc5Unorm {
        return crate::engine3d::assets::bcn::decode_bc5(blocks, side, side);
    }
    if matches!(format, TextureFormat::Astc6x6Unorm) {
        return rai_engine_core::assets::decode_astc6x6_level(blocks, side, side);
    }
    let side = side.max(1);
    let side_usize = side as usize;
    let blocks_per_row = side_usize.div_ceil(4);
    let mut out = vec![0u8; side_usize * side_usize * 4];
    let mut block = [0u8; 4 * 4 * 4];
    for by in 0..blocks_per_row {
        for bx in 0..blocks_per_row {
            let start = (by * blocks_per_row + bx) * 16;
            let Some(compressed) = blocks.get(start..start + 16) else {
                continue;
            };
            bcdec_rs::bc7(compressed, &mut block, 4 * 4);
            for y in 0..4usize {
                let ty = by * 4 + y;
                if ty >= side_usize {
                    break;
                }
                for x in 0..4usize {
                    let tx = bx * 4 + x;
                    if tx >= side_usize {
                        break;
                    }
                    let src = (y * 4 + x) * 4;
                    let dst = (ty * side_usize + tx) * 4;
                    out[dst..dst + 4].copy_from_slice(&block[src..src + 4]);
                }
            }
        }
    }
    out
}

pub(super) fn solid_white_rgba(size: u32) -> Vec<u8> {
    resize_rgba_vec_to_layer(vec![255, 255, 255, 255], 1, 1, size, size)
}

/// Promedio RGB mip0 (sRGB bytes → linear aproximado).
pub fn rgba_mip0_average_linear(mip0: &[u8]) -> [f32; 3] {
    if mip0.len() < 4 {
        return [1.0, 1.0, 1.0];
    }
    let px = mip0.len() / 4;
    if px == 0 {
        return [1.0, 1.0, 1.0];
    }
    let mut r = 0u64;
    let mut g = 0u64;
    let mut b = 0u64;
    for i in 0..px {
        let o = i * 4;
        r += mip0[o] as u64;
        g += mip0[o + 1] as u64;
        b += mip0[o + 2] as u64;
    }
    let n = px as f64;
    [
        (r as f64 / n / 255.0) as f32,
        (g as f64 / n / 255.0) as f32,
        (b as f64 / n / 255.0) as f32,
    ]
}
