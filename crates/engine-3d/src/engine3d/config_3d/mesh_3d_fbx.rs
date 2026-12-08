use std::path::Path;
use std::sync::Arc;

use super::mesh_3d::{
    CpuModelMeshPart, LoadedModelMesh, estimate_mesh_forward_xz,
    normalize_vertices_height_feet_pivot, vertex_local_bounds,
};
use crate::engine3d::config_3d::model_asset::MaterialTextureCpu;
use crate::engine3d::mesh::{Vertex, upload};
use crate::engine3d::vulkan::SharedGpu;

fn white_pixel() -> (Vec<u8>, u32, u32) {
    (vec![255, 255, 255, 255], 1, 1)
}

fn decode_image_bytes(bytes: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let img = image::load_from_memory(bytes).ok()?;
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    Some((rgba.into_raw(), w, h))
}

fn load_image_path(path: &Path) -> (Vec<u8>, u32, u32) {
    match image::open(path) {
        Ok(img) => {
            let rgba = img.to_rgba8();
            let (w, h) = (rgba.width(), rgba.height());
            (rgba.into_raw(), w, h)
        }
        Err(_) => white_pixel(),
    }
}

fn linear_to_srgb_byte(x: f32) -> u8 {
    let x = x.clamp(0.0, 1.0);
    let srgb = if x <= 0.0031308 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    };
    (srgb.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn encode_linear_data_rgba_as_srgb_bytes(mut rgba: Vec<u8>) -> Vec<u8> {
    for px in rgba.as_chunks_mut::<4>().0 {
        px[0] = linear_to_srgb_byte(px[0] as f32 / 255.0);
        px[1] = linear_to_srgb_byte(px[1] as f32 / 255.0);
        px[2] = linear_to_srgb_byte(px[2] as f32 / 255.0);
    }
    rgba
}

fn texture_to_material(
    texture: &ufbx::Texture,
    fbx_dir: &Path,
    encode_linear_data: bool,
) -> Arc<MaterialTextureCpu> {
    let (mut rgba, width, height) = texture_rgba(texture, fbx_dir);
    if encode_linear_data {
        rgba = encode_linear_data_rgba_as_srgb_bytes(rgba);
    }
    Arc::new(MaterialTextureCpu {
        rgba: Arc::from(rgba.into_boxed_slice()),
        width,
        height,
        layer_mips: None,
        encoded_chain: None,
    })
}

fn ufbx_matrix_to_mat4(m: &ufbx::Matrix) -> glam::Mat4 {
    glam::Mat4::from_cols(
        glam::Vec4::new(m.m00 as f32, m.m10 as f32, m.m20 as f32, 0.0),
        glam::Vec4::new(m.m01 as f32, m.m11 as f32, m.m21 as f32, 0.0),
        glam::Vec4::new(m.m02 as f32, m.m12 as f32, m.m22 as f32, 0.0),
        glam::Vec4::new(m.m03 as f32, m.m13 as f32, m.m23 as f32, 1.0),
    )
}

fn push_fbx_mesh_triangles(
    mesh: &ufbx::Mesh,
    world: glam::Mat4,
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
) {
    use glam::{Mat3, Vec3};

    let mut tri_indices = vec![0u32; mesh.max_face_triangles * 3];
    let world3 = Mat3::from_mat4(world);
    // ufbx solo expone tangentes si el FBX las trae: sin este chequeo,
    // `get_vertex_vec3` hace panic sobre un stream vacío.
    let has_authored_tangents = mesh.vertex_tangent.exists && mesh.vertex_bitangent.exists;

    let face_iter: Box<dyn Iterator<Item = u32>> = if !mesh.material_parts.is_empty() {
        Box::new(
            mesh.material_parts
                .iter()
                .flat_map(|part| part.face_indices.iter().copied()),
        )
    } else {
        Box::new((0..mesh.faces.len() as u32).collect::<Vec<_>>().into_iter())
    };

    for face_index in face_iter {
        let face = mesh.faces[face_index as usize];
        let num_tris = mesh.triangulate_face(&mut tri_indices, face);
        let corner_count = num_tris as usize * 3;
        for &index in &tri_indices[..corner_count] {
            let ix = index as usize;
            let pos = ufbx::get_vertex_vec3(&mesh.vertex_position, ix);
            let norm = ufbx::get_vertex_vec3(&mesh.vertex_normal, ix);
            let uv = ufbx::get_vertex_vec2(&mesh.vertex_uv, ix);
            let wp = world.transform_point3(Vec3::new(pos.x as f32, pos.y as f32, pos.z as f32));
            let wn = (world3 * Vec3::new(norm.x as f32, norm.y as f32, norm.z as f32))
                .normalize_or_zero();
            // Tangente/bitangente autorales en espacio de mundo. Sin ellas queda
            // MISSING_TANGENT y MikkTSpace las genera después.
            let tangent = if has_authored_tangents {
                let tang = ufbx::get_vertex_vec3(&mesh.vertex_tangent, ix);
                let bitang = ufbx::get_vertex_vec3(&mesh.vertex_bitangent, ix);
                let wt = world3 * Vec3::new(tang.x as f32, tang.y as f32, tang.z as f32);
                let wb = world3 * Vec3::new(bitang.x as f32, bitang.y as f32, bitang.z as f32);
                crate::engine3d::mesh::tangent_from_bitangent(
                    wt.to_array(),
                    wb.to_array(),
                    wn.to_array(),
                )
            } else {
                crate::engine3d::mesh::MISSING_TANGENT
            };
            vertices.push(Vertex {
                position: wp.to_array(),
                normal: wn.to_array(),
                uv: [uv.x as f32, uv.y as f32],
                tangent,
            });
            indices.push(vertices.len() as u32 - 1);
        }
    }
}

pub fn load_fbx(
    gpu: &SharedGpu,
    path: &Path,
    normalize_to_extent: Option<f32>,
) -> Result<Vec<LoadedModelMesh>, String> {
    let opts = ufbx::LoadOpts {
        generate_missing_normals: true,
        load_external_files: true,
        target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
        target_unit_meters: 1.0,
        space_conversion: ufbx::SpaceConversion::ModifyGeometry,
        ..Default::default()
    };

    let scene = ufbx::load_file(
        path.to_str()
            .ok_or_else(|| "ruta FBX no válida (UTF-8)".to_string())?,
        opts,
    )
    .map_err(|e| format!("fbx error: {e:?}"))?;

    let fbx_dir = path.parent().unwrap_or_else(|| Path::new("."));

    let mut vertices: Vec<Vertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut rgba = white_pixel().0;
    let mut tex_w = 1u32;
    let mut tex_h = 1u32;
    let mut texture_picked = false;

    for node in scene.nodes.iter() {
        let Some(mesh_ref) = node.mesh.as_ref() else {
            continue;
        };
        let mesh: &ufbx::Mesh = mesh_ref.as_ref();

        if !texture_picked
            && let Some(mat) = mesh.materials.first().map(|m| m.as_ref())
            && let Some(tex) = texture_from_material(mat)
        {
            let (r, w, h) = texture_rgba(tex, fbx_dir);
            rgba = r;
            tex_w = w;
            tex_h = h;
            texture_picked = true;
        }

        let world = ufbx_matrix_to_mat4(&node.geometry_to_world);
        push_fbx_mesh_triangles(mesh, world, &mut vertices, &mut indices);
    }

    if vertices.is_empty() {
        return Err("el archivo FBX no contiene mallas".into());
    }

    normalize_vertices_height_feet_pivot(&mut vertices, normalize_to_extent.unwrap_or(1.8));
    crate::engine3d::mesh::generate_tangents(&mut vertices, &indices);
    let local_bounds = vertex_local_bounds(&vertices);
    let meta = crate::engine3d::config_3d::fbx_facing::forward_xz_from_ufbx_front(
        scene.settings.axes.front,
    );
    let est = estimate_mesh_forward_xz(&vertices);
    let forward_xz = crate::engine3d::config_3d::fbx_facing::resolve_fbx_forward_xz(meta, est);

    Ok(vec![LoadedModelMesh {
        mesh: upload(gpu, &vertices, &indices, "fbx-mesh", None),
        rgba,
        width: tex_w,
        height: tex_h,
        forward_xz,
        local_bounds,
    }])
}

fn compose_metallic_roughness_texture(
    fbx_dir: &Path,
    roughness_tex: Option<&ufbx::Texture>,
    metalness_tex: Option<&ufbx::Texture>,
) -> Option<Arc<MaterialTextureCpu>> {
    let (r_rgba, rw, rh) = roughness_tex.map(|t| texture_rgba(t, fbx_dir))?;
    let (m_rgba, mw, mh) = metalness_tex
        .map(|t| texture_rgba(t, fbx_dir))
        .unwrap_or_else(|| (vec![255, 255, 255, 255], rw, rh));
    let w = rw.max(mw);
    let h = rh.max(mh);
    let sample = |rgba: &[u8], sw: u32, sh: u32, x: u32, y: u32, c: usize| -> u8 {
        let sx = ((x as u64 * sw as u64) / w as u64).min(sw as u64 - 1) as u32;
        let sy = ((y as u64 * sh as u64) / h as u64).min(sh as u64 - 1) as u32;
        rgba[((sy * sw + sx) * 4) as usize + c]
    };
    let mut out = vec![255u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            // glTF packed MR: G=roughness, B=metallic. Store as linear-data-in-srgb-image.
            let rough = sample(&r_rgba, rw, rh, x, y, 0) as f32 / 255.0;
            let metal = sample(&m_rgba, mw, mh, x, y, 0) as f32 / 255.0;
            out[i] = 255;
            out[i + 1] = linear_to_srgb_byte(rough);
            out[i + 2] = linear_to_srgb_byte(metal);
            out[i + 3] = 255;
        }
    }
    Some(Arc::new(MaterialTextureCpu {
        rgba: Arc::from(out.into_boxed_slice()),
        width: w,
        height: h,
        layer_mips: None,
        encoded_chain: None,
    }))
}

