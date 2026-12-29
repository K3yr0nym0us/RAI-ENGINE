//! Billboard ("impostor") for distant vegetation: the model is rasterized on
//! the CPU from the front and from the side into a cutout albedo atlas and a
//! normal atlas, drawn on two crossed quads lit like the real model.

use std::sync::Arc;

use crate::engine3d::config_3d::lod_policy;
use crate::engine3d::config_3d::mesh_3d::{CpuModelMeshPart, vertex_local_bounds};
use crate::engine3d::mesh::Vertex;

/// Atlas side; each of the two views uses one half of the width. It is the
/// largest side of the standard texture array, which shrinks it on lower tiers.
pub const IMPOSTOR_SIDE: usize = 1024;
const VIEW_WIDTH: usize = IMPOSTOR_SIDE / 2;
const SOURCE_MAX_SIDE: u32 = 1024;
pub const IMPOSTOR_ALPHA_CUTOFF: f32 = 0.5;

pub struct Impostor {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub rgba: Arc<[u8]>,
    /// Tangent space normals for the quads above.
    pub normals: Arc<[u8]>,
    /// Both atlases at half side, for the 512 px texture array of the low tier:
    /// resizing on upload would stall the engine thread.
    pub half: [Arc<[u8]>; 2],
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

/// Bounds size of a whole model.
pub(crate) fn model_extent(parts: &[CpuModelMeshPart]) -> glam::Vec3 {
    let (min, max) = parts
        .iter()
        .fold((glam::Vec3::MAX, glam::Vec3::MIN), |(min, max), part| {
            let (low, high) = vertex_local_bounds(&part.vertices);
            (min.min(low.into()), max.max(high.into()))
        });
    (max - min).max(glam::Vec3::ZERO)
}

/// Billboard of a whole model; `None` unless it is vegetation worth one (see
/// `lod_policy::wants_billboard`).
pub fn for_model(parts: &[CpuModelMeshPart]) -> Option<Impostor> {
    let triangles: usize = parts.iter().map(|part| part.indices.len() / 3).sum();
    if !lod_policy::wants_billboard(triangles, model_extent(parts))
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
        Some(texel) => tint(
            std::array::from_fn(|c| f32::from(texel[c]) / 255.0),
            part.color,
        ),
        None => tint([1.0; 4], part.color),
    }
}

/// 2x2 average of an `IMPOSTOR_SIDE` RGBA atlas.
fn halve(rgba: &[u8]) -> Arc<[u8]> {
    let row = IMPOSTOR_SIDE * 4;
    let mut out = Vec::with_capacity(rgba.len() / 4);
    for pair in rgba.chunks_exact(row * 2) {
        let (top, bottom) = pair.split_at(row);
        for (a, b) in top.as_chunks::<8>().0.iter().zip(bottom.as_chunks::<8>().0) {
            out.extend((0..4).map(|c| {
                let sum = [a[c], a[c + 4], b[c], b[c + 4]].map(u32::from);
                ((sum.iter().sum::<u32>() + 2) / 4) as u8
            }));
        }
    }
    out.into()
}

/// sRGB texel times the linear glTF factor, as `forward.frag` does, back in sRGB.
fn tint(texel: [f32; 4], factor: [f32; 4]) -> [f32; 4] {
    // The usual white factor needs no conversions, which run per baked pixel.
    if factor[..3] == [1.0; 3] {
        return [texel[0], texel[1], texel[2], texel[3] * factor[3]];
    }
    std::array::from_fn(|c| {
        if c == 3 {
            return texel[c] * factor[c];
        }
        let linear = if texel[c] <= 0.04045 {
            texel[c] / 12.92
        } else {
            ((texel[c] + 0.055) / 1.055).powf(2.4)
        } * factor[c];
        if linear <= 0.0031308 {
            linear * 12.92
        } else {
            1.055 * linear.powf(1.0 / 2.4) - 0.055
        }
    })
}

/// Tangent frame of a quad: the columns of the TBN that `forward.frag` builds.
struct Frame {
    tangent: glam::Vec3,
    bitangent: glam::Vec3,
    normal: glam::Vec3,
}

impl Frame {
    fn of(vertex: &Vertex) -> Self {
        let normal = glam::Vec3::from_array(vertex.normal);
        let [x, y, z, w] = vertex.tangent;
        let tangent = glam::Vec3::new(x, y, z);
        let bitangent = normal.cross(tangent) * w.signum();
        Self {
            tangent,
            bitangent,
            normal,
        }
    }

