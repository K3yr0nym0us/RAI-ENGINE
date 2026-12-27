//! Transcodificación de texturas de un `.raiasset` para el artefacto de build.
//!
//! El bake del editor guarda las texturas en BC por rol (BC7, o BC5 para
//! normales tangentes; RGBA8 solo bajo 64 px o si la codificación falla).
//! Este paso es independiente y puro (bytes → bytes): convierte a BC de la
//! plataforma destino las texturas que lleguen en RGBA8 (proyectos legados
//! del bake sin compresión y assets <64 px del bake actual) y deja pasar
//! intactas las que ya vienen en BC, sin re-codificar con pérdida. Los
//! chunks que no son textura se copian byte a byte (misma forma almacenada,
//! LZ4 incluido); solo cambian los payloads de textura, sus tamaños y los
//! offsets del directorio. Quien llama escribe el resultado solo en copias
//! de staging/dist: nunca en los `.raiasset` del proyecto.

use std::collections::HashMap;

use super::bcn::{
    Bc7AlphaMode, decode_rtex_mips_rgba, encode_astc6x6_level, encode_bc1_level, encode_bc5_level,
    encode_bc7_level, mip_dimensions,
};
use super::raiasset::{ChunkEntry, ChunkType, RaiassetFile, read_material_chunk, read_raiasset};
use super::rtex::{RtexData, TextureFormat, read_rtex, write_rtex};

/// Plataforma destino del artefacto de build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformTextureProfile {
    /// Windows (Vulkan): albedo BC7, normal BC5, resto BC7 opaco.
    WindowsVulkan,
    /// Linux (Vulkan/X11/Wayland): mismo esquema que Windows.
    LinuxVulkan,
    /// Android (ASTC 6x6 LDR). Perfil de cook CLI only: no hay runtime/export
    /// Android en este repo; se verifica inspeccionando el payload.
    AndroidAstc,
}

impl PlatformTextureProfile {
    /// Nombre corto para CLI/logs (`windows` / `linux` / `android`).
    pub fn name(self) -> &'static str {
        match self {
            PlatformTextureProfile::WindowsVulkan => "windows",
            PlatformTextureProfile::LinuxVulkan => "linux",
            PlatformTextureProfile::AndroidAstc => "android",
        }
    }

    /// `true` si el perfil es una plataforma de juego construible end-to-end
    /// por los scripts de build de este repo.
    pub fn is_build_target(self) -> bool {
        matches!(self, Self::WindowsVulkan | Self::LinuxVulkan)
    }

    /// Formato destino de una textura segun plataforma y rol.
    ///
    pub(crate) fn format_for(self, role: TextureRole) -> TextureFormat {
        match self {
            PlatformTextureProfile::WindowsVulkan | PlatformTextureProfile::LinuxVulkan => {
                match role {
                    TextureRole::Normal => TextureFormat::Bc5Unorm,
                    _ => TextureFormat::Bc7Unorm,
                }
            }
            // Android: ASTC 6x6 para todos los roles (formato del perfil).
            PlatformTextureProfile::AndroidAstc => TextureFormat::Astc6x6Unorm,
        }
    }
}

/// Rol de una textura dentro de su material, tal y como lo guarda el chunk
/// `Material` del `.raiasset` (`MaterialDesc`). Es lo que decide el formato
/// destino en el cook.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextureRole {
    /// Albedo (dato sRGB).
    Albedo,
    /// Metallic-roughness glTF: G = rugosidad, B = metalicidad (lineal).
    MetallicRoughness,
    /// Oclusión ambiente: R = AO (lineal).
    Occlusion,
    /// Emisivo.
    Emissive,
    /// Normal map en espacio tangente: x/y (lineal, sin conversión sRGB).
    Normal,
}

impl TextureRole {
    /// Prioridad al resolver una textura compartida entre ranuras: el formato
    /// más restrictivo manda (un normal compartido no debe salir en BC7).
    fn priority(self) -> u8 {
        match self {
            TextureRole::Albedo => 0,
            TextureRole::Emissive => 1,
            TextureRole::Occlusion => 2,
            TextureRole::MetallicRoughness => 3,
            TextureRole::Normal => 4,
        }
    }
}

