use std::collections::HashMap;

use crate::engine3d::config_3d::worldgen::types::{
    SPLAT_ATLAS_TILES, SPLAT_ATLAS_TILES_PER_PAGE, SPLAT_SOURCE_TILE_PX, SplatAtlas,
};

/// Sella en el atlas los splats primario y de bosque ya copiados por el worker.
pub(super) fn worldgen_stamp_column_splat(
    texture_array: &mut crate::engine3d::texture::TextureArray,
    vulkan: &crate::engine3d::vulkan::SharedGpu,
    columns: &mut HashMap<(i32, i32), (usize, u32, u32, u64)>,
    atlas: &mut SplatAtlas,
    tex_layers: &mut Vec<crate::engine3d::texture::TextureLayer>,
    epoch: u64,
    cx: i32,
    cz: i32,
    splat: Option<(&[u8], u32)>,
    forest_splat: Option<(&[u8], u32)>,
) -> Option<(usize, u32, u32)> {
    if let Some(&(tex_idx, tile, forest_tile, cached_epoch)) = columns.get(&(cx, cz))
        && cached_epoch == epoch
    {
        return Some((tex_idx, tile, forest_tile));
    }
    let Some((pixels, dim)) = splat else {
        return columns
            .get(&(cx, cz))
            .map(|(tex_idx, tile, forest_tile, _)| (*tex_idx, *tile, *forest_tile));
    };
    let (forest_pixels, forest_dim) = forest_splat.unwrap_or((pixels, dim));

    if let Some(&(tex_idx, tile, forest_tile, _)) = columns.get(&(cx, cz)) {
        let primary_ok = stamp_splat_tile(
            texture_array,
            vulkan,
            tex_layers,
            tex_idx,
            tile,
            pixels,
            dim,
        );
        let forest_ok = stamp_splat_tile(
            texture_array,
            vulkan,
            tex_layers,
            tex_idx,
            forest_tile,
            forest_pixels,
            forest_dim,
        );
        if primary_ok && forest_ok {
            columns.insert((cx, cz), (tex_idx, tile, forest_tile, epoch));
            return Some((tex_idx, tile, forest_tile));
        }
        return Some((tex_idx, tile, forest_tile));
    }

    if let Some((tex_idx, tile, forest_tile)) =
        alloc_splat_tile_pair(texture_array, vulkan, atlas, tex_layers)
    {
        let primary_ok = stamp_splat_tile(
            texture_array,
            vulkan,
            tex_layers,
            tex_idx,
            tile,
            pixels,
            dim,
        );
        let forest_ok = stamp_splat_tile(
            texture_array,
            vulkan,
            tex_layers,
            tex_idx,
            forest_tile,
            forest_pixels,
            forest_dim,
        );
        if primary_ok && forest_ok {
            columns.insert((cx, cz), (tex_idx, tile, forest_tile, epoch));
            return Some((tex_idx, tile, forest_tile));
        }
        log::warn!("[worldgen] no se pudo sellar el splat de la columna ({cx},{cz}) en el atlas");
    } else {
        log::warn!("[worldgen] atlas de splats lleno: la columna ({cx},{cz}) usa el fallback");
    }
    columns
        .get(&(cx, cz))
        .map(|(tex_idx, tile, forest_tile, _)| (*tex_idx, *tile, *forest_tile))
}

/// Reserva dos tiles (primario y bosque) en la misma página del atlas.
fn alloc_splat_tile_pair(
    texture_array: &mut crate::engine3d::texture::TextureArray,
    vulkan: &crate::engine3d::vulkan::SharedGpu,
    atlas: &mut SplatAtlas,
    tex_layers: &mut Vec<crate::engine3d::texture::TextureLayer>,
) -> Option<(usize, u32, u32)> {
    let per_page = SPLAT_ATLAS_TILES_PER_PAGE;
    let page = (atlas.next_tile / per_page) as usize;
    let tile = atlas.next_tile % per_page;
    // Mantener el par en la misma página para que ambos tiles compartan capa GPU.
    if tile + 1 >= per_page {
        atlas.next_tile = ((page as u32) + 1) * per_page;
        return alloc_splat_tile_pair(texture_array, vulkan, atlas, tex_layers);
    }
    while atlas.pages.len() <= page {
        let blank = vec![0u8; (SPLAT_SOURCE_TILE_PX * SPLAT_SOURCE_TILE_PX * 4) as usize];
        match texture_array.pack(vulkan, &blank, SPLAT_SOURCE_TILE_PX, SPLAT_SOURCE_TILE_PX) {
            Ok(gpu_layer)
                if gpu_layer != crate::engine3d::texture::TextureArray::fallback_layer() =>
            {
                let tex_idx = tex_layers.len();
                tex_layers.push(gpu_layer);
                atlas.pages.push(tex_idx);
            }
            Ok(_) => {
                log::warn!("[worldgen] no hay capa GPU libre para una página del atlas de splats");
                return None;
            }
            Err(error) => {
                log::warn!("[worldgen] no se pudo crear una página del atlas de splats: {error}");
                return None;
            }
        }
    }
    let tex_idx = *atlas.pages.get(page)?;
    atlas.next_tile = atlas.next_tile.saturating_add(2);
    Some((tex_idx, tile, tile + 1))
}

