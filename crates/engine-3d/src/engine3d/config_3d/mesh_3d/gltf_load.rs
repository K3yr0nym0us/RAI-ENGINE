use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use crate::engine3d::config_3d::model_asset::{self, GltfFile, MaterialTextureCpu};
use crate::engine3d::config_3d::skin_diag;
use crate::engine3d::mesh::{Vertex, upload};

use super::geometry::{
    apply_quat_to_vertices, estimate_mesh_forward_xz, forward_xz_from_node_world,
    normalize_prims_centered_height, normalize_prims_height_feet_pivot,
    normalize_vertices_height_feet_pivot, recenter_vertices_to_local_feet, resolve_mesh_forward_xz,
    upright_quat_from_vertices_bounds, vertex_bounds, vertex_local_bounds,
};
use super::texture_prep::{
    MaterialPbrCache, MaterialPbrMaps, cached_base_color_texture, full_res_gltf_material_texture,
    gltf_material_pbr, resolve_gltf_primitive_texture, upgrade_gltf_part_textures, white_pixel,
};
use super::types::{CpuModelMeshPart, GltfRawPrim, LoadedModelMesh, ModelPreloadOptions};

/// Despacha por extensión: glTF (`.glb`/`.gltf`).
/// Si `normalize_to_extent` es `Some`, centra la malla en el origen y escala al alto indicado.
pub fn load_model_file(
    gpu: &crate::engine3d::vulkan::SharedGpu,
    path: &Path,
    normalize_to_extent: Option<f32>,
) -> Result<Vec<LoadedModelMesh>, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match ext.as_str() {
        "glb" | "gltf" => {
            if let Some(extent) = normalize_to_extent {
                let file = crate::engine3d::config_3d::model_asset::import_gltf(path)?;
                load_gltf_preview_from_file(gpu, file.as_ref(), extent)
            } else {
                load_gltf(gpu, path, normalize_to_extent)
            }
        }
        "fbx" => super::super::mesh_3d_fbx::load_fbx(gpu, path, normalize_to_extent),
        other => Err(format!(
            "formato no soportado: .{other} (usa .glb, .gltf o .fbx)"
        )),
    }
}

pub fn preload_model_cpu_bundle(
    path: &Path,
    options: ModelPreloadOptions,
) -> Result<super::types::ModelPreloadCpuBundle, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match ext.as_str() {
        "glb" | "gltf" => {
            let file = model_asset::import_gltf(path)?;
            // Un solo parseo del glTF: las dos variantes (editor y
            // `::play_character` a 1,7 m) normalizan una copia de las mismas
            // estructuras internas en vez de recorrer el archivo otra vez.
            let parsed = if model_asset::gltf_needs_model_asset(file.as_ref()) {
                let label = path.file_name().and_then(|n| n.to_str()).unwrap_or("model");
                match model_asset::parse_gltf_model(file.as_ref()) {
                    Some(parsed) => Some(parsed),
                    None => {
                        skin_diag::log_skinned_unavailable(label, "parse_gltf_model devolvi� None");
                        None
                    }
                }
            } else {
                None
            };
            // Una sola cach� por importaci�n: la variante `::play_character` reusa
            // los mapas PBR ya decodificados del editor (mismo asset, sin repetir
            // decode + cadenas de mips).
            let mut pbr_cache = MaterialPbrCache::default();
            let anim_asset = parsed
                .as_ref()
                .and_then(|parsed| model_asset::finish_gltf_model(parsed.clone(), None))
                .map(Arc::new);
            let mut parts =
                gltf_cpu_parts(file.as_ref(), anim_asset.as_deref(), None, &mut pbr_cache)?;
            upgrade_gltf_part_textures(file.as_ref(), &mut parts);
            let play_parts = if options.warm_play_character {
                let play_extent =
                    crate::engine3d::config_3d::character_anchor::PLAY_CHARACTER_BODY_HEIGHT;
                let play_asset = parsed
                    .and_then(|parsed| model_asset::finish_gltf_model(parsed, Some(play_extent)))
                    .map(Arc::new);
                let mut play = gltf_cpu_parts(
                    file.as_ref(),
                    play_asset.as_deref(),
                    Some(play_extent),
                    &mut pbr_cache,
                )?;
                upgrade_gltf_part_textures(file.as_ref(), &mut play);
                Some(play)
            } else {
                None
            };
            Ok((parts, anim_asset, play_parts))
        }
        "fbx" => {
            let parts = super::super::mesh_3d_fbx::load_fbx_cpu(path, None)?;
            let play_parts = if options.warm_play_character {
                Some(super::super::mesh_3d_fbx::load_fbx_cpu(
                    path,
                    Some(crate::engine3d::config_3d::character_anchor::PLAY_CHARACTER_BODY_HEIGHT),
                )?)
            } else {
                None
            };
            let anim_asset = model_asset::load_model_asset(path, None);
            Ok((parts, anim_asset, play_parts))
        }
        other => Err(format!(
            "formato no soportado: .{other} (usa .glb, .gltf o .fbx)"
        )),
    }
}

