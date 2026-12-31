//! Formatos de assets importados (.raiasset, .rtex) - sin dependencia GPU.

mod bcn;
pub mod image_decode;
mod mesh;
mod raiasset;
mod rtex;
mod texture_tiers;
mod transcode;
pub mod vertex_codec;

pub use bcn::{
    Bc7AlphaMode, TextureCompressionProfile, compress_rtex_bc7_parallel, compress_rtex_image,
    decode_astc6x6_level, decode_bc_level, decode_bc1_level, decode_bc5_level, decode_bc7_level,
    decode_rtex_mips_rgba, encode_astc6x6_level, encode_bc1_level, encode_bc5_level,
    encode_bc7_level, mip_dimensions, normal_z_byte, pack_orm, pad_to_blocks, rgba_mip_chain,
};
pub use mesh::{SkinnedMeshVertex, StaticMeshVertex};
pub use raiasset::{
    ASSET_HEADER_SIZE, AssetFlags, AssetHeader, AssetState, BakeInput, BakeLod, BakeMeshPart,
    BakeSkinnedPart, ChunkEntry, ChunkType, ImportedAnimationClip, ImportedSkeleton, MaterialDesc,
    RAI_FORMAT_VERSION, RAI_IMPORTER_VERSION, RAIA_MAGIC, RaiassetFile, SourceExt,
    read_material_chunk, read_raiasset, write_raiasset, write_raiasset_atomic, write_string,
};
pub use rtex::{
    CompressionType, RTEX_MAGIC, RTEX_VERSION, RtexData, TextureFormat, read_rtex, write_rtex,
};
pub use texture_tiers::{
    raiasset_same_content, read_raiasset_texture_side, resolve_largest_texture_file,
    resolve_texture_tier_path, split_tier_stem,
};
pub use transcode::{PlatformTextureProfile, TextureRole, transcode_raiasset_textures};
