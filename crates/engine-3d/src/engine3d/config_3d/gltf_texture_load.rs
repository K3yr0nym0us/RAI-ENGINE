// Política de texturas embebidas en glTF/GLB (carga en editor + catálogo por material).

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Cursor, Seek};
use std::path::{Path, PathBuf};

use base64::Engine as _;
use gltf::image::Source;
use image::{DynamicImage, GenericImageView, ImageReader};
use rayon::prelude::*;

use crate::engine3d::assets::image_decode;

/// Dimensiones leyendo solo la cabecera a través del decoder de `image` (sin decodificar píxeles).
///
/// `with_guessed_format` detecta el formato por magic bytes, así que cubre PNG/JPEG/WebP y
/// cualquier formato añadido a la crate. Devuelve `None` si el formato no se reconoce.
fn dimensions_via_image_reader<R: BufRead + Seek>(reader: R) -> Option<(u32, u32)> {
    let mut reader = ImageReader::new(reader).with_guessed_format().ok()?;
    reader.limits(image_decode::decode_limits());
    let (w, h) = reader.into_dimensions().ok()?;
    (w > 0 && h > 0).then_some((w, h))
}

/// Fallback temporal: dimensiones aproximadas leyendo solo cabecera JPEG/PNG (sin decodificar píxeles).
///
/// Se conserva un tiempo para formatos poco comunes que `image` no detecte; retirar en un commit posterior.
pub fn peek_encoded_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() >= 24 && bytes[0] == 0x89 && bytes[1..4] == *b"PNG" {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        return (w > 0 && h > 0).then_some((w, h));
    }
    if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        let mut i = 2usize;
        while i + 9 < bytes.len() {
            if bytes[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = bytes[i + 1];
            if (0xC0..=0xC3).contains(&marker) || (0xC5..=0xC7).contains(&marker) || marker == 0xC9
            {
                if i + 9 >= bytes.len() {
                    break;
                }
                let h = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
                let w = u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]) as u32;
                return (w > 0 && h > 0).then_some((w, h));
            }
            if marker == 0xD8 || marker == 0xD9 {
                i += 2;
                continue;
            }
            if i + 3 >= bytes.len() {
                break;
            }
            let seg_len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
            if seg_len < 2 {
                break;
            }
            i += 2 + seg_len;
        }
    }
    None
}

/// Texto para emparejar imágenes embebidas con materiales (nombre glTF + URI).
pub fn gltf_image_search_label(image: gltf::Image) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(name) = image.name() {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            parts.push(trimmed.to_lowercase());
        }
    }
    if let Source::Uri { uri, .. } = image.source() {
        let stem = Path::new(uri)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(uri);
        parts.push(stem.to_lowercase());
        parts.push(uri.to_lowercase());
    }
    parts.join(" ")
}

/// Dimensiones sin copiar el blob embebido completo ni decodificar píxeles (crítico en GLB grandes).
pub fn peek_gltf_image_dimensions(
    image: gltf::Image,
    buffers: &[gltf::buffer::Data],
    base: Option<&Path>,
) -> Option<(u32, u32)> {
    match image.source() {
        Source::View { view, .. } => {
            let parent = &buffers[view.buffer().index()].0;
            let begin = view.offset();
            let end = begin.saturating_add(view.length()).min(parent.len());
            let bytes = &parent[begin..end];
            dimensions_via_image_reader(Cursor::new(bytes))
                .or_else(|| peek_encoded_dimensions(bytes))
        }
        Source::Uri { uri, .. } => {
            let base = base?;
            let path = base.join(uri.strip_prefix('/').unwrap_or(uri));
            let file = std::fs::File::open(&path).ok()?;
            if let Some(dims) = dimensions_via_image_reader(BufReader::new(file)) {
                return Some(dims);
            }
            // Fallback: solo si `image` no reconoce el formato, leemos la cabecera fija.
            let mut file = std::fs::File::open(path).ok()?;
            let mut header = [0u8; 32 * 1024];
            let n = std::io::Read::read(&mut file, &mut header).ok()?;
            peek_encoded_dimensions(&header[..n])
        }
    }
}

fn pick_smallest_among_image_indices(
    doc: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    base: Option<&Path>,
    allowed: &HashSet<usize>,
) -> Option<usize> {
    let mut best: Option<(usize, u64)> = None;
    for image in doc.images() {
        let idx = image.index();
        if !allowed.is_empty() && !allowed.contains(&idx) {
            continue;
        }
        let Some((w, h)) = peek_gltf_image_dimensions(image, buffers, base) else {
            continue;
        };
        let area = u64::from(w) * u64::from(h);
        if best.is_none_or(|(_, a)| area < a) {
            best = Some((idx, area));
        }
    }
    best.map(|(i, _)| i)
}

