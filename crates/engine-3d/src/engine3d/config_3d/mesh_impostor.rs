//! Billboard ("impostor") for distant vegetation: the model is rasterized on
//! the CPU from the front and from the side into one cutout atlas, drawn on two
//! crossed quads.

use std::sync::Arc;

use crate::engine3d::config_3d::mesh_3d::CpuModelMeshPart;
use crate::engine3d::mesh::Vertex;

/// Atlas side; each of the two views uses one half of the width.
pub const IMPOSTOR_SIDE: usize = 512;
const VIEW_WIDTH: usize = IMPOSTOR_SIDE / 2;
/// Vegetation below this triangle count is cheap enough without a billboard.
const IMPOSTOR_MIN_TRIANGLES: usize = 5_000;
const SOURCE_MAX_SIDE: u32 = 512;
pub const IMPOSTOR_ALPHA_CUTOFF: f32 = 0.5;

pub struct Impostor {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub rgba: Arc<[u8]>,
}

pub struct ImpostorPart<'a> {
    pub vertices: &'a [Vertex],
    pub indices: &'a [u32],
    pub rgba: &'a [u8],
    pub width: u32,
    pub height: u32,
    pub color: [f32; 4],
    pub cutoff: f32,
}

/// Albedo of a CPU material at no more than `SOURCE_MAX_SIDE`.
fn albedo(part: &CpuModelMeshPart) -> (Vec<u8>, u32, u32) {
    let texture = &part.texture;
    if let Some(chain) = texture.encoded_chain.as_ref() {
        let level = (0..chain.mips.len())
            .find(|&level| (chain.side >> level) <= SOURCE_MAX_SIDE)
            .unwrap_or(0);
        let side = (chain.side >> level).max(1);
        let rgba =
            crate::engine3d::texture::decode_block_level(chain.format, &chain.mips[level], side);
        return (rgba, side, side);
    }
    if let Some(mips) = texture.layer_mips.as_ref() {
        let level = (0..mips.len())
            .find(|&level| (texture.width >> level) <= SOURCE_MAX_SIDE)
            .unwrap_or(0);
        let side = (texture.width >> level).max(1);
        return (mips[level].clone(), side, side);
    }
    (texture.rgba.to_vec(), texture.width, texture.height)
}

/// Billboard of a whole model; `None` unless it is heavy vegetation.
pub fn for_model(parts: &[CpuModelMeshPart]) -> Option<Impostor> {
    let triangles: usize = parts.iter().map(|part| part.indices.len() / 3).sum();
    if triangles < IMPOSTOR_MIN_TRIANGLES
        || !parts.iter().any(|part| {
            super::mesh_lod::is_foliage(&part.vertices, &part.indices, part.alpha_mode != 0)
        })
    {
        return None;
    }
    let textures: Vec<_> = parts.iter().map(albedo).collect();
    let inputs: Vec<_> = parts
        .iter()
        .zip(&textures)
        .map(|(part, (rgba, width, height))| ImpostorPart {
            vertices: &part.vertices,
            indices: &part.indices,
            rgba,
            width: *width,
            height: *height,
            color: part.base_color_factor,
            cutoff: if part.alpha_mode == 0 {
                0.0
            } else if part.alpha_mode == 1 {
                part.alpha_cutoff
            } else {
                IMPOSTOR_ALPHA_CUTOFF
            },
        })
        .collect();
    bake(&inputs)
}

fn sample(part: &ImpostorPart<'_>, uv: [f32; 2]) -> [f32; 4] {
    let x = ((uv[0].rem_euclid(1.0) * part.width as f32) as u32).min(part.width.saturating_sub(1));
    let y =
        ((uv[1].rem_euclid(1.0) * part.height as f32) as u32).min(part.height.saturating_sub(1));
    let offset = (y * part.width + x) as usize * 4;
    match part.rgba.get(offset..offset + 4) {
        Some(texel) => std::array::from_fn(|c| f32::from(texel[c]) / 255.0 * part.color[c]),
        None => part.color,
    }
}

