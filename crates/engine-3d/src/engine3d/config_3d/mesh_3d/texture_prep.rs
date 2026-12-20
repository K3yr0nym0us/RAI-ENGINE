use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use rayon::prelude::*;

use crate::engine3d::config_3d::model_asset::{
    self, MaterialTextureCpu, empty_rgba_placeholder, shared_white_material_texture,
};

use super::types::CpuModelMeshPart;

/// Mip-chain a la resolución de origen (hasta `MODEL_TEXTURE_SIZE`) por material.
/// Así una textura 2K/4K horneada llega intacta al tier que la pida.
pub fn prepare_cpu_parts_textures_for_gpu(parts: &mut [CpuModelMeshPart]) {
    // La cadena se genera una vez por material: la primera pieza que la necesita
    // marca la textura compartida. Se recogen antes de paralelizar para no
    // recorrer `parts` mientras se escribe en él.
    let mut first_by_material: Vec<(u32, Arc<MaterialTextureCpu>)> = Vec::new();
    let mut seen: HashSet<u32> = HashSet::new();
    for part in parts.iter() {
        // Una cadena ya codificada (.raiasset) no se decodifica ni se regenera.
        if part.texture.encoded_chain.is_some() {
            continue;
        }
        if part
            .texture
            .layer_mips
            .as_ref()
            .is_some_and(|mips| crate::engine3d::texture::layer_mip_chain_valid_for_array(mips))
        {
            continue;
        }
        if seen.insert(part.material_index) {
            first_by_material.push((part.material_index, Arc::clone(&part.texture)));
        }
    }

    // Las texturas son independientes: una cadena por material en paralelo.
    let chains: Vec<(u32, Arc<MaterialTextureCpu>)> = first_by_material
        .par_iter()
        .map(|(material_index, texture)| {
            let chain = crate::engine3d::texture::build_layer_mip_chain_timed(
                texture.effective_rgba().to_vec(),
                texture.width,
                texture.height,
            );
            (
                *material_index,
                Arc::new(MaterialTextureCpu {
                    rgba: empty_rgba_placeholder(),
                    width: chain.side,
                    height: chain.side,
                    layer_mips: Some(Arc::new(chain.mips)),
                    encoded_chain: None,
                }),
            )
        })
        .collect();
    let by_material: HashMap<u32, Arc<MaterialTextureCpu>> = chains.into_iter().collect();

    for part in parts.iter_mut() {
        if part.texture.encoded_chain.is_some() {
            continue;
        }
        if part
            .texture
            .layer_mips
            .as_ref()
            .is_some_and(|mips| crate::engine3d::texture::layer_mip_chain_valid_for_array(mips))
        {
            continue;
        }
        if let Some(shared) = by_material.get(&part.material_index) {
            part.texture = Arc::clone(shared);
        }
    }
}

/// Textura `baseColor` a resolución completa (hasta `MODEL_TEXTURE_SIZE`) de un
/// material glTF. Los `material_textures` del import usan la variante más
/// pequeña; el bake y la carga directa necesitan la imagen real.
pub fn full_res_gltf_material_texture(
    file: &model_asset::GltfFile,
    material_index: u32,
) -> Option<Arc<MaterialTextureCpu>> {
    let material = file.doc.materials().nth(material_index as usize)?;
    let image_index = material
        .pbr_metallic_roughness()
        .base_color_texture()
        .map(|info| info.texture().source().index())?;
    let base = Path::new(&file.path).parent();
    let data = crate::engine3d::config_3d::gltf_texture_load::decode_gltf_image_at_index(
        &file.doc,
        &file.buffers,
        base,
        image_index,
    )
    .ok()?;
    let (rgba, width, height) = model_asset::gltf_image_data_to_rgba(&data);
    let chain = crate::engine3d::texture::build_layer_mip_chain_timed(rgba, width, height);
    Some(Arc::new(MaterialTextureCpu {
        rgba: empty_rgba_placeholder(),
        width: chain.side,
        height: chain.side,
        layer_mips: Some(Arc::new(chain.mips)),
        encoded_chain: None,
    }))
}