fn primary_material_token(mat_name: &str) -> Option<String> {
    let lower = mat_name.trim().to_lowercase();
    if lower.is_empty() {
        return None;
    }
    if lower.starts_with("material") {
        return Some(lower);
    }
    lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.len() >= 3)
        .max_by_key(|t| t.len())
        .map(|t| t.to_string())
}

pub fn token_matches_label(token: &str, label: &str) -> bool {
    if token.is_empty() || label.is_empty() {
        return false;
    }
    if label == token {
        return true;
    }
    if let Some(rest) = label.strip_prefix(token)
        && (rest.is_empty() || rest.starts_with(|c: char| !c.is_alphanumeric()))
    {
        return true;
    }
    for pat in [
        format!("{token}_"),
        format!("_{token}_"),
        format!("_{token}"),
        format!("-{token}-"),
        format!("-{token}"),
    ] {
        if label.contains(pat.as_str()) {
            return true;
        }
    }
    false
}

pub fn material_names_related(a: &str, b: &str) -> bool {
    let a = a.trim().to_lowercase();
    let b = b.trim().to_lowercase();
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a == b {
        return true;
    }
    match (primary_material_token(&a), primary_material_token(&b)) {
        (Some(ta), Some(tb)) if ta == tb => true,
        (Some(ta), _) => token_matches_label(&ta, &b),
        (_, Some(tb)) => token_matches_label(&tb, &a),
        _ => false,
    }
}

pub fn material_name_matches_image_label(mat_name: &str, label: &str) -> bool {
    let label = label.trim().to_lowercase();
    if label.is_empty() {
        return false;
    }
    let mat = mat_name.trim().to_lowercase();
    if !mat.is_empty() && token_matches_label(&mat, &label) {
        return true;
    }
    if let Some(token) = primary_material_token(mat_name) {
        return token_matches_label(&token, &label);
    }
    false
}

/// Imágenes que algún material usa en cualquier slot (`baseColor`, `metallicRoughness`,
/// `normal`, `emissive`, `occlusion`). Evita reutilizar mapas de otro propósito/material
/// como albedo cuando el GLB no trae nombres de imagen.
fn referenced_image_indices(doc: &gltf::Document) -> HashSet<u32> {
    let mut out: HashSet<u32> = HashSet::new();
    for mat in doc.materials() {
        let pbr = mat.pbr_metallic_roughness();
        if let Some(info) = pbr.base_color_texture() {
            out.insert(info.texture().source().index() as u32);
        }
        if let Some(info) = pbr.metallic_roughness_texture() {
            out.insert(info.texture().source().index() as u32);
        }
        if let Some(info) = mat.normal_texture() {
            out.insert(info.texture().source().index() as u32);
        }
        if let Some(info) = mat.emissive_texture() {
            out.insert(info.texture().source().index() as u32);
        }
        if let Some(info) = mat.occlusion_texture() {
            out.insert(info.texture().source().index() as u32);
        }
    }
    out
}

pub fn discover_material_image_indices(
    doc: &gltf::Document,
    material_index: usize,
    mat_name: &str,
    image_labels: &HashMap<u32, String>,
    all_variants: &[(u32, u32, u32)],
    all_by_image_index: &[(u32, u32, u32)],
) -> HashSet<u32> {
    let material_count = doc.materials().len();
    let mut indices: HashSet<u32> = HashSet::new();

    if let Some(mat) = doc.materials().nth(material_index)
        && let Some(info) = mat.pbr_metallic_roughness().base_color_texture()
    {
        indices.insert(info.texture().source().index() as u32);
    }

    for (other_idx, other) in doc.materials().enumerate() {
        let other_name = other.name().unwrap_or("");
        if other_idx != material_index && !material_names_related(mat_name, other_name) {
            continue;
        }
        if let Some(info) = other.pbr_metallic_roughness().base_color_texture() {
            indices.insert(info.texture().source().index() as u32);
        }
    }

    for &(idx, _, _) in all_variants {
        if let Some(label) = image_labels.get(&idx)
            && material_name_matches_image_label(mat_name, label)
        {
            indices.insert(idx);
        }
    }

    if indices.len() <= 1 && material_count >= 2 {
        // Variantes de resolución sin nombre: solo imágenes huérfanas (ningún material
        // las usa en otro slot). Tomar por rango mapas de normal/roughness de otro
        // material deja el modelo con texturas equivocadas (GLB con más de una imagen
        // por material, p. ej. un modelo con varios materiales: 11 imágenes para 4 materiales).
        let referenced = referenced_image_indices(doc);
        let free: Vec<(u32, u32, u32)> = all_by_image_index
            .iter()
            .copied()
            .filter(|(idx, _, _)| !referenced.contains(idx))
            .collect();
        if free.len() >= material_count * 2 {
            let per_mat = free.len() / material_count;
            if per_mat >= 2 {
                let start = material_index * per_mat;
                let end = start + per_mat;
                if end <= free.len() {
                    for &(idx, _, _) in &free[start..end] {
                        indices.insert(idx);
                    }
                }
            }
        }
    }

    indices
}

