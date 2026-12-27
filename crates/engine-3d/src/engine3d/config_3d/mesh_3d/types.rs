use std::sync::Arc;

use crate::engine3d::config_3d::model_asset::MaterialTextureCpu;
use crate::engine3d::mesh::{Mesh, Vertex};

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
    /// Billboard of the whole model, carried by its first part.
    pub impostor: Option<Arc<crate::engine3d::config_3d::mesh_impostor::Impostor>>,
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

/// Precarga en hilo: un solo `gltf::import` para malla estática en editor.
pub type ModelPreloadCpuBundle = (
    Vec<CpuModelMeshPart>,
    Option<Arc<crate::engine3d::config_3d::model_asset::ModelAsset>>,
    Option<Vec<CpuModelMeshPart>>,
);

pub(super) struct GltfRawPrim {
    pub(super) vertices: Vec<Vertex>,
    pub(super) indices: Vec<u32>,
    pub(super) material_index: u32,
    pub(super) texture: Arc<MaterialTextureCpu>,
    pub(super) metallic_roughness_texture: Option<Arc<MaterialTextureCpu>>,
    pub(super) occlusion_texture: Option<Arc<MaterialTextureCpu>>,
    pub(super) emissive_texture: Option<Arc<MaterialTextureCpu>>,
    pub(super) normal_texture: Option<Arc<MaterialTextureCpu>>,
    pub(super) roughness: f32,
    pub(super) metallic: f32,
    pub(super) ior: f32,
    pub(super) base_color_factor: [f32; 4],
    pub(super) emissive_factor: [f32; 3],
    pub(super) normal_scale: f32,
    pub(super) alpha_mode: u8,
    pub(super) alpha_cutoff: f32,
}