/// Sustituye las texturas 1K del import por la imagen `baseColor` real de cada
/// material (bake `.raiasset` y carga directa con 2K/4K).
pub fn upgrade_gltf_part_textures(file: &model_asset::GltfFile, parts: &mut [CpuModelMeshPart]) {
    let mut by_material: HashMap<u32, Arc<MaterialTextureCpu>> = HashMap::new();
    for part in parts.iter_mut() {
        let material_index = part.material_index;
        let fallback = Arc::clone(&part.texture);
        let upgraded = by_material.entry(material_index).or_insert_with(|| {
            cached_base_color_texture(file, material_index)
                .or_else(|| full_res_gltf_material_texture(file, material_index))
                .unwrap_or(fallback)
        });
        part.texture = Arc::clone(upgraded);
    }
}

/// Cadena ya horneada en `import_gltf` para el `baseColor` de un material.
///
/// `material_textures` se construye desde esa misma imagen (el "smallest albedo"
/// solo considera el índice de `baseColorTexture`), así que volver a decodificar
/// y regenerar la cadena duplicaba decode + resize + mips: ~1 s por textura 2K
/// en build debug. Solo se reutiliza si su lado cubre la resolución nativa.
pub(super) fn cached_base_color_texture(
    file: &model_asset::GltfFile,
    material_index: u32,
) -> Option<Arc<MaterialTextureCpu>> {
    let cached = file.material_textures.get(&material_index)?;
    let side = crate::engine3d::texture::layer_mip_chain_base_side(cached.layer_mips.as_deref()?)?;
    let material = file.doc.materials().nth(material_index as usize)?;
    let image_index = material
        .pbr_metallic_roughness()
        .base_color_texture()
        .map(|info| info.texture().source().index())?;
    let native = file
        .doc
        .images()
        .nth(image_index)
        .and_then(|image| {
            crate::engine3d::config_3d::gltf_texture_load::peek_gltf_image_dimensions(
                image,
                &file.buffers,
                Path::new(&file.path).parent(),
            )
        })
        .map(|(w, h)| w.max(h));
    if native.is_some_and(|native| side >= native) {
        Some(Arc::clone(cached))
    } else {
        None
    }
}

pub(super) fn white_pixel() -> (Vec<u8>, u32, u32) {
    (vec![255, 255, 255, 255], 1, 1)
}

#[derive(Clone)]
pub(in crate::engine3d::config_3d) struct MaterialPbrMaps {
    pub(super) metallic_roughness: Option<Arc<MaterialTextureCpu>>,
    pub(super) occlusion: Option<Arc<MaterialTextureCpu>>,
    pub(super) emissive: Option<Arc<MaterialTextureCpu>>,
    pub(super) normal: Option<Arc<MaterialTextureCpu>>,
    /// glTF `normalTexture.scale`; 1.0 cuando el material no trae normal map.
    pub(super) normal_scale: f32,
}

impl Default for MaterialPbrMaps {
    fn default() -> Self {
        Self {
            metallic_roughness: None,
            occlusion: None,
            emissive: None,
            normal: None,
            normal_scale: 1.0,
        }
    }
}

/// Mapas PBR ya resueltos durante una importación.
///
/// `images` guarda decode + cadena de mips por índice de imagen: la misma imagen
/// tarda ~1 s en debug por cadena y se usa en varios materiales y en la variante
/// `::play_character`, así que se comparte entre todas las pasadas del modelo.
#[derive(Default)]
pub(super) struct MaterialPbrCache {
    maps: HashMap<u32, MaterialPbrMaps>,
    // Sin clave por rol: los bytes ya no se reescriben según el canal (los
    // mapas de datos van lineales tal cual la fuente y albedo/emisivo sRGB),
    // así que la misma imagen produce la misma textura en cualquier ranura.
    images: HashMap<usize, Arc<MaterialTextureCpu>>,
}

impl MaterialPbrCache {
    pub(super) fn maps_for(
        &mut self,
        file: &model_asset::GltfFile,
        material_index: u32,
    ) -> MaterialPbrMaps {
        if let Some(maps) = self.maps.get(&material_index) {
            return maps.clone();
        }
        let maps = gltf_material_pbr_maps(file, material_index, &mut self.images);
        self.maps.insert(material_index, maps.clone());
        maps
    }

