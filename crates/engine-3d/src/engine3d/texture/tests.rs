use std::collections::HashSet;
use std::sync::Arc;

use rai_engine_core::assets::TextureFormat;

use super::mips::*;
use super::*;

#[test]
fn next_capacity_doubles_until_hard_cap() {
    assert_eq!(next_capacity(TextureArray::INITIAL_LAYERS), 64);
    assert_eq!(next_capacity(64), 128);
    assert_eq!(next_capacity(128), TextureArray::MAX_LAYERS);
    // Array 4K: nunca salta de 4 directo a 256 (≈20 GiB de VRAM).
    assert_eq!(next_capacity(4), 8);
    assert_eq!(next_capacity(8), 16);
    assert_eq!(next_capacity(16), 32);
}

#[test]
fn layer_mip_chain_accepts_any_power_of_two_side() {
    for side in [64u32, 512, 1024, 2048, MODEL_TEXTURE_SIZE] {
        let mips = generate_mip_chain_owned(solid_white_rgba(side), side, side);
        assert_eq!(layer_mip_chain_base_side(&mips), Some(side));
        assert!(layer_mip_chain_valid_for_array(&mips));
    }
}

#[test]
fn downsample_2x_averages_each_2x2_block() {
    // Damero 4×4: cada bloque 2×2 mezcla dos 0 y dos 255 → 127,5 redondeado.
    let mut rgba = Vec::with_capacity(4 * 4 * 4);
    for y in 0..4u32 {
        for x in 0..4u32 {
            let value = if (x + y).is_multiple_of(2) {
                0u8
            } else {
                255u8
            };
            rgba.extend_from_slice(&[value, value / 2, value.saturating_add(1), 200]);
        }
    }
    let out = downsample_2x(&rgba, 4, 4, 2, 2);
    assert_eq!(out.len(), 2 * 2 * 4);
    for px in out.as_chunks::<4>().0 {
        assert_eq!(px[0], 128, "256/2 redondeado");
        assert_eq!(px[1], 64);
        assert_eq!(px[2], 128);
        // El alfa no se toca: 200 en las cuatro muestras.
        assert_eq!(px[3], 200);
    }
}

#[test]
fn downsample_2x_replicates_edges_on_odd_sides() {
    // 3×1 → 2×1: la columna derecha repite el último texel (no inventa negro).
    let rgba = [10u8, 0, 0, 255, 20, 0, 0, 255, 40, 0, 0, 255];
    let out = downsample_2x(&rgba, 3, 1, 2, 1);
    assert_eq!(out, vec![15, 0, 0, 255, 40, 0, 0, 255]);
}

#[test]
fn mip_chain_sides_halve_down_to_one() {
    let mips = generate_mip_chain_owned(vec![128u8; 16 * 16 * 4], 16, 16);
    let sides: Vec<u32> = mips
        .iter()
        .map(|mip| ((mip.len() / 4) as f64).sqrt() as u32)
        .collect();
    assert_eq!(sides, vec![16, 8, 4, 2, 1]);
    // 4×1: `mip_level_count` usa el lado mayor y la altura se queda en 1.
    let mips = generate_mip_chain_owned(vec![128u8; 4 * 4], 4, 1);
    let lens: Vec<usize> = mips.iter().map(Vec::len).collect();
    assert_eq!(lens, vec![16, 8, 4]);
}

#[test]
fn layer_mip_chain_rejects_incomplete_chains() {
    let mut mips = generate_mip_chain_owned(solid_white_rgba(256), 256, 256);
    assert_eq!(layer_mip_chain_base_side(&mips), Some(256));
    mips.pop();
    assert_eq!(layer_mip_chain_base_side(&mips), None);
    // Mip intermedio con tamaño incorrecto.
    let mut broken = generate_mip_chain_owned(solid_white_rgba(256), 256, 256);
    broken[2].push(0);
    assert_eq!(layer_mip_chain_base_side(&broken), None);
}

#[test]
fn build_layer_mip_chain_preserves_native_side_up_to_4k() {
    let chain = build_layer_mip_chain_timed(vec![255u8; 2048 * 2048 * 4], 2048, 2048);
    assert_eq!(chain.side, 2048);
    assert_eq!(chain.mips[0].len(), 2048 * 2048 * 4);
    // Una fuente pequeña no se infla.
    let small = build_layer_mip_chain_timed(vec![255u8; 64 * 64 * 4], 64, 64);
    assert_eq!(small.side, 64);
}

