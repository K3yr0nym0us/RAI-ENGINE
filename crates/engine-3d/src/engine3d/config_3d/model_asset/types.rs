//! Modelo de datos del asset: clips, mallas skinned, materiales y `ModelAsset`.

use super::*;

pub const MAX_JOINTS: usize = 512;

/// glTF `alphaMode` de un material: 0 = OPAQUE, 1 = MASK, 2 = BLEND.
/// Espejo de `mesh::ALPHA_MODE_*`; viaja a `InstanceData::alpha_params`.
pub const ALPHA_MODE_OPAQUE: u8 = 0;
pub const ALPHA_MODE_MASK: u8 = 1;
pub const ALPHA_MODE_BLEND: u8 = 2;
/// `alphaCutoff` glTF por defecto para MASK.
pub const ALPHA_CUTOFF_DEFAULT: f32 = 0.5;

/// Extrae `(alpha_mode, alpha_cutoff)` glTF de un material.
/// Sin esto el runtime ignoraba el modo: todo material iba al pase opaco y el
/// shader descartaba los texels con alfa < 0.98, borrando el pelo de tarjetas
/// MASK/BLEND en la entidad colocada (el ghost no descarta y se veía completo).
pub fn gltf_material_alpha(material: gltf::Material<'_>) -> (u8, f32) {
    match material.alpha_mode() {
        gltf::material::AlphaMode::Mask => (
            ALPHA_MODE_MASK,
            material.alpha_cutoff().unwrap_or(ALPHA_CUTOFF_DEFAULT),
        ),
        gltf::material::AlphaMode::Blend => (ALPHA_MODE_BLEND, ALPHA_CUTOFF_DEFAULT),
        gltf::material::AlphaMode::Opaque => (ALPHA_MODE_OPAQUE, ALPHA_CUTOFF_DEFAULT),
    }
}

#[derive(Clone, Debug)]
pub struct ModelClipInfo {
    pub name: String,
    pub duration_s: f32,
    pub fps: f32,
}

#[derive(Clone, Debug)]
pub enum AnimProperty {
    Translation,
    Rotation,
    Scale,
}

#[derive(Clone, Debug)]
pub struct AnimKeyframe {
    pub time: f32,
    pub translation: Option<[f32; 3]>,
    pub rotation: Option<[f32; 4]>, // xyzw
    pub scale: Option<[f32; 3]>,
}

#[derive(Clone, Debug)]
pub struct AnimChannel {
    pub joint_index: usize,
    pub property: AnimProperty,
    pub keyframes: Vec<AnimKeyframe>,
}

#[derive(Clone, Debug)]
pub struct AnimationClip {
    /// Stable clip id (`anim_...`); renaming keeps it.
    pub id: String,
    /// Display-only clip name.
    pub name: String,
    pub duration_s: f32,
    pub fps: f32,
    pub channels: Vec<AnimChannel>,
}

