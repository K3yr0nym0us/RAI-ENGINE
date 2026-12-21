use std::collections::HashMap;
use std::sync::Arc;

use rayon::prelude::*;

use rai_engine_core::assets::{CompressionType, MaterialDesc, RtexData, TextureFormat};

use crate::engine3d::config_3d::mesh_3d::CpuModelMeshPart;
use crate::engine3d::config_3d::model_asset::MaterialTextureCpu;

/// Canal del material al que pertenece una textura. Decide el formato del
/// `.rtex` en el bake: los normal maps van a BC5 (dos canales), el resto a BC7.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum TextureSemantic {
    Albedo,
    MetallicRoughness,
    Occlusion,
    Emissive,
    Normal,
}

/// Los bytes son RGBA8 tal cual la fuente, sin conversión: el `.rtex` solo
/// admite la etiqueta `Rgba8UnormSrgb`, pero en GPU todo va a arrays UNORM
/// (`R8G8B8A8_UNORM`/`BC7_UNORM_BLOCK`/`BC5_UNORM_BLOCK`, incl. albedo y mapas
/// de datos en la misma imagen BC7), así que la decodificación sRGB→lineal la
/// hace el shader solo para albedo/emisivo; MR/AO/normales se muestrean
/// lineales crudos, como los guarda la fuente. Se conservan los mips CPU
/// (generados con `imageops`) para el bake/precarga; en tiempo de ejecución la
/// cadena se regenera con blits.
/// Cuando la cadena se puede comprimir, se guarda en BC7 (~4:1): si encaja en
/// un array de bloques, el loader conserva los bloques codificados y los sube
/// tal cual (solo decodifica el nivel del tier para el array estándar). Los
/// normales tangentes van a BC5, que dedica los dos canales al `x`/`y`; la `z`
/// se reconstruye en el shader al muestrear la cadena BC5.
///
/// El cook de build (`transcode_raiasset_textures` de core) es independiente:
/// trabaja sobre copias en staging y nunca reescribe los `.raiasset` del proyecto.
pub(super) fn texture_to_rtex(
    tex: &MaterialTextureCpu,
    semantic: TextureSemantic,
    max_side: u32,
) -> RtexData {
    // Solo se hornea lo que el tier puede muestrear: los niveles por encima de
    // su lado no se comprimen ni se guardan (un asset por tier). Nunca se
    // reescala hacia arriba: si la fuente es 2K y el tier 4K, el asset del tier
    // guarda la cadena 2K tal cual y el runtime la sirve desde un array de 2K.
    let (mips, width, height) = tier_capped_mips(tex, max_side);
    // BC5 solo si el canal trae de verdad un normal map; si no, sigue en BC7.
    if semantic == TextureSemantic::Normal
        && mips
            .first()
            .is_some_and(|mip| super::super::bcn::is_tangent_space_normal_map(mip, width, height))
        && let Some(encoded) = super::super::bcn::encode_bc5_chain(&mips, width, height)
    {
        return RtexData {
            width,
            height,
            texture_format: TextureFormat::Bc5Unorm,
            compression_type: CompressionType::None,
            mips: encoded,
        };
    }
    // El alfa solo puede importar en el albedo; MR, AO y emisivo van opacos.
    let alpha_mode = match semantic {
        TextureSemantic::Albedo => super::super::bcn::Bc7AlphaMode::Alpha,
        _ => super::super::bcn::Bc7AlphaMode::Opaque,
    };
    if let Some(encoded) = super::super::bcn::encode_bc7_chain(&mips, width, height, alpha_mode) {
        return RtexData {
            width,
            height,
            texture_format: TextureFormat::Bc7Unorm,
            compression_type: CompressionType::None,
            mips: encoded,
        };
    }
    RtexData {
        width,
        height,
        texture_format: TextureFormat::Rgba8UnormSrgb,
        compression_type: CompressionType::None,
        mips,
    }
}