#[test]
fn albedo_sample_mip_avoids_walking_the_full_4k_mip() {
    let mips = generate_mip_chain_owned(solid_white_rgba(4096), 4096, 4096);
    let sample = albedo_sample_mip(&mips).expect("mip para albedo");
    let pixels = sample.len() / 4;
    let side = (pixels as f64).sqrt() as u32;
    assert!(side <= 256, "lado {side} > 256");
}

#[test]
fn next_capacity_never_exceeds_max_layers() {
    assert_eq!(
        next_capacity(TextureArray::MAX_LAYERS),
        TextureArray::MAX_LAYERS
    );
    assert_eq!(next_capacity(256), 256);
    assert_eq!(next_capacity(300), TextureArray::MAX_LAYERS);
}

#[test]
fn array_side_follows_tier_cap() {
    assert_eq!(array_side_for_cap(512), 512);
    assert_eq!(array_side_for_cap(1024), 1024);
    assert_eq!(array_side_for_cap(2048), 2048);
    assert_eq!(array_side_for_cap(4096), 4096);
    assert_eq!(array_side_for_cap(10_000), MODEL_TEXTURE_SIZE);
    assert_eq!(array_side_for_cap(1), 4);
}

#[test]
fn bc7_geometry_stops_at_four_pixels() {
    let (_, rgba_mips) = array_geometry_for(512, TextureArray::FORMAT);
    let (_, bc7_mips) = array_geometry_for(512, TextureArray::BC7_FORMAT);
    assert_eq!(rgba_mips, 10);
    assert_eq!(bc7_mips, 8);
    // 512 … 4 → el último mip es un bloque completo.
    let chain = white_block_chain(Some(TextureFormat::Bc7Unorm), 512, bc7_mips);
    assert_eq!(chain.len(), 8);
    assert_eq!(chain[0].0, 512);
    assert_eq!(chain.last().expect("último").0, 4);
    assert_eq!(chain[0].2.len(), (512 / 4) * (512 / 4) * 16);
}

#[test]
fn bc5_geometry_and_blocks_match_bc7() {
    // BC5 usa el mismo bloque 4×4 de 16 B que BC7: la geometría del array y
    // las regiones de subida son idénticas.
    let (extent_bc7, bc7_mips) = array_geometry_for(2048, TextureArray::BC7_FORMAT);
    let (extent_bc5, bc5_mips) = array_geometry_for(2048, TextureArray::BC5_FORMAT);
    assert_eq!((extent_bc5.width, extent_bc5.height), (2048, 2048));
    assert_eq!((extent_bc7.width, extent_bc7.height), (2048, 2048));
    assert_eq!(bc5_mips, bc7_mips);
    assert_eq!(
        block_format_for(TextureArray::BC5_FORMAT),
        Some(TextureFormat::Bc5Unorm)
    );
    assert_eq!(
        block_format_for(TextureArray::BC7_FORMAT),
        Some(TextureFormat::Bc7Unorm)
    );
    assert_eq!(block_format_for(TextureArray::FORMAT), None);

    let chain = white_block_chain(Some(TextureFormat::Bc5Unorm), 512, 8);
    assert_eq!(chain[0].2.len(), TextureFormat::Bc5Unorm.mip_len(512, 512));
    assert_eq!(chain.last().expect("último").2.len(), 16);
}

#[test]
fn normal_maps_go_to_the_bc5_array_only_above_the_standard_side() {
    use MaterialArrayTarget::{Model, Normal, Standard};
    // Tier Low (tope 512): todo al array estándar RGBA, sin crear el de normales.
    assert_eq!(
        material_array_target(MaterialTextureKind::Normal, 2048, 512),
        Standard
    );
    // Tier alto: el normal hi-res se separa en BC5 y el resto sigue en modelos.
    assert_eq!(
        material_array_target(MaterialTextureKind::Normal, 2048, 4096),
        Normal
    );
    assert_eq!(
        material_array_target(MaterialTextureKind::Color, 2048, 4096),
        Model
    );
    // Una fuente de 1K nunca abandona el array estándar.
    assert_eq!(
        material_array_target(MaterialTextureKind::Color, 1024, 4096),
        Standard
    );
    assert_eq!(
        material_array_target(MaterialTextureKind::Normal, 1024, 4096),
        Standard
    );
}

#[test]
fn tier_repack_decision_follows_the_effective_layer_side() {
    // Tier que baja: la capa subida a 2048 no sirve para un tope de 1024.
    assert!(needs_tier_repack(Some(2048), Some(2048), 1024));
    assert!(!needs_tier_repack(Some(2048), Some(1024), 1024));
    // Tier que sube con un asset que solo trae 512: nada que re-subir.
    assert!(!needs_tier_repack(Some(512), Some(512), 4096));
    // Capa de array de bloques invalidada por el reescalado (2K → 4K).
    assert!(needs_tier_repack(Some(2048), None, 4096));
    // Textura que nunca llegó a subirse.
    assert!(needs_tier_repack(None, None, 1024));
    assert!(needs_tier_repack(None, Some(512), 1024));
    // Origen que ya cabe en el tier: no hay nada que re-subir.
    assert!(!needs_tier_repack(Some(1024), Some(1024), 4096));
}