/// Menor imagen embebida asociada al `baseColor` de un material concreto.
pub fn pick_smallest_embedded_for_material(
    doc: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    base: Option<&Path>,
    material_index: usize,
) -> Option<usize> {
    let mat = doc.materials().nth(material_index)?;
    let mat_indices: HashSet<usize> = mat
        .pbr_metallic_roughness()
        .base_color_texture()
        .map(|info| info.texture().source().index())
        .into_iter()
        .collect();
    if mat_indices.is_empty() {
        return None;
    }
    pick_smallest_among_image_indices(doc, buffers, base, &mat_indices)
        .or_else(|| mat_indices.iter().copied().next())
}

fn decode_gltf_image_uri(uri: &str, base: Option<&Path>) -> Option<DynamicImage> {
    if let Some(rest) = uri.strip_prefix("data:") {
        let (_, encoded) = rest.split_once(";base64,")?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .ok()?;
        return image_decode::decode_image_bytes(&bytes);
    }
    if uri.contains(':') && !uri.starts_with("file:") {
        return None;
    }
    let path = if let Some(rest) = uri
        .strip_prefix("file://")
        .or_else(|| uri.strip_prefix("file:"))
    {
        PathBuf::from(rest)
    } else {
        base?.join(uri.strip_prefix('/').unwrap_or(uri))
    };
    image_decode::decode_image_file(&path)
}

fn gltf_data_from_dynamic(image: DynamicImage) -> Option<gltf::image::Data> {
    use gltf::image::Format;
    let (width, height) = image.dimensions();
    let format = match &image {
        DynamicImage::ImageLuma8(_) => Format::R8,
        DynamicImage::ImageLumaA8(_) => Format::R8G8,
        DynamicImage::ImageRgb8(_) => Format::R8G8B8,
        DynamicImage::ImageRgba8(_) => Format::R8G8B8A8,
        DynamicImage::ImageLuma16(_) => Format::R16,
        DynamicImage::ImageLumaA16(_) => Format::R16G16,
        DynamicImage::ImageRgb16(_) => Format::R16G16B16,
        DynamicImage::ImageRgba16(_) => Format::R16G16B16A16,
        DynamicImage::ImageRgb32F(_) => Format::R32G32B32FLOAT,
        DynamicImage::ImageRgba32F(_) => Format::R32G32B32A32FLOAT,
        _ => return None,
    };
    Some(gltf::image::Data {
        pixels: image.into_bytes(),
        format,
        width,
        height,
    })
}

pub fn decode_gltf_image_at_index(
    doc: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    base: Option<&Path>,
    index: usize,
) -> Result<gltf::image::Data, String> {
    let image = doc
        .images()
        .nth(index)
        .ok_or_else(|| format!("imagen glTF índice {index} inexistente"))?;
    let decoded = match image.source() {
        Source::View { view, .. } => {
            let parent = buffers
                .get(view.buffer().index())
                .map(|data| data.0.as_slice())
                .ok_or_else(|| format!("imagen glTF índice {index} sin buffer"))?;
            let begin = view.offset();
            let end = begin
                .checked_add(view.length())
                .ok_or_else(|| format!("imagen glTF índice {index} fuera de rango"))?;
            let bytes = parent
                .get(begin..end)
                .ok_or_else(|| format!("imagen glTF índice {index} fuera de rango"))?;
            image_decode::decode_image_bytes(bytes)
        }
        Source::Uri { uri, .. } => decode_gltf_image_uri(uri, base),
    }
    .ok_or_else(|| format!("error decodificando imagen {index}: formato inválido o límites"))?;
    gltf_data_from_dynamic(decoded).ok_or_else(|| format!("formato de imagen {index} no soportado"))
}

/// Decodifica la variante embebida más pequeña del `baseColor` de cada material.
///
/// Los materiales son independientes: la decodificación corre en paralelo y los
/// resultados se recogen en el orden de índice de material (el mapa final no
/// depende de qué hilo termine antes).
pub fn import_material_smallest_albedos_profiled(
    doc: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    base: Option<&Path>,
    _model_path: Option<&str>,
) -> HashMap<usize, gltf::image::Data> {
    let decoded: Vec<(usize, gltf::image::Data)> = (0..doc.materials().len())
        .into_par_iter()
        .filter_map(|mi| {
            let img_idx = pick_smallest_embedded_for_material(doc, buffers, base, mi)?;
            let data = decode_gltf_image_at_index(doc, buffers, base, img_idx).ok()?;
            Some((mi, data))
        })
        .collect();
    decoded.into_iter().collect()
}