/// Recorta la textura al lado del tier. Con cadena de mips (camino GLB) basta
/// con descartar los niveles superiores: el primero que cabe pasa a ser mip 0.
/// Una imagen suelta (FBX/legacy) se reescala una sola vez.
pub(super) fn tier_capped_mips(
    tex: &MaterialTextureCpu,
    max_side: u32,
) -> (Vec<Vec<u8>>, u32, u32) {
    let max_side = max_side.max(4);
    if let Some(chain) = &tex.layer_mips {
        // El lado real de la cadena, no el declarado en la textura: los
        // importadores pueden dejar `width` de la imagen base y mips ya reducidos.
        let side = crate::engine3d::texture::layer_mip_chain_base_side(chain)
            .unwrap_or_else(|| tex.width.max(tex.height));
        let (mips, side) = truncate_mip_chain_to_side(chain, side, max_side);
        return (mips, side, side);
    }
    let side = tex.width.max(tex.height);
    if side <= max_side {
        return (vec![tex.rgba.to_vec()], tex.width, tex.height);
    }
    let width = ((tex.width as u64 * max_side as u64) / side as u64).max(1) as u32;
    let height = ((tex.height as u64 * max_side as u64) / side as u64).max(1) as u32;
    match image::RgbaImage::from_raw(tex.width, tex.height, tex.rgba.to_vec()) {
        Some(image) => (
            vec![
                image::imageops::resize(
                    &image,
                    width,
                    height,
                    image::imageops::FilterType::Triangle,
                )
                .into_raw(),
            ],
            width,
            height,
        ),
        None => (vec![tex.rgba.to_vec()], tex.width, tex.height),
    }
}

/// Descarta los mips por encima de `max_side` y devuelve `(mips, lado del nuevo
/// mip 0)`. El lado baja a la mitad por nivel, así que la cadena resultante sigue
/// siendo válida para el array.
pub(super) fn truncate_mip_chain_to_side(
    mips: &[Vec<u8>],
    side: u32,
    max_side: u32,
) -> (Vec<Vec<u8>>, u32) {
    let mut side = side.max(1);
    let mut start = 0usize;
    while side > max_side && start + 1 < mips.len() {
        side /= 2;
        start += 1;
    }
    (mips[start..].to_vec(), side)
}