#[test]
fn a_layer_lowered_to_the_standard_array_records_the_tier_side() {
    // El array estándar sigue al tier (`standard_array_side_for_cap`): con
    // Low mide 512, no 1024. Registrar `min(origen, TEXTURE_SIZE)` dejaba la
    // capa marcada como incompleta para siempre y el repack la volvía a
    // bajar en cada cambio de tier.
    let (source, cap) = (2048u32, 512u32);
    let desired = source.min(cap);
    assert_eq!(desired, 512);
    assert!(!needs_tier_repack(Some(source), Some(desired), cap));
    // Este valor cuenta como pendiente.
    assert!(needs_tier_repack(
        Some(source),
        Some(source.min(TextureArray::TEXTURE_SIZE)),
        cap
    ));
}

#[test]
fn new_sized_model_array_geometry_is_4k_with_13_mips() {
    let (extent, mips) = array_geometry_for(MODEL_TEXTURE_SIZE, TextureArray::FORMAT);
    assert_eq!(MODEL_TEXTURE_SIZE, 4096);
    assert_eq!(extent.width, 4096);
    assert_eq!(extent.height, 4096);
    assert_eq!(mips, 13);
}

#[test]
fn reset_white_pixel_uses_the_array_size() {
    let white = solid_white_rgba(MODEL_TEXTURE_SIZE);
    assert_eq!(
        white.len(),
        (MODEL_TEXTURE_SIZE * MODEL_TEXTURE_SIZE * 4) as usize
    );
    assert!(white.iter().all(|&b| b == 255));

    // El array por defecto sigue generando un blanco de 1024².
    let white = solid_white_rgba(TextureArray::TEXTURE_SIZE);
    assert_eq!(
        white.len(),
        (TextureArray::TEXTURE_SIZE * TextureArray::TEXTURE_SIZE * 4) as usize
    );
    assert!(white.iter().all(|&b| b == 255));
}

#[test]
fn hi_res_layer_tag_is_inverse_and_unique() {
    let legacy_layer = 1u32;
    let tagged = tag_hi_res_layer(legacy_layer);
    assert_eq!(untag_layer(tagged), legacy_layer);
    assert_eq!(untag_layer(legacy_layer), legacy_layer);
    assert!(tagged & HI_RES_LAYER_TAG != 0);
    assert_eq!(legacy_layer & HI_RES_LAYER_TAG, 0);
    // Una capa 4K etiquetada nunca compara igual que una del array estándar con el
    // mismo número de capa real: los dos arrays empiezan a contar en 0.
    assert_ne!(tagged, legacy_layer);
    assert_ne!(tagged, 0);
    assert!(
        untag_layer(tagged) < TextureArray::MAX_LAYERS,
        "la capa desenmascarada debe seguir siendo un índice Vulkan válido"
    );
    // El array intermedio usa otro bit: la misma capa real en los dos arrays
    // no colisiona, y `untag_layer` limpia las dos marcas.
    let mid = tag_mid_res_layer(legacy_layer);
    assert_ne!(mid, tagged);
    assert_ne!(mid, legacy_layer);
    assert_eq!(untag_layer(mid), legacy_layer);
    assert_eq!(layer_block_array_slot(tagged), Some(BlockArraySlot::Main));
    assert_eq!(layer_block_array_slot(mid), Some(BlockArraySlot::Mid));
    assert_eq!(layer_block_array_slot(legacy_layer), None);
}

#[test]
fn every_block_array_has_its_own_layer_namespace() {
    use super::{MaterialTextureKind, tag_block_layer};
    // Un mismo número de capa en los cuatro arrays de bloques debe dar
    // cuatro valores distintos: `swap_texture_layer` recambia por valor y no
    // puede distinguir el array de destino.
    let layer = 7u32;
    let arrays = [
        (MaterialTextureKind::Color, BlockArraySlot::Main),
        (MaterialTextureKind::Color, BlockArraySlot::Mid),
        (MaterialTextureKind::Normal, BlockArraySlot::Main),
        (MaterialTextureKind::Normal, BlockArraySlot::Mid),
    ];
    let tags: Vec<u32> = arrays
        .iter()
        .map(|&(kind, slot)| tag_block_layer(kind, slot, layer))
        .collect();
    for (index, &tag) in tags.iter().enumerate() {
        assert_eq!(untag_layer(tag), layer, "la capa real se recupera intacta");
        assert_eq!(
            layer_block_array_slot(tag),
            Some(arrays[index].1),
            "el slot se lee de la marca"
        );
        for (other_index, &other) in tags.iter().enumerate() {
            if index != other_index {
                assert_ne!(
                    tag, other,
                    "{:?} y {:?} no pueden compartir valor de capa",
                    arrays[index], arrays[other_index]
                );
            }
        }
    }
}

