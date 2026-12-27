mod array;
mod bleed;
mod mips;
mod types;

#[cfg(test)]
mod tests;

pub use self::array::TextureArray;
pub(crate) use self::bleed::bleed_transparent;
pub use self::mips::{
    albedo_sample_mip, block_array_mip_levels, block_format_for, build_layer_mip_chain_timed,
    chain_albedo_linear, clamp_rgba_to_max_source_dim, encoded_window_for_array,
    layer_mip_chain_base_side, layer_mip_chain_valid_for_array, rgba_mip0_average_linear,
};
pub(crate) use self::mips::{decode_block_level, generate_mip_chain_owned};
pub use self::types::{
    AlbedoArray, BLOCK_ARRAY_LAYER_TAGS, BlockArraySlot, EncodedMipChain, HI_RES_LAYER_TAG,
    LayerMipChain, MID_RES_LAYER_TAG, MID_TEXTURE_SIZE, MODEL_TEXTURE_SIZE, MaterialArrayTarget,
    MaterialTextureKind, MaterialTextureRole, NORMAL_ARRAY_LAYER_TAG, TextureChainSource,
    TextureLayer, array_side_for_cap, block_array_slot_for_chain, block_array_slot_for_texture,
    layer_block_array_slot, layer_is_packed, material_array_target, needs_tier_repack,
    standard_array_side_for_cap, tag_block_layer, tag_hi_res_layer, tag_mid_res_layer,
    tag_normal_layer, untag_layer,
};