fn read_gltf_primitive(
    primitive: &gltf::Primitive,
    world: glam::Mat4,
    buffers: &[gltf::buffer::Data],
    material_textures: &HashMap<u32, Arc<MaterialTextureCpu>>,
    material_albedos: &HashMap<usize, gltf::image::Data>,
    albedo_cache: &mut HashMap<usize, Arc<MaterialTextureCpu>>,
    pbr_cache: &mut MaterialPbrCache,
    file_for_maps: Option<&model_asset::GltfFile>,
) -> Result<GltfRawPrim, String> {
    use glam::{Mat3, Vec3};
    log::debug!(
        "[GLTF] Leyendo primitiva (material {:?})",
        primitive.material().index()
    );

    let reader = primitive.reader(|buf| Some(&buffers[buf.index()]));

    let positions: Vec<[f32; 3]> = reader
        .read_positions()
        .ok_or_else(|| "primitiva sin posiciones".to_string())?
        .collect();

    let normals: Vec<[f32; 3]> = reader
        .read_normals()
        .map(|n| n.collect())
        .unwrap_or_else(|| vec![[0.0, 1.0, 0.0]; positions.len()]);

    let uvs: Vec<[f32; 2]> = reader
        .read_tex_coords(0)
        .map(|tc| tc.into_f32().collect())
        .unwrap_or_else(|| vec![[0.0, 0.0]; positions.len()]);

    let tangents: Option<Vec<[f32; 4]>> = reader.read_tangents().map(|t| t.collect());

    let indices: Vec<u32> = reader
        .read_indices()
        .map(|i| i.into_u32().collect())
        .unwrap_or_else(|| (0..positions.len() as u32).collect());

    // Para normales: usar la 3x3 del mundo y normalizar. Para rotación pura o
    // escala uniforme es exacto; con escala no uniforme queda algo distorsionado
    // pero aceptable (alternativa correcta sería inverse-transpose).
    let world3 = Mat3::from_mat4(world);

    let mut vertices: Vec<Vertex> = positions
        .into_iter()
        .enumerate()
        .map(|(i, pos)| {
            let norm = normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]);
            let uv = uvs.get(i).copied().unwrap_or([0.0, 0.0]);
            let wp = world.transform_point3(Vec3::from(pos));
            let wn = (world3 * Vec3::from(norm)).normalize_or_zero();
            let tangent = if let Some(ts) = tangents.as_ref().and_then(|t| t.get(i).copied()) {
                let wt = (world3 * Vec3::from([ts[0], ts[1], ts[2]])).normalize_or_zero();
                [wt.x, wt.y, wt.z, ts[3]]
            } else {
                [0.0, 0.0, 0.0, 1.0]
            };
            Vertex {
                position: wp.to_array(),
                normal: wn.to_array(),
                uv,
                tangent,
            }
        })
        .collect();
    crate::engine3d::mesh::generate_tangents(&mut vertices, &indices);

    let material = primitive.material();
    let mat_idx = material.index().unwrap_or(0);
    let pbr = material.pbr_metallic_roughness();
    let roughness = pbr.roughness_factor();
    let metallic = pbr.metallic_factor();
    let ior = if metallic > 0.5 { 0.0 } else { 1.5 };
    let base_color_factor = pbr.base_color_factor();
    let emissive_factor = material.emissive_factor();
    let (alpha_mode, alpha_cutoff) = model_asset::gltf_material_alpha(material);

    let texture =
        resolve_gltf_primitive_texture(mat_idx, material_textures, material_albedos, albedo_cache);
    let maps = if let Some(file) = file_for_maps {
        pbr_cache.maps_for(file, mat_idx as u32)
    } else {
        MaterialPbrMaps::default()
    };

    log::debug!(
        "[GLTF] Primitiva lista (material {mat_idx}, verts={}, tris={}, tangentes={})",
        vertices.len(),
        indices.len() / 3,
        if tangents.is_some() {
            "del fichero"
        } else {
            "generadas"
        }
    );

    Ok(GltfRawPrim {
        vertices,
        indices,
        material_index: mat_idx as u32,
        texture,
        metallic_roughness_texture: maps.metallic_roughness,
        occlusion_texture: maps.occlusion,
        emissive_texture: maps.emissive,
        normal_texture: maps.normal,
        roughness,
        metallic,
        ior,
        base_color_factor,
        emissive_factor,
        normal_scale: maps.normal_scale,
        alpha_mode,
        alpha_cutoff,
    })
}