#[test]
fn a_layer_is_only_reuploadable_while_it_is_packed() {
    // Capa 3 de un array con 4 capas empaquetadas: se puede re-subir.
    assert!(layer_is_packed(tag_hi_res_layer(3), 4));
    assert!(layer_is_packed(tag_mid_res_layer(3), 4));
    // El array se recreó con menos capas empaquetadas: la capa 3 ya no está.
    assert!(!layer_is_packed(tag_hi_res_layer(3), 2));
    assert!(!layer_is_packed(tag_mid_res_layer(3), 2));
    // El límite es exclusivo y la capa 0 (fallback) nunca se re-sube.
    assert!(layer_is_packed(tag_hi_res_layer(2), 3));
    assert!(!layer_is_packed(tag_hi_res_layer(3), 3));
    assert!(!layer_is_packed(tag_hi_res_layer(0), 4));
    // Una capa del array estándar no tiene marca de array de bloques.
    assert!(!layer_is_packed(3, 4));
}

#[test]
fn swapping_a_layer_only_touches_its_own_array() {
    use super::{MaterialTextureKind, tag_block_layer};
    // Mismo recambio por valor que `swap_texture_layer` sobre las claves del
    // caché: la capa 3 del array de modelos no debe arrastrar a la capa 3 del
    // array de normales (el fallo que dejaba `::normal` apuntando a una capa
    // fuera de las empaquetadas del array BC5).
    let model_main = tag_block_layer(MaterialTextureKind::Color, BlockArraySlot::Main, 3);
    let normal_main = tag_block_layer(MaterialTextureKind::Normal, BlockArraySlot::Main, 3);
    let mut layers = std::collections::HashMap::from([
        ("model::mat0".to_string(), model_main),
        ("model::mat1".to_string(), model_main),
        ("model::mat0::normal".to_string(), normal_main),
    ]);
    let replacement = tag_block_layer(MaterialTextureKind::Color, BlockArraySlot::Mid, 9);
    for value in layers.values_mut() {
        if *value == model_main {
            *value = replacement;
        }
    }
    assert_eq!(layers["model::mat0"], replacement);
    assert_eq!(layers["model::mat1"], replacement);
    assert_eq!(
        layers["model::mat0::normal"], normal_main,
        "la capa del array de normales no se recambia"
    );
}

#[test]
fn albedo_array_follows_the_layer_tags() {
    use super::{AlbedoArray, tag_hi_res_layer, tag_mid_res_layer};
    assert_eq!(AlbedoArray::from_layer(3), AlbedoArray::Standard);
    assert_eq!(
        AlbedoArray::from_layer(tag_hi_res_layer(3)),
        AlbedoArray::Main
    );
    assert_eq!(
        AlbedoArray::from_layer(tag_mid_res_layer(3)),
        AlbedoArray::Mid
    );
    assert!(!AlbedoArray::Standard.is_block());
    assert!(AlbedoArray::Main.is_block());
    assert!(AlbedoArray::Mid.is_block());
}

#[test]
fn chain_routing_never_picks_an_array_bigger_than_the_chain() {
    // Ultra (array principal 4096): una cadena 2K va al intermedio, una 4K al
    // principal y una 1K al estándar.
    assert_eq!(
        block_array_slot_for_chain(2048, 4096),
        Some(BlockArraySlot::Mid)
    );
    assert_eq!(
        block_array_slot_for_chain(4096, 4096),
        Some(BlockArraySlot::Main)
    );
    assert_eq!(block_array_slot_for_chain(1024, 4096), None);
    // High (array 2048): la 2K cabe exacta en el principal y la 4K se sirve
    // de sus mips bajos (ventana), nunca del intermedio.
    assert_eq!(
        block_array_slot_for_chain(2048, 2048),
        Some(BlockArraySlot::Main)
    );
    assert_eq!(
        block_array_slot_for_chain(4096, 2048),
        Some(BlockArraySlot::Main)
    );
    // Medium (1024): el lado efectivo es 1K y se sirve del array estándar.
    assert_eq!(block_array_slot_for_chain(2048, 1024), None);
    // Lado sin array (entre 1025 y 2047) con tier 4K: mejor estándar que
    // escalar hacia arriba.
    assert_eq!(block_array_slot_for_chain(1500, 4096), None);
}