/// Texturas del modelo pendientes de comprimir y los materiales que las usan.
///
/// Se resuelve una sola vez por modelo: cada tier reutiliza la misma lista y solo
/// cambia el recorte de la cadena (`texture_to_rtex`).
pub(super) fn collect_pending_textures(
    editor_parts: &[CpuModelMeshPart],
    play_parts: Option<&[CpuModelMeshPart]>,
) -> (
    Vec<(Arc<MaterialTextureCpu>, TextureSemantic)>,
    Vec<MaterialDesc>,
) {
    // Textura pendiente de comprimir. El orden de este `Vec` es el orden de
    // chunk del `.raiasset`; la compresión paralela lo respeta.
    let mut pending: Vec<(Arc<MaterialTextureCpu>, TextureSemantic)> = Vec::new();
    let mut tex_index: HashMap<(usize, TextureSemantic), u32> = HashMap::new();
    let mut ensure_tex = |tex: &Arc<MaterialTextureCpu>, semantic: TextureSemantic| -> u32 {
        let key = (Arc::as_ptr(tex) as usize, semantic);
        if let Some(&idx) = tex_index.get(&key) {
            return idx;
        }
        let idx = pending.len() as u32;
        pending.push((Arc::clone(tex), semantic));
        tex_index.insert(key, idx);
        idx
    };

    let mut by_material: HashMap<u32, &CpuModelMeshPart> = HashMap::new();
    for part in editor_parts.iter().chain(play_parts.into_iter().flatten()) {
        by_material.entry(part.material_index).or_insert(part);
    }
    let mut material_indices: Vec<u32> = by_material.keys().copied().collect();
    material_indices.sort_unstable();

    let mut materials: Vec<MaterialDesc> = Vec::with_capacity(material_indices.len());

    for mi in material_indices {
        let part = by_material[&mi];
        let texture_chunk_index = ensure_tex(&part.texture, TextureSemantic::Albedo);
        let metallic_roughness_texture_chunk_index = part
            .metallic_roughness_texture
            .as_ref()
            .map(|t| ensure_tex(t, TextureSemantic::MetallicRoughness))
            .unwrap_or(u32::MAX);
        let occlusion_texture_chunk_index = part
            .occlusion_texture
            .as_ref()
            .map(|t| ensure_tex(t, TextureSemantic::Occlusion))
            .unwrap_or(u32::MAX);
        let emissive_texture_chunk_index = part
            .emissive_texture
            .as_ref()
            .map(|t| ensure_tex(t, TextureSemantic::Emissive))
            .unwrap_or(u32::MAX);
        let normal_texture_chunk_index = part
            .normal_texture
            .as_ref()
            .map(|t| ensure_tex(t, TextureSemantic::Normal))
            .unwrap_or(u32::MAX);
        if normal_texture_chunk_index != u32::MAX
            || metallic_roughness_texture_chunk_index != u32::MAX
            || occlusion_texture_chunk_index != u32::MAX
            || emissive_texture_chunk_index != u32::MAX
        {
            log::debug!(
                "[bake] material {mi}: albedo={} mr={} ao={} emissive={} normal={}",
                texture_chunk_index,
                metallic_roughness_texture_chunk_index,
                occlusion_texture_chunk_index,
                emissive_texture_chunk_index,
                normal_texture_chunk_index
            );
        }
        materials.push(MaterialDesc {
            material_index: mi,
            texture_chunk_index,
            metallic_roughness_texture_chunk_index,
            occlusion_texture_chunk_index,
            emissive_texture_chunk_index,
            normal_texture_chunk_index,
            name: format!("material_{mi}"),
            base_color_factor: part.base_color_factor,
            emissive_factor: part.emissive_factor,
            normal_scale: part.normal_scale,
            alpha_mode: part.alpha_mode,
            alpha_cutoff: part.alpha_cutoff,
        });
    }

    (pending, materials)
}

/// Lado de textura que usa un tier (`0` = cadena completa).
pub(super) fn tier_max_side(tier: u16) -> u32 {
    if tier == 0 {
        crate::engine3d::texture::MODEL_TEXTURE_SIZE
    } else {
        u32::from(tier)
    }
}

/// Codifica las texturas de todos los tiers en un único recorrido paralelo sobre
/// `(tier, textura)`.
///
/// Hornear varios tiers «a la vez» con un `par_iter` por tier multiplicaría los
/// hilos de rayon (sobre-suscripción) y tardaría más que en serie; una sola pasada
/// plana reparte el mismo trabajo entre el mismo pool acotado.
pub(super) fn encode_tier_textures(
    pending: &[(Arc<MaterialTextureCpu>, TextureSemantic)],
    tiers: &[u16],
) -> Vec<Vec<RtexData>> {
    let mut jobs: Vec<(usize, u16, usize)> = Vec::with_capacity(tiers.len() * pending.len());
    for (tier_index, &tier) in tiers.iter().enumerate() {
        for texture_index in 0..pending.len() {
            jobs.push((tier_index, tier, texture_index));
        }
    }
    // `collect` sobre un iterador indexado conserva el orden de `jobs`, así que
    // dos bakes del mismo modelo y tier producen los mismos bytes de chunk.
    let encoded: Vec<RtexData> = jobs
        .par_iter()
        .map(|&(_, tier, texture_index)| {
            let (tex, semantic) = &pending[texture_index];
            texture_to_rtex(tex.as_ref(), *semantic, tier_max_side(tier))
        })
        .collect();
    let mut per_tier: Vec<Vec<RtexData>> = tiers
        .iter()
        .map(|_| Vec::with_capacity(pending.len()))
        .collect();
    for ((tier_index, _, _), rtex) in jobs.into_iter().zip(encoded) {
        per_tier[tier_index].push(rtex);
    }
    per_tier
}
