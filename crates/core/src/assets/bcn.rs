//! Codec BC1/BC5/BC7 y perfiles de compresión de textura para el cook/build.
//!
//! El bake del editor guarda BC por rol en el `.raiasset` del proyecto (con
//! su propio encoder en engine-3d, mismos ajustes); este codec de core lo usa
//! el cook de build, independiente, para convertir a BC por plataforma las
//! RGBA8 que queden (assets <64 px o codificación fallida) sobre copias en
//! staging. El codificador es `intel_tex_2` y el decodificador `bcdec_rs`,
//! con los ajustes *basic* y el relleno de bordes por replicación del bake.
//!
//! BC5 guarda solo `x`/`y`: al codificar se toman R/G de la imagen y al
//! decodificar la `z` se reconstruye en lineal (los bytes de normal ya van
//! cuantizados 0..1 sin curva; ver `assets::bcn::normal_z_byte` de engine-3d),
//! para que el camino CPU coincida con el shader.
//!
//! Espacio de color: estos helpers trabajan sobre bytes tal cual. El albedo
//! se cocina como dato sRGB (el formato del contenedor no distingue variante
//! sRGB/lineal en BC7/BC1) y los mapas de datos (ORM) van lineales, sin
//! conversión (ver [`pack_orm`]).

use super::rtex::{CompressionType, RtexData, TextureFormat};

/// Qué ajustes BC7 usar: el alfa solo importa en el albedo; el resto de mapas
/// va opaco para dar más bits efectivos al color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bc7AlphaMode {
    /// Conserva el canal alfa (`intel_tex_2` *basic* con alfa).
    Alpha,
    /// Sin alfa (`intel_tex_2` *basic* opaco): decodifica con alfa 255.
    Opaque,
}

/// Perfil de compresión que el cook aplica a una textura. Es el knob que el
/// build elige por tier/plataforma: BC7 para el perfil completo y BC1 para
/// texturas opacas pequeñas o de presupuesto estrecho.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureCompressionProfile {
    /// Mips RGBA8 sin comprimir (respaldo, p. ej. por debajo del tamaño útil).
    Uncompressed,
    /// BC1 (4 bpp): solo RGB opaco; el alfa no se conserva.
    Bc1,
    /// BC7 opaco (8 bpp): mapas de datos (ORM/MR/AO) y emisivo.
    Bc7Opaque,
    /// BC7 con alfa (8 bpp): albedo.
    Bc7Alpha,
    /// BC5 (8 bpp, dos canales): normal maps (`x`/`y`; la `z` se reconstruye).
    Bc5,
    /// ASTC 6×6 LDR (8 bpp, 128-bit block). Perfil Android (cook CLI).
    Astc6x6,
}

impl TextureCompressionProfile {
    /// `texture_format` del `.rtex` que produce este perfil.
    pub fn texture_format(self) -> TextureFormat {
        match self {
            TextureCompressionProfile::Uncompressed => TextureFormat::Rgba8UnormSrgb,
            TextureCompressionProfile::Bc1 => TextureFormat::Bc1Unorm,
            TextureCompressionProfile::Bc7Opaque => TextureFormat::Bc7Unorm,
            TextureCompressionProfile::Bc7Alpha => TextureFormat::Bc7Unorm,
            TextureCompressionProfile::Bc5 => TextureFormat::Bc5Unorm,
            TextureCompressionProfile::Astc6x6 => TextureFormat::Astc6x6Unorm,
        }
    }
}

/// Comprime un nivel RGBA8 a BC1 (bloques 4×4 de 8 B).
///
/// Rellena la imagen a múltiplos de 4 texels replicando el borde, igual que el
/// bake de BC7/BC5. El alfa de entrada se ignora: BC1 solo guarda color (con
/// el modo de 1 bit si el codificador lo activa, que este perfil no busca).
pub fn encode_bc1_level(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let width = width.max(1);
    let height = height.max(1);
    let (padded, padded_w, padded_h) = pad_to_blocks(rgba, width, height);
    let surface = intel_tex_2::RgbaSurface {
        data: &padded,
        width: padded_w,
        height: padded_h,
        stride: padded_w * 4,
    };
    intel_tex_2::bc1::compress_blocks(&surface)
}