pub fn load_fbx_cpu(
    path: &Path,
    normalize_to_extent: Option<f32>,
) -> Result<Vec<CpuModelMeshPart>, String> {
    let opts = ufbx::LoadOpts {
        generate_missing_normals: true,
        load_external_files: true,
        target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
        target_unit_meters: 1.0,
        space_conversion: ufbx::SpaceConversion::ModifyGeometry,
        ..Default::default()
    };

    let scene = ufbx::load_file(
        path.to_str()
            .ok_or_else(|| "ruta FBX no válida (UTF-8)".to_string())?,
        opts,
    )
    .map_err(|e| format!("fbx error: {e:?}"))?;

    let fbx_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut rgba = white_pixel().0;
    let mut tex_w = 1u32;
    let mut tex_h = 1u32;
    let mut texture_picked = false;
    let mut roughness = 0.5;
    let mut metallic = 0.0;
    let mut base_color_factor = [1.0f32, 1.0, 1.0, 1.0];
    let mut emissive_factor = [0.0f32, 0.0, 0.0];
    let mut metallic_roughness_texture: Option<Arc<MaterialTextureCpu>> = None;
    let mut occlusion_texture: Option<Arc<MaterialTextureCpu>> = None;
    let mut emissive_texture: Option<Arc<MaterialTextureCpu>> = None;
    let mut normal_texture: Option<Arc<MaterialTextureCpu>> = None;

    for node in scene.nodes.iter() {
        let Some(mesh_ref) = node.mesh.as_ref() else {
            continue;
        };
        let mesh: &ufbx::Mesh = mesh_ref.as_ref();

        if let Some(mat) = mesh.materials.first().map(|m| m.as_ref()) {
            if !texture_picked && let Some(tex) = texture_from_material(mat) {
                let (r, w, h) = texture_rgba(tex, fbx_dir);
                rgba = r;
                tex_w = w;
                tex_h = h;
                texture_picked = true;
            }
            roughness = mat.pbr.roughness.value_vec4.x as f32;
            metallic = mat.pbr.metalness.value_vec4.x as f32;
            let bc = mat.pbr.base_color.value_vec4;
            base_color_factor = [bc.x as f32, bc.y as f32, bc.z as f32, bc.w as f32];
            let em = mat.pbr.emission_color.value_vec4;
            emissive_factor = [em.x as f32, em.y as f32, em.z as f32];

            if metallic_roughness_texture.is_none() {
                let rtex = mat.pbr.roughness.texture.as_ref().map(|t| t.as_ref());
                let mtex = mat.pbr.metalness.texture.as_ref().map(|t| t.as_ref());
                metallic_roughness_texture =
                    compose_metallic_roughness_texture(fbx_dir, rtex, mtex);
            }
            if occlusion_texture.is_none() {
                occlusion_texture = mat
                    .pbr
                    .ambient_occlusion
                    .texture
                    .as_ref()
                    .map(|t| texture_to_material(t.as_ref(), fbx_dir, true));
            }
            if emissive_texture.is_none() {
                emissive_texture = mat
                    .pbr
                    .emission_color
                    .texture
                    .as_ref()
                    .or(mat.fbx.emission_color.texture.as_ref())
                    .map(|t| texture_to_material(t.as_ref(), fbx_dir, false));
            }
            if normal_texture.is_none() {
                normal_texture = mat
                    .pbr
                    .normal_map
                    .texture
                    .as_ref()
                    .or(mat.fbx.normal_map.texture.as_ref())
                    .or(mat.fbx.bump.texture.as_ref())
                    .map(|t| texture_to_material(t.as_ref(), fbx_dir, true));
            }
        }

        let world = ufbx_matrix_to_mat4(&node.geometry_to_world);
        push_fbx_mesh_triangles(mesh, world, &mut vertices, &mut indices);
    }

    if vertices.is_empty() {
        return Err("el archivo FBX no contiene mallas".into());
    }

    normalize_vertices_height_feet_pivot(&mut vertices, normalize_to_extent.unwrap_or(1.8));
    crate::engine3d::mesh::generate_tangents(&mut vertices, &indices);

    let ior = if metallic > 0.5 { 0.0 } else { 1.5 };

    Ok(vec![CpuModelMeshPart {
        forward_xz: estimate_mesh_forward_xz(&vertices),
        local_bounds: vertex_local_bounds(&vertices),
        vertices,
        indices,
        lods: [None, None],
        material_index: 0,
        texture: Arc::new(MaterialTextureCpu {
            rgba: Arc::from(rgba.into_boxed_slice()),
            width: tex_w,
            height: tex_h,
            layer_mips: None,
            encoded_chain: None,
        }),
        metallic_roughness_texture,
        occlusion_texture,
        emissive_texture,
        normal_texture,
        roughness,
        metallic,
        ior,
        base_color_factor,
        emissive_factor,
    }])
}

fn texture_from_material(material: &ufbx::Material) -> Option<&ufbx::Texture> {
    if material.pbr.base_color.texture_enabled
        && let Some(tex) = material.pbr.base_color.texture.as_ref()
    {
        return Some(tex.as_ref());
    }
    if material.fbx.diffuse_color.texture_enabled
        && let Some(tex) = material.fbx.diffuse_color.texture.as_ref()
    {
        return Some(tex.as_ref());
    }
    material
        .textures
        .first()
        .map(|entry| entry.texture.as_ref())
}

fn texture_rgba(texture: &ufbx::Texture, fbx_dir: &Path) -> (Vec<u8>, u32, u32) {
    if !texture.content.is_empty()
        && let Some(decoded) = decode_image_bytes(&texture.content)
    {
        return decoded;
    }

    for name in [
        texture.absolute_filename.as_ref(),
        texture.filename.as_ref(),
        texture.relative_filename.as_ref(),
    ] {
        if name.is_empty() {
            continue;
        }
        let path = Path::new(name);
        let resolved = if path.is_absolute() {
            path.to_path_buf()
        } else {
            fbx_dir.join(path)
        };
        if resolved.is_file() {
            return load_image_path(&resolved);
        }
    }

    white_pixel()
}
