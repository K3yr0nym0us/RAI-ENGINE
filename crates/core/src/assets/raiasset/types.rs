use crate::assets::mesh::{SkinnedMeshVertex, StaticMeshVertex};
use crate::assets::rtex::RtexData;

pub const RAIA_MAGIC: &[u8; 4] = b"RAIA";
/// Sube al cambiar el bake (chunks LZ4 con entrada de directorio de 32 B; sobre
/// texturas BC7/BC5, LODs horneados, tangentes MikkTSpace y meshopt).
/// v13: mapas de datos (MR/AO/normales) ya no se reescriben a sRGB al importar
/// (el shader decodifica sRGB→lineal solo albedo/emisivo y reconstruye la
/// normal BC5 en lineal), y el chunk `Material` guarda `normal_scale`.
/// Los assets v12 quedan reusables solo si se rehornean: sin rebake conservarían
/// los bytes de datos inflados por la curva.
/// v15: las primitivas skinned del bake por recorrido de nodos quedan en el
/// espacio de la malla (sin el mundo acumulado), como manda la paleta glTF;
/// antes una raíz de escena girada (Sketchfab −90°X) las horneaba tumbadas.
/// Los assets v14 con ese layout conservan los vértices girados sin rebake.
/// v16: el jugador por defecto pasa de malla estática a skinned (su fuente es
/// ahora un GLB con esqueleto humanoide); sin clips propios, el esqueleto y
/// las piezas skinned viajan en el bake para recibir retargets.
/// v17: el parseo glTF acepta canales de rotación cuantizados (I8/I16/U8/U16
/// normalizados), antes descartados en silencio — los clips horneados con
/// v16 perdían sus rotaciones y solo conservaban la traslación de raíz.
pub const RAI_IMPORTER_VERSION: u16 = 17;

pub const ASSET_HEADER_SIZE: usize = 128;
pub const CHUNK_ENTRY_SIZE: usize = 32;
/// Tope estricto del tamaño descomprimido de un chunk `.raiasset`.
/// Los chunks LZ4 son mallas, esqueletos, clips y metadatos; las texturas
/// grandes van sin comprimir. 64 MiB cubre de sobra los assets reales (el chunk
/// comprimido más grande del repo ronda 0,5 MiB) y evita que un prefijo LZ4
/// corrupto reserve memoria arbitraria antes de descomprimir.
pub const MAX_DECOMPRESSED_CHUNK_BYTES: usize = 64 * 1024 * 1024;
/// Tope estricto del total descomprimido acumulado de todos los chunks LZ4 de un
/// `.raiasset`. Evita que muchos chunks individuales válidos (cada uno bajo el
/// tope por chunk) expandan a memoria excesiva en conjunto.
pub const MAX_DECOMPRESSED_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Bit set on the stored `chunk_type` of a vertex chunk that uses the compact
/// layout of [`crate::assets::vertex_codec`]. Chunks without it are the legacy
/// `f32` layout. Older readers reject the unknown type instead of misreading it.
pub(crate) const PACKED_VERTEX_FLAG: u32 = 0x100;

/// Prefijo `u32` LE con el tamaño sin comprimir que añade `compress_prepend_size`.
pub(super) const LZ4_SIZE_PREFIX_BYTES: usize = 4;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetState {
    Importing = 0,
    Ready = 1,
    Failed = 2,
    /// El tier activo ya está horneado y el modelo se puede usar, pero quedan
    /// tiers superiores horneándose en segundo plano. Mientras dure, el editor
    /// mantiene bloqueado el selector de resolución.
    BakingTiers = 3,
}