/// Comprime un nivel RGBA8 a BC7 (bloques 4×4 de 16 B) con el modo indicado.
pub fn encode_bc7_level(rgba: &[u8], width: u32, height: u32, alpha: Bc7AlphaMode) -> Vec<u8> {
    let width = width.max(1);
    let height = height.max(1);
    let (padded, padded_w, padded_h) = pad_to_blocks(rgba, width, height);
    let surface = intel_tex_2::RgbaSurface {
        data: &padded,
        width: padded_w,
        height: padded_h,
        stride: padded_w * 4,
    };
    let settings = match alpha {
        Bc7AlphaMode::Alpha => intel_tex_2::bc7::alpha_basic_settings(),
        Bc7AlphaMode::Opaque => intel_tex_2::bc7::opaque_basic_settings(),
    };
    intel_tex_2::bc7::compress_blocks(&settings, &surface)
}

/// Cadena de mips BC7 opaca con los ajustes *fast*, repartiendo las filas de
/// bloques entre hilos (los bloques BC son independientes). Para cocinar sobre
/// la marcha la librería de texturas: unas 30 veces más rápida que el perfil
/// *basic* en un solo hilo, con menos de 0,1 dB de diferencia.
pub fn compress_rtex_bc7_parallel(
    rgba: &[u8],
    width: u32,
    height: u32,
) -> Result<RtexData, String> {
    let width = width.max(1);
    let height = height.max(1);
    if rgba.len() != (width as usize) * (height as usize) * 4 {
        return Err("el tamaño de la imagen RGBA no coincide".into());
    }
    let threads = std::thread::available_parallelism()
        .map_or(1, |count| count.get().saturating_sub(2).max(1));
    let settings = intel_tex_2::bc7::opaque_fast_settings();
    let (mut w, mut h) = (width, height);
    let mut mips = Vec::new();
    for level in rgba_mip_chain(rgba, width, height) {
        let (padded, padded_w, padded_h) = pad_to_blocks(&level, w, h);
        let stride = padded_w * 4;
        let rows = (padded_h / 4).div_ceil(threads as u32).max(16) * 4;
        let blocks = std::thread::scope(|scope| {
            let strips: Vec<_> = padded
                .chunks((stride * rows) as usize)
                .map(|strip| {
                    scope.spawn(move || {
                        let surface = intel_tex_2::RgbaSurface {
                            data: strip,
                            width: padded_w,
                            height: strip.len() as u32 / stride,
                            stride,
                        };
                        intel_tex_2::bc7::compress_blocks(&settings, &surface)
                    })
                })
                .collect();
            let mut blocks = Vec::new();
            for strip in strips {
                blocks.extend(strip.join().map_err(|_| "falló el codificador BC7")?);
            }
            Ok::<_, String>(blocks)
        })?;
        mips.push(blocks);
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    Ok(RtexData {
        width,
        height,
        texture_format: TextureFormat::Bc7Unorm,
        compression_type: CompressionType::None,
        mips,
    })
}

/// Comprime un nivel RGBA8 a BC5 (bloques 4×4 de 16 B, dos canales) tomando
/// R/G como `x`/`y` del normal map. La `z` (canal B) no se guarda.
pub fn encode_bc5_level(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let width = width.max(1);
    let height = height.max(1);
    let (padded, padded_w, padded_h) = pad_to_blocks(rgba, width, height);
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

/// Decodifica los bloques BC1 de un mip a RGBA8 exacto (`width`×`height`),
/// recortando el relleno de los mips menores de 4 px. Los bloques que falten
/// en `blocks` salen a cero (mismo criterio indulgente que engine-3d).
pub fn decode_bc1_level(blocks: &[u8], width: u32, height: u32) -> Vec<u8> {
    let width = width.max(1);
    let height = height.max(1);
    let blocks_x = (width as usize).div_ceil(4);
    let blocks_y = (height as usize).div_ceil(4);
    let mut out = vec![0u8; (width as usize) * (height as usize) * 4];
    let mut block = [0u8; 4 * 4 * 4];
    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            let start = (by * blocks_x + bx) * 8;
            let Some(compressed) = blocks.get(start..start + 8) else {
                continue;
            };
            bcdec_rs::bc1(compressed, &mut block, 4 * 4);
            copy_block(&block, &mut out, width, height, bx, by);
        }
    }
    out
}