/// Recorre el árbol de nodos acumulando la transformación de mundo. Para cada
/// nodo con mesh, hornea esa matriz en los vértices de sus primitivas.
fn walk_gltf_node(
    node: gltf::Node,
    parent_world: glam::Mat4,
    buffers: &[gltf::buffer::Data],
    material_textures: &HashMap<u32, Arc<MaterialTextureCpu>>,
    material_albedos: &HashMap<usize, gltf::image::Data>,
    albedo_cache: &mut HashMap<usize, Arc<MaterialTextureCpu>>,
    pbr_cache: &mut MaterialPbrCache,
    file_for_maps: Option<&model_asset::GltfFile>,
    out: &mut Vec<GltfRawPrim>,
) -> Result<(), String> {
    use glam::{Mat4, Quat, Vec3};

    let local = match node.transform() {
        gltf::scene::Transform::Matrix { matrix } => Mat4::from_cols_array_2d(&matrix),
        gltf::scene::Transform::Decomposed {
            translation,
            rotation,
            scale,
        } => Mat4::from_scale_rotation_translation(
            Vec3::from(scale),
            Quat::from_array(rotation),
            Vec3::from(translation),
        ),
    };
    let world = parent_world * local;

    if let Some(mesh) = node.mesh() {
        // Una malla con skin se dibuja por paleta de joints: el transform del
        // nodo no aplica (spec glTF) y su espacio estático es el de la malla.
        // Acumular el mundo aquí la tumbaba cuando la raíz de escena traía una
        // rotación de conversión (p. ej. Sketchfab -90�X): el cuerpo quedaba
        // acostado en las piezas del editor mientras el render skinned (que
        // sí ignora el nodo) se veía derecho.
        let prim_world = if node.skin().is_some() {
            Mat4::IDENTITY
        } else {
            world
        };
        for primitive in mesh.primitives() {
            out.push(read_gltf_primitive(
                &primitive,
                prim_world,
                buffers,
                material_textures,
                material_albedos,
                albedo_cache,
                pbr_cache,
                file_for_maps,
            )?);
        }
    }

    for child in node.children() {
        walk_gltf_node(
            child,
            world,
            buffers,
            material_textures,
            material_albedos,
            albedo_cache,
            pbr_cache,
            file_for_maps,
            out,
        )?;
    }
    Ok(())
}

