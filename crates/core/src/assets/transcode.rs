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
    Bc7AlphaMode, decode_rtex_mips_rgba, encode_bc1_level, encode_bc5_level, encode_bc7_level,
    mip_dimensions, rgba_mip_chain,
};
use super::raiasset::{ChunkEntry, ChunkType, RaiassetFile, read_material_chunk, read_raiasset};
use super::rtex::{RtexData, TextureFormat, read_rtex, write_rtex};

/// Plataforma destino del artefacto de build. Hoy Windows y Linux comparten
/// el esquema BC (Vulkan); el enum queda abierto a perfiles futuros (p. ej.
/// ASTC si se abre Android).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformTextureProfile {
    /// Windows (Vulkan): albedo BC7, normal BC5, resto BC7 opaco.
    WindowsVulkan,
    /// Linux (Vulkan/X11/Wayland): mismo esquema que Windows.
    LinuxVulkan,
}

impl PlatformTextureProfile {
    /// Nombre corto para CLI/logs (`windows` / `linux`).
    pub fn name(self) -> &'static str {
        match self {
            PlatformTextureProfile::WindowsVulkan => "windows",
            PlatformTextureProfile::LinuxVulkan => "linux",
        }
    }

    /// Formato BC destino de una textura según su rol. El modo BC7 con/sin
    /// alfa lo decide la presencia de alfa en la imagen, no este método.
    pub(crate) fn format_for(self, role: TextureRole) -> TextureFormat {
        match self {
            // Windows y Linux comparten esquema en esta tanda.
            PlatformTextureProfile::WindowsVulkan | PlatformTextureProfile::LinuxVulkan => {
                match role {
                    TextureRole::Albedo => TextureFormat::Bc7Unorm,
                    TextureRole::MetallicRoughness => TextureFormat::Bc7Unorm,
                    TextureRole::Occlusion => TextureFormat::Bc7Unorm,
                    TextureRole::Emissive => TextureFormat::Bc7Unorm,
                    TextureRole::Normal => TextureFormat::Bc5Unorm,
                }
            }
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

/// Una textura RTEX → bytes RTEX en el formato destino del rol.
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
    // Ya en BC (bake del editor): pasa intacta, sin una segunda pérdida al
    // re-codificar. Solo se valida que los mips decodifiquen completos.
    if rtex.texture_format.is_block_compressed() {
        decode_rtex_mips_rgba(rtex)
            .ok_or_else(|| "textura truncada: un mip no decodifica a RGBA".to_string())?;
        let mut bytes = Vec::new();
        write_rtex(&mut bytes, rtex)
            .map_err(|e| format!("no se pudo serializar la textura: {e}"))?;
        return Ok(bytes);
    }
    let role = role.unwrap_or(TextureRole::Albedo);
    let decoded = decode_rtex_mips_rgba(rtex)
        .ok_or_else(|| "textura truncada: un mip no decodifica a RGBA".to_string())?;
    // Sin cadena (un nivel): se genera completa, como hace `compress_rtex_image`.
    let levels: Vec<Vec<u8>> = if decoded.len() == 1 {
        rgba_mip_chain(&decoded[0], rtex.width, rtex.height)
    } else {
        decoded
    };
    let has_alpha = levels[0].as_chunks::<4>().0.iter().any(|px| px[3] < 255);
    let format = platform.format_for(role);
    let mut mips = Vec::with_capacity(levels.len());
    for (level, rgba) in levels.iter().enumerate() {
        let (w, h) = mip_dimensions(rtex.width, rtex.height, level);
        mips.push(match format {
            TextureFormat::Rgba8UnormSrgb => rgba.clone(),
            TextureFormat::Bc1Unorm => encode_bc1_level(rgba, w, h),
            TextureFormat::Bc5Unorm => encode_bc5_level(rgba, w, h),
            TextureFormat::Bc7Unorm => {
                let alpha = if role == TextureRole::Albedo && has_alpha {
                    Bc7AlphaMode::Alpha
                } else {
                    Bc7AlphaMode::Opaque
                };
                encode_bc7_level(rgba, w, h, alpha)
            }
        });
    }
    let out = RtexData {
        width: rtex.width,
        height: rtex.height,
        texture_format: format,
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
        out[base..base + 4].copy_from_slice(&(entry.chunk_type as u32).to_le_bytes());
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
}