/// Decodifica los bloques BC7 de un mip a RGBA8 exacto (`width`×`height`),
/// recortando el relleno de los mips menores de 4 px.
pub fn decode_bc7_level(blocks: &[u8], width: u32, height: u32) -> Vec<u8> {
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
            copy_block(&block, &mut out, width, height, bx, by);
        }
    }
    out
}

/// Comprime un nivel RGBA8 a ASTC 6x6 LDR (bloques 6×6 de 16 B).
///
/// Usado por el perfil de cook Android (CLI). Perfil lineal LDR: los bytes
/// fuente se tratan como valores UNORM y el encoder optimiza para decodificación
/// UNORM8.
pub fn encode_astc6x6_level(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let width = width.max(1);
    let height = height.max(1);
    let blocks_x = width.div_ceil(6);
    let blocks_y = height.div_ceil(6);
    let out_len = (blocks_x as usize) * (blocks_y as usize) * 16;
    let mut out = vec![0u8; out_len];
    let config = match ctt_astcenc::config_init(
        ctt_astcenc::Profile::Ldr,
        6,
        6,
        1,
        ctt_astcenc::Preset::Medium,
        ctt_astcenc::Flags::USE_DECODE_UNORM8,
    ) {
        Ok(config) => config,
        Err(_) => return out,
    };
    let mut context = match ctt_astcenc::Context::new(&config) {
        Ok(context) => context,
        Err(_) => return out,
    };
    let mut data = rgba.to_vec();
    let slice: *mut std::ffi::c_void = data.as_mut_ptr().cast();
    let mut slices = [slice];
    let mut image = ctt_astcenc::bindings::astcenc_image {
        dim_x: width,
        dim_y: height,
        dim_z: 1,
        data_type: ctt_astcenc::bindings::astcenc_type_ASTCENC_TYPE_U8,
        data: slices.as_mut_ptr(),
    };
    if context
        .compress(&mut image, ctt_astcenc::Swizzle::IDENTITY, &mut out)
        .is_err()
    {
        out.fill(0);
    }
    out
}

/// Decodifica bloques ASTC 6x6 LDR a RGBA8 exacto (`width`×`height`).
pub fn decode_astc6x6_level(blocks: &[u8], width: u32, height: u32) -> Vec<u8> {
    let width = width.max(1);
    let height = height.max(1);
    let mut out = vec![0u8; (width as usize) * (height as usize) * 4];
    let config = match ctt_astcenc::config_init(
        ctt_astcenc::Profile::Ldr,
        6,
        6,
        1,
        ctt_astcenc::Preset::Medium,
        ctt_astcenc::Flags::USE_DECODE_UNORM8,
    ) {
        Ok(config) => config,
        Err(_) => return out,
    };
    let mut context = match ctt_astcenc::Context::new(&config) {
        Ok(context) => context,
        Err(_) => return out,
    };
    let slice: *mut std::ffi::c_void = out.as_mut_ptr().cast();
    let mut slices = [slice];
    let mut image = ctt_astcenc::bindings::astcenc_image {
        dim_x: width,
        dim_y: height,
        dim_z: 1,
        data_type: ctt_astcenc::bindings::astcenc_type_ASTCENC_TYPE_U8,
        data: slices.as_mut_ptr(),
    };
    let _ = context.decompress(blocks, &mut image, ctt_astcenc::Swizzle::IDENTITY);
    out
}