/// Una sola malla (nodo principal) para sustituir jugador FP - evita subir toda la escena a GPU.
pub fn load_gltf_preview_from_file(
    gpu: &crate::engine3d::vulkan::SharedGpu,
    file: &crate::engine3d::config_3d::model_asset::GltfFile,
    normalize_to_extent: f32,
) -> Result<Vec<LoadedModelMesh>, String> {
    let node_ix = crate::engine3d::config_3d::model_asset::gltf_primary_mesh_node_index(file)
        .ok_or_else(|| "el archivo glTF no contiene mallas".to_string())?;
    let scene = file
        .doc
        .default_scene()
        .or_else(|| file.doc.scenes().next())
        .ok_or_else(|| "glTF sin escena".to_string())?;
    let scene_parents = crate::engine3d::config_3d::model_asset::build_gltf_node_parents(&scene);
    let world = crate::engine3d::config_3d::model_asset::world_matrix_for_gltf_node_index(
        &file.doc,
        &scene_parents,
        node_ix,
    );
    let node = file
        .doc
        .nodes()
        .nth(node_ix)
        .ok_or_else(|| "nodo glTF inválido".to_string())?;
    let mesh = node.mesh().ok_or_else(|| "nodo sin mesh".to_string())?;

    let mut vertices: Vec<Vertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut rgba = white_pixel().0;
    let mut tex_w = 1u32;
    let mut tex_h = 1u32;

    let mut albedo_cache: HashMap<usize, Arc<MaterialTextureCpu>> = HashMap::new();
    let mut pbr_cache = MaterialPbrCache::default();
    for primitive in mesh.primitives() {
        let prim = read_gltf_primitive(
            &primitive,
            world,
            &file.buffers,
            &file.material_textures,
            &file.material_smallest_albedos,
            &mut albedo_cache,
            &mut pbr_cache,
            Some(file),
        )?;
        let base = vertices.len() as u32;
        vertices.extend(prim.vertices);
        indices.extend(prim.indices.iter().map(|i| i + base));
        if tex_w <= 1 && prim.texture.width > 1 {
            // Vista previa: la textura real del material a resolución completa
            // para que el modelo suelto respete el tier global.
            let texture = cached_base_color_texture(file, prim.material_index)
                .or_else(|| full_res_gltf_material_texture(file, prim.material_index))
                .unwrap_or_else(|| Arc::clone(&prim.texture));
            rgba = texture.effective_rgba().to_vec();
            tex_w = texture.width;
            tex_h = texture.height;
        }
    }

    if vertices.is_empty() {
        return Err("el archivo glTF no contiene geometría".into());
    }

    let (min, max) = vertex_bounds(&vertices);
    let sample: Vec<glam::Vec3> = vertices
        .iter()
        .map(|v| glam::Vec3::from_array(v.position))
        .collect();
    let upright = upright_quat_from_vertices_bounds(min, max, &sample);
    apply_quat_to_vertices(&mut vertices, upright);
    // Jugador FP: pies en Y=0 (cápsula de colisión).
    normalize_vertices_height_feet_pivot(&mut vertices, normalize_to_extent);
    recenter_vertices_to_local_feet(&mut vertices);
    let meta_fwd = forward_xz_from_node_world(world);
    let est_fwd = estimate_mesh_forward_xz(&vertices);
    let forward_xz = resolve_mesh_forward_xz(meta_fwd, est_fwd);

    let local_bounds = vertex_local_bounds(&vertices);

    Ok(vec![LoadedModelMesh {
        mesh: upload(gpu, &vertices, &indices, "gltf-preview", None),
        rgba,
        width: tex_w,
        height: tex_h,
        forward_xz,
        local_bounds,
    }])
}