#[derive(Clone, Debug)]
pub struct SkinnedMeshData {
    pub vertices: Vec<SkinnedVertex>,
    pub indices: Vec<u32>,
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Una pieza de malla skinned (glTF suele traer varias: cuerpo, ropa, accesorios).
#[derive(Clone, Debug)]
pub struct SkinnedMeshPart {
    /// Nombre del nodo glTF (p. ej. Body, Hair) para filtrar forward del jugador.
    pub name: String,
    /// Índice de material glTF para textura por pieza.
    pub material_index: u32,
    pub mesh: SkinnedMeshData,
    /// Mundo del nodo de malla en bind (referencia / IBM fallback).
    pub mesh_bind_world: Mat4,
    /// `geometry_to_bone` por hueso para esta pieza (identidad si el hueso no influye aquí).
    pub inverse_bind: Vec<[[f32; 4]; 4]>,
    pub base_color_factor: [f32; 4],
    pub emissive_factor: [f32; 3],
    /// glTF `normalTexture.scale` (1.0 por defecto/FBX); viaja en
    /// `emissive_factor.w` del instance skinned.
    pub normal_scale: f32,
    /// glTF `alphaMode`/`alphaCutoff` del material (ver `gltf_material_alpha`);
    /// viajan en `alpha_params` del instance skinned.
    pub alpha_mode: u8,
    pub alpha_cutoff: f32,
}

static NEXT_MODEL_ASSET_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Unique runtime identity for a `ModelAsset` instance (retarget plan cache key).
pub(crate) fn next_model_asset_id() -> u64 {
    NEXT_MODEL_ASSET_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

#[derive(Clone, Debug)]
pub struct ModelAsset {
    /// Unique runtime identity (not persisted; copied on clone so clones of
    /// the same asset share cached retarget plans).
    pub instance_id: u64,
    #[allow(dead_code)]
    pub path: String,
    pub joint_parents: Vec<Option<usize>>,
    #[allow(dead_code)]
    pub inverse_bind: Vec<[[f32; 4]; 4]>,
    /// Pose local de bind por joint (base antes de mezclar clips).
    pub bind_local: Vec<Mat4>,
    /// Mundo del padre de escena fuera del skin (p. ej. Armature).
    pub joint_prefix_world: Vec<Mat4>,
    pub joint_names: Vec<String>,
    pub parts: Vec<SkinnedMeshPart>,
    pub clips: Vec<AnimationClip>,
    /// Centrado/escala aplicados a la malla skinned (misma convención que `mesh_3d`).
    pub mesh_normalize: Mat4,
    /// Forward estimado en XZ (metadata de nodo + geometría).
    pub facing_forward_xz: glam::Vec2,
    /// Índice de nodo de escena por joint (`skin.joints`).
    pub joint_gltf_nodes: Vec<usize>,
    /// glTF: padre en la escena y local de bind (cadena hasta raíz).
    pub gltf_scene_parents: HashMap<usize, usize>,
    pub gltf_bind_node_local: HashMap<usize, Mat4>,
    /// Bind pose en IBM (nodos con TRS≈id); globals = inverse(IBM), no jerarquía de nodos.
    pub bind_pose_from_ibm: bool,
}

/// Textura CPU compartida por material: RGBA + mips, o bloques BC7 tal cual.
#[derive(Clone)]
pub struct MaterialTextureCpu {
    /// Solo se usa cuando `layer_mips` es `None`. Con mips precalculados, leer `effective_rgba()`.
    pub rgba: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
    pub layer_mips: Option<Arc<Vec<Vec<u8>>>>,
    /// Cadena BC7 sin decodificar (`.raiasset` horneado). El array de modelos ya
    /// es BC7, así que se sube tal cual y se evita materializar RGBA + recomprimir.
    /// Los importadores en caliente (glTF/FBX) dejan `None`.
    pub encoded_chain: Option<Arc<crate::engine3d::texture::EncodedMipChain>>,
}

impl MaterialTextureCpu {
    /// Layer base listo para GPU / preview. Evita duplicar el buffer 4K cuando hay mips.
    pub fn effective_rgba(&self) -> &[u8] {
        self.layer_mips
            .as_ref()
            .and_then(|mips| mips.first())
            .map(Vec::as_slice)
            .unwrap_or(&self.rgba)
    }

    /// Cadena lista para el array GPU: los bloques si vienen del asset, si no los
    /// mips RGBA. `None` cuando la textura es una imagen suelta sin mips.
    pub fn chain_source(&self) -> Option<crate::engine3d::texture::TextureChainSource<'_>> {
        use crate::engine3d::texture::TextureChainSource;
        if let Some(chain) = self.encoded_chain.as_deref() {
            return Some(TextureChainSource::Encoded(chain));
        }
        self.layer_mips
            .as_deref()
            .map(|mips| TextureChainSource::Rgba(mips.as_slice()))
    }
}

/// glTF/GLB ya parseado (evita repetir `gltf::import` en la misma carga).
pub struct GltfFile {
    pub path: String,
    pub doc: gltf::Document,
    pub buffers: Vec<gltf::buffer::Data>,
    /// Variante embebida más pequeña por índice de material.
    pub material_smallest_albedos: HashMap<usize, gltf::image::Data>,
    /// RGBA + mips compartidos por `material_index` (precalculados en import).
    pub material_textures: HashMap<u32, Arc<MaterialTextureCpu>>,
}