/// Transcodifica las texturas RGBA8 de un `.raiasset` a los formatos BC de
/// `platform`, devolviendo el archivo de build. Función pura: no toca disco.
///
/// Cada textura RGBA8 se asigna por el rol que le dan los chunks `Material`
/// (albedo→BC7 con alfa si lo tiene, normal→BC5, metallic-roughness/
/// oclusión/emisivo→BC7 opaco). Una textura sin rol asignado se trata como
/// albedo (chunk 0 es el albedo por defecto del loader). Si una textura trae
/// un solo mip se genera la cadena completa; si ya trae cadena se conserva
/// su número de niveles. Las texturas que ya vienen en BC (salida normal del
/// bake del editor) pasan intactas, sin decodificar ni re-codificar.
///
/// **Desviación ORM→BC7Opaque (antes que BC4):** la checklist de build pedía
/// «ORM BC4», pero BC4 es de un solo canal y el pipeline actual no guarda una textura
/// ORM única de 3 canales: guarda metallic-roughness (G+B, dos canales) y
/// oclusión (R) como texturas separadas, muestreadas como tales por el
/// shader. BC4 no puede portar metallic-roughness y, para oclusión, exigiría
/// un `texture_format` Bc4 y un camino de loader/shader nuevos. Hasta que eso
/// exista, MR y AO salen en BC7 opaco (16 B/bloque, igual que BC5); es una
/// limitación de formato declarada, no una elección de calidad.
///
/// Entrada inválida (magic, chunks o texturas corruptas) → `Err` con el
/// contexto del chunk; nunca entra en pánico. Los metadatos no-textura
/// quedan byte-idénticos salvo payloads de textura y offsets/tamaños.
/// Transcodifica las texturas RGBA8 de un `.raiasset` a los formatos de
/// `platform`. Función pura: no toca disco.
pub fn transcode_raiasset_textures(
    input: &[u8],
    platform: PlatformTextureProfile,
) -> Result<Vec<u8>, String> {
    let file = read_raiasset(input.to_vec())
        .map_err(|e| format!("el .raiasset de entrada es inválido: {e}"))?;
    let roles = texture_roles(&file)?;

    // Payload de salida por chunk, en el orden del directorio original.
    let mut payloads: Vec<Payload> = Vec::with_capacity(file.chunks.len());
    for entry in &file.chunks {
        if entry.chunk_type == ChunkType::Texture {
            let rtex = read_texture_body(&file, entry)?;
            let bytes = transcode_texture(&rtex, platform, roles.get(&entry.chunk_index).copied())?;
            payloads.push(Payload::Texture(bytes));
        } else {
            payloads.push(Payload::Stored);
        }
    }

    assemble(&file, &payloads)
}

/// Mapa `chunk_index` de textura → rol, desde los chunks `Material`.
fn texture_roles(file: &RaiassetFile) -> Result<HashMap<u32, TextureRole>, String> {
    let mut roles: HashMap<u32, TextureRole> = HashMap::new();
    let assign = |index: u32, role: TextureRole, roles: &mut HashMap<u32, TextureRole>| {
        if index == u32::MAX {
            return;
        }
        let better = roles
            .get(&index)
            .is_none_or(|current| role.priority() > current.priority());
        if better {
            roles.insert(index, role);
        }
    };
    for entry in file.chunks_of_type(ChunkType::Material) {
        let data = body_bytes(file, entry)
            .map_err(|e| format!("chunk de material {} ilegible: {e}", entry.chunk_index))?;
        let desc = read_material_chunk(data)
            .map_err(|e| format!("chunk de material {} inválido: {e}", entry.chunk_index))?;
        assign(desc.texture_chunk_index, TextureRole::Albedo, &mut roles);
        assign(
            desc.metallic_roughness_texture_chunk_index,
            TextureRole::MetallicRoughness,
            &mut roles,
        );
        assign(
            desc.occlusion_texture_chunk_index,
            TextureRole::Occlusion,
            &mut roles,
        );
        assign(
            desc.emissive_texture_chunk_index,
            TextureRole::Emissive,
            &mut roles,
        );
        assign(
            desc.normal_texture_chunk_index,
            TextureRole::Normal,
            &mut roles,
        );
    }
    Ok(roles)
}

/// Cuerpo ya descomprimido de un chunk (materiales y texturas), con chequeo
/// de rangos sin asumir offsets sanos.
fn body_bytes<'a>(file: &'a RaiassetFile, entry: &ChunkEntry) -> Result<&'a [u8], String> {
    if entry.compressed {
        return file
            .chunk_data(entry)
            .map_err(|e| format!("chunk {}: {e}", entry.chunk_index));
    }
    stored_slice(file, entry)
}

/// Bytes tal y como están almacenados en el archivo (forma LZ4 si aplica).
fn stored_slice<'a>(file: &'a RaiassetFile, entry: &ChunkEntry) -> Result<&'a [u8], String> {
    let start = usize::try_from(entry.offset)
        .map_err(|_| format!("chunk {} con offset fuera de rango", entry.chunk_index))?;
    let size = usize::try_from(entry.size)
        .map_err(|_| format!("chunk {} con tamaño fuera de rango", entry.chunk_index))?;
    let end = start
        .checked_add(size)
        .ok_or_else(|| format!("chunk {} fuera de rango", entry.chunk_index))?;
    file.raw_bytes
        .get(start..end)
        .ok_or_else(|| format!("chunk {} fuera del archivo", entry.chunk_index))
}

fn read_texture_body(file: &RaiassetFile, entry: &ChunkEntry) -> Result<RtexData, String> {
    let data = body_bytes(file, entry)
        .map_err(|e| format!("textura {} ilegible: {e}", entry.chunk_index))?;
    read_rtex(&mut std::io::Cursor::new(data))
        .map_err(|e| format!("textura {} inválida: {e}", entry.chunk_index))
}

/// Cuenta de mips de una cadena completa hasta 1x1.
fn full_mip_count(width: u32, height: u32) -> usize {
    let (mut w, mut h) = (width.max(1), height.max(1));
    let mut count = 1usize;
    while w > 1 || h > 1 {
        w = (w / 2).max(1);
        h = (h / 2).max(1);
        count += 1;
    }
    count
}

