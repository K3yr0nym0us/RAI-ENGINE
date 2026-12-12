//! Bake de modelos CPU → `.raiasset` binario.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use rayon::prelude::*;

use rai_engine_core::assets::{
    BakeInput, BakeMeshPart, BakeSkinnedPart, CompressionType, MaterialDesc, RAI_IMPORTER_VERSION,
    RtexData, SourceExt, TextureFormat, write_raiasset_atomic,
};

use crate::engine3d::config_3d::mesh_3d::CpuModelMeshPart;
use crate::engine3d::config_3d::model_asset::{MaterialTextureCpu, ModelAsset};
use crate::engine3d::mesh::{SkinnedVertex, Vertex};

/// Hilos del pool de horneado para `cores` núcleos lógicos: siempre deja dos
/// libres (uno cuando la máquina tiene uno o dos) para el hilo de la UI y el
/// compositor.
pub(crate) fn bake_threads(cores: usize) -> usize {
    cores.saturating_sub(2).max(1)
}

static BAKE_POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();

/// Pool dedicado y reutilizado para todo el trabajo pesado de importación y
/// horneado. Se crea una sola vez por proceso; cualquier `par_iter` anidado usa
/// este pool en vez del global, que ocuparía todos los núcleos lógicos.
pub(crate) fn bake_pool() -> &'static rayon::ThreadPool {
    BAKE_POOL.get_or_init(|| {
        let cores = std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1);
        let threads = bake_threads(cores);
        log::info!("[bake] pool de horneado: {threads} hilos (núcleos detectados: {cores})");
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|index| format!("rai-bake-{index}"))
            .build()
            .expect("no se pudo crear el pool de horneado")
    })
}

/// Instala el pool acotado alrededor de un bloque de trabajo pesado.
pub(crate) fn install_bake_pool<F, R>(work: F) -> R
where
    F: FnOnce() -> R + Send,
    R: Send,
{
    bake_pool().install(work)
}

fn source_ext_from_path(path: &Path) -> SourceExt {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "gltf" => SourceExt::Gltf,
        "fbx" => SourceExt::Fbx,
        _ => SourceExt::Glb,
    }
}

fn category_to_u8(category: Option<&str>) -> u8 {
    match category {
        Some("character") => 0,
        Some("environment") => 1,
        _ => 2,
    }
}