fn load_gltf(
    gpu: &crate::engine3d::vulkan::SharedGpu,
    path: &Path,
    normalize_to_extent: Option<f32>,
) -> Result<Vec<LoadedModelMesh>, String> {
    use glam::Mat4;

    let file = model_asset::import_gltf(path)?;
    let doc = &file.doc;
    let buffers = &file.buffers;
    let material_albedos = &file.material_smallest_albedos;
    let material_textures = &file.material_textures;

    let mut prims: Vec<GltfRawPrim> = Vec::new();
    let mut albedo_cache: HashMap<usize, Arc<MaterialTextureCpu>> = HashMap::new();
    let mut pbr_cache = MaterialPbrCache::default();

    // Preferir la escena por defecto; si no hay escenas (raro), caer a iterar
    // meshes con matriz identidad para no romper archivos antiguos.
    if let Some(scene) = doc.default_scene().or_else(|| doc.scenes().next()) {
        for root in scene.nodes() {
            walk_gltf_node(
                root,
                Mat4::IDENTITY,
                buffers,
                material_textures,
                material_albedos,
                &mut albedo_cache,
                &mut pbr_cache,
                Some(file.as_ref()),
                &mut prims,
            )?;
        }
    } else {
        for mesh in doc.meshes() {
            for primitive in mesh.primitives() {
                prims.push(read_gltf_primitive(
                    &primitive,
                    Mat4::IDENTITY,
                    buffers,
                    material_textures,
                    material_albedos,
                    &mut albedo_cache,
                    &mut pbr_cache,
                    Some(file.as_ref()),
                )?);
            }
        }
    }

    if prims.is_empty() {
        return Err("el archivo glTF no contiene mallas".into());
    }

    if let Some(extent) = normalize_to_extent {
        // Un solo factor y pivote para todo el modelo: normalizar cada primitiva
        // por separado deformaba personajes con varias mallas/skins.
        normalize_prims_centered_height(&mut prims, extent);
    }

    let mut meshes = Vec::with_capacity(prims.len());
    let mut texture_cache: HashMap<u32, Arc<MaterialTextureCpu>> = HashMap::new();
    for p in prims {
        let texture = texture_cache.entry(p.material_index).or_insert_with(|| {
            cached_base_color_texture(file.as_ref(), p.material_index)
                .or_else(|| full_res_gltf_material_texture(file.as_ref(), p.material_index))
                .unwrap_or_else(|| Arc::clone(&p.texture))
        });
        let forward_xz = estimate_mesh_forward_xz(&p.vertices);
        let local_bounds = vertex_local_bounds(&p.vertices);
        meshes.push(LoadedModelMesh {
            mesh: upload(gpu, &p.vertices, &p.indices, "gltf-mesh", None),
            rgba: texture.effective_rgba().to_vec(),
            width: texture.width,
            height: texture.height,
            forward_xz,
            local_bounds,
        });
    }
    Ok(meshes)
}