/// Orthographic view: `project` maps a position to `(x, y, depth)` in pixels of
/// the view, larger depth closer to the viewer.
fn rasterize(
    atlas: &mut [u8],
    offset_x: usize,
    parts: &[ImpostorPart<'_>],
    project: impl Fn([f32; 3]) -> [f32; 3],
) {
    let mut depth = vec![f32::MIN; VIEW_WIDTH * IMPOSTOR_SIDE];
    for part in parts {
        for tri in part.indices.as_chunks::<3>().0 {
            let Some(corners) = tri
                .iter()
                .map(|&i| part.vertices.get(i as usize))
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            let p: [[f32; 3]; 3] = std::array::from_fn(|i| project(corners[i].position));
            let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
                - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
            if area.abs() < 1e-6 {
                continue;
            }
            let min_x = p.iter().map(|c| c[0]).fold(f32::MAX, f32::min).max(0.0) as usize;
            let max_x = (p.iter().map(|c| c[0]).fold(f32::MIN, f32::max).ceil() as usize)
                .min(VIEW_WIDTH - 1);
            let min_y = p.iter().map(|c| c[1]).fold(f32::MAX, f32::min).max(0.0) as usize;
            let max_y = (p.iter().map(|c| c[1]).fold(f32::MIN, f32::max).ceil() as usize)
                .min(IMPOSTOR_SIDE - 1);
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let edge = |a: [f32; 3], b: [f32; 3]| {
                        ((b[0] - a[0]) * (py - a[1]) - (px - a[0]) * (b[1] - a[1])) / area
                    };
                    let w = [edge(p[1], p[2]), edge(p[2], p[0]), edge(p[0], p[1])];
                    if w.iter().any(|&w| w < 0.0) {
                        continue;
                    }
                    let z = w[0] * p[0][2] + w[1] * p[1][2] + w[2] * p[2][2];
                    let slot = y * VIEW_WIDTH + x;
                    if z <= depth[slot] {
                        continue;
                    }
                    let uv = std::array::from_fn(|c| {
                        (0..3).map(|i| w[i] * corners[i].uv[c]).sum::<f32>()
                    });
                    let color = sample(part, uv);
                    if color[3] < part.cutoff {
                        continue;
                    }
                    depth[slot] = z;
                    let pixel = (y * IMPOSTOR_SIDE + offset_x + x) * 4;
                    for c in 0..3 {
                        atlas[pixel + c] = (color[c].clamp(0.0, 1.0) * 255.0) as u8;
                    }
                    atlas[pixel + 3] = 255;
                }
            }
        }
    }
}

/// Spreads leaf colour into the empty texels so mips do not darken the edges.
fn dilate(atlas: &mut [u8]) {
    let mut filled: Vec<bool> = atlas.as_chunks::<4>().0.iter().map(|p| p[3] > 0).collect();
    for _ in 0..8 {
        let previous = filled.clone();
        for i in 0..previous.len() {
            if previous[i] {
                continue;
            }
            let (x, y) = (i % IMPOSTOR_SIDE, i / IMPOSTOR_SIDE);
            let neighbour = [
                (x > 0).then(|| i - 1),
                (x + 1 < IMPOSTOR_SIDE).then(|| i + 1),
                (y > 0).then(|| i - IMPOSTOR_SIDE),
                (y + 1 < IMPOSTOR_SIDE).then(|| i + IMPOSTOR_SIDE),
            ]
            .into_iter()
            .flatten()
            .find(|&n| previous[n]);
            if let Some(n) = neighbour {
                atlas.copy_within(n * 4..n * 4 + 3, i * 4);
                filled[i] = true;
            }
        }
    }
}

pub fn bake(parts: &[ImpostorPart<'_>]) -> Option<Impostor> {
    let mut min = glam::Vec3::splat(f32::MAX);
    let mut max = glam::Vec3::splat(f32::MIN);
    for vertex in parts.iter().flat_map(|part| part.vertices) {
        let position = glam::Vec3::from_array(vertex.position);
        min = min.min(position);
        max = max.max(position);
    }
    let size = max - min;
    if !size.is_finite() || size.y <= f32::EPSILON || size.x.max(size.z) <= f32::EPSILON {
        return None;
    }
    let (width, height) = (VIEW_WIDTH as f32, IMPOSTOR_SIDE as f32);
    let mut atlas = vec![0u8; IMPOSTOR_SIDE * IMPOSTOR_SIDE * 4];
    let down = |y: f32| (max.y - y) / size.y * height;
    rasterize(&mut atlas, 0, parts, |p| {
        [
            (p[0] - min.x) / size.x.max(f32::EPSILON) * width,
            down(p[1]),
            p[2],
        ]
    });
    rasterize(&mut atlas, VIEW_WIDTH, parts, |p| {
        [
            (max.z - p[2]) / size.z.max(f32::EPSILON) * width,
            down(p[1]),
            p[0],
        ]
    });
    if atlas.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        return None;
    }
    dilate(&mut atlas);

    let center = (min + max) * 0.5;
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    // `(left, right)` in XZ, atlas column start and facing direction.
    let planes = [
        ([min.x, center.z], [max.x, center.z], 0.0, glam::Vec3::Z),
        ([center.x, max.z], [center.x, min.z], 0.5, glam::Vec3::X),
    ];
    for (left, right, u, facing) in planes {
        for side in [1.0, -1.0] {
            let base = vertices.len() as u32;
            // Leaning normal: lit like a crown instead of a flat wall.
            let normal = (facing * side * 0.6 + glam::Vec3::Y * 0.8)
                .normalize()
                .to_array();
            for (corner, y, du, v) in [
                (left, min.y, 0.0, 1.0),
                (right, min.y, 0.5, 1.0),
                (right, max.y, 0.5, 0.0),
                (left, max.y, 0.0, 0.0),
            ] {
                vertices.push(Vertex {
                    position: [corner[0], y, corner[1]],
                    normal,
                    uv: [u + du, v],
                    tangent: crate::engine3d::mesh::MISSING_TANGENT,
                });
            }
            let order = if side > 0.0 {
                [0, 1, 2, 0, 2, 3]
            } else {
                [0, 2, 1, 0, 3, 2]
            };
            indices.extend(order.map(|i| base + i));
        }
    }
    crate::engine3d::mesh::generate_tangents(&mut vertices, &indices);
    Some(Impostor {
        vertices,
        indices,
        rgba: atlas.into(),
    })
}