/// Completa una cadena de mips RGBA parcial generando los niveles faltantes
/// desde el último mip disponible hasta 1x1.
fn complete_mip_chain(mut levels: Vec<Vec<u8>>, width: u32, height: u32) -> Vec<Vec<u8>> {
    let expected = full_mip_count(width, height);
    if levels.is_empty() {
        return levels;
    }
    if levels.len() >= expected {
        levels.truncate(expected);
        return levels;
    }
    // Extiende desde el último nivel disponible.
    let mut last_index = levels.len() - 1;
    let (mut w, mut h) = mip_dimensions(width, height, last_index);
    while levels.len() < expected {
        let next = downsample_rgba_box2(&levels[last_index], w, h);
        levels.push(next);
        last_index += 1;
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    levels
}

fn downsample_rgba_box2(src: &[u8], w: u32, h: u32) -> Vec<u8> {
    let nw = (w / 2).max(1);
    let nh = (h / 2).max(1);
    let mut out = vec![0u8; (nw as usize) * (nh as usize) * 4];
    for y in 0..nh {
        for x in 0..nw {
            let mut accum = [0u32; 4];
            let mut count = 0u32;
            for oy in 0..2u32 {
                for ox in 0..2u32 {
                    let sx = (x * 2 + ox).min(w - 1);
                    let sy = (y * 2 + oy).min(h - 1);
                    let i = ((sy * w + sx) * 4) as usize;
                    if let Some(px) = src.get(i..i + 4) {
                        accum[0] += px[0] as u32;
                        accum[1] += px[1] as u32;
                        accum[2] += px[2] as u32;
                        accum[3] += px[3] as u32;
                        count += 1;
                    }
                }
            }
            let di = ((y * nw + x) * 4) as usize;
            let c = count.max(1);
            out[di] = (accum[0] / c) as u8;
            out[di + 1] = (accum[1] / c) as u8;
            out[di + 2] = (accum[2] / c) as u8;
            out[di + 3] = (accum[3] / c) as u8;
        }
    }
    out
}

/// Una textura RTEX -> bytes RTEX en el formato destino.
fn transcode_texture(
    rtex: &RtexData,
    platform: PlatformTextureProfile,
    role: Option<TextureRole>,
) -> Result<Vec<u8>, String> {
    if rtex.width == 0 || rtex.height == 0 || rtex.mips.is_empty() {
        return Err(format!(
            "textura de {}x{} sin mips",
            rtex.width, rtex.height
        ));
    }
    let role = role.unwrap_or(TextureRole::Albedo);
    let target_format = platform.format_for(role);
    let source_format = rtex.texture_format;

    // Mismo formato comprimido: conserva los bloques existentes byte-identicos.
    // Solo completa mips faltantes (decodifica para generar los nuevos).
    if source_format.is_block_compressed() && source_format == target_format {
        decode_rtex_mips_rgba(rtex)
            .ok_or_else(|| "textura truncada: un mip no decodifica a RGBA".to_string())?;

        let width = rtex.width;
        let height = rtex.height;
        let mut mips = rtex.mips.clone();
        let expected = full_mip_count(width, height);
        if mips.len() < expected {
            let decode_src = RtexData {
                width,
                height,
                texture_format: source_format,
                compression_type: super::rtex::CompressionType::None,
                mips: mips.clone(),
            };
            let decoded = decode_rtex_mips_rgba(&decode_src)
                .ok_or_else(|| "textura truncada: un mip no decodifica a RGBA".to_string())?;
            let completed = complete_mip_chain(decoded, width, height);
            let has_alpha = completed[0].as_chunks::<4>().0.iter().any(|px| px[3] < 255);
            for (level, rgba) in completed.iter().enumerate().skip(mips.len()) {
                let (w, h) = mip_dimensions(width, height, level);
                mips.push(encode_level(target_format, role, has_alpha, rgba, w, h));
            }
        } else if mips.len() > expected {
            mips.truncate(expected);
        }

        if mips.len() == rtex.mips.len() {
            return write_rtex_data(width, height, target_format, rtex.mips.clone());
        }
        return write_rtex_data(width, height, target_format, mips);
    }

    // Formato distinto o fuente RGBA: decodifica, completa, re-codifica.
    let decoded = decode_rtex_mips_rgba(rtex)
        .ok_or_else(|| "textura truncada: un mip no decodifica a RGBA".to_string())?;
    let levels = complete_mip_chain(decoded, rtex.width, rtex.height);
    let width = rtex.width;
    let height = rtex.height;
    let has_alpha = levels
        .first()
        .is_some_and(|mip0| mip0.as_chunks::<4>().0.iter().any(|px| px[3] < 255));
    let mut mips = Vec::with_capacity(levels.len());
    for (level, rgba) in levels.iter().enumerate() {
        let (w, h) = mip_dimensions(width, height, level);
        mips.push(encode_level(target_format, role, has_alpha, rgba, w, h));
    }
    write_rtex_data(width, height, target_format, mips)
}

fn encode_level(
    format: TextureFormat,
    role: TextureRole,
    has_alpha: bool,
    rgba: &[u8],
    width: u32,
    height: u32,
) -> Vec<u8> {
    match format {
        TextureFormat::Rgba8UnormSrgb => rgba.to_vec(),
        TextureFormat::Bc1Unorm => encode_bc1_level(rgba, width, height),
        TextureFormat::Bc5Unorm => encode_bc5_level(rgba, width, height),
        TextureFormat::Bc7Unorm => {
            let alpha = if role == TextureRole::Albedo && has_alpha {
                Bc7AlphaMode::Alpha
            } else {
                Bc7AlphaMode::Opaque
            };
            encode_bc7_level(rgba, width, height, alpha)
        }
        TextureFormat::Astc6x6Unorm => encode_astc6x6_level(rgba, width, height),
    }
}

fn write_rtex_data(
    width: u32,
    height: u32,
    texture_format: TextureFormat,
    mips: Vec<Vec<u8>>,
) -> Result<Vec<u8>, String> {
    let out = RtexData {
        width,
        height,
        texture_format,
        compression_type: super::rtex::CompressionType::None,
        mips,
    };
    let mut bytes = Vec::new();
    write_rtex(&mut bytes, &out).map_err(|e| format!("no se pudo serializar la textura: {e}"))?;
    Ok(bytes)
}

/// Payload de salida de un chunk.
enum Payload {
    /// Copia almacenada tal cual (misma forma, LZ4 incluido).
    Stored,
    /// RTEX ya transcodificado (se escribe sin LZ4, como el bake).
    Texture(Vec<u8>),
}

/// Reempaqueta cabecera + directorio + blobs con los payloads nuevos,
/// conservando orden, tipos e índices de chunks y la forma almacenada de
/// los que no son textura.
fn assemble(file: &RaiassetFile, payloads: &[Payload]) -> Result<Vec<u8>, String> {
    const HEADER_SIZE: usize = 128;
    const ENTRY_SIZE: usize = 32;
    // `read_raiasset` ya garantizó la cabecera completa.
    let mut out: Vec<u8> = file
        .raw_bytes
        .get(..HEADER_SIZE)
        .ok_or_else(|| "el .raiasset de entrada es inválido: cabecera truncada".to_string())?
        .to_vec();
    out.resize(HEADER_SIZE + file.chunks.len() * ENTRY_SIZE, 0);

    let mut records: Vec<(u64, u64, bool)> = Vec::with_capacity(payloads.len());
    for (entry, payload) in file.chunks.iter().zip(payloads.iter()) {
        while !out.len().is_multiple_of(8) {
            out.push(0);
        }
        let offset = out.len() as u64;
        let (size, compressed) = match payload {
            Payload::Stored => {
                out.extend_from_slice(stored_slice(file, entry)?);
                (entry.size, entry.compressed)
            }
            Payload::Texture(bytes) => {
                out.extend_from_slice(bytes);
                (bytes.len() as u64, false)
            }
        };
        records.push((offset, size, compressed));
    }

    for (i, (entry, (offset, size, compressed))) in
        file.chunks.iter().zip(records.iter()).enumerate()
    {
        let base = HEADER_SIZE + i * ENTRY_SIZE;
        out[base..base + 4].copy_from_slice(&entry.stored_type().to_le_bytes());
        out[base + 4..base + 8].copy_from_slice(&entry.chunk_index.to_le_bytes());
        out[base + 8] = u8::from(*compressed);
        out[base + 16..base + 24].copy_from_slice(&offset.to_le_bytes());
        out[base + 24..base + 32].copy_from_slice(&size.to_le_bytes());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::bcn::compress_rtex_image;
    use super::super::raiasset::{
        BakeInput, MaterialDesc, SourceExt, read_raiasset, write_raiasset,
    };
    use super::super::rtex::{CompressionType, RtexData, TextureFormat};
    use super::*;

    #[test]
    fn transcode_keeps_compact_vertex_chunks() {
        let input = sample_raiasset_with_vertices();
        let out = transcode_raiasset_textures(&input, PlatformTextureProfile::AndroidAstc)
            .expect("transcode");
        let file = read_raiasset(out).expect("read out");
        let entry = file.chunks_of_type(ChunkType::MeshEditorVert)[0];
        assert!(entry.packed_vertices);
        assert_eq!(file.read_editor_vertices(entry).expect("vertices").len(), 3);
    }

    fn sample_raiasset_with_vertices() -> Vec<u8> {
        let vertex = crate::assets::StaticMeshVertex {
            position: [1.0, 2.0, 3.0],
            normal: [0.0, 1.0, 0.0],
            uv: [0.5, 0.5],
            tangent: [1.0, 0.0, 0.0, 1.0],
        };
        let input = BakeInput {
            category: 0,
            source_ext: SourceExt::Glb,
            source_size: 1,
            source_mtime_secs: 1,
            source_sha256: None,
            bake_tier: 0,
            textures: Vec::new(),
            materials: Vec::new(),
            editor_parts: vec![crate::assets::BakeMeshPart {
                part_index: 0,
                material_index: 0,
                forward_xz: [0.0, 1.0],
                local_bounds: ([0.0; 3], [1.0; 3]),
                vertices: vec![vertex; 3],
                indices: vec![0, 1, 2],
                lods: [None, None],
            }],
            play_parts: None,
            skinned_parts: None,
            skeleton: None,
            clips: Vec::new(),
        };
        let mut buf = Vec::new();
        write_raiasset(&mut buf, &input).expect("write_raiasset");
        buf
    }

    fn gradient(w: u32, h: u32, alpha: bool) -> Vec<u8> {
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                out.extend_from_slice(&[
                    (x * 255 / (w - 1).max(1)) as u8,
                    (y * 255 / (h - 1).max(1)) as u8,
                    ((x + y) * 255 / (w + h - 2).max(1)) as u8,
                    if alpha {
                        (x * 255 / (w - 1).max(1)) as u8
                    } else {
                        255
                    },
                ]);
            }
        }
        out
    }

    fn rtex_rgba(w: u32, h: u32, rgba: Vec<u8>, full_chain: bool) -> RtexData {
        if full_chain {
            compress_rtex_image(
                &rgba,
                w,
                h,
                super::super::bcn::TextureCompressionProfile::Uncompressed,
            )
            .expect("cadena rgba")
        } else {
            RtexData {
                width: w,
                height: h,
                texture_format: TextureFormat::Rgba8UnormSrgb,
                compression_type: CompressionType::None,
                mips: vec![rgba],
            }
        }
    }

    fn desc(albedo: u32, mr: u32, ao: u32, emissive: u32, normal: u32) -> MaterialDesc {
        MaterialDesc {
            material_index: 0,
            texture_chunk_index: albedo,
            metallic_roughness_texture_chunk_index: mr,
            occlusion_texture_chunk_index: ao,
            emissive_texture_chunk_index: emissive,
            normal_texture_chunk_index: normal,
            name: "mat".to_string(),
            base_color_factor: [1.0, 1.0, 1.0, 1.0],
            emissive_factor: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            alpha_mode: 0,
            alpha_cutoff: 0.5,
        }
    }

    fn build_input(textures: Vec<RtexData>, materials: Vec<MaterialDesc>) -> Vec<u8> {
        let input = BakeInput {
            category: 0,
            source_ext: SourceExt::Glb,
            source_size: 0,
            source_mtime_secs: 0,
            source_sha256: None,
            bake_tier: 0,
            textures,
            materials,
            editor_parts: Vec::new(),
            play_parts: None,
            skinned_parts: None,
            skeleton: None,
            clips: Vec::new(),
        };
        let mut buf = Vec::new();
        write_raiasset(&mut buf, &input).expect("write_raiasset");
        buf
    }

    fn texture_of(file: &RaiassetFile, chunk_index: u32) -> RtexData {
        let entry = file
            .chunks
            .iter()
            .find(|c| c.chunk_type == ChunkType::Texture && c.chunk_index == chunk_index)
            .expect("chunk de textura");
        file.read_texture(entry).expect("read_texture")
    }

    fn mae(a: &[u8], b: &[u8], channels: &[usize]) -> f64 {
        let mut sum = 0f64;
        let mut count = 0f64;
        for (pa, pb) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
            for &c in channels {
                sum += f64::from(pa[c].abs_diff(pb[c]));
                count += 1.0;
            }
        }
        sum / count
    }

    /// Archivo sintético con las cinco ranuras de un material (32×32).
    /// Devuelve (bytes, fuentes RGBA por chunk_index).
    fn five_slot_input() -> (Vec<u8>, Vec<Vec<u8>>) {
        let side = 32u32;
        let albedo = gradient(side, side, true);
        let mut mr = Vec::new();
        let mut ao = Vec::new();
        let mut normal = Vec::new();
        for y in 0..side {
            for x in 0..side {
                mr.extend_from_slice(&[255, (x * 8) as u8, (y * 8) as u8, 255]);
                ao.extend_from_slice(&[(x * 8) as u8, 255, 255, 255]);
                normal.extend_from_slice(&[(100 + x * 3) as u8, (100 + y * 3) as u8, 200, 255]);
            }
        }
        let emissive = gradient(side, side, false);
        let textures = vec![
            rtex_rgba(side, side, albedo.clone(), true),
            rtex_rgba(side, side, mr.clone(), false),
            rtex_rgba(side, side, ao.clone(), false),
            rtex_rgba(side, side, emissive.clone(), false),
            rtex_rgba(side, side, normal.clone(), false),
        ];
        let bytes = build_input(textures, vec![desc(0, 1, 2, 3, 4)]);
        (bytes, vec![albedo, mr, ao, emissive, normal])
    }

    #[test]
    fn transcodes_by_role_windows() {
        let (input, src) = five_slot_input();
        let out = transcode_raiasset_textures(&input, PlatformTextureProfile::WindowsVulkan)
            .expect("transcodificar");
        let in_file = read_raiasset(input.clone()).expect("read in");
        let out_file = read_raiasset(out).expect("read out");
        assert_eq!(out_file.chunks.len(), in_file.chunks.len());
        assert_eq!(out_file.header.material_count, 1);
        // El chunk de material (no-textura) queda byte-idéntico en claro.
        let mat_in = in_file.chunks_of_type(ChunkType::Material)[0];
        let mat_out = out_file.chunks_of_type(ChunkType::Material)[0];
        assert_eq!(
            in_file.chunk_data(mat_in).expect("material in"),
            out_file.chunk_data(mat_out).expect("material out")
        );

        let expected = [
            TextureFormat::Bc7Unorm, // albedo
            TextureFormat::Bc7Unorm, // MR
            TextureFormat::Bc7Unorm, // AO
            TextureFormat::Bc7Unorm, // emisivo
            TextureFormat::Bc5Unorm, // normal
        ];
        for (idx, format) in expected.into_iter().enumerate() {
            assert_eq!(
                texture_of(&out_file, idx as u32).texture_format,
                format,
                "chunk {idx}"
            );
        }

        // Mips: el albedo traía cadena (se conserva); el resto la genera (32→1 = 6).
        assert_eq!(texture_of(&out_file, 0).mips.len(), 6);
        assert_eq!(texture_of(&out_file, 1).mips.len(), 6);
        assert_eq!(texture_of(&out_file, 4).mips.len(), 6);

        let albedo = decode_rtex_mips_rgba(&texture_of(&out_file, 0)).expect("decode albedo");
        let e = mae(&src[0], &albedo[0], &[0, 1, 2]);
        eprintln!("transcode albedo BC7α MAE RGB: {e:.2}");
        assert!(e < 5.0, "albedo RGB: {e:.2}");
        let ea = mae(&src[0], &albedo[0], &[3]);
        eprintln!("transcode albedo BC7α MAE alfa: {ea:.2}");
        assert!(ea < 12.0, "albedo alfa: {ea:.2}");

        let mr = decode_rtex_mips_rgba(&texture_of(&out_file, 1)).expect("decode mr");
        let e = mae(&src[1], &mr[0], &[1, 2]);
        eprintln!("transcode MR BC7 MAE G/B: {e:.2}");
        assert!(e < 5.0, "MR G/B: {e:.2}");

        let ao = decode_rtex_mips_rgba(&texture_of(&out_file, 2)).expect("decode ao");
        let e = mae(&src[2], &ao[0], &[0]);
        assert!(e < 5.0, "AO R: {e:.2}");

        let normal = decode_rtex_mips_rgba(&texture_of(&out_file, 4)).expect("decode normal");
        let e = mae(&src[4], &normal[0], &[0, 1]);
        eprintln!("transcode normal BC5 MAE R/G: {e:.2}");
        assert!(e < 6.0, "normal R/G: {e:.2}");
        assert!(normal[0].as_chunks::<4>().0.iter().all(|px| px[3] == 255));
    }

    #[test]
    fn linux_uses_the_same_scheme_as_windows() {
        let (input, _) = five_slot_input();
        for platform in [
            PlatformTextureProfile::WindowsVulkan,
            PlatformTextureProfile::LinuxVulkan,
        ] {
            let out = transcode_raiasset_textures(&input, platform).expect("transcodificar");
            let file = read_raiasset(out).expect("read out");
            assert_eq!(
                texture_of(&file, 0).texture_format,
                TextureFormat::Bc7Unorm,
                "{platform:?}"
            );
            assert_eq!(
                texture_of(&file, 1).texture_format,
                TextureFormat::Bc7Unorm,
                "{platform:?}"
            );
            assert_eq!(
                texture_of(&file, 4).texture_format,
                TextureFormat::Bc5Unorm,
                "{platform:?}"
            );
        }
    }

    #[test]
    fn legacy_bc_input_transcodes() {
        // Mixto: albedo BC7 ya horneado pasa intacto; normal RGBA se cocina a BC5.
        let side = 32u32;
        let albedo_src = gradient(side, side, true);
        let albedo_bc7 = compress_rtex_image(
            &albedo_src,
            side,
            side,
            super::super::bcn::TextureCompressionProfile::Bc7Alpha,
        )
        .expect("bc7 previo");
        let normal_src = gradient(side, side, false);
        let input = build_input(
            vec![albedo_bc7, rtex_rgba(side, side, normal_src, false)],
            vec![desc(0, u32::MAX, u32::MAX, u32::MAX, 1)],
        );
        let out = transcode_raiasset_textures(&input, PlatformTextureProfile::WindowsVulkan)
            .expect("transcodificar legado");
        let file = read_raiasset(out).expect("read out");
        assert_eq!(texture_of(&file, 0).texture_format, TextureFormat::Bc7Unorm);
        assert_eq!(texture_of(&file, 1).texture_format, TextureFormat::Bc5Unorm);
        let back = decode_rtex_mips_rgba(&texture_of(&file, 0)).expect("decode");
        let e = mae(&albedo_src, &back[0], &[0, 1, 2]);
        eprintln!("transcode legado BC7 MAE RGB: {e:.2}");
        assert!(e < 6.0, "legado albedo: {e:.2}");
    }

    #[test]
    fn already_bc_input_passes_through_untouched() {
        // Salida normal del bake del editor (BC7 albedo + BC5 normal): el cook
        // no re-codifica nada; los bloques quedan byte-idénticos.
        let side = 32u32;
        let albedo_bc7 = compress_rtex_image(
            &gradient(side, side, true),
            side,
            side,
            super::super::bcn::TextureCompressionProfile::Bc7Alpha,
        )
        .expect("bc7 previo");
        let normal_bc5 = compress_rtex_image(
            &gradient(side, side, false),
            side,
            side,
            super::super::bcn::TextureCompressionProfile::Bc5,
        )
        .expect("bc5 previo");
        let input = build_input(
            vec![albedo_bc7.clone(), normal_bc5.clone()],
            vec![desc(0, u32::MAX, u32::MAX, u32::MAX, 1)],
        );
        let out = transcode_raiasset_textures(&input, PlatformTextureProfile::WindowsVulkan)
            .expect("transcodificar bc");
        let file = read_raiasset(out).expect("read out");
        let albedo = texture_of(&file, 0);
        let normal = texture_of(&file, 1);
        assert_eq!(albedo.texture_format, TextureFormat::Bc7Unorm);
        assert_eq!(albedo.mips, albedo_bc7.mips, "BC7 no se re-codifica");
        assert_eq!(normal.texture_format, TextureFormat::Bc5Unorm);
        assert_eq!(normal.mips, normal_bc5.mips, "BC5 no se re-codifica");
    }

    #[test]
    fn unreferenced_texture_defaults_to_albedo() {
        let side = 16u32;
        let input = build_input(
            vec![rtex_rgba(side, side, gradient(side, side, false), false)],
            Vec::new(),
        );
        let out = transcode_raiasset_textures(&input, PlatformTextureProfile::LinuxVulkan)
            .expect("transcodificar sin materiales");
        let file = read_raiasset(out).expect("read out");
        assert_eq!(texture_of(&file, 0).texture_format, TextureFormat::Bc7Unorm);
    }

    #[test]
    fn corrupt_inputs_error_without_panic() {
        let (valid, _) = five_slot_input();
        for bad in [
            Vec::new(),
            b"basura".to_vec(),
            valid[..48].to_vec(),
            valid[..valid.len() / 2].to_vec(),
        ] {
            let err = transcode_raiasset_textures(&bad, PlatformTextureProfile::WindowsVulkan)
                .expect_err("debe fallar");
            assert!(!err.is_empty());
        }
        let mut bad_magic = valid.clone();
        bad_magic[0] = b'X';
        assert!(
            transcode_raiasset_textures(&bad_magic, PlatformTextureProfile::WindowsVulkan).is_err()
        );
    }

    #[test]
    fn android_astc_profile_transcodes_and_roundtrips() {
        let (input, src) = five_slot_input();
        let out = transcode_raiasset_textures(&input, PlatformTextureProfile::AndroidAstc)
            .expect("transcodificar android");
        let file = read_raiasset(out).expect("read out");
        for idx in 0..5 {
            let tex = texture_of(&file, idx);
            assert_eq!(
                tex.texture_format,
                TextureFormat::Astc6x6Unorm,
                "chunk {idx}"
            );
            assert_eq!(tex.mips.len(), 6, "cadena completa chunk {idx}");
            for (level, mip) in tex.mips.iter().enumerate() {
                let (w, h) = mip_dimensions(tex.width, tex.height, level);
                assert_eq!(
                    mip.len(),
                    TextureFormat::Astc6x6Unorm.mip_len(w, h),
                    "mip {level} chunk {idx}"
                );
            }
        }
        let albedo = decode_rtex_mips_rgba(&texture_of(&file, 0)).expect("decode albedo");
        let e = mae(&src[0], &albedo[0], &[0, 1, 2]);
        eprintln!("android astc albedo MAE RGB: {e:.2}");
        assert!(e < 25.0, "astc albedo RGB: {e:.2}");
    }

    #[test]
    fn partial_mip_chain_is_completed() {
        let side = 32u32;
        let rgba = gradient(side, side, false);
        // Two mips only (32x32 and 16x16) - partial chain.
        let partial = RtexData {
            width: side,
            height: side,
            texture_format: TextureFormat::Rgba8UnormSrgb,
            compression_type: CompressionType::None,
            mips: vec![rgba.clone(), downsample_rgba_box2(&rgba, 32, 32)],
        };
        let input = build_input(vec![partial], Vec::new());
        let out = transcode_raiasset_textures(&input, PlatformTextureProfile::LinuxVulkan)
            .expect("transcodificar parcial");
        let file = read_raiasset(out).expect("read out");
        let tex = texture_of(&file, 0);
        assert_eq!(tex.texture_format, TextureFormat::Bc7Unorm);
        assert_eq!(tex.mips.len(), 6, "debe completar hasta 1x1");
        let (w, h) = mip_dimensions(tex.width, tex.height, tex.mips.len() - 1);
        assert_eq!((w, h), (1, 1));
    }

    #[test]
    fn platform_changes_packing_without_touching_input() {
        let (input, _) = five_slot_input();
        let original = input.clone();
        let win = transcode_raiasset_textures(&input, PlatformTextureProfile::WindowsVulkan)
            .expect("win");
        let android = transcode_raiasset_textures(&input, PlatformTextureProfile::AndroidAstc)
            .expect("android");
        assert_eq!(input, original, "input no debe mutar");
        assert_ne!(win, android, "platform debe cambiar packing");

        let win_file = read_raiasset(win).expect("win");
        let android_file = read_raiasset(android).expect("android");
        assert_eq!(
            texture_of(&win_file, 1).texture_format,
            TextureFormat::Bc7Unorm
        );
        assert_eq!(
            texture_of(&android_file, 1).texture_format,
            TextureFormat::Astc6x6Unorm
        );
    }

    fn baked_bc7_bc5_input() -> (Vec<u8>, RtexData, RtexData) {
        let side = 32u32;
        let albedo_bc7 = compress_rtex_image(
            &gradient(side, side, true),
            side,
            side,
            super::super::bcn::TextureCompressionProfile::Bc7Alpha,
        )
        .expect("bc7 baked");
        // Normal con gradiente no trivial para verificar reconstruccion de Z.
        let mut normal_rgba = Vec::new();
        for y in 0..side {
            for x in 0..side {
                normal_rgba.extend_from_slice(&[
                    (100 + x * 3) as u8,
                    (100 + y * 2) as u8,
                    200,
                    255,
                ]);
            }
        }
        let normal_bc5 = compress_rtex_image(
            &normal_rgba,
            side,
            side,
            super::super::bcn::TextureCompressionProfile::Bc5,
        )
        .expect("bc5 baked");
        let input = build_input(
            vec![albedo_bc7.clone(), normal_bc5.clone()],
            vec![desc(0, u32::MAX, u32::MAX, u32::MAX, 1)],
        );
        (input, albedo_bc7, normal_bc5)
    }

    #[test]
    fn baked_bc7_bc5_to_android_astc_reencodes() {
        let (input, albedo_bc7, normal_bc5) = baked_bc7_bc5_input();
        let out = transcode_raiasset_textures(&input, PlatformTextureProfile::AndroidAstc)
            .expect("cook android");
        let file = read_raiasset(out).expect("read out");
        let albedo = texture_of(&file, 0);
        let normal = texture_of(&file, 1);
        assert_eq!(albedo.texture_format, TextureFormat::Astc6x6Unorm);
        assert_eq!(normal.texture_format, TextureFormat::Astc6x6Unorm);
        assert_eq!(albedo.mips.len(), albedo_bc7.mips.len());
        assert_eq!(normal.mips.len(), normal_bc5.mips.len());

        // El contenido sigue siendo valido (no basura). Comparamos contra la
        // decodificacion de la fuente BC original.
        let src_albedo = decode_rtex_mips_rgba(&albedo_bc7).expect("src albedo");
        let out_albedo = decode_rtex_mips_rgba(&albedo).expect("out albedo");
        let e = mae(&src_albedo[0], &out_albedo[0], &[0, 1, 2]);
        assert!(e < 25.0, "android albedo from bc7: {e:.2}");

        let src_normal = decode_rtex_mips_rgba(&normal_bc5).expect("src normal");
        let out_normal = decode_rtex_mips_rgba(&normal).expect("out normal");
        let e = mae(&src_normal[0], &out_normal[0], &[0, 1, 2]);
        assert!(e < 25.0, "android normal from bc5 (z reconstruida): {e:.2}");
    }

    #[test]
    fn baked_bc7_partial_chain_is_completed_without_reencoding_existing_mips() {
        let side = 32u32;
        let src = gradient(side, side, true);
        let full = compress_rtex_image(
            &src,
            side,
            side,
            super::super::bcn::TextureCompressionProfile::Bc7Alpha,
        )
        .expect("bc7 full");
        // Cadena parcial: solo los 2 primeros mips.
        let partial = RtexData {
            width: side,
            height: side,
            texture_format: TextureFormat::Bc7Unorm,
            compression_type: CompressionType::None,
            mips: full.mips[..2].to_vec(),
        };
        let input = build_input(
            vec![partial.clone()],
            vec![desc(0, u32::MAX, u32::MAX, u32::MAX, u32::MAX)],
        );
        let out = transcode_raiasset_textures(&input, PlatformTextureProfile::WindowsVulkan)
            .expect("cook");
        let file = read_raiasset(out).expect("read out");
        let tex = texture_of(&file, 0);
        assert_eq!(tex.texture_format, TextureFormat::Bc7Unorm);
        assert_eq!(tex.mips.len(), full.mips.len(), "debe completar cadena");
        // Los mips existentes quedan byte-identicos.
        assert_eq!(tex.mips[0], partial.mips[0]);
        assert_eq!(tex.mips[1], partial.mips[1]);
        // Los mips nuevos decodifican correctamente.
        let decoded = decode_rtex_mips_rgba(&tex).expect("decode");
        assert_eq!(decoded.len(), full.mips.len());
        let (lw, lh) = mip_dimensions(side, side, decoded.len() - 1);
        assert_eq!((lw, lh), (1, 1));
    }

    #[test]
    fn baked_bc5_partial_chain_completes_with_reconstructed_z() {
        let side = 16u32;
        let mut normal_rgba = Vec::new();
        for y in 0..side {
            for x in 0..side {
                normal_rgba.extend_from_slice(&[(80 + x * 8) as u8, (90 + y * 6) as u8, 200, 255]);
            }
        }
        let full = compress_rtex_image(
            &normal_rgba,
            side,
            side,
            super::super::bcn::TextureCompressionProfile::Bc5,
        )
        .expect("bc5 full");
        let partial = RtexData {
            width: side,
            height: side,
            texture_format: TextureFormat::Bc5Unorm,
            compression_type: CompressionType::None,
            mips: full.mips[..1].to_vec(),
        };
        let input = build_input(
            vec![partial.clone()],
            vec![desc(u32::MAX, u32::MAX, u32::MAX, u32::MAX, 0)],
        );
        let out =
            transcode_raiasset_textures(&input, PlatformTextureProfile::LinuxVulkan).expect("cook");
        let file = read_raiasset(out).expect("read out");
        let tex = texture_of(&file, 0);
        assert_eq!(tex.texture_format, TextureFormat::Bc5Unorm);
        assert_eq!(tex.mips.len(), full.mips.len());
        assert_eq!(tex.mips[0], partial.mips[0], "mip existente byte-identico");
        let decoded = decode_rtex_mips_rgba(&tex).expect("decode");
        // Z reconstruida: canal azul no es cero y alfa opaco.
        let mip0 = &decoded[0];
        assert!(
            mip0.as_chunks::<4>()
                .0
                .iter()
                .all(|px| px[2] > 0 && px[3] == 255)
        );
    }
}