/// Partes estáticas (editor/play) desde el bind pose skinned del `ModelAsset`.
///
/// Reproduce la paleta del render skinned (`N � global � geometry_to_bone � N?�`)
/// para que la malla estática quede en el mismo sitio que la animada.
fn cpu_parts_from_skinned_asset(
    file: &GltfFile,
    asset: &model_asset::ModelAsset,
    pbr_cache: &mut MaterialPbrCache,
) -> Vec<CpuModelMeshPart> {
    use glam::{Mat3, Mat4, Vec3};

    let inv_norm = asset.mesh_normalize.inverse();
    let mut albedo_cache: HashMap<usize, Arc<MaterialTextureCpu>> = HashMap::new();
    let mut out = Vec::with_capacity(asset.parts.len());
    // Los mapas PBR (imágenes 2K/4K) se decodifican en paralelo antes del
    // recorrido serial de piezas; cada material los pide una sola vez.
    let mut material_indices: Vec<u32> =
        asset.parts.iter().map(|part| part.material_index).collect();
    material_indices.sort_unstable();
    material_indices.dedup();
    pbr_cache.preload(file, &material_indices);
    log::debug!(
        "[GLTF] Convirtiendo partes skinned a CPU: {} partes",
        asset.parts.len()
    );
    for (part_i, part) in asset.parts.iter().enumerate() {
        if part.mesh.vertices.is_empty() {
            continue;
        }
        // Piezas cuya IBM no está poblada para sus joints (props rígidos anclados a
        // nodos sin skin) colapsarían al origen: se descartan para que el llamador
        // conserve el recorrido de nodos original.
        let palette_usable = part.mesh.vertices.iter().all(|v| {
            (0..4).all(|slot| {
                v.weights[slot] <= 1e-8
                    || part
                        .inverse_bind
                        .get(v.joints[slot] as usize)
                        .is_some_and(model_asset::gltf_ibm_is_populated)
            })
        });
        if !palette_usable {
            continue;
        }
        let globals =
            model_asset::gltf_skinned_part_globals_for_palette(asset, part, &asset.bind_local);
        let joint_count = asset.joint_names.len().max(globals.len());
        let mut palette: Vec<Mat4> = vec![Mat4::IDENTITY; joint_count];
        for (ji, global) in globals.iter().enumerate() {
            let g2b = Mat4::from_cols_array_2d(&part.inverse_bind[ji]);
            palette[ji] = asset.mesh_normalize * *global * g2b * inv_norm;
        }

        let mut vertices = Vec::with_capacity(part.mesh.vertices.len());
        for v in &part.mesh.vertices {
            let position = model_asset::skinned_vertex_position(&palette, v);
            let mut normal = Vec3::ZERO;
            for slot in 0..4 {
                let weight = v.weights[slot];
                if weight <= 1e-8 {
                    continue;
                }
                let Some(matrix) = palette.get(v.joints[slot] as usize) else {
                    continue;
                };
                normal += Mat3::from_mat4(*matrix) * Vec3::from_array(v.normal) * weight;
            }
            let normal = normal.normalize_or_zero();
            let mut tangent = Vec3::ZERO;
            for slot in 0..4 {
                let weight = v.weights[slot];
                if weight <= 1e-8 {
                    continue;
                }
                let Some(matrix) = palette.get(v.joints[slot] as usize) else {
                    continue;
                };
                tangent += Mat3::from_mat4(*matrix)
                    * Vec3::from_array([v.tangent[0], v.tangent[1], v.tangent[2]])
                    * weight;
            }
            let tangent = tangent.normalize_or_zero();
            let tangent = if tangent.length_squared() > 1e-8 {
                [tangent.x, tangent.y, tangent.z, v.tangent[3]]
            } else {
                v.tangent
            };
            vertices.push(Vertex {
                position: position.to_array(),
                normal: if normal.length_squared() > 1e-8 {
                    normal.to_array()
                } else {
                    v.normal
                },
                uv: v.uv,
                tangent,
            });
        }

        let material_index = part.material_index;
        let (roughness, metallic, ior, base_color_factor, emissive_factor) =
            gltf_material_pbr(file, material_index);
        let texture = resolve_gltf_primitive_texture(
            material_index as usize,
            &file.material_textures,
            &file.material_smallest_albedos,
            &mut albedo_cache,
        );
        let maps = pbr_cache.maps_for(file, material_index);
        out.push(CpuModelMeshPart {
            forward_xz: estimate_mesh_forward_xz(&vertices),
            local_bounds: vertex_local_bounds(&vertices),
            vertices,
            indices: part.mesh.indices.clone(),
            lods: [None, None],
            impostor: None,
            material_index,
            texture,
            metallic_roughness_texture: maps.metallic_roughness,
            occlusion_texture: maps.occlusion,
            emissive_texture: maps.emissive,
            normal_texture: maps.normal,
            roughness,
            metallic,
            ior,
            base_color_factor,
            emissive_factor,
            normal_scale: maps.normal_scale,
            alpha_mode: part.alpha_mode,
            alpha_cutoff: part.alpha_cutoff,
        });
        log::debug!(
            "[GLTF] Parte skinned {part_i} lista (material {material_index}, verts={})",
            out.last().map(|p| p.vertices.len()).unwrap_or(0)
        );
    }
    log::debug!(
        "[GLTF] Conversión skinned->CPU completada: {} partes",
        out.len()
    );
    out
}

pub fn load_gltf_cpu_from_file(
    file: &GltfFile,
    normalize_to_extent: Option<f32>,
) -> Result<Vec<CpuModelMeshPart>, String> {
    // GLB con skinning: el bind pose es la única colocación válida de las piezas.
    // Los nodos de malla pueden colgar fuera del esqueleto y no llevar la transform
    // que las sitúa (p. ej. export FBXglTF de Sketchfab: pelo en el origen, arma
    // desplazada), así que se evalúa con la misma paleta que dibuja el skinning.
    let asset = if model_asset::gltf_needs_model_asset(file) {
        model_asset::load_model_asset_from_gltf(file, normalize_to_extent)
    } else {
        None
    };
    let mut pbr_cache = MaterialPbrCache::default();
    gltf_cpu_parts(file, asset.as_deref(), normalize_to_extent, &mut pbr_cache)
}