/// Canal del material al que pertenece una textura. Decide el formato del
/// `.rtex` en el bake: los normal maps van a BC5 (dos canales), el resto a BC7.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum TextureSemantic {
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
fn texture_to_rtex(tex: &MaterialTextureCpu, semantic: TextureSemantic, max_side: u32) -> RtexData {
    // Solo se hornea lo que el tier puede muestrear: los niveles por encima de
    // su lado no se comprimen ni se guardan (un asset por tier). Nunca se
    // reescala hacia arriba: si la fuente es 2K y el tier 4K, el asset del tier
    // guarda la cadena 2K tal cual y el runtime la sirve desde un array de 2K.
    let (mips, width, height) = tier_capped_mips(tex, max_side);
    // BC5 solo si el canal trae de verdad un normal map; si no, sigue en BC7.
    if semantic == TextureSemantic::Normal
        && mips
            .first()
            .is_some_and(|mip| super::bcn::is_tangent_space_normal_map(mip, width, height))
        && let Some(encoded) = super::bcn::encode_bc5_chain(&mips, width, height)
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
        TextureSemantic::Albedo => super::bcn::Bc7AlphaMode::Alpha,
        _ => super::bcn::Bc7AlphaMode::Opaque,
    };
    if let Some(encoded) = super::bcn::encode_bc7_chain(&mips, width, height, alpha_mode) {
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
fn tier_capped_mips(tex: &MaterialTextureCpu, max_side: u32) -> (Vec<Vec<u8>>, u32, u32) {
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
fn truncate_mip_chain_to_side(mips: &[Vec<u8>], side: u32, max_side: u32) -> (Vec<Vec<u8>>, u32) {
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
fn collect_pending_textures(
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
fn tier_max_side(tier: u16) -> u32 {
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
fn encode_tier_textures(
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

/// Cuánto puede degradar el overdraw optimizer la eficiencia de la caché de
/// vértices a cambio de reducir solapamiento (1.05 = hasta 5 %).
const OVERDRAW_THRESHOLD: f32 = 1.05;

/// Reordena una parte para la GPU con meshoptimizer: fusión de duplicados →
/// caché de vértices → overdraw → fetch de vértices. No cambia topología,
/// posiciones ni material: solo el orden de los índices y el de los vértices.
/// Si la parte trae índices fuera de rango se omite la optimización: meshoptimizer
/// valida con `assert` y leería fuera del buffer.
fn optimize_part_gpu_order<T: bytemuck::Pod>(vertices: &mut Vec<T>, indices: &mut [u32]) {
    if vertices.is_empty() || indices.len() < 3 || !indices.len().is_multiple_of(3) {
        return;
    }
    if indices.iter().any(|&i| i as usize >= vertices.len()) {
        log::warn!(
            "[bake] meshopt omitido: índice fuera de rango ({} vértices)",
            vertices.len()
        );
        return;
    }

    // El FBX llega sin indexar (un vértice por esquina) y el glTF puede repetir
    // atributos idénticos: fusionarlos antes de optimizar deja el buffer del
    // tamaño real del modelo. `remap` vale `~0` en los vértices sin usar.
    let (unique, remap) = meshopt::generate_vertex_remap(vertices.as_slice(), Some(&*indices));
    if unique < vertices.len() {
        let remapped_indices = meshopt::remap_index_buffer(Some(&*indices), vertices.len(), &remap);
        let mut compacted: Vec<T> = Vec::with_capacity(unique);
        compacted.resize(unique, vertices[0]);
        for (index, vertex) in vertices.iter().enumerate() {
            let target = remap[index] as usize;
            if target < unique {
                compacted[target] = *vertex;
            }
        }
        *vertices = compacted;
        indices.copy_from_slice(&remapped_indices);
    }

    let vertex_count = vertices.len();
    meshopt::optimize_vertex_cache_in_place(indices, vertex_count);

    // Overdraw necesita el offset de `position`, que es el primer campo en
    // `StaticMeshVertex` y `SkinnedMeshVertex`.
    if let Ok(adapter) = meshopt::VertexDataAdapter::new(
        bytemuck::cast_slice(vertices.as_slice()),
        std::mem::size_of::<T>(),
        0,
    ) {
        meshopt::optimize_overdraw_in_place(indices, &adapter, OVERDRAW_THRESHOLD);
    }

    let unique = meshopt::optimize_vertex_fetch_in_place(indices, vertices);
    vertices.truncate(unique);
}

/// Vértices mínimos de una parte para hornear variantes LOD (mismo umbral que
/// el LOD de runtime, `model_lod::MODEL_LOD_MIN_VERTICES`).
const LOD_MIN_VERTICES: usize = 2048;
/// Triángulos objetivo de LOD1 y LOD2, como fracción de LOD0.
const LOD_TARGET_RATIOS: [f32; 2] = [0.5, 0.25];
/// Error relativo máximo aceptado al simplificar (respecto a la extensión).
const LOD_MAX_ERROR: f32 = 0.02;

fn part_to_bake(part: &CpuModelMeshPart, part_index: u16) -> BakeMeshPart {
    let mut vertices: Vec<rai_engine_core::assets::StaticMeshVertex> = part
        .vertices
        .iter()
        .map(|v| rai_engine_core::assets::StaticMeshVertex {
            position: v.position,
            normal: v.normal,
            uv: v.uv,
            tangent: v.tangent,
        })
        .collect();
    let mut indices = part.indices.clone();
    optimize_part_gpu_order(&mut vertices, &mut indices);
    let lods = bake_static_lods(&vertices, &indices);
    BakeMeshPart {
        part_index,
        material_index: part.material_index,
        forward_xz: [part.forward_xz.x, part.forward_xz.y],
        local_bounds: part.local_bounds,
        vertices,
        indices,
        lods,
    }
}

/// Hornea LOD1/LOD2 con `meshopt::simplify` (error acotado, bordes bloqueados)
/// y compacta los vértices a los que usa cada variante. Los índices
/// simplificados referencian el buffer original, así que sin la compactación
/// cada LOD arrastraría el VBO completo a GPU.
fn bake_static_lods(
    vertices: &[rai_engine_core::assets::StaticMeshVertex],
    indices: &[u32],
) -> [Option<rai_engine_core::assets::BakeLod>; 2] {
    if vertices.len() < LOD_MIN_VERTICES || indices.len() < 6 {
        return [None, None];
    }
    let Ok(adapter) = meshopt::VertexDataAdapter::new(
        bytemuck::cast_slice(vertices),
        std::mem::size_of::<rai_engine_core::assets::StaticMeshVertex>(),
        0,
    ) else {
        return [None, None];
    };

    LOD_TARGET_RATIOS.map(|ratio| {
        let target = ((indices.len() as f32 * ratio) as usize / 3) * 3;
        if target < 3 {
            return None;
        }
        let lod_indices = meshopt::simplify(
            indices,
            &adapter,
            target,
            LOD_MAX_ERROR,
            meshopt::SimplifyOptions::LockBorder,
            None,
        );
        if lod_indices.len() < 3 || lod_indices.len() >= indices.len() {
            return None;
        }
        let (unique, remap) = meshopt::generate_vertex_remap(vertices, Some(&lod_indices));
        let remapped_indices =
            meshopt::remap_index_buffer(Some(&lod_indices), vertices.len(), &remap);
        let mut lod_vertices = vec![vertices[0]; unique];
        for (index, vertex) in vertices.iter().enumerate() {
            let slot = remap[index] as usize;
            if slot < unique {
                lod_vertices[slot] = *vertex;
            }
        }
        Some(rai_engine_core::assets::BakeLod {
            vertices: lod_vertices,
            indices: remapped_indices,
        })
    })
}

fn skinned_part_to_bake(
    name: &str,
    material_index: u32,
    part_index: u16,
    vertices: &[SkinnedVertex],
    indices: &[u32],
) -> BakeSkinnedPart {
    let mut verts: Vec<rai_engine_core::assets::SkinnedMeshVertex> = vertices
        .iter()
        .map(|v| rai_engine_core::assets::SkinnedMeshVertex {
            position: v.position,
            normal: v.normal,
            uv: v.uv,
            tangent: v.tangent,
            joints: v.joints,
            weights: v.weights,
        })
        .collect();
    let mut indices = indices.to_vec();
    optimize_part_gpu_order(&mut verts, &mut indices);
    BakeSkinnedPart {
        part_index,
        name: name.to_string(),
        material_index,
        vertices: verts,
        indices,
    }
}

/// Modelo preparado para hornear uno o varios tiers sin volver a parsearlo.
///
/// La malla, los materiales, el esqueleto y los clips se resuelven una vez; las
/// texturas quedan pendientes de codificar por tier. Así el tier activo se hornea
/// primero y los superiores después reutilizan las mismas cadenas de origen.
pub struct PreparedBake {
    /// Base sin texturas: todo lo que es idéntico entre tiers.
    template: BakeInput,
    pending: Vec<(Arc<MaterialTextureCpu>, TextureSemantic)>,
}

impl PreparedBake {
    pub fn new(
        source_path: &Path,
        category: Option<&str>,
        editor_parts: &[CpuModelMeshPart],
        play_parts: Option<&[CpuModelMeshPart]>,
        anim_asset: Option<&ModelAsset>,
    ) -> Self {
        let (source_size, source_mtime_secs) = super::registry::source_fingerprint(source_path);
        let (pending, materials) = collect_pending_textures(editor_parts, play_parts);

        let editor_bake: Vec<BakeMeshPart> = editor_parts
            .iter()
            .enumerate()
            .map(|(i, p)| part_to_bake(p, i as u16))
            .collect();

        let play_bake = play_parts.map(|parts| {
            parts
                .iter()
                .enumerate()
                .map(|(i, p)| part_to_bake(p, i as u16))
                .collect::<Vec<_>>()
        });

        let skinned_parts = anim_asset.map(|asset| {
            asset
                .parts
                .iter()
                .enumerate()
                .map(|(i, part)| {
                    skinned_part_to_bake(
                        &part.name,
                        part.material_index,
                        i as u16,
                        &part.mesh.vertices,
                        &part.mesh.indices,
                    )
                })
                .collect::<Vec<_>>()
        });

        let skeleton = anim_asset.map(|asset| rai_engine_core::assets::ImportedSkeleton {
            blob: super::model_asset_blob::serialize_skeleton(asset),
        });

        let clips = anim_asset
            .map(|asset| {
                asset
                    .clips
                    .iter()
                    .map(|clip| rai_engine_core::assets::ImportedAnimationClip {
                        name: clip.name.clone(),
                        duration_s: clip.duration_s,
                        fps: clip.fps,
                        blob: super::model_asset_blob::serialize_animation_clip(clip),
                    })
                    .collect()
            })
            .unwrap_or_default();

        Self {
            template: BakeInput {
                category: category_to_u8(category),
                source_ext: source_ext_from_path(source_path),
                source_size,
                source_mtime_secs,
                source_sha256: None,
                bake_tier: 0,
                textures: Vec::new(),
                materials,
                editor_parts: editor_bake,
                play_parts: play_bake,
                skinned_parts,
                skeleton,
                clips,
            },
            pending,
        }
    }

    /// Texturas distintas del modelo (una por material y canal).
    pub fn texture_count(&self) -> usize {
        self.pending.len()
    }

    /// Materiales del modelo.
    pub fn material_count(&self) -> usize {
        self.template.materials.len()
    }

    /// `BakeInput` con las cadenas recortadas a `tier` (`0` = cadena completa).
    pub fn input_for_tier(&self, tier: u16) -> BakeInput {
        let mut inputs = self.inputs_for_tiers(&[tier]);
        inputs.pop().expect("se pidió un tier")
    }

    /// Un `BakeInput` por tier. Las texturas de todos los tiers se comprimen en
    /// un solo recorrido paralelo (ver [`encode_tier_textures`]).
    pub fn inputs_for_tiers(&self, tiers: &[u16]) -> Vec<BakeInput> {
        encode_tier_textures(&self.pending, tiers)
            .into_iter()
            .zip(tiers.iter().copied())
            .map(|(textures, tier)| BakeInput {
                textures,
                bake_tier: tier,
                ..self.template.clone()
            })
            .collect()
    }

    /// Hornea `outputs` (`tier`, ruta) escribiendo un `.raiasset` por tier.
    /// Devuelve el resultado en el mismo orden que `outputs`.
    pub fn bake_tiers_to_disk(
        &self,
        outputs: &[(u16, std::path::PathBuf)],
    ) -> Vec<(u16, Result<(), String>)> {
        let tiers: Vec<u16> = outputs.iter().map(|(tier, _)| *tier).collect();
        // Todas las texturas se codifican en la misma pasada; la malla se clona
        // por tier solo al escribir ese tier, para no tener N copias a la vez.
        let encoded = encode_tier_textures(&self.pending, &tiers);
        outputs
            .iter()
            .zip(encoded)
            .map(|((tier, path), textures)| {
                let input = BakeInput {
                    textures,
                    bake_tier: *tier,
                    ..self.template.clone()
                };
                (*tier, bake_to_raiasset(path, &input))
            })
            .collect()
    }
}

/// Construye `BakeInput` desde el bundle de precarga CPU.
///
/// Conserva la cadena de mips completa: lo usan los assets empaquetados (jugador
/// y raptor), que deben servir a cualquier tier.
pub fn build_bake_input(
    source_path: &Path,
    category: Option<&str>,
    editor_parts: &[CpuModelMeshPart],
    play_parts: Option<&[CpuModelMeshPart]>,
    anim_asset: Option<&ModelAsset>,
) -> BakeInput {
    PreparedBake::new(source_path, category, editor_parts, play_parts, anim_asset).input_for_tier(0)
}

/// Bake de un único tier: las cadenas se recortan a `tier_side` y la cabecera
/// declara el tier horneado. Los niveles por encima no se comprimen ni se guardan.
pub fn build_bake_input_for_tier(
    source_path: &Path,
    category: Option<&str>,
    editor_parts: &[CpuModelMeshPart],
    play_parts: Option<&[CpuModelMeshPart]>,
    anim_asset: Option<&ModelAsset>,
    tier_side: u32,
) -> BakeInput {
    let tier = u16::try_from(tier_side).unwrap_or(u16::MAX);
    PreparedBake::new(source_path, category, editor_parts, play_parts, anim_asset)
        .input_for_tier(tier)
}

pub fn bake_to_raiasset(raiasset_path: &Path, input: &BakeInput) -> Result<(), String> {
    write_raiasset_atomic(raiasset_path, input).map_err(|e| e.to_string())?;
    let bytes = std::fs::metadata(raiasset_path)
        .map(|m| m.len())
        .unwrap_or(0);
    log::debug!(
        "[bake] {} -> {bytes} B (tier={} estaticas={} play={} skinned={} clips={})",
        raiasset_path.display(),
        if input.bake_tier == 0 {
            "completa".to_string()
        } else {
            format!("{}px", input.bake_tier)
        },
        input.editor_parts.len(),
        input.play_parts.as_ref().map_or(0, Vec::len),
        input.skinned_parts.as_ref().map_or(0, Vec::len),
        input.clips.len()
    );
    Ok(())
}

pub fn current_importer_version() -> u16 {
    RAI_IMPORTER_VERSION
}

// Silence unused import warning for Vertex used in type inference paths
#[allow(dead_code)]
fn _vertex_layout_check(_: &Vertex) {}

#[cfg(test)]
mod tests {
    use super::*;
    use rai_engine_core::assets::StaticMeshVertex;

    fn vertex(position: [f32; 3], uv: [f32; 2]) -> StaticMeshVertex {
        StaticMeshVertex {
            position,
            normal: [0.0, 1.0, 0.0],
            uv,
            tangent: [1.0, 0.0, 0.0, 1.0],
        }
    }

    /// Clave de posición con tolerancia, para comparar triángulos sin orden.
    fn key(position: [f32; 3]) -> [i64; 3] {
        [0, 1, 2].map(|i| (position[i] as f64 * 1e6).round() as i64)
    }

    fn triangle_set(vertices: &[StaticMeshVertex], indices: &[u32]) -> Vec<[[i64; 3]; 3]> {
        let mut tris: Vec<[[i64; 3]; 3]> = indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|tri| {
                let mut corners = [
                    key(vertices[tri[0] as usize].position),
                    key(vertices[tri[1] as usize].position),
                    key(vertices[tri[2] as usize].position),
                ];
                corners.sort();
                corners
            })
            .collect();
        tris.sort();
        tris
    }

    fn grid_mesh() -> (Vec<StaticMeshVertex>, Vec<u32>) {
        let mut vertices = Vec::new();
        for z in 0..3 {
            for x in 0..3 {
                vertices.push(vertex(
                    [x as f32, 0.0, z as f32],
                    [x as f32 * 0.5, z as f32 * 0.5],
                ));
            }
        }
        // 8 quads en orden disperso para que el optimizador tenga algo que reordenar.
        let quads = [(3, 4, 0, 1), (6, 7, 3, 4), (1, 2, 4, 5), (4, 5, 7, 8)];
        let mut indices = Vec::new();
        for (a, b, c, d) in quads {
            indices.extend_from_slice(&[a, b, c, c, b, d]);
        }
        (vertices, indices)
    }

    #[test]
    fn meshopt_reorder_preserves_triangles() {
        let (mut vertices, mut indices) = grid_mesh();
        let before = triangle_set(&vertices, &indices);

        optimize_part_gpu_order(&mut vertices, &mut indices);

        assert_eq!(indices.len(), before.len() * 3);
        assert_eq!(triangle_set(&vertices, &indices), before);
        assert!(indices.iter().all(|&i| (i as usize) < vertices.len()));
    }

    #[test]
    fn meshopt_drops_unused_vertices() {
        let (mut vertices, mut indices) = grid_mesh();
        let used = triangle_set(&vertices, &indices)
            .iter()
            .flatten()
            .collect::<std::collections::HashSet<_>>()
            .len();
        for extra in 0..4 {
            vertices.push(vertex([9.0 + extra as f32, 0.0, 9.0], [0.0, 0.0]));
        }

        optimize_part_gpu_order(&mut vertices, &mut indices);

        assert_eq!(vertices.len(), used);
    }

    #[test]
    fn meshopt_merges_duplicate_vertices() {
        // Quad sin indexar: 6 esquinas con solo 4 posiciones distintas.
        let mut vertices = vec![
            vertex([0.0, 0.0, 0.0], [0.0, 0.0]),
            vertex([1.0, 0.0, 0.0], [1.0, 0.0]),
            vertex([1.0, 1.0, 0.0], [1.0, 1.0]),
            vertex([0.0, 0.0, 0.0], [0.0, 0.0]),
            vertex([1.0, 1.0, 0.0], [1.0, 1.0]),
            vertex([0.0, 1.0, 0.0], [0.0, 1.0]),
        ];
        let mut indices = vec![0, 1, 2, 3, 4, 5];

        optimize_part_gpu_order(&mut vertices, &mut indices);

        assert_eq!(
            vertices.len(),
            4,
            "las esquinas compartidas deben fusionarse"
        );
        assert!(indices.iter().all(|&i| (i as usize) < vertices.len()));
    }

    /// Grid de (side+1)² vértices con 2 triángulos por celda.
    fn grid(side: usize) -> (Vec<StaticMeshVertex>, Vec<u32>) {
        let mut vertices = Vec::with_capacity((side + 1) * (side + 1));
        for z in 0..=side {
            for x in 0..=side {
                vertices.push(vertex(
                    [x as f32, 0.0, z as f32],
                    [x as f32 / side as f32, z as f32 / side as f32],
                ));
            }
        }
        let at = |x: usize, z: usize| (z * (side + 1) + x) as u32;
        let mut indices = Vec::with_capacity(side * side * 6);
        for z in 0..side {
            for x in 0..side {
                indices.extend_from_slice(&[
                    at(x, z),
                    at(x, z + 1),
                    at(x + 1, z + 1),
                    at(x, z),
                    at(x + 1, z + 1),
                    at(x + 1, z),
                ]);
            }
        }
        (vertices, indices)
    }

    #[test]
    fn baked_lods_shrink_and_stay_valid() {
        let (vertices, indices) = grid(48); // 2401 vértices, 4608 triángulos
        assert!(vertices.len() > LOD_MIN_VERTICES);

        let lods = bake_static_lods(&vertices, &indices);

        let lod1 = lods[0].as_ref().expect("LOD1 horneado");
        let lod2 = lods[1].as_ref().expect("LOD2 horneado");
        assert!(lod1.indices.len() < indices.len(), "LOD1 no redujo");
        assert!(
            lod2.indices.len() <= lod1.indices.len(),
            "LOD2 debe ser igual o más agresivo que LOD1"
        );
        // La compactación deja solo los vértices que la variante usa.
        for lod in [lod1, lod2] {
            assert!(lod.vertices.len() <= vertices.len());
            assert!(
                lod.indices
                    .iter()
                    .all(|&i| (i as usize) < lod.vertices.len())
            );
            assert!(lod.indices.len().is_multiple_of(3));
        }
    }

    #[test]
    fn small_parts_get_no_lods() {
        let (vertices, indices) = grid(8); // 81 vértices: por debajo del umbral
        assert!(
            bake_static_lods(&vertices, &indices)
                .iter()
                .all(Option::is_none)
        );
    }

    #[test]
    fn meshopt_skips_invalid_input() {
        let (mut vertices, mut indices) = grid_mesh();
        indices[0] = vertices.len() as u32 + 10;
        let before = indices.clone();

        optimize_part_gpu_order(&mut vertices, &mut indices);

        assert_eq!(indices, before, "los índices inválidos no deben tocarse");
    }

    fn material_texture(width: u32, height: u32, rgba: &[u8]) -> MaterialTextureCpu {
        MaterialTextureCpu {
            rgba: std::sync::Arc::from(rgba),
            width,
            height,
            layer_mips: None,
            encoded_chain: None,
        }
    }

    /// Imagen con variación espacial para que BC7 no comprima todo a un color.
    fn pattern_rgba(seed: u32, side: u32) -> Vec<u8> {
        let mut rgba = Vec::with_capacity((side * side * 4) as usize);
        for y in 0..side {
            for x in 0..side {
                rgba.extend_from_slice(&[
                    ((x * 7 + seed * 13) % 256) as u8,
                    ((y * 11 + seed * 5) % 256) as u8,
                    ((x * y + seed * 3) % 256) as u8,
                    255,
                ]);
            }
        }
        rgba
    }

    fn textured_part(material_index: u32) -> CpuModelMeshPart {
        CpuModelMeshPart {
            vertices: Vec::new(),
            indices: Vec::new(),
            lods: [None, None],
            material_index,
            texture: Arc::new(material_texture(64, 64, &pattern_rgba(material_index, 64))),
            metallic_roughness_texture: Some(Arc::new(material_texture(
                64,
                64,
                &pattern_rgba(material_index + 20, 64),
            ))),
            occlusion_texture: None,
            emissive_texture: Some(Arc::new(material_texture(
                64,
                64,
                &pattern_rgba(material_index + 40, 64),
            ))),
            normal_texture: Some(Arc::new(material_texture(64, 64, &flat_normal_rgba(64)))),
            forward_xz: glam::Vec2::new(0.0, 1.0),
            local_bounds: ([0.0; 3], [1.0; 3]),
            roughness: 0.5,
            metallic: 0.0,
            ior: 1.5,
            base_color_factor: [1.0; 4],
            emissive_factor: [0.0; 3],
            normal_scale: 1.0,
            alpha_mode: 0,
            alpha_cutoff: 0.5,
        }
    }

    #[test]
    fn bake_threads_always_leave_cores_for_the_ui() {
        // Casos del brief: nunca menos de 1 y siempre dos núcleos libres (uno
        // cuando la máquina no tiene más).
        assert_eq!(super::bake_threads(1), 1);
        assert_eq!(super::bake_threads(2), 1);
        assert_eq!(super::bake_threads(4), 2);
        assert_eq!(super::bake_threads(8), 6);
        assert_eq!(super::bake_threads(32), 30);
    }

    #[test]
    fn bake_is_byte_deterministic_with_parallel_texture_encoding() {
        let parts: Vec<CpuModelMeshPart> = (0..5u32).map(textured_part).collect();
        let source = Path::new("modelo_determinista.glb");
        let first = build_bake_input(source, None, &parts, None, None);
        // Otra pasada: la compresión BC7/BC5 corre en paralelo; el orden de los
        // chunks debe depender del orden de aparición, no del fin de cada hilo.
        let second = build_bake_input(source, None, &parts, None, None);
        assert_eq!(first.textures.len(), second.textures.len());

        let mut a = Vec::new();
        rai_engine_core::assets::write_raiasset(&mut a, &first).expect("write a");
        let mut b = Vec::new();
        rai_engine_core::assets::write_raiasset(&mut b, &second).expect("write b");
        assert_eq!(a, b, "dos bakes del mismo modelo difieren");
    }

    /// Cadena cuadrada descendente (side → 1) con variación espacial por nivel.
    fn chained_texture(side: u32, seed: u32) -> MaterialTextureCpu {
        let mut mips = Vec::new();
        let mut current = side;
        loop {
            mips.push(pattern_rgba(seed + current, current));
            if current == 1 {
                break;
            }
            current = (current / 2).max(1);
        }
        MaterialTextureCpu {
            rgba: std::sync::Arc::from(pattern_rgba(seed, side)),
            width: side,
            height: side,
            layer_mips: Some(Arc::new(mips)),
            encoded_chain: None,
        }
    }

    fn tier_test_parts() -> Vec<CpuModelMeshPart> {
        let mut part = textured_part(0);
        part.texture = Arc::new(chained_texture(256, 7));
        vec![part]
    }

    #[test]
    fn tier_bake_drops_every_mip_above_the_tier_side() {
        let parts = tier_test_parts();
        let input = build_bake_input_for_tier(
            Path::new("modelo_por_tier.glb"),
            None,
            &parts,
            None,
            None,
            64,
        );
        // El asset declara el tier y ninguna textura guarda mips por encima.
        assert_eq!(input.bake_tier, 64);
        assert_eq!(
            input.textures[0].width, 64,
            "el mip 0 pasa a ser el del tier"
        );
        assert_eq!(input.textures[0].mips.len(), 7, "64, 32, 16, 8, 4, 2 y 1");
        for tex in &input.textures {
            assert!(
                tex.width.max(tex.height) <= 64,
                "textura por encima del tier: {}x{}",
                tex.width,
                tex.height
            );
            assert_eq!(
                tex.mips[0].len(),
                tex.texture_format.mip_len(tex.width, tex.height)
            );
        }

        // Tras el contenedor: la cabecera conserva el tier y los .rtex tampoco
        // traen niveles superiores.
        let mut buf = Vec::new();
        rai_engine_core::assets::write_raiasset(&mut buf, &input).expect("write");
        let file = rai_engine_core::assets::read_raiasset(buf).expect("read");
        assert_eq!(file.header.bake_tier, 64);
        for entry in file.chunks_of_type(rai_engine_core::assets::ChunkType::Texture) {
            let tex = file.read_texture(entry).expect("texture");
            assert!(tex.width.max(tex.height) <= 64);
            assert_eq!(
                tex.mips[0].len(),
                tex.texture_format.mip_len(tex.width, tex.height)
            );
        }
    }

    #[test]
    fn tier_bake_is_byte_deterministic_for_the_same_model_and_tier() {
        let parts = tier_test_parts();
        let source = Path::new("modelo_por_tier.glb");
        let first = build_bake_input_for_tier(source, None, &parts, None, None, 128);
        let second = build_bake_input_for_tier(source, None, &parts, None, None, 128);
        let mut a = Vec::new();
        rai_engine_core::assets::write_raiasset(&mut a, &first).expect("write a");
        let mut b = Vec::new();
        rai_engine_core::assets::write_raiasset(&mut b, &second).expect("write b");
        assert_eq!(a, b, "dos bakes del mismo tier difieren");
        assert_eq!(first.bake_tier, 128);
    }

    /// Normal map plano lineal (128,128,255) tal cual lo deja el import de
    /// glTF/FBX (ya sin reescritura sRGB de los datos).
    fn flat_normal_rgba(side: u32) -> Vec<u8> {
        [128u8, 128, 255, 255].repeat((side * side) as usize)
    }

    /// Medición manual del bake por tier con el modelo real del repo.
    ///
    /// ```text
    /// cargo test -p rai-engine-3d measure_fsb_operator_tiers -- --ignored --nocapture
    /// ```
    #[test]
    #[ignore = "medición manual del bake por tier (dev/3D Models/GLB/Characters/fsb_operator.glb)"]
    fn measure_fsb_operator_tiers() {
        use crate::engine3d::config_3d::mesh_3d::{ModelPreloadOptions, preload_model_cpu_bundle};

        let glb = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../dev/3D Models/GLB/Characters/fsb_operator.glb");
        if !glb.is_file() {
            eprintln!("[medición] falta {}", glb.display());
            return;
        }

        let started = std::time::Instant::now();
        let (parts, anim_asset, play_parts) =
            preload_model_cpu_bundle(&glb, ModelPreloadOptions::library(None)).expect("precarga");
        println!(
            "[medición] malla y texturas: {} ms (partes={})",
            started.elapsed().as_millis(),
            parts.len()
        );

        let started = std::time::Instant::now();
        let prepared = PreparedBake::new(
            &glb,
            None,
            &parts,
            play_parts.as_deref(),
            anim_asset.as_deref(),
        );
        println!(
            "[medición] preparación del bake: {} ms (texturas={} materiales={})",
            started.elapsed().as_millis(),
            prepared.texture_count(),
            prepared.material_count()
        );

        let dir = std::env::temp_dir().join(format!("rai_medicion_tiers_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        // `0` es el bake de cadena completa que hacía el import antes del cambio.
        for tier in [0u16, 512, 1024, 2048, 4096] {
            let started = std::time::Instant::now();
            // Mismo pool acotado que el import real.
            let input = super::install_bake_pool(|| prepared.input_for_tier(tier));
            let encode_ms = started.elapsed().as_millis();
            let path = dir.join(format!("fsb_operator_t{tier}.raiasset"));
            let started = std::time::Instant::now();
            bake_to_raiasset(&path, &input).expect("bake del tier");
            let write_ms = started.elapsed().as_millis();
            let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            println!(
                "[medición] tier {tier:>4}: texturas {encode_ms:>6} ms, escritura {write_ms:>5} ms, {bytes} B"
            );
        }

        // Lo que hace el import: el tier activo primero y los superiores después,
        // todos en un solo recorrido paralelo.
        let outputs: Vec<(u16, std::path::PathBuf)> = [2048u16, 4096]
            .into_iter()
            .map(|tier| (tier, dir.join(format!("lote_fsb_t{tier}.raiasset"))))
            .collect();
        let started = std::time::Instant::now();
        let results = super::install_bake_pool(|| prepared.bake_tiers_to_disk(&outputs));
        println!(
            "[medición] lote 2048+4096 en un recorrido: {} ms (fallos={})",
            started.elapsed().as_millis(),
            results
                .iter()
                .filter(|(_, outcome)| outcome.is_err())
                .count()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn normal_maps_bake_to_bc5_and_the_rest_to_bc7() {
        let normal = material_texture(64, 64, &flat_normal_rgba(64));

        let rtex = texture_to_rtex(&normal, TextureSemantic::Normal, 4096);
        assert_eq!(rtex.texture_format, TextureFormat::Bc5Unorm);
        assert_eq!(rtex.mips[0].len(), TextureFormat::Bc5Unorm.mip_len(64, 64));
        // Ida y vuelta: el plano debe sobrevivir con el azul reconstruido.
        let decoded = super::super::bcn::decode_rtex_mips(&rtex);
        assert_eq!(decoded[0].len(), 64 * 64 * 4);
        for (channel, expected) in [128i32, 128, 255, 255].into_iter().enumerate() {
            let value = decoded[0][channel] as i32;
            assert!(
                (value - expected).abs() <= 4,
                "canal {channel}: {value} vs {expected}"
            );
        }

        // La misma imagen en el canal de albedo sigue en BC7.
        let rtex = texture_to_rtex(&normal, TextureSemantic::Albedo, 4096);
        assert_eq!(rtex.texture_format, TextureFormat::Bc7Unorm);

        // Y como no lleva normal map, el canal de normales tampoco va a BC5.
        let albedo = material_texture(64, 64, &[200u8, 40, 40, 255].repeat(64 * 64));
        let rtex = texture_to_rtex(&albedo, TextureSemantic::Normal, 4096);
        assert_eq!(rtex.texture_format, TextureFormat::Bc7Unorm);
    }

    /// Textura con cadena de mips completa de `side` (como las del importador GLB).
    fn chain_texture(side: u32) -> MaterialTextureCpu {
        let chain = crate::engine3d::texture::build_layer_mip_chain_timed(
            pattern_rgba(3, side),
            side,
            side,
        );
        MaterialTextureCpu {
            rgba: std::sync::Arc::from(chain.mips[0].as_slice()),
            width: side,
            height: side,
            layer_mips: Some(std::sync::Arc::new(chain.mips)),
            encoded_chain: None,
        }
    }

    #[test]
    fn a_2k_source_is_never_upscaled_to_the_4k_tier() {
        let tex = chain_texture(2048);
        // Tier Ultra: la cadena se guarda 2K tal cual, no se estira a 4K.
        let rtex = texture_to_rtex(&tex, TextureSemantic::Albedo, 4096);
        assert_eq!((rtex.width, rtex.height), (2048, 2048));
        assert_eq!(
            rtex.mips[0].len(),
            TextureFormat::Bc7Unorm.mip_len(2048, 2048)
        );
        // Y en un tier mayor que la fuente imaginaria tampoco cambiaría.
        assert_eq!(rtex.width, 2048);
    }

    #[test]
    fn lower_tiers_are_still_baked_from_a_larger_source() {
        let tex = chain_texture(2048);
        // Tier 1024: se recorta la misma cadena al mip 1024 y se comprime.
        let rtex = texture_to_rtex(&tex, TextureSemantic::Albedo, 1024);
        assert_eq!((rtex.width, rtex.height), (1024, 1024));
        assert_eq!(
            rtex.mips[0].len(),
            TextureFormat::Bc7Unorm.mip_len(1024, 1024)
        );
        // Tier 2K: la fuente entera.
        let rtex = texture_to_rtex(&tex, TextureSemantic::Albedo, 2048);
        assert_eq!((rtex.width, rtex.height), (2048, 2048));
        // Tier 512: el más bajo sigue disponible.
        let rtex = texture_to_rtex(&tex, TextureSemantic::Albedo, 512);
        assert_eq!((rtex.width, rtex.height), (512, 512));
    }
}