    /// Decodifica por adelantado (en paralelo) las imágenes de los mapas PBR de
    /// estos materiales. `gltf_material_pbr_maps` sigue siendo el único que
    /// decide qué textura usa cada canal, pero al encontrar la imagen en caché
    /// no repite decode ni cadena de mips (~1 s por textura 2K en debug).
    pub(super) fn preload(&mut self, file: &model_asset::GltfFile, material_indices: &[u32]) {
        let mut keys: Vec<usize> = Vec::new();
        let mut seen: HashSet<usize> = self.images.keys().copied().collect();
        let mut push = |image_index: usize| {
            if seen.insert(image_index) {
                keys.push(image_index);
            }
        };
        for mi in material_indices {
            let Some(material) = file.doc.materials().nth(*mi as usize) else {
                continue;
            };
            if let Some(info) = material
                .pbr_metallic_roughness()
                .metallic_roughness_texture()
            {
                push(info.texture().source().index());
            }
            if let Some(occ) = material.occlusion_texture() {
                push(occ.texture().source().index());
            }
            if let Some(info) = material.emissive_texture() {
                push(info.texture().source().index());
            }
            if let Some(info) = material.normal_texture() {
                push(info.texture().source().index());
            }
        }
        // Imágenes independientes entre sí: mismo orden de claves, resultados en
        // su posición (no depende de qué hilo termine antes).
        let decoded: Vec<(usize, Arc<MaterialTextureCpu>)> = keys
            .par_iter()
            .filter_map(|&image_index| {
                gltf_image_to_material_texture(file, image_index).map(|tex| (image_index, tex))
            })
            .collect();
        self.images.extend(decoded);
    }
}

/// Lee una primitiva glTF aplicando la matriz `world` del nodo al que pertenece
/// (importante para respetar la metadata de orientación que muchos exportadores
/// dejan en los nodos, p. ej. la corrección Z-upY-up que mete una
/// rotación 90� en el `Armature`/root).
fn decode_gltf_material_albedo(
    mat_idx: usize,
    material_albedos: &HashMap<usize, gltf::image::Data>,
) -> (Vec<u8>, u32, u32) {
    if let Some(img) = material_albedos.get(&mat_idx) {
        crate::engine3d::config_3d::model_asset::gltf_image_data_to_rgba(img)
    } else {
        white_pixel()
    }
}

/// Decodifica una imagen glTF a textura de material sin tocar los bytes: los
/// mapas de datos (MR/AO/normales) van lineales tal cual la fuente y el
/// albedo/emisivo conservan sus bytes sRGB; la decodificación sRGBlineal de
/// estos dos últimos la hace el shader (los arrays GPU son UNORM y mezclan
/// roles en la misma imagen, así que un formato sRGB por imagen no vale).
fn gltf_image_to_material_texture(
    file: &model_asset::GltfFile,
    image_index: usize,
) -> Option<Arc<MaterialTextureCpu>> {
    let base = Path::new(&file.path).parent();
    let data = crate::engine3d::config_3d::gltf_texture_load::decode_gltf_image_at_index(
        &file.doc,
        &file.buffers,
        base,
        image_index,
    )
    .ok()?;
    let (rgba, width, height) = model_asset::gltf_image_data_to_rgba(&data);
    let chain = crate::engine3d::texture::build_layer_mip_chain_timed(rgba, width, height);
    Some(Arc::new(MaterialTextureCpu {
        rgba: empty_rgba_placeholder(),
        width: chain.side,
        height: chain.side,
        layer_mips: Some(Arc::new(chain.mips)),
        encoded_chain: None,
    }))
}

