//! Contenedor binario `.raiasset` - Header + tabla de chunks + blobs.

mod codec;
mod read;
mod types;
mod write;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod vertex_tests;

pub use self::codec::{read_material_chunk, write_string};
pub use self::read::{RaiassetFile, read_raiasset};
pub use self::types::{
    ASSET_HEADER_SIZE, AssetFlags, AssetHeader, AssetState, BakeInput, BakeLod, BakeMeshPart,
    BakeSkinnedPart, CHUNK_ENTRY_SIZE, ChunkEntry, ChunkType, ImportedAnimationClip,
    ImportedSkeleton, MaterialDesc, RAI_FORMAT_VERSION, RAI_IMPORTER_VERSION, RAIA_MAGIC,
    SourceExt,
};
pub use self::write::{write_raiasset, write_raiasset_atomic};