    fn encode(&self, world: glam::Vec3) -> [u8; 3] {
        [self.tangent, self.bitangent, self.normal]
            .map(|axis| ((world.dot(axis) * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8)
    }
}

/// Orthographic view: `project` maps a position to `(x, y, depth)` in pixels of
/// the view, larger depth closer to the viewer.
fn rasterize(
    atlas: &mut [u8],
    normals: &mut [u8],
    frame: &Frame,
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
                    let normal = (0..3)
                        .map(|i| glam::Vec3::from_array(corners[i].normal) * w[i])
                        .sum::<glam::Vec3>()
                        .normalize_or(frame.normal);
                    normals[pixel..pixel + 3].copy_from_slice(&frame.encode(normal));
                    normals[pixel + 3] = 255;
                }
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
            let normal = (facing * side).to_array();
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

    let (width, height) = (VIEW_WIDTH as f32, IMPOSTOR_SIDE as f32);
    let mut atlas = vec![0u8; IMPOSTOR_SIDE * IMPOSTOR_SIDE * 4];
    let mut normals = atlas.clone();
    let down = |y: f32| (max.y - y) / size.y * height;
    // Front quads start at vertex 0 (facing Z) and 8 (facing X).
    let front = Frame::of(&vertices[0]);
    rasterize(&mut atlas, &mut normals, &front, 0, parts, |p| {
        [
            (p[0] - min.x) / size.x.max(f32::EPSILON) * width,
            down(p[1]),
            p[2],
        ]
    });
    let side_frame = Frame::of(&vertices[8]);
    rasterize(
        &mut atlas,
        &mut normals,
        &side_frame,
        VIEW_WIDTH,
        parts,
        |p| {
            [
                (max.z - p[2]) / size.z.max(f32::EPSILON) * width,
                down(p[1]),
                p[0],
            ]
        },
    );
    if atlas.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        return None;
    }
    // Without this the distant mips average black into the leaves.
    let side = IMPOSTOR_SIDE as u32;
    crate::engine3d::texture::bleed_transparent(&mut atlas, side, side);
    crate::engine3d::texture::bleed_transparent(&mut normals, side, side);

    let half = [halve(&atlas), halve(&normals)];

    Some(Impostor {
        vertices,
        indices,
        rgba: atlas.into(),
        normals: normals.into(),
        half,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_material_factor_applies_in_linear_space() {
        assert!((tint([0.5, 0.5, 0.5, 1.0], [1.0; 4])[0] - 0.5).abs() < 1e-3);
        // Half the light of an sRGB 1.0 texel is about 0.735 in sRGB, not 0.5.
        let half = tint([1.0; 4], [0.5, 0.5, 0.5, 1.0]);
        assert!((half[0] - 0.735).abs() < 0.01);
    }

    #[test]
    fn baked_normals_rebuild_the_model_normal_on_the_quads() {
        let normal = glam::Vec3::new(0.3, 0.8, 0.52).normalize();
        let vertices =
            [[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 2.0, 0.0]].map(|position| Vertex {
                position,
                normal: normal.to_array(),
                uv: [0.0; 2],
                tangent: crate::engine3d::mesh::MISSING_TANGENT,
            });
        let texture = [255u8; 4];
        let impostor = bake(&[ImpostorPart {
            vertices: &vertices,
            indices: &[0, 1, 2],
            rgba: &texture,
            width: 1,
            height: 1,
            color: [1.0; 4],
            cutoff: 0.5,
        }])
        .expect("impostor");
        // Middle of the front view, as `forward.frag` decodes it.
        let at = (IMPOSTOR_SIDE / 2 * IMPOSTOR_SIDE + VIEW_WIDTH / 2) * 4;
        let texel: [f32; 3] =
            std::array::from_fn(|c| f32::from(impostor.normals[at + c]) / 255.0 * 2.0 - 1.0);
        let frame = Frame::of(&impostor.vertices[0]);
        let rebuilt =
            frame.tangent * texel[0] + frame.bitangent * texel[1] + frame.normal * texel[2];
        assert!(rebuilt.normalize().dot(normal) > 0.999, "{rebuilt:?}");
        // Image up is towards smaller v, so the green axis points up.
        assert!(frame.bitangent.y.abs() > 0.99, "{:?}", frame.bitangent);
    }
}