#[test]
fn material_maps_share_the_mid_array_at_ultra_and_albedo_keeps_its_side() {
    use super::{BlockArraySlot, MaterialTextureRole};
    // Ultra: el albedo 4K va al principal y el 2K al intermedio.
    assert_eq!(
        block_array_slot_for_texture(MaterialTextureRole::Albedo, 4096, 4096),
        Some(BlockArraySlot::Main)
    );
    assert_eq!(
        block_array_slot_for_texture(MaterialTextureRole::Albedo, 2048, 4096),
        Some(BlockArraySlot::Mid)
    );
    // Los mapas comparten array (el set 4 es único por frame): una cadena 4K
    // se sirve de los mips 2K del intermedio, sin re-codificar.
    assert_eq!(
        block_array_slot_for_texture(MaterialTextureRole::Map, 4096, 4096),
        Some(BlockArraySlot::Mid)
    );
    assert_eq!(
        block_array_slot_for_texture(MaterialTextureRole::Map, 2048, 4096),
        Some(BlockArraySlot::Mid)
    );
    // High: el principal ya es 2K y no hace falta el intermedio.
    assert_eq!(
        block_array_slot_for_texture(MaterialTextureRole::Map, 2048, 2048),
        Some(BlockArraySlot::Main)
    );
    assert_eq!(
        block_array_slot_for_texture(MaterialTextureRole::Albedo, 4096, 2048),
        Some(BlockArraySlot::Main)
    );
    // Una textura de 1K sigue en el array estándar.
    assert_eq!(
        block_array_slot_for_texture(MaterialTextureRole::Map, 1024, 4096),
        None
    );
}

#[test]
fn clamp_rgba_keeps_small_textures_untouched() {
    let rgba = vec![7u8; 64 * 32 * 4];
    let (out, w, h) = clamp_rgba_to_max_source_dim(rgba.clone(), 64, 32, 1024);
    assert_eq!((w, h), (64, 32));
    assert_eq!(out, rgba);
}

#[test]
fn clamp_rgba_scales_the_longest_side_to_the_cap() {
    let rgba = vec![255u8; 2048 * 1024 * 4];
    let (out, w, h) = clamp_rgba_to_max_source_dim(rgba, 2048, 1024, 512);
    assert_eq!((w, h), (512, 256));
    assert_eq!(out.len(), (512 * 256 * 4) as usize);
}

#[test]
fn select_mip_for_cap_picks_the_largest_mip_under_the_cap() {
    let mips = vec![
        vec![0u8; 1024 * 1024 * 4],
        vec![0u8; 512 * 512 * 4],
        vec![0u8; 256 * 256 * 4],
    ];
    assert_eq!(
        select_mip_for_cap(&mips, 2048).map(Vec::len),
        Some(1024 * 1024 * 4)
    );
    assert_eq!(
        select_mip_for_cap(&mips, 1024).map(Vec::len),
        Some(1024 * 1024 * 4)
    );
    assert_eq!(
        select_mip_for_cap(&mips, 512).map(Vec::len),
        Some(512 * 512 * 4)
    );
    assert_eq!(
        select_mip_for_cap(&mips, 128).map(Vec::len),
        Some(256 * 256 * 4)
    );
}

/// Cadena BC7 de ceros con el tamaño de bloque correcto en cada nivel.
fn encoded_chain(side: u32) -> EncodedMipChain {
    let mut mips = Vec::new();
    let mut current = side;
    for _ in 0..mip_level_count(side) {
        mips.push(vec![0u8; TextureFormat::Bc7Unorm.mip_len(current, current)]);
        current = (current / 2).max(1);
    }
    EncodedMipChain::new(side, TextureFormat::Bc7Unorm, mips).expect("cadena válida")
}

#[test]
fn encoded_window_starts_at_the_mip_that_matches_the_array() {
    // Origen 2048 con array 512: se empieza en el mip 2 (512) y se suben los
    // 8 niveles que pediría la geometría BC7 del array.
    let (start, levels) = encoded_window_for_array(2048, 12, 512, 8).expect("ventana");
    assert_eq!(start, 2);
    assert_eq!(levels, 8);
    // Cadena y array del mismo lado: mip 0.
    assert_eq!(encoded_window_for_array(1024, 11, 1024, 9), Some((0, 9)));
    assert_eq!(encoded_window_for_array(4096, 13, 4096, 11), Some((0, 11)));
}