/// Primitivas de malla alcanzables desde la escena (mismo criterio que `walk_gltf_node`).
fn scene_mesh_primitive_count(doc: &gltf::Document) -> usize {
    fn walk(node: gltf::Node, out: &mut usize) {
        if let Some(mesh) = node.mesh() {
            *out += mesh.primitives().count();
        }
        for child in node.children() {
            walk(child, out);
        }
    }
    let mut count = 0usize;
    if let Some(scene) = doc.default_scene().or_else(|| doc.scenes().next()) {
        for root in scene.nodes() {
            walk(root, &mut count);
        }
    } else {
        for mesh in doc.meshes() {
            count += mesh.primitives().count();
        }
    }
    count
}

fn gltf_cpu_parts(
    file: &GltfFile,
    asset: Option<&model_asset::ModelAsset>,
    normalize_to_extent: Option<f32>,
    pbr_cache: &mut MaterialPbrCache,
) -> Result<Vec<CpuModelMeshPart>, String> {
    use glam::Mat4;

    if let Some(asset) = asset {
        // Solo se sustituye la colocación estática si el `ModelAsset` cubre todas las
        // primitivas de la escena. Si descartó mallas rígidas (kits de armas sin skin)
        // el recorrido de nodos es la única fuente completa.
        let parts = cpu_parts_from_skinned_asset(file, asset, pbr_cache);
        if !parts.is_empty() && parts.len() >= scene_mesh_primitive_count(&file.doc) {
            return Ok(parts);
        }
    }

    let doc = &file.doc;
    let buffers = &file.buffers;
    let material_albedos = &file.material_smallest_albedos;
    let material_textures = &file.material_textures;

    let mut prims: Vec<GltfRawPrim> = Vec::new();
    let mut albedo_cache: HashMap<usize, Arc<MaterialTextureCpu>> = HashMap::new();

    if let Some(scene) = doc.default_scene().or_else(|| doc.scenes().next()) {
        for root in scene.nodes() {
            walk_gltf_node(
                root,
                Mat4::IDENTITY,
                buffers,
                material_textures,
                material_albedos,
                &mut albedo_cache,
                pbr_cache,
                Some(file),
                &mut prims,
            )?;
        }
    } else {
        for mesh in doc.meshes() {
            for primitive in mesh.primitives() {
                prims.push(read_gltf_primitive(
                    &primitive,
                    Mat4::IDENTITY,
                    buffers,
                    material_textures,
                    material_albedos,
                    &mut albedo_cache,
                    pbr_cache,
                    Some(file),
                )?);
            }
        }
    }

    if prims.is_empty() {
        return Err("el archivo glTF no contiene mallas".into());
    }

    if let Some(extent) = normalize_to_extent {
        // Un solo factor y pivote para todo el modelo: normalizar cada parte por
        // separado (altura 1.7 y recentrado propios) deforma personajes con
        // varias mallas/skins - el skinning las coloca con escalas distintas.
        normalize_prims_height_feet_pivot(&mut prims, extent);
    }

    Ok(prims
        .into_iter()
        .map(|p| CpuModelMeshPart {
            forward_xz: estimate_mesh_forward_xz(&p.vertices),
            local_bounds: vertex_local_bounds(&p.vertices),
            vertices: p.vertices,
            indices: p.indices,
            lods: [None, None],
            impostor: None,
            material_index: p.material_index,
            texture: p.texture,
            metallic_roughness_texture: p.metallic_roughness_texture,
            occlusion_texture: p.occlusion_texture,
            emissive_texture: p.emissive_texture,
            normal_texture: p.normal_texture,
            roughness: p.roughness,
            metallic: p.metallic,
            ior: p.ior,
            base_color_factor: p.base_color_factor,
            emissive_factor: p.emissive_factor,
            normal_scale: p.normal_scale,
            alpha_mode: p.alpha_mode,
            alpha_cutoff: p.alpha_cutoff,
        })
        .collect())
}
