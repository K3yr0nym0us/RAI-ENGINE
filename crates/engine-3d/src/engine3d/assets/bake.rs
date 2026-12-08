//! Bake de modelos CPU → `.raiasset` binario.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use rayon::prelude::*;

use rai_engine_core::assets::{
    BakeInput, BakeMeshPart, BakeSkinnedPart, CompressionType, MaterialDesc, RAI_IMPORTER_VERSION,
    RtexData, SourceExt, TextureFormat, write_raiasset_atomic,
};

use crate::engine3d::config_3d::mesh_3d::CpuModelMeshPart;
use crate::engine3d::config_3d::model_asset::{MaterialTextureCpu, ModelAsset};
use crate::engine3d::mesh::{SkinnedVertex, Vertex};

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

/// Los bytes son RGBA8 sin conversión de color: el `.rtex` solo admite la etiqueta
/// `Rgba8UnormSrgb`, pero en GPU se suben a un array `R8G8B8A8_UNORM` y la lectura
/// lineal la hace el shader. Se conservan los mips CPU (generados con `imageops`)
/// para el bake/precarga; en tiempo de ejecución la cadena se regenera con blits.
/// Cuando la cadena se puede comprimir, se guarda en BC7 (~4:1) y el loader la
/// expande a RGBA8 antes de subirla. El canal de normales va a BC5, que dedica los
/// dos canales al `x`/`y` y deja que el loader reconstruya la `z`.
fn texture_to_rtex(tex: &MaterialTextureCpu, semantic: TextureSemantic) -> RtexData {
    let mips = if let Some(chain) = &tex.layer_mips {
        chain.iter().cloned().collect()
    } else {
        vec![tex.rgba.to_vec()]
    };
    // BC5 solo si el canal trae de verdad un normal map; si no, sigue en BC7.
    if semantic == TextureSemantic::Normal
        && mips
            .first()
            .is_some_and(|mip| super::bcn::is_tangent_space_normal_map(mip, tex.width, tex.height))
        && let Some(encoded) = super::bcn::encode_bc5_chain(&mips, tex.width, tex.height)
    {
        return RtexData {
            width: tex.width,
            height: tex.height,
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
    if let Some(encoded) = super::bcn::encode_bc7_chain(&mips, tex.width, tex.height, alpha_mode) {
        return RtexData {
            width: tex.width,
            height: tex.height,
            texture_format: TextureFormat::Bc7Unorm,
            compression_type: CompressionType::None,
            mips: encoded,
        };
    }
    RtexData {
        width: tex.width,
        height: tex.height,
        texture_format: TextureFormat::Rgba8UnormSrgb,
        compression_type: CompressionType::None,
        mips,
    }
}

fn collect_textures_from_editor_and_play(
    editor_parts: &[CpuModelMeshPart],
    play_parts: Option<&[CpuModelMeshPart]>,
) -> (Vec<RtexData>, Vec<MaterialDesc>) {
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
            log::info!(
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
        });
    }

    // Las texturas son independientes: se comprimen en paralelo. `collect` de
    // `par_iter` conserva el orden de `pending`, así que dos bakes del mismo
    // modelo producen los mismos índices y bytes de chunk.
    let textures: Vec<RtexData> = pending
        .par_iter()
        .map(|(tex, semantic)| texture_to_rtex(tex.as_ref(), *semantic))
        .collect();

    (textures, materials)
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

/// Construye `BakeInput` desde el bundle de precarga CPU.
pub fn build_bake_input(
    source_path: &Path,
    category: Option<&str>,
    editor_parts: &[CpuModelMeshPart],
    play_parts: Option<&[CpuModelMeshPart]>,
    anim_asset: Option<&ModelAsset>,
) -> BakeInput {
    let (source_size, source_mtime_secs) = super::registry::source_fingerprint(source_path);

    let (textures, materials) = collect_textures_from_editor_and_play(editor_parts, play_parts);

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

    BakeInput {
        category: category_to_u8(category),
        source_ext: source_ext_from_path(source_path),
        source_size,
        source_mtime_secs,
        source_sha256: None,
        textures,
        materials,
        editor_parts: editor_bake,
        play_parts: play_bake,
        skinned_parts,
        skeleton,
        clips,
    }
}

pub fn bake_to_raiasset(raiasset_path: &Path, input: &BakeInput) -> Result<(), String> {
    write_raiasset_atomic(raiasset_path, input).map_err(|e| e.to_string())?;
    let bytes = std::fs::metadata(raiasset_path)
        .map(|m| m.len())
        .unwrap_or(0);
    log::info!(
        "[bake] {} -> {bytes} B (estaticas={} play={} skinned={} clips={})",
        raiasset_path.display(),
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
        }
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

    /// Normal map plano (128,128,255 lineales) con la codificación sRGB que deja
    /// el import de glTF/FBX.
    fn flat_normal_rgba(side: u32) -> Vec<u8> {
        [184u8, 184, 255, 255].repeat((side * side) as usize)
    }

    #[test]
    fn normal_maps_bake_to_bc5_and_the_rest_to_bc7() {
        let normal = material_texture(64, 64, &flat_normal_rgba(64));

        let rtex = texture_to_rtex(&normal, TextureSemantic::Normal);
        assert_eq!(rtex.texture_format, TextureFormat::Bc5Unorm);
        assert_eq!(rtex.mips[0].len(), TextureFormat::Bc5Unorm.mip_len(64, 64));
        // Ida y vuelta: el plano debe sobrevivir con el azul reconstruido.
        let decoded = super::super::bcn::decode_rtex_mips(&rtex);
        assert_eq!(decoded[0].len(), 64 * 64 * 4);
        for (channel, expected) in [184i32, 184, 255, 255].into_iter().enumerate() {
            let value = decoded[0][channel] as i32;
            assert!(
                (value - expected).abs() <= 4,
                "canal {channel}: {value} vs {expected}"
            );
        }

        // La misma imagen en el canal de albedo sigue en BC7.
        let rtex = texture_to_rtex(&normal, TextureSemantic::Albedo);
        assert_eq!(rtex.texture_format, TextureFormat::Bc7Unorm);

        // Y como no lleva normal map, el canal de normales tampoco va a BC5.
        let albedo = material_texture(64, 64, &[200u8, 40, 40, 255].repeat(64 * 64));
        let rtex = texture_to_rtex(&albedo, TextureSemantic::Normal);
        assert_eq!(rtex.texture_format, TextureFormat::Bc7Unorm);
    }
}