#[test]
fn encoded_window_rejects_sources_smaller_than_the_array() {
    // BC7 no se puede escalar: 256 en un array 512 debe caer al camino RGBA.
    assert_eq!(encoded_window_for_array(256, 9, 512, 8), None);
    // El caso del congelón: una fuente 2K en el array 4K de Ultra no se puede
    // subir como bloques, y el camino anterior la recomprimía a 4K.
    assert_eq!(
        encoded_window_for_array(2048, 12, 4096, block_array_mip_levels(4096, 4)),
        None
    );
    // Una cadena que no llega a 4×4 tampoco sirve.
    assert_eq!(encoded_window_for_array(2048, 5, 512, 8), None);
    // Lados no potencia de dos.
    assert_eq!(encoded_window_for_array(300, 9, 512, 8), None);
}

#[test]
fn a_tier_switch_always_finds_a_block_window_without_encoding() {
    use super::{
        BlockArraySlot, MaterialTextureRole, array_side_for_cap, block_array_mip_levels,
        block_array_slot_for_texture, encoded_window_for_array,
    };
    // Pares (lado de la cadena, tope del tier) que llegan al array de bloques:
    // una 2K en Ultra debe tener ventana en el intermedio sin re-codificar.
    for (chain_side, cap) in [(2048u32, 4096u32), (4096, 4096), (2048, 2048), (4096, 2048)] {
        let slot = block_array_slot_for_texture(MaterialTextureRole::Map, chain_side, cap)
            .expect("una cadena hi-res siempre tiene array");
        let array_side = match slot {
            BlockArraySlot::Main => array_side_for_cap(cap),
            BlockArraySlot::Mid => super::MID_TEXTURE_SIZE,
        };
        assert!(
            encoded_window_for_array(
                chain_side,
                mip_level_count(chain_side),
                array_side,
                block_array_mip_levels(array_side, 4),
            )
            .is_some(),
            "cadena {chain_side} en array {array_side}: la ventana debe existir sin escalar"
        );
    }
}

#[test]
fn encoded_window_regions_bottom_out_at_four_pixels() {
    let chain = encoded_chain(16);
    let (_, array_mips) = array_geometry_for(8, TextureArray::BC7_FORMAT);
    let (start, levels) =
        encoded_window_for_array(chain.side, chain.levels(), 8, array_mips).expect("ventana");
    assert_eq!((start, levels), (1, 2));
    let regions = block_regions_for_window(&chain, start, levels, 8).expect("regiones");
    assert_eq!(regions.len(), 2);
    assert_eq!((regions[0].0, regions[0].1), (8, 8));
    assert_eq!((regions[1].0, regions[1].1), (4, 4));
    // 8×8 son 2×2 bloques; 4×4 uno.
    assert_eq!(regions[0].2.len(), 4 * 16);
    assert_eq!(regions[1].2.len(), 16);
}

#[test]
fn bc5_chain_regions_use_the_same_window_as_bc7() {
    // Una cadena BC5 de 2048 se sube tal cual a un array BC5 de 2048: 10 mips
    // (2048 … 4) de bloques de 16 B, sin decodificar a RGBA en ningún punto.
    let mut mips = Vec::new();
    let mut current = 2048u32;
    for _ in 0..mip_level_count(2048) {
        mips.push(vec![0u8; TextureFormat::Bc5Unorm.mip_len(current, current)]);
        current = (current / 2).max(1);
    }
    let chain = EncodedMipChain::new(2048, TextureFormat::Bc5Unorm, mips).expect("cadena válida");
    let (_, array_mips) = array_geometry_for(2048, TextureArray::BC5_FORMAT);
    let (start, levels) =
        encoded_window_for_array(chain.side, chain.levels(), 2048, array_mips).expect("ventana");
    assert_eq!((start, levels), (0, 10));
    let regions = block_regions_for_window(&chain, start, levels, 2048).expect("regiones");
    assert_eq!((regions[0].0, regions[0].1), (2048, 2048));
    assert_eq!(
        regions[0].2.len(),
        TextureFormat::Bc5Unorm.mip_len(2048, 2048)
    );
    assert_eq!((regions.last().expect("último").0, 4), (4, 4));
}