/// Copia el splat (lod 0) en el tile del atlas, sin inflarlo al lado de la
/// capa: el tile mide `side / SPLAT_ATLAS_TILES` (64 px con el array a 1024,
/// 32 px con el array a 512 del tier Low).
fn stamp_splat_tile(
    texture_array: &crate::engine3d::texture::TextureArray,
    vulkan: &crate::engine3d::vulkan::SharedGpu,
    tex_layers: &[crate::engine3d::texture::TextureLayer],
    tex_idx: usize,
    tile: u32,
    pixels: &[u8],
    dim: u32,
) -> bool {
    let Some(&gpu_layer) = tex_layers.get(tex_idx) else {
        return false;
    };
    let tile_px = crate::engine3d::config_3d::worldgen::types::splat_tile_px(texture_array.side());
    let Some(tile_pixels) = resize_splat_tile(pixels, dim, tile_px) else {
        log::warn!("[worldgen] splat {dim}×{dim} ilegible para un tile de {tile_px}×{tile_px}");
        return false;
    };
    let (tx, tz) = splat_tile_xy(tile);
    let x = tx * tile_px;
    let y = tz * tile_px;
    match texture_array.blit_layer_tile(vulkan, gpu_layer, x, y, &tile_pixels, tile_px, tile_px) {
        Ok(()) => true,
        Err(error) => {
            log::warn!("[worldgen] no se pudo copiar el tile de splat: {error}");
            false
        }
    }
}

/// Fits the plugin splat to the atlas tile with its border texels on the chunk
/// edges. The shader reads `uv` 0 and 1 at the centers of the first and last
/// texel, while the source texels are centered half a texel inside the chunk:
/// copying them left a straight seam between chunks wherever a weight changed.
fn resize_splat_tile(pixels: &[u8], dim: u32, tile_px: u32) -> Option<Vec<u8>> {
    let (side, out) = (dim as usize, tile_px as usize);
    if side < 2 || out < 2 || pixels.len() < side * side * 4 {
        return None;
    }
    // Lower source texel and blend factor; outside [0, 1] extrapolates.
    let taps: Vec<(usize, f32)> = (0..out)
        .map(|i| {
            let at = i as f32 / (out - 1) as f32 * side as f32 - 0.5;
            let low = (at.floor().max(0.0) as usize).min(side - 2);
            (low, at - low as f32)
        })
        .collect();
    let mut tile = Vec::with_capacity(out * out * 4);
    for &(z, tz) in &taps {
        for &(x, tx) in &taps {
            for channel in 0..4 {
                let texel = |x: usize, z: usize| f32::from(pixels[(z * side + x) * 4 + channel]);
                let near = texel(x, z) + (texel(x + 1, z) - texel(x, z)) * tx;
                let far = texel(x, z + 1) + (texel(x + 1, z + 1) - texel(x, z + 1)) * tx;
                tile.push((near + (far - near) * tz).round().clamp(0.0, 255.0) as u8);
            }
        }
    }
    Some(tile)
}
pub(super) fn splat_tile_xy(tile: u32) -> (u32, u32) {
    (tile % SPLAT_ATLAS_TILES, tile / SPLAT_ATLAS_TILES)
}

/// El mesher manda en `uv.x` la columna y, en cuevas, el peso de roca:
/// `u + 2 * (1 + peso * 255)`. Aquí queda `uv.x = u + 2` y el peso pasa a la
/// tangente `(1 - peso, peso, 0)`, que el terreno no usa para otra cosa.
pub(super) fn unpack_terrain_uv(u: f32) -> (f32, [f32; 4]) {
    if u < 2.0 {
        return (u, [1.0, 0.0, 0.0, 1.0]);
    }
    let code = (u / 2.0).floor();
    let rock = ((code - 1.0) / 255.0).clamp(0.0, 1.0);
    (u - code * 2.0 + 2.0, [1.0 - rock, rock, 0.0, 1.0])
}

/// El recorte al disco interpola UVs; un valor fuera de `[0, 1]` con sampler
/// REPEAT envuelve a la capa 0 (checker) y pinta damero en el terreno.
/// `uv.x >= 1.5` marca interior de cueva (`+2` del mesher); se conserva.
pub(super) fn clamp_chunk_uvs(vertices: &mut [crate::engine3d::mesh::Vertex]) {
    for vertex in vertices {
        vertex.uv[0] = clamp_terrain_u(vertex.uv[0]);
        vertex.uv[1] = vertex.uv[1].clamp(0.0, 1.0);
    }
}

fn clamp_terrain_u(u: f32) -> f32 {
    if u >= 1.5 {
        2.0 + (u - 2.0).clamp(0.0, 1.0)
    } else {
        u.clamp(0.0, 1.0)
    }
}

pub(super) fn mix_terrain_u(a: f32, b: f32, t: f32) -> f32 {
    let cave = a >= 1.5 && b >= 1.5;
    let ua = if a >= 1.5 { a - 2.0 } else { a };
    let ub = if b >= 1.5 { b - 2.0 } else { b };
    let u = (ua + (ub - ua) * t).clamp(0.0, 1.0);
    if cave { u + 2.0 } else { u }
}

#[cfg(test)]
mod seam_tests {
    use super::resize_splat_tile;

    #[test]
    fn neighbouring_tiles_agree_on_their_shared_edge() {
        // A ramp along X over two 8-texel chunks, one unit per source texel.
        let chunk = |first: u32| -> Vec<u8> {
            (0..64u32)
                .flat_map(|i| [(first + i % 8) as u8 * 8 + 4; 4])
                .collect()
        };

        let left = resize_splat_tile(&chunk(0), 8, 4).unwrap();
        let right = resize_splat_tile(&chunk(8), 8, 4).unwrap();

        assert_eq!(left[3 * 4], 64);
        assert_eq!(right[0], 64);
    }
}