pub(in crate::engine3d::config_3d) fn gltf_material_pbr_maps(
    file: &model_asset::GltfFile,
    material_index: u32,
    image_cache: &mut HashMap<usize, Arc<MaterialTextureCpu>>,
) -> MaterialPbrMaps {
    let Some(material) = file.doc.materials().nth(material_index as usize) else {
        log::warn!("[GLTF] material_index {material_index} fuera de rango al cargar mapas PBR");
        return MaterialPbrMaps::default();
    };
    log::debug!("[GLTF] Cargando mapas PBR para material {material_index}");
    let metallic_roughness = material
        .pbr_metallic_roughness()
        .metallic_roughness_texture()
        .map(|info| info.texture().source().index())
        .and_then(|idx| {
            if let Some(cached) = image_cache.get(&idx) {
                return Some(Arc::clone(cached));
            }
            log::debug!("[GLTF] Decodificando MR map material {material_index} image {idx}");
            let tex = gltf_image_to_material_texture(file, idx);
            if let Some(t) = &tex {
                image_cache.insert(idx, Arc::clone(t));
            }
            tex
        });
    if metallic_roughness.is_some() {
        log::debug!("[GLTF] MR map cargado para material {material_index}");
    }
    let occlusion = material
        .occlusion_texture()
        .map(|occ| occ.texture().source().index())
        .and_then(|idx| {
            if let Some(cached) = image_cache.get(&idx) {
                return Some(Arc::clone(cached));
            }
            log::debug!("[GLTF] Decodificando AO map material {material_index} image {idx}");
            let tex = gltf_image_to_material_texture(file, idx);
            if let Some(t) = &tex {
                image_cache.insert(idx, Arc::clone(t));
            }
            tex
        });
    if occlusion.is_some() {
        log::debug!("[GLTF] AO map cargado para material {material_index}");
    }
    let emissive = material
        .emissive_texture()
        .map(|info| info.texture().source().index())
        .and_then(|idx| {
            if let Some(cached) = image_cache.get(&idx) {
                return Some(Arc::clone(cached));
            }
            log::debug!("[GLTF] Decodificando emissive map material {material_index} image {idx}");
            let tex = gltf_image_to_material_texture(file, idx);
            if let Some(t) = &tex {
                image_cache.insert(idx, Arc::clone(t));
            }
            tex
        });
    if emissive.is_some() {
        log::debug!("[GLTF] Emissive map cargado para material {material_index}");
    }
    let normal = material
        .normal_texture()
        .map(|info| info.texture().source().index())
        .and_then(|idx| {
            if let Some(cached) = image_cache.get(&idx) { return Some(Arc::clone(cached)); }
            log::debug!("[GLTF] Decodificando normal map material {material_index} image {idx}");
            let tex = gltf_image_to_material_texture(file, idx);
            if tex.is_none() {
                log::warn!("[GLTF] No se pudo decodificar normalTexture (material {material_index}, image {idx})");
            }
            if let Some(t) = &tex { image_cache.insert(idx, Arc::clone(t)); }
            tex
        });
    if normal.is_some() {
        log::debug!("[GLTF] Normal map cargado para material {material_index}");
    }
    MaterialPbrMaps {
        metallic_roughness,
        occlusion,
        emissive,
        normal,
        // glTF `normalTexture.scale` (1.0 por defecto en la especificación).
        normal_scale: material.normal_texture().map_or(1.0, |info| info.scale()),
    }
}

pub(super) fn resolve_gltf_primitive_texture(
    mat_idx: usize,
    material_textures: &HashMap<u32, Arc<MaterialTextureCpu>>,
    material_albedos: &HashMap<usize, gltf::image::Data>,
    albedo_cache: &mut HashMap<usize, Arc<MaterialTextureCpu>>,
) -> Arc<MaterialTextureCpu> {
    let mat_key = mat_idx as u32;
    if let Some(tex) = material_textures.get(&mat_key) {
        return Arc::clone(tex);
    }
    if let Some(cached) = albedo_cache.get(&mat_idx) {
        return Arc::clone(cached);
    }
    let (rgba_vec, width, height) = decode_gltf_material_albedo(mat_idx, material_albedos);
    if width == 1 && height == 1 && rgba_vec.as_slice() == [255, 255, 255, 255] {
        let white = shared_white_material_texture();
        albedo_cache.insert(mat_idx, Arc::clone(&white));
        return white;
    }
    let arc = Arc::new(MaterialTextureCpu {
        rgba: Arc::from(rgba_vec.into_boxed_slice()),
        width,
        height,
        layer_mips: None,
        encoded_chain: None,
    });
    albedo_cache.insert(mat_idx, Arc::clone(&arc));
    arc
}

/// Materiales PBR del material glTF, igual que `read_gltf_primitive`.
pub(super) fn gltf_material_pbr(
    file: &model_asset::GltfFile,
    material_index: u32,
) -> (f32, f32, f32, [f32; 4], [f32; 3]) {
    let Some(material) = file.doc.materials().nth(material_index as usize) else {
        return (1.0, 0.0, 1.5, [1.0, 1.0, 1.0, 1.0], [0.0, 0.0, 0.0]);
    };
    let pbr = material.pbr_metallic_roughness();
    let roughness = pbr.roughness_factor();
    let metallic = pbr.metallic_factor();
    (
        roughness,
        metallic,
        if metallic > 0.5 { 0.0 } else { 1.5 },
        pbr.base_color_factor(),
        material.emissive_factor(),
    )
}