#[test]
fn decode_block_level_reads_bc5_as_rgba_with_reconstructed_z() {
    // Normal plano canónico lineal tal como lo guarda el pipeline.
    let flat =
        crate::engine3d::assets::bcn::encode_bc5_level(&[128, 128, 255, 255].repeat(4 * 4), 4, 4);
    let rgba = decode_block_level(TextureFormat::Bc5Unorm, &flat, 4);
    assert_eq!(rgba.len(), 4 * 4 * 4);
    for px in rgba.as_chunks::<4>().0 {
        assert_eq!(px[3], 255, "alfa opaco");
        assert!(px[2] >= 250, "z del plano: {}", px[2]);
        assert_eq!(
            px[2],
            crate::engine3d::assets::bcn::normal_z_byte(px[0], px[1])
        );
    }
}

#[test]
fn encoded_chain_validation_matches_block_sizes() {
    assert!(EncodedMipChain::is_valid(
        16,
        TextureFormat::Bc7Unorm,
        &encoded_chain(16).mips
    ));
    // Nivel con bytes de RGBA en vez de bloques.
    assert!(!EncodedMipChain::is_valid(
        16,
        TextureFormat::Bc7Unorm,
        &[vec![0u8; 16 * 16 * 4]]
    ));
    // Cadena incompleta (le falta el último nivel).
    let mut mips = encoded_chain(16).mips.to_vec();
    mips.pop();
    assert!(!EncodedMipChain::is_valid(
        16,
        TextureFormat::Bc7Unorm,
        &mips
    ));
}

#[test]
fn encoded_sample_level_picks_the_tier_mip() {
    let chain = encoded_chain(2048);
    assert_eq!(encoded_sample_level(&chain, 512), Some((2, 512)));
    assert_eq!(encoded_sample_level(&chain, 256), Some((3, 256)));
    assert_eq!(encoded_sample_level(&chain, 4096), Some((0, 2048)));
    // Formato sin decodificador en este módulo.
    let rgba = EncodedMipChain {
        side: 16,
        format: TextureFormat::Rgba8UnormSrgb,
        mips: Arc::new(vec![vec![0u8; 16 * 16 * 4]]),
    };
    assert_eq!(encoded_sample_level(&rgba, 512), None);
}

#[test]
fn default_new_keeps_1024_geometry() {
    // `new()` delega en `new_sized` con estos dos valores.
    assert_eq!(TextureArray::TEXTURE_SIZE, 1024);
    assert_eq!(TextureArray::INITIAL_LAYERS, 32);
    let (extent, mips) = array_geometry_for(TextureArray::TEXTURE_SIZE, TextureArray::FORMAT);
    assert_eq!(extent.width, 1024);
    assert_eq!(extent.height, 1024);
    assert_eq!(mips, 11);
}

#[test]
fn standard_array_side_follows_the_tier_up_to_1024() {
    // Tier global: low 512 / medium 1024 / high 2048 / ultra 4096. El array
    // estándar solo guarda texturas de hasta 1024; por encima de eso el
    // enrutado manda la textura al array de modelos.
    assert_eq!(standard_array_side_for_cap(512), 512);
    assert_eq!(standard_array_side_for_cap(1024), 1024);
    assert_eq!(standard_array_side_for_cap(2048), 1024);
    assert_eq!(standard_array_side_for_cap(4096), 1024);
    assert_eq!(standard_array_side_for_cap(256), 256);
    // Nunca por debajo del mínimo de la geometría.
    assert_eq!(standard_array_side_for_cap(1), 4);
    // El lado es potencia de 2 y la geometría (mips) se recalcula con él.
    for cap in [512u32, 1024, 2048, 4096] {
        let side = standard_array_side_for_cap(cap);
        assert!(side.is_power_of_two());
        let (extent, mips) = array_geometry_for(side, TextureArray::FORMAT);
        assert_eq!(extent.width, side);
        assert_eq!(mips, mip_level_count(side));
    }
}

#[test]
fn resize_side_keeps_every_packed_layer_at_the_same_index() {
    // `resize_side` copia capa `i` → capa `i`: `tex_idx`, `tex_layers` y las
    // páginas del atlas de splats siguen vigentes tras cambiar de tier.
    for packed in [1u32, 2, 7, TextureArray::INITIAL_LAYERS, 64] {
        let pairs: Vec<(u32, u32)> = resize_layer_pairs(packed).collect();
        assert_eq!(pairs.len(), packed as usize);
        assert!(
            pairs
                .iter()
                .enumerate()
                .all(|(i, (from, to))| { *from == i as u32 && *to == i as u32 })
        );
    }
    assert_eq!(resize_layer_pairs(0).count(), 0);
}