/// Decodifica los bloques BC5 de un mip a RGBA8 exacto (`width`×`height`):
/// `bcdec_rs` devuelve RG8; la `z` se reconstruye del vector unitario con la
/// misma curva sRGB del shader y el alfa se rellena a opaco.
pub fn decode_bc5_level(blocks: &[u8], width: u32, height: u32) -> Vec<u8> {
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

/// `z` reconstruida de un normal `(x, y)`: los bytes van cuantizados lineales
/// 0..1 (firmado = byte/255*2-1, sin curva), igual que la rama BC5 del shader:
/// deben coincidir.
pub fn normal_z_byte(x: u8, y: u8) -> u8 {
    let nx = f32::from(x) / 255.0 * 2.0 - 1.0;
    let ny = f32::from(y) / 255.0 * 2.0 - 1.0;
    let nz = (1.0 - nx * nx - ny * ny).max(0.0).sqrt();
    ((nz * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Decodifica un mip (los bytes de un nivel de [`RtexData::mips`]) a RGBA8.
///
/// Devuelve `None` solo para RGBA8 truncado; para BC1/BC5/BC7 los bloques
/// ausentes salen a cero.
pub fn decode_bc_level(
    format: TextureFormat,
    blocks: &[u8],
    width: u32,
    height: u32,
) -> Option<Vec<u8>> {
    match format {
        TextureFormat::Rgba8UnormSrgb => {
            let expected = (width.max(1) as usize) * (height.max(1) as usize) * 4;
            (blocks.len() >= expected).then(|| blocks[..expected].to_vec())
        }
        TextureFormat::Bc1Unorm => Some(decode_bc1_level(blocks, width, height)),
        TextureFormat::Bc7Unorm => Some(decode_bc7_level(blocks, width, height)),
        TextureFormat::Bc5Unorm => Some(decode_bc5_level(blocks, width, height)),
        TextureFormat::Astc6x6Unorm => Some(decode_astc6x6_level(blocks, width, height)),
    }
}

/// Dimensiones `(w, h)` del mip `level`, con el mismo reparto por mitades que
/// [`super::rtex::read_rtex`] (`(w / 2).max(1)` por nivel).
pub fn mip_dimensions(width: u32, height: u32, level: usize) -> (u32, u32) {
    let (mut w, mut h) = (width.max(1), height.max(1));
    for _ in 0..level {
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    (w, h)
}

/// Decodifica toda la cadena de un `.rtex` a RGBA8 (mip0..mipN).
///
/// `None` solo si un mip RGBA8 viene truncado. Es el camino de *fallback*
/// para consumidores sin array BC en GPU y la entrada del transcodificador
/// de cook; el runtime 3D sigue subiendo los bloques BC7/BC5 directos.
pub fn decode_rtex_mips_rgba(data: &RtexData) -> Option<Vec<Vec<u8>>> {
    let mut decoded = Vec::with_capacity(data.mips.len());
    for (level, blocks) in data.mips.iter().enumerate() {
        let (w, h) = mip_dimensions(data.width, data.height, level);
        decoded.push(decode_bc_level(data.texture_format, blocks, w, h)?);
    }
    Some(decoded)
}

/// Cocina una imagen RGBA8 (`width`×`height`) al perfil dado: genera la
/// cadena de mips completa (caja 2×2 hasta 1×1) y la comprime.
///
/// El resultado es un [`RtexData`] nuevo y listo para [`super::rtex::write_rtex`];
/// nada de lo editable se modifica. `compression_type` queda en `None`: el
/// códec vive en `texture_format`, no en ese campo (ver el doc del formato).
pub fn compress_rtex_image(
    rgba: &[u8],
    width: u32,
    height: u32,
    profile: TextureCompressionProfile,
) -> Result<RtexData, String> {
    let width = width.max(1);
    let height = height.max(1);
    let expected = (width as usize) * (height as usize) * 4;
    if rgba.len() != expected {
        return Err(format!(
            "la imagen RGBA mide {} bytes, se esperaban {expected} ({width}x{height})",
            rgba.len()
        ));
    }
    let chain = rgba_mip_chain(rgba, width, height);
    let (mut w, mut h) = (width, height);
    let mut mips = Vec::with_capacity(chain.len());
    for level in &chain {
        mips.push(match profile {
            TextureCompressionProfile::Uncompressed => level.clone(),
            TextureCompressionProfile::Bc1 => encode_bc1_level(level, w, h),
            TextureCompressionProfile::Bc7Opaque => {
                encode_bc7_level(level, w, h, Bc7AlphaMode::Opaque)
            }
            TextureCompressionProfile::Bc7Alpha => {
                encode_bc7_level(level, w, h, Bc7AlphaMode::Alpha)
            }
            TextureCompressionProfile::Bc5 => encode_bc5_level(level, w, h),
            TextureCompressionProfile::Astc6x6 => encode_astc6x6_level(level, w, h),
        });
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    Ok(RtexData {
        width,
        height,
        texture_format: profile.texture_format(),
        compression_type: CompressionType::None,
        mips,
    })
}

/// Empaqueta AO + rugosidad + metalicidad en una textura ORM (RGBA8):
/// R = oclusión ambiente, G = rugosidad, B = metalicidad, A = 255.
///
/// Cada plano es de un canal (`width`×`height` bytes); un plano `None` vale
/// 255 (opaco / rugosidad y metalicidad plenas). No reescala: si un plano no
/// mide `width`×`height`, es error (el reescalado es del importador/cook).
///
/// Espacio de color: dato lineal, **no** sRGB. Al cocinarla se usa el perfil
/// BC7 opaco (`Bc7Opaque`); el canal alfa se desperdicia, pero un solo teclado
/// de textura cubre los tres mapas y BC5 (dos canales) obligaría a partirla
/// en dos texturas sin ahorrar frente a BC7 en este contenedor (ver doc).
pub fn pack_orm(
    ao: Option<&[u8]>,
    roughness: Option<&[u8]>,
    metallic: Option<&[u8]>,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, String> {
    let width = width.max(1);
    let height = height.max(1);
    let plane_len = (width as usize) * (height as usize);
    for (name, plane) in [("ao", ao), ("roughness", roughness), ("metallic", metallic)] {
        if let Some(plane) = plane
            && plane.len() != plane_len
        {
            return Err(format!(
                "el plano {name} mide {} bytes, se esperaban {plane_len} ({width}x{height})",
                plane.len()
            ));
        }
    }
    let mut out = vec![0u8; plane_len * 4];
    for i in 0..plane_len {
        out[i * 4] = ao.map_or(255, |p| p[i]);
        out[i * 4 + 1] = roughness.map_or(255, |p| p[i]);
        out[i * 4 + 2] = metallic.map_or(255, |p| p[i]);
        out[i * 4 + 3] = 255;
    }
    Ok(out)
}

/// Cadena de mips RGBA completa (mip0 = la imagen dada) por caja 2×2 hasta
/// 1×1. La comparte el transcodificador cuando una textura trae un solo nivel.
pub fn rgba_mip_chain(rgba: &[u8], width: u32, height: u32) -> Vec<Vec<u8>> {
    let (mut w, mut h) = (width.max(1), height.max(1));
    let mut chain: Vec<Vec<u8>> = vec![rgba.to_vec()];
    while w > 1 || h > 1 {
        let prev = chain.last().expect("cadena no vacía");
        let (next, nw, nh) = downsample_2x2(prev, w, h);
        chain.push(next);
        w = nw;
        h = nh;
    }
    chain
}

/// Downsample por caja 2×2 con clamp de borde. El lado sale de
/// `(lado / 2).max(1)`, el mismo reparto que lee `read_rtex`.
fn downsample_2x2(rgba: &[u8], width: u32, height: u32) -> (Vec<u8>, u32, u32) {
    let nw = (width / 2).max(1);
    let nh = (height / 2).max(1);
    let mut out = vec![0u8; (nw as usize) * (nh as usize) * 4];
    for y in 0..nh {
        for x in 0..nw {
            let mut acc = [0u32; 4];
            for dy in 0..2 {
                for dx in 0..2 {
                    let sx = (2 * x + dx).min(width - 1) as usize;
                    let sy = (2 * y + dy).min(height - 1) as usize;
                    let src = (sy * width as usize + sx) * 4;
                    for c in 0..4 {
                        acc[c] += u32::from(rgba[src + c]);
                    }
                }
            }
            let dst = ((y * nw + x) * 4) as usize;
            for c in 0..4 {
                out[dst + c] = (acc[c] / 4) as u8;
            }
        }
    }
    (out, nw, nh)
}

/// BC1/BC7 trabajan en bloques 4×4: rellena replicando el borde hasta el
/// múltiplo de 4 (con mínimo 4), igual que el bake de engine-3d.
pub fn pad_to_blocks(rgba: &[u8], width: u32, height: u32) -> (Vec<u8>, u32, u32) {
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

fn copy_block(block: &[u8], out: &mut [u8], width: u32, height: u32, bx: usize, by: usize) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::rtex::{read_rtex, write_rtex};

    /// Gradiente suave + ruido determinista (±8): foto sintética para medir
    /// el error medio de ida y vuelta sin depender de archivos externos.
    fn synthetic_photo(width: u32, height: u32) -> Vec<u8> {
        let mut state: u32 = 0x1234_5678;
        let mut next_noise = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((state >> 24) % 17) as i32 - 8
        };
        let mut out = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let r = ((x * 255) / width.max(1)) as i32 + next_noise();
                let g = ((y * 255) / height.max(1)) as i32 + next_noise();
                let b = (((x + y) * 255) / (width + height).max(1)) as i32 + next_noise();
                out.extend_from_slice(&[
                    r.clamp(0, 255) as u8,
                    g.clamp(0, 255) as u8,
                    b.clamp(0, 255) as u8,
                    255,
                ]);
            }
        }
        out
    }

    fn mae_rgb(a: &[u8], b: &[u8]) -> f64 {
        debug_assert_eq!(a.len(), b.len());
        let mut sum = 0f64;
        let mut count = 0f64;
        for (pa, pb) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
            for c in 0..3 {
                sum += f64::from(pa[c].abs_diff(pb[c]));
                count += 1.0;
            }
        }
        sum / count
    }

    /// Vector BC1 calculado a mano (spec DXT1): c0=blanco, c1=negro, índices
    /// 0,1,2,3 en ciclo → paleta blanca, negra, 170 y 85 (mezclas 2:1 y 1:2).
    #[test]
    fn bc1_hand_vector_decodes_exactly() {
        let mut block = Vec::with_capacity(8);
        block.extend_from_slice(&0xFFFFu16.to_le_bytes());
        block.extend_from_slice(&0x0000u16.to_le_bytes());
        // Texel i usa índice i%4, empaquetado LSB primero: 0b11_10_01_00.
        block.extend_from_slice(&[0xE4u8; 4]);
        let out = decode_bc1_level(&block, 4, 4);
        let palette = [255u8, 0, 170, 85];
        for (i, px) in out.as_chunks::<4>().0.iter().enumerate() {
            assert_eq!(px[0], palette[i % 4], "texel {i} rojo");
            assert_eq!(px[1], palette[i % 4], "texel {i} verde");
            assert_eq!(px[2], palette[i % 4], "texel {i} azul");
            assert_eq!(px[3], 255, "texel {i} alfa");
        }
    }

    #[test]
    fn bc1_hand_vector_red_decodes_exactly() {
        let mut block = Vec::new();
        block.extend_from_slice(&0xF800u16.to_le_bytes()); // rojo RGB565 máximo
        block.extend_from_slice(&0x001Fu16.to_le_bytes()); // azul
        block.extend_from_slice(&[0u8; 4]); // todos índice 0 → c0
        let out = decode_bc1_level(&block, 4, 4);
        assert!(
            out.as_chunks::<4>()
                .0
                .iter()
                .all(|px| px == &[255, 0, 0, 255])
        );
    }

    #[test]
    fn bc1_roundtrip_error_is_bounded() {
        let (w, h) = (64, 64);
        let src = synthetic_photo(w, h);
        let blocks = encode_bc1_level(&src, w, h);
        assert_eq!(blocks.len(), TextureFormat::Bc1Unorm.mip_len(w, h));
        let back = decode_bc1_level(&blocks, w, h);
        let mae = mae_rgb(&src, &back);
        eprintln!("BC1 MAE RGB (foto sintética 64x64): {mae:.2}");
        assert!(mae < 8.0, "MAE BC1 demasiado alto: {mae:.2}");
        assert!(back.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
    }

    /// Fixture generado por el encoder: color plano en BC7 con alfa debe
    /// volver casi exacto (el encoder ISPC y el decoder bcdec son
    /// implementaciones independientes; el acuerdo valida ambos caminos).
    #[test]
    fn bc7_solid_color_roundtrips() {
        let src = [30u8, 120, 200, 255].repeat(4 * 4);
        let blocks = encode_bc7_level(&src, 4, 4, Bc7AlphaMode::Alpha);
        assert_eq!(blocks.len(), 16);
        let back = decode_bc7_level(&blocks, 4, 4);
        for (c, expected) in [30i32, 120, 200, 255].into_iter().enumerate() {
            assert!(
                (i32::from(back[c]) - expected).abs() <= 4,
                "canal {c}: {} vs {expected}",
                back[c]
            );
        }
    }

    #[test]
    fn bc7_roundtrip_error_is_bounded() {
        let (w, h) = (64, 64);
        let src = synthetic_photo(w, h);
        let blocks = encode_bc7_level(&src, w, h, Bc7AlphaMode::Opaque);
        assert_eq!(blocks.len(), TextureFormat::Bc7Unorm.mip_len(w, h));
        let back = decode_bc7_level(&blocks, w, h);
        let mae = mae_rgb(&src, &back);
        eprintln!("BC7 MAE RGB (foto sintética 64x64): {mae:.2}");
        assert!(mae < 5.0, "MAE BC7 demasiado alto: {mae:.2}");
    }

    #[test]
    fn bc7_alpha_mode_preserves_alpha_and_opaque_drops_it() {
        let (w, h) = (64, 4);
        let mut src = Vec::new();
        for y in 0..h {
            for x in 0..w {
                src.extend_from_slice(&[200, 60, 60, (x * 4) as u8]);
                let _ = y;
            }
        }
        let alpha_blocks = encode_bc7_level(&src, w, h, Bc7AlphaMode::Alpha);
        let back = decode_bc7_level(&alpha_blocks, w, h);
        let first = back.as_chunks::<4>().0[0];
        let last = back.as_chunks::<4>().0[(w - 1) as usize];
        assert!(first[3] < 16, "alfa inicial: {}", first[3]);
        assert!(last[3] > 240, "alfa final: {}", last[3]);

        let opaque_blocks = encode_bc7_level(&src, w, h, Bc7AlphaMode::Opaque);
        let back = decode_bc7_level(&opaque_blocks, w, h);
        assert!(back.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
    }

    #[test]
    fn compress_bc7_builds_full_chain_and_roundtrips_rtex() {
        let (w, h) = (64, 64);
        let src = synthetic_photo(w, h);
        let data = compress_rtex_image(&src, w, h, TextureCompressionProfile::Bc7Alpha)
            .expect("comprimir");
        assert_eq!(data.texture_format, TextureFormat::Bc7Unorm);
        assert_eq!(data.mips.len(), 7); // 64,32,16,8,4,2,1
        let mut side = w;
        for mip in &data.mips {
            assert_eq!(mip.len(), TextureFormat::Bc7Unorm.mip_len(side, side));
            side = (side / 2).max(1);
        }
        // El artefacto viaja por el contenedor igual que uno del editor.
        let mut buf = Vec::new();
        write_rtex(&mut buf, &data).unwrap();
        let back = read_rtex(&mut std::io::Cursor::new(buf)).unwrap();
        assert_eq!(back.mips, data.mips);

        let decoded = decode_rtex_mips_rgba(&back).expect("decodificar");
        assert_eq!(decoded.len(), 7);
        // Cada nivel decodifica a su tamaño exacto, también bajo 4 px.
        for (level, mip) in decoded.iter().enumerate() {
            let (mw, mh) = mip_dimensions(w, h, level);
            assert_eq!(mip.len(), (mw * mh * 4) as usize, "mip {level}");
        }
        let mae = mae_rgb(&src, &decoded[0]);
        eprintln!("cook BC7α MAE mip0: {mae:.2}");
        assert!(mae < 5.0, "MAE mip0 BC7 del cook: {mae:.2}");
    }

    #[test]
    fn compress_bc1_uses_8_byte_blocks() {
        let (w, h) = (64, 64);
        let src = synthetic_photo(w, h);
        let data =
            compress_rtex_image(&src, w, h, TextureCompressionProfile::Bc1).expect("comprimir");
        assert_eq!(data.texture_format, TextureFormat::Bc1Unorm);
        assert_eq!(data.mips.len(), 7);
        assert_eq!(data.mips[0].len(), 16 * 16 * 8);
        let decoded = decode_rtex_mips_rgba(&data).expect("decodificar");
        assert_eq!(decoded[0].len(), (w * h * 4) as usize);
        let mae = mae_rgb(&src, &decoded[0]);
        eprintln!("cook BC1 MAE mip0: {mae:.2}");
        assert!(mae < 8.0, "MAE mip0 BC1 del cook: {mae:.2}");
    }

    #[test]
    fn compress_uncompressed_keeps_rgba_mips() {
        let src = synthetic_photo(8, 8);
        let data = compress_rtex_image(&src, 8, 8, TextureCompressionProfile::Uncompressed)
            .expect("comprimir");
        assert_eq!(data.texture_format, TextureFormat::Rgba8UnormSrgb);
        assert_eq!(data.mips[0], src);
        assert_eq!(data.mips.len(), 4); // 8,4,2,1
    }

    #[test]
    fn compress_rejects_wrong_rgba_len() {
        let err = compress_rtex_image(&[0u8; 10], 4, 4, TextureCompressionProfile::Bc1)
            .expect_err("debe fallar");
        assert!(err.contains("se esperaban 64"), "{err}");
    }

    #[test]
    fn bc5_roundtrip_reconstructs_flat_normal_z() {
        // Normal plano lineal (128,128,255) en BC5: x/y vuelven casi exactos,
        // la z reconstruida queda casi máxima y el alfa es opaco.
        let src = [128u8, 128, 255, 255].repeat(4 * 4);
        let blocks = encode_bc5_level(&src, 4, 4);
        assert_eq!(blocks.len(), 16);
        let back = decode_bc5_level(&blocks, 4, 4);
        for px in back.as_chunks::<4>().0 {
            assert!((i32::from(px[0]) - 128).abs() <= 4, "x: {px:?}");
            assert!((i32::from(px[1]) - 128).abs() <= 4, "y: {px:?}");
            assert!(px[2] >= 250, "z reconstruida: {px:?}");
            assert_eq!(px[3], 255, "alfa opaco");
        }
        // Y la cadena completa decodifica igual vía el genérico.
        let data = RtexData {
            width: 4,
            height: 4,
            texture_format: TextureFormat::Bc5Unorm,
            compression_type: CompressionType::None,
            mips: vec![blocks],
        };
        assert_eq!(decode_rtex_mips_rgba(&data).expect("bc5"), vec![back]);
    }

    #[test]
    fn pack_orm_maps_channels() {
        let (w, h) = (4, 3);
        let ao: Vec<u8> = (0..12).map(|i| (i * 20) as u8).collect();
        let rough: Vec<u8> = (0..12).map(|i| (250 - i * 10) as u8).collect();
        let metal: Vec<u8> = (0..12).map(|i| (i * 11) as u8).collect();
        let out = pack_orm(Some(&ao), Some(&rough), Some(&metal), w, h).expect("empaquetar");
        for i in 0..12 {
            assert_eq!(
                &out[i * 4..i * 4 + 4],
                &[ao[i], rough[i], metal[i], 255],
                "pixel {i}"
            );
        }
    }

    #[test]
    fn pack_orm_missing_planes_are_opaque_white() {
        let out = pack_orm(None, None, None, 2, 1).expect("empaquetar");
        assert_eq!(out, vec![255, 255, 255, 255, 255, 255, 255, 255]);
    }

    #[test]
    fn pack_orm_rejects_wrong_plane_len() {
        let err = pack_orm(Some(&[0u8; 3]), None, None, 4, 4).expect_err("debe fallar");
        assert!(err.contains("plano ao"), "{err}");
    }

    #[test]
    fn mip_dimensions_halve_like_read_rtex() {
        assert_eq!(mip_dimensions(64, 32, 0), (64, 32));
        assert_eq!(mip_dimensions(64, 32, 3), (8, 4));
        assert_eq!(mip_dimensions(64, 32, 6), (1, 1));
        assert_eq!(mip_dimensions(1, 1, 5), (1, 1));
    }
}