impl AssetState {
    /// El asset ya se puede servir, aunque queden tiers por hornear.
    pub fn is_usable(self) -> bool {
        matches!(self, Self::Ready | Self::BakingTiers)
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceExt {
    Glb = 0,
    Gltf = 1,
    /// Legado — `.raiasset` antiguos importados desde `.fbx`.
    Fbx = 2,
    /// Origen desconocido o no procedente de un modelo 3D (p. ej. imagen importada como textura).
    Unknown = 3,
}

bitflags::bitflags! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct AssetFlags: u32 {
        const HAS_PLAY_CHARACTER = 1;
        const HAS_SKINNED        = 2;
        const HAS_SHA256         = 4;
    }
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChunkType {
    Texture = 1,
    Material = 2,
    MeshPartMeta = 3,
    MeshEditorVert = 4,
    MeshEditorIdx = 5,
    MeshPlayVert = 6,
    MeshPlayIdx = 7,
    MeshSkinnedVert = 8,
    MeshSkinnedIdx = 9,
    Skeleton = 10,
    AnimClip = 11,
    // Variantes simplificadas precalculadas en el bake (solo mallas estáticas).
    MeshEditorLod1Vert = 12,
    MeshEditorLod1Idx = 13,
    MeshEditorLod2Vert = 14,
    MeshEditorLod2Idx = 15,
    MeshPlayLod1Vert = 16,
    MeshPlayLod1Idx = 17,
    MeshPlayLod2Vert = 18,
    MeshPlayLod2Idx = 19,
}

impl ChunkType {
    pub(crate) fn holds_vertices(self) -> bool {
        matches!(
            self,
            Self::MeshEditorVert
                | Self::MeshPlayVert
                | Self::MeshSkinnedVert
                | Self::MeshEditorLod1Vert
                | Self::MeshEditorLod2Vert
                | Self::MeshPlayLod1Vert
                | Self::MeshPlayLod2Vert
        )
    }

    /// Chunks `(vértices, índices)` de la variante LOD `level` (`1`/`2`) para
    /// `play` (variante de personaje) o para editor. `None` si el nivel no existe.
    pub fn lod_chunks(play: bool, level: usize) -> Option<(ChunkType, ChunkType)> {
        match (play, level) {
            (false, 1) => Some((ChunkType::MeshEditorLod1Vert, ChunkType::MeshEditorLod1Idx)),
            (false, 2) => Some((ChunkType::MeshEditorLod2Vert, ChunkType::MeshEditorLod2Idx)),
            (true, 1) => Some((ChunkType::MeshPlayLod1Vert, ChunkType::MeshPlayLod1Idx)),
            (true, 2) => Some((ChunkType::MeshPlayLod2Vert, ChunkType::MeshPlayLod2Idx)),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct AssetHeader {
    pub importer_version: u16,
    pub flags: AssetFlags,
    pub category: u8,
    pub source_ext: SourceExt,
    /// Lado del tier gráfico con el que se horneó el asset (`512`, `1024`,
    /// `2048`, `4096`). `0` = cadena completa (assets empaquetados o legados),
    /// que sirve a cualquier tier.
    pub bake_tier: u16,
    pub chunk_count: u16,
    pub material_count: u16,
    pub clip_count: u16,
    pub source_size: u64,
    pub source_mtime_secs: u64,
    pub source_sha256: [u8; 32],
}

#[derive(Clone, Debug)]
pub struct ChunkEntry {
    pub chunk_type: ChunkType,
    pub chunk_index: u32,
    /// El cuerpo va comprimido con LZ4 (`compress_prepend_size`).
    pub compressed: bool,
    /// Vertex chunk stored in the compact layout (see `PACKED_VERTEX_FLAG`).
    pub packed_vertices: bool,
    pub offset: u64,
    pub size: u64,
}

impl ChunkEntry {
    /// `chunk_type` as written in the directory.
    pub(crate) fn stored_type(&self) -> u32 {
        let flag = if self.packed_vertices {
            PACKED_VERTEX_FLAG
        } else {
            0
        };
        self.chunk_type as u32 | flag
    }
}

#[derive(Clone, Debug)]
pub struct MaterialDesc {
    pub material_index: u32,
    pub texture_chunk_index: u32,
    pub metallic_roughness_texture_chunk_index: u32,
    pub occlusion_texture_chunk_index: u32,
    pub emissive_texture_chunk_index: u32,
    pub normal_texture_chunk_index: u32,
    pub name: String,
    pub base_color_factor: [f32; 4],
    pub emissive_factor: [f32; 3],
    /// glTF `normalTexture.scale` (1.0 si el material no trae normal map o el
    /// asset es anterior a v13). Se persiste tras el nombre para que un chunk
    /// v12 siga leyéndose con el valor por defecto.
    pub normal_scale: f32,
    /// glTF `alphaMode`: 0 = OPAQUE, 1 = MASK, 2 = BLEND (0 si el chunk es
    /// anterior a v14). Sin esto el runtime descartaba en el pase opaco todo
    /// texel con alfa < 0.98 y las tarjetas de pelo (MASK/BLEND) desaparecían
    /// en la entidad colocada aunque el ghost las mostrara completas.
    pub alpha_mode: u8,
    /// glTF `alphaCutoff` para MASK (0.5 por defecto). Ignorado en OPAQUE/BLEND.
    pub alpha_cutoff: f32,
}

#[derive(Clone, Debug)]
pub struct BakeLod {
    pub vertices: Vec<StaticMeshVertex>,
    pub indices: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct BakeMeshPart {
    pub part_index: u16,
    pub material_index: u32,
    pub forward_xz: [f32; 2],
    pub local_bounds: ([f32; 3], [f32; 3]),
    pub vertices: Vec<StaticMeshVertex>,
    pub indices: Vec<u32>,
    /// LOD1 y LOD2 precalculados con meshopt. `None` si la parte no los merece
    /// o si el asset se horneó antes de existir esta función.
    pub lods: [Option<BakeLod>; 2],
}

#[derive(Clone, Debug)]
pub struct BakeSkinnedPart {
    pub part_index: u16,
    pub name: String,
    pub material_index: u32,
    pub vertices: Vec<SkinnedMeshVertex>,
    pub indices: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct ImportedAnimationClip {
    pub name: String,
    pub duration_s: f32,
    pub fps: f32,
    pub blob: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct ImportedSkeleton {
    pub blob: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct BakeInput {
    pub category: u8,
    pub source_ext: SourceExt,
    pub source_size: u64,
    pub source_mtime_secs: u64,
    pub source_sha256: Option<[u8; 32]>,
    /// Lado del tier del bake (`0` = cadena completa).
    pub bake_tier: u16,
    pub textures: Vec<RtexData>,
    pub materials: Vec<MaterialDesc>,
    pub editor_parts: Vec<BakeMeshPart>,
    pub play_parts: Option<Vec<BakeMeshPart>>,
    pub skinned_parts: Option<Vec<BakeSkinnedPart>>,
    pub skeleton: Option<ImportedSkeleton>,
    pub clips: Vec<ImportedAnimationClip>,
}
