//! Formatos de assets importados (.raiasset, .rtex) — sin dependencia GPU.

mod mesh;
mod raiasset;
mod rtex;

pub use mesh::{SkinnedMeshVertex, StaticMeshVertex};
pub use raiasset::{
    ASSET_HEADER_SIZE, AssetFlags, AssetHeader, AssetState, BakeInput, BakeMeshPart,
    BakeSkinnedPart, ChunkEntry, ChunkType, ImportedAnimationClip, ImportedSkeleton, MaterialDesc,
    RAI_ASSET_VERSION, RAI_IMPORTER_VERSION, RAIA_MAGIC, RaiassetFile, SourceExt,
    read_material_chunk, read_raiasset, write_raiasset, write_raiasset_atomic,
};
pub use rtex::{CompressionType, RtexData, TextureFormat, read_rtex, write_rtex};
