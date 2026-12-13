// ── Primitivas de malla exclusivas del modo 3D ────────────────────────────────

use crate::engine3d::config_3d::model_asset::{
    MaterialTextureCpu, empty_rgba_placeholder, shared_white_material_texture,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use rayon::prelude::*;

use crate::engine3d::config_3d::model_asset::{self, GltfFile};
use crate::engine3d::config_3d::skin_diag;
use crate::engine3d::mesh::{Mesh, Vertex, upload};

pub struct LoadedModelMesh {
    pub mesh: Mesh,
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Forward horizontal en espacio local de la malla (plano XZ), para alinear al jugador FP.
    pub forward_xz: glam::Vec2,
    /// AABB en espacio local tras normalizar (para cápsula del jugador FP).
    pub local_bounds: ([f32; 3], [f32; 3]),
}

pub fn vertex_local_bounds(vertices: &[Vertex]) -> ([f32; 3], [f32; 3]) {
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for v in vertices {
        for i in 0..3 {
            min[i] = min[i].min(v.position[i]);
            max[i] = max[i].max(v.position[i]);
        }
    }
    (min, max)
}

/// Variante LOD precalculada por el bake (LOD1/LOD2). Las partes importadas
/// en caliente no las traen: llegan al cargar el `.raiasset`.
#[derive(Clone)]
pub struct CpuModelLod {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

/// Malla parseada en CPU (sin upload GPU); usada por precarga en segundo plano.
#[derive(Clone)]
pub struct CpuModelMeshPart {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// Variantes LOD1/LOD2 horneadas; `None` si el asset no las incluye.
    pub lods: [Option<CpuModelLod>; 2],
    pub material_index: u32,
    /// Textura compartida por material (`Arc`); mips precalculados en import GLB.
    pub texture: Arc<MaterialTextureCpu>,
    pub metallic_roughness_texture: Option<Arc<MaterialTextureCpu>>,
    pub occlusion_texture: Option<Arc<MaterialTextureCpu>>,
    pub emissive_texture: Option<Arc<MaterialTextureCpu>>,
    pub normal_texture: Option<Arc<MaterialTextureCpu>>,
    pub forward_xz: glam::Vec2,
    pub local_bounds: ([f32; 3], [f32; 3]),
    pub roughness: f32,
    pub metallic: f32,
    pub ior: f32,
    pub base_color_factor: [f32; 4],
    pub emissive_factor: [f32; 3],
    /// glTF `normalTexture.scale` (1.0 en rutas sin ese dato). Viaja al shader
    /// en `emissive_factor.w` del instance y se persiste en el chunk Material.
    pub normal_scale: f32,
    /// glTF `alphaMode`/`alphaCutoff` (0/0.5 en FBX y rutas sin dato); viajan en
    /// `alpha_params` del instance y se persisten en el chunk Material.
    pub alpha_mode: u8,
    pub alpha_cutoff: f32,
}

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
fn cached_base_color_texture(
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

/// Opciones de precarga (Recursos vs spawn / jugador).
#[derive(Clone, Copy, Debug)]
pub struct ModelPreloadOptions {
    /// Variante `::play_character` (~1.7 m); solo personajes.
    pub warm_play_character: bool,
}

impl ModelPreloadOptions {
    pub fn library(category: Option<&str>) -> Self {
        let is_character = category == Some("character");
        Self {
            warm_play_character: is_character,
        }
    }
}

/// Estima hacia dónde "mira" la malla en XZ (tras centrar/normalizar).
pub fn estimate_mesh_forward_xz(vertices: &[Vertex]) -> glam::Vec2 {
    if vertices.is_empty() {
        return glam::Vec2::new(0.0, 1.0);
    }
    let positions: Vec<[f32; 3]> = vertices.iter().map(|v| v.position).collect();
    estimate_forward_xz_from_positions(&positions)
}

/// Estima forward en XZ desde posiciones (compartido con `model_asset` torso).
pub fn estimate_forward_xz_from_positions(positions: &[[f32; 3]]) -> glam::Vec2 {
    if positions.is_empty() {
        return glam::Vec2::new(0.0, 1.0);
    }
    let mut pos_z = 0.0f32;
    let mut neg_z = 0.0f32;
    let mut pos_x = 0.0f32;
    let mut neg_x = 0.0f32;
    for p in positions {
        if p[2] > 0.0 {
            pos_z += p[2];
        } else {
            neg_z += -p[2];
        }
        if p[0] > 0.0 {
            pos_x += p[0];
        } else {
            neg_x += -p[0];
        }
    }
    let mut weights = [pos_z, neg_z, pos_x, neg_x];
    weights.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    let primary = weights[0];
    let secondary = weights[1].max(1e-8);
    if primary < secondary * 1.08 {
        return glam::Vec2::new(0.0, 1.0);
    }
    if pos_z.max(neg_z) >= pos_x.max(neg_x) {
        if pos_z >= neg_z {
            glam::Vec2::new(0.0, 1.0)
        } else {
            glam::Vec2::new(0.0, -1.0)
        }
    } else if pos_x >= neg_x {
        glam::Vec2::new(1.0, 0.0)
    } else {
        glam::Vec2::new(-1.0, 0.0)
    }
}

/// Combina forward de metadata del nodo con estimación geométrica (glTF/GLB).
pub fn resolve_mesh_forward_xz(meta: glam::Vec2, geometry_est: glam::Vec2) -> glam::Vec2 {
    let dot = meta.dot(geometry_est);
    if dot < -0.5 {
        return geometry_est;
    }
    if dot < 0.35 {
        return geometry_est;
    }
    meta
}

fn upright_candidates() -> [glam::Quat; 6] {
    use glam::Quat;
    use std::f32::consts::FRAC_PI_2;
    [
        Quat::IDENTITY,
        Quat::from_rotation_x(-FRAC_PI_2),
        Quat::from_rotation_x(FRAC_PI_2),
        Quat::from_rotation_z(-FRAC_PI_2),
        Quat::from_rotation_z(FRAC_PI_2),
        Quat::from_rotation_y(std::f32::consts::PI),
    ]
}

pub fn aabb_y_extent_score(min: [f32; 3], max: [f32; 3]) -> f32 {
    let sy = (max[1] - min[1]).max(1e-8);
    let sx = max[0] - min[0];
    let sz = max[2] - min[2];
    sy / sx.max(sz).max(1e-8)
}

fn upright_candidate_score(
    min: [f32; 3],
    max: [f32; 3],
    sample_points: &[glam::Vec3],
    cand: glam::Quat,
) -> f32 {
    let mat = glam::Mat4::from_quat(cand);
    let (tmin, tmax) = transform_aabb_corners_for_play(min, max, mat);
    let y_score = aabb_y_extent_score(tmin, tmax);
    if sample_points.is_empty() {
        return y_score;
    }
    let mid_y = (tmax[1] + tmin[1]) * 0.5;
    let avg_y = sample_points
        .iter()
        .map(|p| mat.transform_point3(*p).y)
        .sum::<f32>()
        / sample_points.len() as f32;
    let feet_bonus = if avg_y < mid_y { 0.1 } else { 0.0 };
    y_score + feet_bonus
}

/// AABB + centroide bajo (pies abajo) para desempatar ±90° en rigs de terceros/GLB.
pub fn upright_quat_from_vertices_bounds(
    min: [f32; 3],
    max: [f32; 3],
    sample_points: &[glam::Vec3],
) -> glam::Quat {
    let mut best = glam::Quat::IDENTITY;
    let mut best_score = upright_candidate_score(min, max, sample_points, best);
    for cand in upright_candidates() {
        let score = upright_candidate_score(min, max, sample_points, cand);
        if score > best_score + 1e-4 {
            best_score = score;
            best = cand;
        }
    }
    best
}

/// Forward en XZ desde el eje −Z del nodo (convención glTF).
pub fn forward_xz_from_node_world(world: glam::Mat4) -> glam::Vec2 {
    use glam::Vec3;
    let dir = world.transform_vector3(-Vec3::Z);
    let xz = glam::Vec2::new(dir.x, dir.z);
    if xz.length_squared() < 1e-8 {
        glam::Vec2::new(0.0, 1.0)
    } else {
        xz.normalize()
    }
}

pub fn transform_aabb_corners_for_play(
    min: [f32; 3],
    max: [f32; 3],
    mat: glam::Mat4,
) -> ([f32; 3], [f32; 3]) {
    use glam::Vec3;
    let corners = [
        Vec3::new(min[0], min[1], min[2]),
        Vec3::new(max[0], min[1], min[2]),
        Vec3::new(min[0], max[1], min[2]),
        Vec3::new(max[0], max[1], min[2]),
        Vec3::new(min[0], min[1], max[2]),
        Vec3::new(max[0], min[1], max[2]),
        Vec3::new(min[0], max[1], max[2]),
        Vec3::new(max[0], max[1], max[2]),
    ];
    let mut out_min = [f32::MAX; 3];
    let mut out_max = [f32::MIN; 3];
    for c in corners {
        let p = mat.transform_point3(c);
        for i in 0..3 {
            out_min[i] = out_min[i].min(p[i]);
            out_max[i] = out_max[i].max(p[i]);
        }
    }
    (out_min, out_max)
}

/// Despacha por extensión: glTF (`.glb`/`.gltf`).
/// Si `normalize_to_extent` es `Some`, centra la malla en el origen y escala al alto indicado.
pub fn load_model_file(
    gpu: &crate::engine3d::vulkan::SharedGpu,
    path: &Path,
    normalize_to_extent: Option<f32>,
) -> Result<Vec<LoadedModelMesh>, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match ext.as_str() {
        "glb" | "gltf" => {
            if let Some(extent) = normalize_to_extent {
                let file = crate::engine3d::config_3d::model_asset::import_gltf(path)?;
                load_gltf_preview_from_file(gpu, file.as_ref(), extent)
            } else {
                load_gltf(gpu, path, normalize_to_extent)
            }
        }
        "fbx" => super::mesh_3d_fbx::load_fbx(gpu, path, normalize_to_extent),
        other => Err(format!(
            "formato no soportado: .{other} (usa .glb, .gltf o .fbx)"
        )),
    }
}

/// Precarga en hilo: un solo `gltf::import` para malla estática en editor.
pub type ModelPreloadCpuBundle = (
    Vec<CpuModelMeshPart>,
    Option<Arc<model_asset::ModelAsset>>,
    Option<Vec<CpuModelMeshPart>>,
);

pub fn preload_model_cpu_bundle(
    path: &Path,
    options: ModelPreloadOptions,
) -> Result<ModelPreloadCpuBundle, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match ext.as_str() {
        "glb" | "gltf" => {
            let file = model_asset::import_gltf(path)?;
            // Un solo parseo del glTF: las dos variantes (editor y
            // `::play_character` a 1,7 m) normalizan una copia de las mismas
            // estructuras internas en vez de recorrer el archivo otra vez.
            let parsed = if model_asset::gltf_needs_model_asset(file.as_ref()) {
                let label = path.file_name().and_then(|n| n.to_str()).unwrap_or("model");
                match model_asset::parse_gltf_model(file.as_ref()) {
                    Some(parsed) => Some(parsed),
                    None => {
                        skin_diag::log_skinned_unavailable(label, "parse_gltf_model devolvió None");
                        None
                    }
                }
            } else {
                None
            };
            // Una sola caché por importación: la variante `::play_character` reusa
            // los mapas PBR ya decodificados del editor (mismo asset, sin repetir
            // decode + cadenas de mips).
            let mut pbr_cache = MaterialPbrCache::default();
            let anim_asset = parsed
                .as_ref()
                .and_then(|parsed| model_asset::finish_gltf_model(parsed.clone(), None))
                .map(Arc::new);
            let mut parts =
                gltf_cpu_parts(file.as_ref(), anim_asset.as_deref(), None, &mut pbr_cache)?;
            upgrade_gltf_part_textures(file.as_ref(), &mut parts);
            let play_parts = if options.warm_play_character {
                let play_extent =
                    crate::engine3d::config_3d::character_anchor::PLAY_CHARACTER_BODY_HEIGHT;
                let play_asset = parsed
                    .and_then(|parsed| model_asset::finish_gltf_model(parsed, Some(play_extent)))
                    .map(Arc::new);
                let mut play = gltf_cpu_parts(
                    file.as_ref(),
                    play_asset.as_deref(),
                    Some(play_extent),
                    &mut pbr_cache,
                )?;
                upgrade_gltf_part_textures(file.as_ref(), &mut play);
                Some(play)
            } else {
                None
            };
            Ok((parts, anim_asset, play_parts))
        }
        "fbx" => {
            let parts = super::mesh_3d_fbx::load_fbx_cpu(path, None)?;
            let play_parts = if options.warm_play_character {
                Some(super::mesh_3d_fbx::load_fbx_cpu(
                    path,
                    Some(crate::engine3d::config_3d::character_anchor::PLAY_CHARACTER_BODY_HEIGHT),
                )?)
            } else {
                None
            };
            let anim_asset = model_asset::load_model_asset(path, None);
            Ok((parts, anim_asset, play_parts))
        }
        other => Err(format!(
            "formato no soportado: .{other} (usa .glb, .gltf o .fbx)"
        )),
    }
}

fn white_pixel() -> (Vec<u8>, u32, u32) {
    (vec![255, 255, 255, 255], 1, 1)
}

#[derive(Clone)]
struct MaterialPbrMaps {
    metallic_roughness: Option<Arc<MaterialTextureCpu>>,
    occlusion: Option<Arc<MaterialTextureCpu>>,
    emissive: Option<Arc<MaterialTextureCpu>>,
    normal: Option<Arc<MaterialTextureCpu>>,
    /// glTF `normalTexture.scale`; 1.0 cuando el material no trae normal map.
    normal_scale: f32,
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
struct MaterialPbrCache {
    maps: HashMap<u32, MaterialPbrMaps>,
    // Sin clave por rol: los bytes ya no se reescriben según el canal (los
    // mapas de datos van lineales tal cual la fuente y albedo/emisivo sRGB),
    // así que la misma imagen produce la misma textura en cualquier ranura.
    images: HashMap<usize, Arc<MaterialTextureCpu>>,
}

impl MaterialPbrCache {
    fn maps_for(&mut self, file: &model_asset::GltfFile, material_index: u32) -> MaterialPbrMaps {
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
    /// no repite decode ni cadena de mips (≈1 s por textura 2K en debug).
    fn preload(&mut self, file: &model_asset::GltfFile, material_indices: &[u32]) {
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

struct GltfRawPrim {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    material_index: u32,
    texture: Arc<MaterialTextureCpu>,
    metallic_roughness_texture: Option<Arc<MaterialTextureCpu>>,
    occlusion_texture: Option<Arc<MaterialTextureCpu>>,
    emissive_texture: Option<Arc<MaterialTextureCpu>>,
    normal_texture: Option<Arc<MaterialTextureCpu>>,
    roughness: f32,
    metallic: f32,
    ior: f32,
    base_color_factor: [f32; 4],
    emissive_factor: [f32; 3],
    normal_scale: f32,
    alpha_mode: u8,
    alpha_cutoff: f32,
}

/// Lee una primitiva glTF aplicando la matriz `world` del nodo al que pertenece
/// (importante para respetar la metadata de orientación que muchos exportadores
/// dejan en los nodos, p. ej. la corrección Z-up→Y-up que mete una
/// rotación 90° en el `Armature`/root).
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
/// albedo/emisivo conservan sus bytes sRGB; la decodificación sRGB→lineal de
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

fn gltf_material_pbr_maps(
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

fn read_gltf_primitive(
    primitive: &gltf::Primitive,
    world: glam::Mat4,
    buffers: &[gltf::buffer::Data],
    material_textures: &HashMap<u32, Arc<MaterialTextureCpu>>,
    material_albedos: &HashMap<usize, gltf::image::Data>,
    albedo_cache: &mut HashMap<usize, Arc<MaterialTextureCpu>>,
    pbr_cache: &mut MaterialPbrCache,
    file_for_maps: Option<&model_asset::GltfFile>,
) -> Result<GltfRawPrim, String> {
    use glam::{Mat3, Vec3};
    log::debug!(
        "[GLTF] Leyendo primitiva (material {:?})",
        primitive.material().index()
    );

    let reader = primitive.reader(|buf| Some(&buffers[buf.index()]));

    let positions: Vec<[f32; 3]> = reader
        .read_positions()
        .ok_or_else(|| "primitiva sin posiciones".to_string())?
        .collect();

    let normals: Vec<[f32; 3]> = reader
        .read_normals()
        .map(|n| n.collect())
        .unwrap_or_else(|| vec![[0.0, 1.0, 0.0]; positions.len()]);

    let uvs: Vec<[f32; 2]> = reader
        .read_tex_coords(0)
        .map(|tc| tc.into_f32().collect())
        .unwrap_or_else(|| vec![[0.0, 0.0]; positions.len()]);

    let tangents: Option<Vec<[f32; 4]>> = reader.read_tangents().map(|t| t.collect());

    let indices: Vec<u32> = reader
        .read_indices()
        .map(|i| i.into_u32().collect())
        .unwrap_or_else(|| (0..positions.len() as u32).collect());

    // Para normales: usar la 3x3 del mundo y normalizar. Para rotación pura o
    // escala uniforme es exacto; con escala no uniforme queda algo distorsionado
    // pero aceptable (alternativa correcta sería inverse-transpose).
    let world3 = Mat3::from_mat4(world);

    let mut vertices: Vec<Vertex> = positions
        .into_iter()
        .enumerate()
        .map(|(i, pos)| {
            let norm = normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]);
            let uv = uvs.get(i).copied().unwrap_or([0.0, 0.0]);
            let wp = world.transform_point3(Vec3::from(pos));
            let wn = (world3 * Vec3::from(norm)).normalize_or_zero();
            let tangent = if let Some(ts) = tangents.as_ref().and_then(|t| t.get(i).copied()) {
                let wt = (world3 * Vec3::from([ts[0], ts[1], ts[2]])).normalize_or_zero();
                [wt.x, wt.y, wt.z, ts[3]]
            } else {
                [0.0, 0.0, 0.0, 1.0]
            };
            Vertex {
                position: wp.to_array(),
                normal: wn.to_array(),
                uv,
                tangent,
            }
        })
        .collect();
    crate::engine3d::mesh::generate_tangents(&mut vertices, &indices);

    let material = primitive.material();
    let mat_idx = material.index().unwrap_or(0);
    let pbr = material.pbr_metallic_roughness();
    let roughness = pbr.roughness_factor();
    let metallic = pbr.metallic_factor();
    let ior = if metallic > 0.5 { 0.0 } else { 1.5 };
    let base_color_factor = pbr.base_color_factor();
    let emissive_factor = material.emissive_factor();
    let (alpha_mode, alpha_cutoff) = model_asset::gltf_material_alpha(material);

    let texture =
        resolve_gltf_primitive_texture(mat_idx, material_textures, material_albedos, albedo_cache);
    let maps = if let Some(file) = file_for_maps {
        pbr_cache.maps_for(file, mat_idx as u32)
    } else {
        MaterialPbrMaps::default()
    };

    log::debug!(
        "[GLTF] Primitiva lista (material {mat_idx}, verts={}, tris={}, tangentes={})",
        vertices.len(),
        indices.len() / 3,
        if tangents.is_some() {
            "del fichero"
        } else {
            "generadas"
        }
    );

    Ok(GltfRawPrim {
        vertices,
        indices,
        material_index: mat_idx as u32,
        texture,
        metallic_roughness_texture: maps.metallic_roughness,
        occlusion_texture: maps.occlusion,
        emissive_texture: maps.emissive,
        normal_texture: maps.normal,
        roughness,
        metallic,
        ior,
        base_color_factor,
        emissive_factor,
        normal_scale: maps.normal_scale,
        alpha_mode,
        alpha_cutoff,
    })
}

fn resolve_gltf_primitive_texture(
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

/// Recorre el árbol de nodos acumulando la transformación de mundo. Para cada
/// nodo con mesh, hornea esa matriz en los vértices de sus primitivas.
fn walk_gltf_node(
    node: gltf::Node,
    parent_world: glam::Mat4,
    buffers: &[gltf::buffer::Data],
    material_textures: &HashMap<u32, Arc<MaterialTextureCpu>>,
    material_albedos: &HashMap<usize, gltf::image::Data>,
    albedo_cache: &mut HashMap<usize, Arc<MaterialTextureCpu>>,
    pbr_cache: &mut MaterialPbrCache,
    file_for_maps: Option<&model_asset::GltfFile>,
    out: &mut Vec<GltfRawPrim>,
) -> Result<(), String> {
    use glam::{Mat4, Quat, Vec3};

    let local = match node.transform() {
        gltf::scene::Transform::Matrix { matrix } => Mat4::from_cols_array_2d(&matrix),
        gltf::scene::Transform::Decomposed {
            translation,
            rotation,
            scale,
        } => Mat4::from_scale_rotation_translation(
            Vec3::from(scale),
            Quat::from_array(rotation),
            Vec3::from(translation),
        ),
    };
    let world = parent_world * local;

    if let Some(mesh) = node.mesh() {
        // Una malla con skin se dibuja por paleta de joints: el transform del
        // nodo no aplica (spec glTF) y su espacio estático es el de la malla.
        // Acumular el mundo aquí la tumbaba cuando la raíz de escena traía una
        // rotación de conversión (p. ej. Sketchfab −90°X): el cuerpo quedaba
        // acostado en las piezas del editor mientras el render skinned (que
        // sí ignora el nodo) se veía derecho.
        let prim_world = if node.skin().is_some() {
            Mat4::IDENTITY
        } else {
            world
        };
        for primitive in mesh.primitives() {
            out.push(read_gltf_primitive(
                &primitive,
                prim_world,
                buffers,
                material_textures,
                material_albedos,
                albedo_cache,
                pbr_cache,
                file_for_maps,
            )?);
        }
    }

    for child in node.children() {
        walk_gltf_node(
            child,
            world,
            buffers,
            material_textures,
            material_albedos,
            albedo_cache,
            pbr_cache,
            file_for_maps,
            out,
        )?;
    }
    Ok(())
}

/// Una sola malla (nodo principal) para sustituir jugador FP — evita subir toda la escena a GPU.
pub fn load_gltf_preview_from_file(
    gpu: &crate::engine3d::vulkan::SharedGpu,
    file: &crate::engine3d::config_3d::model_asset::GltfFile,
    normalize_to_extent: f32,
) -> Result<Vec<LoadedModelMesh>, String> {
    let node_ix = crate::engine3d::config_3d::model_asset::gltf_primary_mesh_node_index(file)
        .ok_or_else(|| "el archivo glTF no contiene mallas".to_string())?;
    let scene = file
        .doc
        .default_scene()
        .or_else(|| file.doc.scenes().next())
        .ok_or_else(|| "glTF sin escena".to_string())?;
    let scene_parents = crate::engine3d::config_3d::model_asset::build_gltf_node_parents(&scene);
    let world = crate::engine3d::config_3d::model_asset::world_matrix_for_gltf_node_index(
        &file.doc,
        &scene_parents,
        node_ix,
    );
    let node = file
        .doc
        .nodes()
        .nth(node_ix)
        .ok_or_else(|| "nodo glTF inválido".to_string())?;
    let mesh = node.mesh().ok_or_else(|| "nodo sin mesh".to_string())?;

    let mut vertices: Vec<Vertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut rgba = white_pixel().0;
    let mut tex_w = 1u32;
    let mut tex_h = 1u32;

    let mut albedo_cache: HashMap<usize, Arc<MaterialTextureCpu>> = HashMap::new();
    let mut pbr_cache = MaterialPbrCache::default();
    for primitive in mesh.primitives() {
        let prim = read_gltf_primitive(
            &primitive,
            world,
            &file.buffers,
            &file.material_textures,
            &file.material_smallest_albedos,
            &mut albedo_cache,
            &mut pbr_cache,
            Some(file),
        )?;
        let base = vertices.len() as u32;
        vertices.extend(prim.vertices);
        indices.extend(prim.indices.iter().map(|i| i + base));
        if tex_w <= 1 && prim.texture.width > 1 {
            // Vista previa: la textura real del material a resolución completa
            // para que el modelo suelto respete el tier global.
            let texture = cached_base_color_texture(file, prim.material_index)
                .or_else(|| full_res_gltf_material_texture(file, prim.material_index))
                .unwrap_or_else(|| Arc::clone(&prim.texture));
            rgba = texture.effective_rgba().to_vec();
            tex_w = texture.width;
            tex_h = texture.height;
        }
    }

    if vertices.is_empty() {
        return Err("el archivo glTF no contiene geometría".into());
    }

    let (min, max) = vertex_bounds(&vertices);
    let sample: Vec<glam::Vec3> = vertices
        .iter()
        .map(|v| glam::Vec3::from_array(v.position))
        .collect();
    let upright = upright_quat_from_vertices_bounds(min, max, &sample);
    apply_quat_to_vertices(&mut vertices, upright);
    // Jugador FP: pies en Y=0 (cápsula de colisión).
    normalize_vertices_height_feet_pivot(&mut vertices, normalize_to_extent);
    recenter_vertices_to_local_feet(&mut vertices);
    let meta_fwd = forward_xz_from_node_world(world);
    let est_fwd = estimate_mesh_forward_xz(&vertices);
    let forward_xz = resolve_mesh_forward_xz(meta_fwd, est_fwd);

    let local_bounds = vertex_local_bounds(&vertices);

    Ok(vec![LoadedModelMesh {
        mesh: upload(gpu, &vertices, &indices, "gltf-preview", None),
        rgba,
        width: tex_w,
        height: tex_h,
        forward_xz,
        local_bounds,
    }])
}

fn load_gltf(
    gpu: &crate::engine3d::vulkan::SharedGpu,
    path: &Path,
    normalize_to_extent: Option<f32>,
) -> Result<Vec<LoadedModelMesh>, String> {
    use glam::Mat4;

    let file = model_asset::import_gltf(path)?;
    let doc = &file.doc;
    let buffers = &file.buffers;
    let material_albedos = &file.material_smallest_albedos;
    let material_textures = &file.material_textures;

    let mut prims: Vec<GltfRawPrim> = Vec::new();
    let mut albedo_cache: HashMap<usize, Arc<MaterialTextureCpu>> = HashMap::new();
    let mut pbr_cache = MaterialPbrCache::default();

    // Preferir la escena por defecto; si no hay escenas (raro), caer a iterar
    // meshes con matriz identidad para no romper archivos antiguos.
    if let Some(scene) = doc.default_scene().or_else(|| doc.scenes().next()) {
        for root in scene.nodes() {
            walk_gltf_node(
                root,
                Mat4::IDENTITY,
                buffers,
                material_textures,
                material_albedos,
                &mut albedo_cache,
                &mut pbr_cache,
                Some(file.as_ref()),
                &mut prims,
            )?;
        }
    } else {
        for mesh in doc.meshes() {
            for primitive in mesh.primitives() {
                prims.push(read_gltf_primitive(
                    &primitive,
                    Mat4::IDENTITY,
                    buffers,
                    material_textures,
                    material_albedos,
                    &mut albedo_cache,
                    &mut pbr_cache,
                    Some(file.as_ref()),
                )?);
            }
        }
    }

    if prims.is_empty() {
        return Err("el archivo glTF no contiene mallas".into());
    }

    if let Some(extent) = normalize_to_extent {
        // Un solo factor y pivote para todo el modelo: normalizar cada primitiva
        // por separado deformaba personajes con varias mallas/skins.
        normalize_prims_centered_height(&mut prims, extent);
    }

    let mut meshes = Vec::with_capacity(prims.len());
    let mut texture_cache: HashMap<u32, Arc<MaterialTextureCpu>> = HashMap::new();
    for p in prims {
        let texture = texture_cache.entry(p.material_index).or_insert_with(|| {
            cached_base_color_texture(file.as_ref(), p.material_index)
                .or_else(|| full_res_gltf_material_texture(file.as_ref(), p.material_index))
                .unwrap_or_else(|| Arc::clone(&p.texture))
        });
        let forward_xz = estimate_mesh_forward_xz(&p.vertices);
        let local_bounds = vertex_local_bounds(&p.vertices);
        meshes.push(LoadedModelMesh {
            mesh: upload(gpu, &p.vertices, &p.indices, "gltf-mesh", None),
            rgba: texture.effective_rgba().to_vec(),
            width: texture.width,
            height: texture.height,
            forward_xz,
            local_bounds,
        });
    }
    Ok(meshes)
}

/// Materiales PBR del material glTF, igual que `read_gltf_primitive`.
fn gltf_material_pbr(file: &GltfFile, material_index: u32) -> (f32, f32, f32, [f32; 4], [f32; 3]) {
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

/// Partes estáticas (editor/play) desde el bind pose skinned del `ModelAsset`.
///
/// Reproduce la paleta del render skinned (`N · global · geometry_to_bone · N⁻¹`)
/// para que la malla estática quede en el mismo sitio que la animada.
fn cpu_parts_from_skinned_asset(
    file: &GltfFile,
    asset: &model_asset::ModelAsset,
    pbr_cache: &mut MaterialPbrCache,
) -> Vec<CpuModelMeshPart> {
    use glam::{Mat3, Mat4, Vec3};

    let inv_norm = asset.mesh_normalize.inverse();
    let mut albedo_cache: HashMap<usize, Arc<MaterialTextureCpu>> = HashMap::new();
    let mut out = Vec::with_capacity(asset.parts.len());
    // Los mapas PBR (imágenes 2K/4K) se decodifican en paralelo antes del
    // recorrido serial de piezas; cada material los pide una sola vez.
    let mut material_indices: Vec<u32> =
        asset.parts.iter().map(|part| part.material_index).collect();
    material_indices.sort_unstable();
    material_indices.dedup();
    pbr_cache.preload(file, &material_indices);
    log::debug!(
        "[GLTF] Convirtiendo partes skinned a CPU: {} partes",
        asset.parts.len()
    );
    for (part_i, part) in asset.parts.iter().enumerate() {
        if part.mesh.vertices.is_empty() {
            continue;
        }
        // Piezas cuya IBM no está poblada para sus joints (props rígidos anclados a
        // nodos sin skin) colapsarían al origen: se descartan para que el llamador
        // conserve el recorrido de nodos original.
        let palette_usable = part.mesh.vertices.iter().all(|v| {
            (0..4).all(|slot| {
                v.weights[slot] <= 1e-8
                    || part
                        .inverse_bind
                        .get(v.joints[slot] as usize)
                        .is_some_and(model_asset::gltf_ibm_is_populated)
            })
        });
        if !palette_usable {
            continue;
        }
        let globals =
            model_asset::gltf_skinned_part_globals_for_palette(asset, part, &asset.bind_local);
        let joint_count = asset.joint_names.len().max(globals.len());
        let mut palette: Vec<Mat4> = vec![Mat4::IDENTITY; joint_count];
        for (ji, global) in globals.iter().enumerate() {
            let g2b = Mat4::from_cols_array_2d(&part.inverse_bind[ji]);
            palette[ji] = asset.mesh_normalize * *global * g2b * inv_norm;
        }

        let mut vertices = Vec::with_capacity(part.mesh.vertices.len());
        for v in &part.mesh.vertices {
            let position = model_asset::skinned_vertex_position(&palette, v);
            let mut normal = Vec3::ZERO;
            for slot in 0..4 {
                let weight = v.weights[slot];
                if weight <= 1e-8 {
                    continue;
                }
                let Some(matrix) = palette.get(v.joints[slot] as usize) else {
                    continue;
                };
                normal += Mat3::from_mat4(*matrix) * Vec3::from_array(v.normal) * weight;
            }
            let normal = normal.normalize_or_zero();
            let mut tangent = Vec3::ZERO;
            for slot in 0..4 {
                let weight = v.weights[slot];
                if weight <= 1e-8 {
                    continue;
                }
                let Some(matrix) = palette.get(v.joints[slot] as usize) else {
                    continue;
                };
                tangent += Mat3::from_mat4(*matrix)
                    * Vec3::from_array([v.tangent[0], v.tangent[1], v.tangent[2]])
                    * weight;
            }
            let tangent = tangent.normalize_or_zero();
            let tangent = if tangent.length_squared() > 1e-8 {
                [tangent.x, tangent.y, tangent.z, v.tangent[3]]
            } else {
                v.tangent
            };
            vertices.push(Vertex {
                position: position.to_array(),
                normal: if normal.length_squared() > 1e-8 {
                    normal.to_array()
                } else {
                    v.normal
                },
                uv: v.uv,
                tangent,
            });
        }

        let material_index = part.material_index;
        let (roughness, metallic, ior, base_color_factor, emissive_factor) =
            gltf_material_pbr(file, material_index);
        let texture = resolve_gltf_primitive_texture(
            material_index as usize,
            &file.material_textures,
            &file.material_smallest_albedos,
            &mut albedo_cache,
        );
        let maps = pbr_cache.maps_for(file, material_index);
        out.push(CpuModelMeshPart {
            forward_xz: estimate_mesh_forward_xz(&vertices),
            local_bounds: vertex_local_bounds(&vertices),
            vertices,
            indices: part.mesh.indices.clone(),
            lods: [None, None],
            material_index,
            texture,
            metallic_roughness_texture: maps.metallic_roughness,
            occlusion_texture: maps.occlusion,
            emissive_texture: maps.emissive,
            normal_texture: maps.normal,
            roughness,
            metallic,
            ior,
            base_color_factor,
            emissive_factor,
            normal_scale: maps.normal_scale,
            alpha_mode: part.alpha_mode,
            alpha_cutoff: part.alpha_cutoff,
        });
        log::debug!(
            "[GLTF] Parte skinned {part_i} lista (material {material_index}, verts={})",
            out.last().map(|p| p.vertices.len()).unwrap_or(0)
        );
    }
    log::debug!(
        "[GLTF] Conversión skinned->CPU completada: {} partes",
        out.len()
    );
    out
}

pub fn load_gltf_cpu_from_file(
    file: &GltfFile,
    normalize_to_extent: Option<f32>,
) -> Result<Vec<CpuModelMeshPart>, String> {
    // GLB con skinning: el bind pose es la única colocación válida de las piezas.
    // Los nodos de malla pueden colgar fuera del esqueleto y no llevar la transform
    // que las sitúa (p. ej. export FBX→glTF de Sketchfab: pelo en el origen, arma
    // desplazada), así que se evalúa con la misma paleta que dibuja el skinning.
    let asset = if model_asset::gltf_needs_model_asset(file) {
        model_asset::load_model_asset_from_gltf(file, normalize_to_extent)
    } else {
        None
    };
    let mut pbr_cache = MaterialPbrCache::default();
    gltf_cpu_parts(file, asset.as_deref(), normalize_to_extent, &mut pbr_cache)
}

/// Primitivas de malla alcanzables desde la escena (mismo criterio que `walk_gltf_node`).
fn scene_mesh_primitive_count(doc: &gltf::Document) -> usize {
    fn walk(node: gltf::Node, out: &mut usize) {
        if let Some(mesh) = node.mesh() {
            *out += mesh.primitives().count();
        }
        for child in node.children() {
            walk(child, out);
        }
    }
    let mut count = 0usize;
    if let Some(scene) = doc.default_scene().or_else(|| doc.scenes().next()) {
        for root in scene.nodes() {
            walk(root, &mut count);
        }
    } else {
        for mesh in doc.meshes() {
            count += mesh.primitives().count();
        }
    }
    count
}

fn gltf_cpu_parts(
    file: &GltfFile,
    asset: Option<&model_asset::ModelAsset>,
    normalize_to_extent: Option<f32>,
    pbr_cache: &mut MaterialPbrCache,
) -> Result<Vec<CpuModelMeshPart>, String> {
    use glam::Mat4;

    if let Some(asset) = asset {
        // Solo se sustituye la colocación estática si el `ModelAsset` cubre todas las
        // primitivas de la escena. Si descartó mallas rígidas (kits de armas sin skin)
        // el recorrido de nodos es la única fuente completa.
        let parts = cpu_parts_from_skinned_asset(file, asset, pbr_cache);
        if !parts.is_empty() && parts.len() >= scene_mesh_primitive_count(&file.doc) {
            return Ok(parts);
        }
    }

    let doc = &file.doc;
    let buffers = &file.buffers;
    let material_albedos = &file.material_smallest_albedos;
    let material_textures = &file.material_textures;

    let mut prims: Vec<GltfRawPrim> = Vec::new();
    let mut albedo_cache: HashMap<usize, Arc<MaterialTextureCpu>> = HashMap::new();

    if let Some(scene) = doc.default_scene().or_else(|| doc.scenes().next()) {
        for root in scene.nodes() {
            walk_gltf_node(
                root,
                Mat4::IDENTITY,
                buffers,
                material_textures,
                material_albedos,
                &mut albedo_cache,
                pbr_cache,
                Some(file),
                &mut prims,
            )?;
        }
    } else {
        for mesh in doc.meshes() {
            for primitive in mesh.primitives() {
                prims.push(read_gltf_primitive(
                    &primitive,
                    Mat4::IDENTITY,
                    buffers,
                    material_textures,
                    material_albedos,
                    &mut albedo_cache,
                    pbr_cache,
                    Some(file),
                )?);
            }
        }
    }

    if prims.is_empty() {
        return Err("el archivo glTF no contiene mallas".into());
    }

    if let Some(extent) = normalize_to_extent {
        // Un solo factor y pivote para todo el modelo: normalizar cada parte por
        // separado (altura 1.7 y recentrado propios) deforma personajes con
        // varias mallas/skins — el skinning las coloca con escalas distintas.
        normalize_prims_height_feet_pivot(&mut prims, extent);
    }

    Ok(prims
        .into_iter()
        .map(|p| CpuModelMeshPart {
            forward_xz: estimate_mesh_forward_xz(&p.vertices),
            local_bounds: vertex_local_bounds(&p.vertices),
            vertices: p.vertices,
            indices: p.indices,
            lods: [None, None],
            material_index: p.material_index,
            texture: p.texture,
            metallic_roughness_texture: p.metallic_roughness_texture,
            occlusion_texture: p.occlusion_texture,
            emissive_texture: p.emissive_texture,
            normal_texture: p.normal_texture,
            roughness: p.roughness,
            metallic: p.metallic,
            ior: p.ior,
            base_color_factor: p.base_color_factor,
            emissive_factor: p.emissive_factor,
            normal_scale: p.normal_scale,
            alpha_mode: p.alpha_mode,
            alpha_cutoff: p.alpha_cutoff,
        })
        .collect())
}

fn vertex_bounds(vertices: &[Vertex]) -> ([f32; 3], [f32; 3]) {
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for v in vertices {
        for i in 0..3 {
            min[i] = min[i].min(v.position[i]);
            max[i] = max[i].max(v.position[i]);
        }
    }
    (min, max)
}

fn apply_quat_to_vertices(vertices: &mut [Vertex], q: glam::Quat) {
    use glam::{Mat3, Vec3};
    let m = Mat3::from_quat(q);
    for v in vertices.iter_mut() {
        let p = Vec3::from_array(v.position);
        let n = Vec3::from_array(v.normal);
        let t = Vec3::from_array([v.tangent[0], v.tangent[1], v.tangent[2]]);
        v.position = (m * p).to_array();
        let nn = (m * n).normalize_or_zero();
        if nn.length_squared() > 1e-8 {
            v.normal = nn.to_array();
        }
        let tn = (m * t).normalize_or_zero();
        if tn.length_squared() > 1e-8 {
            v.tangent = [tn.x, tn.y, tn.z, v.tangent[3]];
        }
    }
}

/// Factor y desplazamiento para normalizar un grupo de mallas por altura Y,
/// con los pies en Y=0 y el centro X/Z en el origen.
fn uniform_height_feet_pivot(min: [f32; 3], max: [f32; 3], target_height: f32) -> (f32, [f32; 3]) {
    let height = (max[1] - min[1]).max(1e-5);
    let scale = (target_height / height).clamp(0.001, 50.0);
    let offset = [-(min[0] + max[0]) * 0.5, -min[1], -(min[2] + max[2]) * 0.5];
    (scale, offset)
}

/// Factor y desplazamiento centrando los tres ejes (mismo pivot que el cubo placeholder).
fn uniform_height_centered(min: [f32; 3], max: [f32; 3], target_height: f32) -> (f32, [f32; 3]) {
    let height = (max[1] - min[1]).max(1e-5);
    let scale = (target_height / height).clamp(0.001, 50.0);
    let offset = [
        -(min[0] + max[0]) * 0.5,
        -(min[1] + max[1]) * 0.5,
        -(min[2] + max[2]) * 0.5,
    ];
    (scale, offset)
}

/// Bounds del conjunto de mallas como si fuera un solo modelo.
fn prims_group_bounds(prims: &[GltfRawPrim]) -> Option<([f32; 3], [f32; 3])> {
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    let mut any = false;
    for part in prims {
        if part.vertices.is_empty() {
            continue;
        }
        let (part_min, part_max) = vertex_bounds(&part.vertices);
        for i in 0..3 {
            min[i] = min[i].min(part_min[i]);
            max[i] = max[i].max(part_max[i]);
        }
        any = true;
    }
    any.then_some((min, max))
}

fn apply_uniform_transform(vertices: &mut [Vertex], scale: f32, offset: [f32; 3]) {
    let offset = glam::Vec3::from_array(offset);
    for v in vertices.iter_mut() {
        let p = glam::Vec3::from_array(v.position) + offset;
        v.position = (p * scale).to_array();
    }
}

/// Normaliza todas las mallas con el MISMO factor y pivote (altura global, pies
/// en Y=0, centro X/Z global). Necesario para personajes con varias mallas/skins:
/// escalar cada parte a 1.7 m por su cuenta las deja desproporcionadas entre sí.
fn normalize_prims_height_feet_pivot(prims: &mut [GltfRawPrim], target_height: f32) {
    let Some((min, max)) = prims_group_bounds(prims) else {
        return;
    };
    let (scale, offset) = uniform_height_feet_pivot(min, max, target_height);
    for part in prims.iter_mut() {
        apply_uniform_transform(&mut part.vertices, scale, offset);
    }
}

/// Igual que [`normalize_prims_height_feet_pivot`] pero centrada en los tres ejes.
fn normalize_prims_centered_height(prims: &mut [GltfRawPrim], target_height: f32) {
    let Some((min, max)) = prims_group_bounds(prims) else {
        return;
    };
    let (scale, offset) = uniform_height_centered(min, max, target_height);
    for part in prims.iter_mut() {
        apply_uniform_transform(&mut part.vertices, scale, offset);
    }
}

/// Escala por altura Y y deja los pies en Y=0; centra solo en X/Z (colocación en suelo).
pub fn normalize_vertices_height_feet_pivot(vertices: &mut [Vertex], target_height: f32) {
    if vertices.is_empty() {
        return;
    }
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for v in vertices.iter() {
        for i in 0..3 {
            min[i] = min[i].min(v.position[i]);
            max[i] = max[i].max(v.position[i]);
        }
    }
    let height = (max[1] - min[1]).max(1e-5);
    let scale = (target_height / height).clamp(0.001, 50.0);
    let cx = (min[0] + max[0]) * 0.5;
    let min_y = min[1];
    let cz = (min[2] + max[2]) * 0.5;
    for v in vertices.iter_mut() {
        v.position[0] = (v.position[0] - cx) * scale;
        v.position[1] = (v.position[1] - min_y) * scale;
        v.position[2] = (v.position[2] - cz) * scale;
    }
}

/// Centra la malla en el origen y escala a `target_height` en Y (mismo pivot que el cubo placeholder).
/// Asegura pies en Y=0 y centro XZ en origen (pivote = `Transform.position`).
pub fn recenter_vertices_to_local_feet(vertices: &mut [Vertex]) {
    if vertices.is_empty() {
        return;
    }
    let (min, max) = vertex_local_bounds(vertices);
    let shift = glam::Vec3::new((min[0] + max[0]) * 0.5, min[1], (min[2] + max[2]) * 0.5);
    if shift.length_squared() < 1e-8 {
        return;
    }
    for v in vertices.iter_mut() {
        let p = glam::Vec3::from_array(v.position) - shift;
        v.position = p.to_array();
    }
}

/// Extensión del plano en X/Z en espacio local (antes de `Transform.scale`).
pub const GROUND_PLANE_MESH_EXTENT: f32 = 40.0;

/// Baldosas de 8px en la textura checker 128×128 → 16 cuadros por unidad UV.
pub const GROUND_CHECKER_TILES_PER_UV: f32 = 16.0;

/// UV del suelo para que cada baldosín del checker mida `cell_size` metros en mundo
/// (tras `sync_ground_plane_to_world_bounds`: escala = límites / `GROUND_PLANE_MESH_EXTENT`).
pub fn create_ground_plane(
    gpu: &crate::engine3d::vulkan::SharedGpu,
    world_width: f32,
    world_depth: f32,
    cell_size: f32,
) -> Mesh {
    const SEGMENTS: u32 = 20;
    const SIZE: f32 = GROUND_PLANE_MESH_EXTENT;

    let half = SIZE / 2.0;
    let step = SIZE / SEGMENTS as f32;
    let cell = cell_size.max(0.05);
    let tiles = GROUND_CHECKER_TILES_PER_UV;

    let mut vertices: Vec<Vertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();

    for z in 0..=SEGMENTS {
        for x in 0..=SEGMENTS {
            let px = -half + x as f32 * step;
            let pz = -half + z as f32 * step;
            let u = (px + half) / SIZE * world_width / cell / tiles;
            let v = (pz + half) / SIZE * world_depth / cell / tiles;
            vertices.push(Vertex {
                position: [px, 0.0, pz],
                normal: [0.0, 1.0, 0.0],
                uv: [u, v],
                tangent: [1.0, 0.0, 0.0, 1.0],
            });
        }
    }

    let stride = SEGMENTS + 1;
    let mut rt_indices: Vec<u32> = Vec::new();
    for z in 0..SEGMENTS {
        for x in 0..SEGMENTS {
            let tl = z * stride + x;
            let tr = tl + 1;
            let bl = tl + stride;
            let br = bl + 1;
            indices.extend_from_slice(&[tl, bl, tr, tr, bl, br]);
            // Cara opuesta: visible desde arriba (FPS) y desde abajo sin depender del cull global.
            indices.extend_from_slice(&[tl, tr, bl, tr, br, bl]);
            // RT: solo cara superior (normal +Y) para evitar hits duplicados.
            rt_indices.extend_from_slice(&[tl, bl, tr, tr, bl, br]);
        }
    }

    upload(gpu, &vertices, &indices, "ground-plane", Some(&rt_indices))
}

#[cfg(test)]
pub mod uniform_normalize_tests {
    use super::*;

    #[test]
    fn group_normalization_shares_factor_between_parts() {
        // Personaje con dos mallas de alturas distintas: el cuerpo mide 3.4 y el
        // arma 1.7. Antes cada parte se normalizaba a 1.7 por separado; ahora el
        // grupo comparte factor y pivote, así que las proporciones se mantienen.
        let (scale, offset) = uniform_height_feet_pivot([0.0, 0.0, 0.0], [4.0, 3.4, 2.0], 1.7);
        assert!((scale - 0.5).abs() < 1e-6, "scale = {scale}");
        assert!((offset[0] + 2.0).abs() < 1e-6, "centro X");
        assert!((offset[2] + 1.0).abs() < 1e-6, "centro Z");
        assert!(offset[1].abs() < 1e-6, "pies en Y=0");

        // El techo acaba en la altura objetivo y la mitad del cuerpo en 0.85.
        let top = (3.4 + offset[1]) * scale;
        let mid = (1.7 + offset[1]) * scale;
        assert!((top - 1.7).abs() < 1e-6);
        assert!((mid - 0.85).abs() < 1e-6);
    }

    #[test]
    fn pbr_data_maps_keep_source_bytes_and_normal_scale_is_read() {
        // Los mapas de datos (MR/AO/normales) ya no se reescriben a sRGB al
        // importar: los bytes de la fuente pasan intactos a la cadena de mips.
        // Y `normalTexture.scale` del glTF llega a `MaterialPbrMaps`.
        let source = [64u8, 128, 192, 255];
        let img = image::RgbaImage::from_pixel(4, 4, image::Rgba(source));
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("codificar PNG de prueba");
        let json = format!(
            r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":{len}}}] ,"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":{len}}}],"images":[{{"bufferView":0,"mimeType":"image/png"}}],"textures":[{{"source":0}},{{"source":0}},{{"source":0}}],"materials":[{{"pbrMetallicRoughness":{{"metallicRoughnessTexture":{{"index":0}}}},"occlusionTexture":{{"index":0}},"emissiveTexture":{{"index":1}},"emissiveFactor":[1,1,1],"normalTexture":{{"index":2,"scale":2.5}}}}]}}"#,
            len = png.len()
        );
        let doc = gltf::Gltf::from_slice(json.as_bytes())
            .expect("glTF mínimo")
            .document;
        let file = model_asset::GltfFile {
            path: "prueba.gltf".to_string(),
            doc,
            buffers: vec![gltf::buffer::Data(png)],
            material_smallest_albedos: HashMap::new(),
            material_textures: HashMap::new(),
        };
        let mut cache: HashMap<usize, Arc<MaterialTextureCpu>> = HashMap::new();
        let maps = gltf_material_pbr_maps(&file, 0, &mut cache);
        assert_eq!(maps.normal_scale, 2.5, "normalTexture.scale del material");
        for (label, tex) in [
            ("MR", maps.metallic_roughness.as_ref()),
            ("AO", maps.occlusion.as_ref()),
            ("emisivo", maps.emissive.as_ref()),
            ("normal", maps.normal.as_ref()),
        ] {
            let tex = tex.unwrap_or_else(|| panic!("falta el mapa {label}"));
            let mip0 = tex.effective_rgba();
            assert!(
                mip0.as_chunks::<4>().0.iter().all(|px| px == &source),
                "{label} debe conservar los bytes de la fuente: {mip0:?}"
            );
        }
        // Sin normal map el factor vale 1.0 (MaterialPbrMaps::default).
        assert_eq!(MaterialPbrMaps::default().normal_scale, 1.0);
    }

    #[test]
    fn skinned_editor_parts_stay_upright_under_rotated_scene_root() {
        // GLB de Sketchfab: raíz de escena con rotación −90°X y mallas skinned
        // colgando de ella. Sus piezas estáticas del editor deben quedar en el
        // espacio de la malla (verticales), no tumbadas por el mundo acumulado.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../dev/3D Models/GLB/Characters/swat_operator_4k_followers_special_remaster.glb",
        );
        if !path.is_file() {
            return;
        }
        let (parts, _anim, _play) =
            preload_model_cpu_bundle(&path, ModelPreloadOptions::library(None))
                .expect("precarga swat");
        assert!(!parts.is_empty(), "swat sin piezas del editor");
        let mut min = [f32::MAX; 3];
        let mut max = [f32::MIN; 3];
        for part in &parts {
            for i in 0..3 {
                min[i] = min[i].min(part.local_bounds.0[i]);
                max[i] = max[i].max(part.local_bounds.1[i]);
            }
        }
        let span = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
        assert!(
            span[1] > span[2],
            "el cuerpo debe quedar vertical (Y dominante): span={span:?} min={min:?} max={max:?}"
        );
    }

    #[test]
    fn centered_normalization_centers_all_axes() {
        let (scale, offset) = uniform_height_centered([0.0, 0.0, 0.0], [2.0, 2.0, 2.0], 1.7);
        let center = [1.0f32, 1.0, 1.0];
        for (value, shift) in center.iter().zip(offset.iter()) {
            assert!(((value + shift) * scale).abs() < 1e-6);
        }
    }
}