#[test]
fn resize_only_prefills_the_fallback_layer_of_a_compressed_array() {
    // Las capas 1..N de un array BC7/BC5 las rellena el repack del tier sobre
    // la imagen nueva; pintarlas de blanco en `resize_side` era trabajo
    // tirado (21 MiB por capa en 4K, con su submit y espera).
    assert_eq!(resize_prefilled_layers(0).collect::<Vec<_>>(), vec![0]);
    assert_eq!(resize_prefilled_layers(1).collect::<Vec<_>>(), vec![0]);
    assert_eq!(resize_prefilled_layers(12).collect::<Vec<_>>(), vec![0]);
    // La capa 0 sigue siendo un blanco válido: el bloque se repite, no se
    // comprime un RGBA 4K en CPU.
    let chain = white_block_chain(Some(TextureFormat::Bc7Unorm), 4096, 11);
    assert_eq!(chain.len(), 11);
    assert_eq!(chain[0].2.len(), 16 * 1024 * 1024);
    let block = &chain[0].2[..16];
    assert_eq!(chain[0].2, block.repeat(chain[0].2.len() / 16));
    assert_eq!(chain.last().expect("último mip").2.len(), 16);
}

#[test]
fn staged_activation_fills_only_the_live_layers_the_repack_did_not_touch() {
    // Capas 1, 2 y 4 las subió el repack; la 3 es una textura embebida del
    // glTF que el job no cubre y se deja en blanco al enlazar.
    let uploaded: HashSet<TextureLayer> = [1, 2, 4].into_iter().collect();
    let live: HashSet<TextureLayer> = [1, 2, 3, 4].into_iter().collect();
    assert_eq!(staged_layers_to_fill(5, &uploaded, &live), vec![3]);
    // Sin capas pendientes no se toca nada.
    let all: HashSet<TextureLayer> = [1, 2, 3, 4].into_iter().collect();
    assert!(staged_layers_to_fill(5, &all, &live).is_empty());
    // La capa 0 (fallback) nunca entra en el repaso.
    assert!(staged_layers_to_fill(1, &HashSet::new(), &live).is_empty());
    // Una capa que el repack no subió pero ya no referencia nadie no se
    // pinta: el relleno solo protege lo que el shader puede muestrear.
    let live: HashSet<TextureLayer> = [1, 2, 4].into_iter().collect();
    assert!(staged_layers_to_fill(5, &uploaded, &live).is_empty());
}

#[test]
fn a_new_tier_change_refills_every_live_layer_again() {
    // `resize_side` vacía `staged_uploaded` al recrear la imagen de trabajo:
    // el plan de relleno vuelve a cubrir todas las capas vivas y no se queda
    // con las del tier anterior ni deja capas sin rellenar si el tier cambia
    // dos veces seguidas (el relleno anterior ya no aplica a la imagen nueva).
    let live: HashSet<TextureLayer> = [1, 2, 3, 4, 5].into_iter().collect();
    let previous_tier: HashSet<TextureLayer> = [1, 2, 3].into_iter().collect();
    assert!(staged_layers_to_fill(4, &previous_tier, &live).is_empty());
    assert_eq!(
        staged_layers_to_fill(4, &HashSet::new(), &live),
        vec![1, 2, 3],
        "un cambio de tier nuevo vuelve a rellenar todas las capas vivas"
    );
    // Con más capas empaquetadas, el plan crece con ellas y sigue empezando
    // por la 1 (la 0 es el fallback).
    assert_eq!(
        staged_layers_to_fill(6, &HashSet::new(), &live),
        vec![1, 2, 3, 4, 5]
    );
}

#[test]
fn resize_batch_covers_every_packed_layer_and_no_capacity_slot() {
    // Solo se graban las capas empaquetadas del array enlazado, no las
    // reservadas por la capacidad: un array de 64 huecos con 5 capas hace 5
    // blits y 5 cadenas de mips, no 64.
    let max_layers = 64u32;
    let packed = 5u32;
    let pairs: Vec<(TextureLayer, TextureLayer)> = resize_layer_pairs(packed).collect();
    assert_eq!(pairs.len(), packed as usize);
    assert!(pairs.iter().all(|&(from, to)| from == to));
    assert!(
        pairs
            .iter()
            .all(|&(from, _)| from < packed && from < max_layers)
    );
}

#[test]
fn tile_data_validation_rejects_short_and_overflowing_buffers() {
    assert!(tile_data_fits(4 * 4 * 4, 4, 4));
    assert!(tile_data_fits(4 * 4 * 4 + 1, 4, 4));
    assert!(!tile_data_fits(4 * 4 * 4 - 1, 4, 4));
    assert!(!tile_data_fits(0, 0, 0));
    // El producto en `usize` (y aun en `u64`) no debe desbordar ni aceptar
    // un buffer corto para dimensiones enormes.
    assert!(!tile_data_fits(usize::MAX, u32::MAX, u32::MAX));
}
