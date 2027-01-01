//! Caché e importación de ficheros glTF, listado de clips y entrada de carga.

use super::*;

pub fn gltf_import_cache_key(path: &Path) -> String {
    std::fs::canonicalize(path)
        .unwrap_or_else(|_| PathBuf::from(path))
        .display()
        .to_string()
}

pub fn gltf_import_cache() -> &'static Mutex<HashMap<String, Arc<GltfFile>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<GltfFile>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Invalida el parseo glTF en memoria (p. ej. tras reemplazar el archivo en disco).
pub fn invalidate_gltf_import_cache(path: &Path) {
    let key = gltf_import_cache_key(path);
    if let Ok(mut cache) = gltf_import_cache().lock() {
        cache.remove(&key);
    }
}

/// Extensiones en `extensionsRequired` que podemos ignorar sin romper la escena.
const IGNORABLE_REQUIRED_EXTENSIONS: &[&str] = &["KHR_texture_transform"];
const GLB_CHUNK_JSON: u32 = 0x4E4F_534A;

fn strip_ignorable_required_extensions(value: &mut serde_json::Value) -> Vec<String> {
    let Some(obj) = value.as_object_mut() else {
        return Vec::new();
    };
    let Some(required) = obj
        .get_mut("extensionsRequired")
        .and_then(|v| v.as_array_mut())
    else {
        return Vec::new();
    };
    let mut removed = Vec::new();
    required.retain(|entry| {
        let Some(name) = entry.as_str() else {
            return true;
        };
        if IGNORABLE_REQUIRED_EXTENSIONS.contains(&name) {
            if !removed.iter().any(|r| r == name) {
                removed.push(name.to_string());
            }
            false
        } else {
            true
        }
    });
    if required.is_empty() {
        obj.remove("extensionsRequired");
    }
    removed
}

fn sanitize_glb_bytes(bytes: Vec<u8>) -> Result<(Vec<u8>, Vec<String>), String> {
    if bytes.len() < 20 {
        return Ok((bytes, Vec::new()));
    }
    let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    let declared_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    let chunk_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let chunk_type = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    if version != 2
        || chunk_type != GLB_CHUNK_JSON
        || declared_len < 20
        || declared_len > bytes.len()
    {
        return Ok((bytes, Vec::new()));
    }
    let Some(json_end) = 20usize.checked_add(chunk_len) else {
        return Ok((bytes, Vec::new()));
    };
    if json_end > declared_len {
        return Ok((bytes, Vec::new()));
    }
    let Ok(mut value) = serde_json::from_slice::<serde_json::Value>(&bytes[20..json_end]) else {
        return Ok((bytes, Vec::new()));
    };
    let removed = strip_ignorable_required_extensions(&mut value);
    if removed.is_empty() {
        return Ok((bytes, removed));
    }
    let mut json = serde_json::to_vec(&value).map_err(|e| format!("gltf error: {e}"))?;
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let new_json_len = u32::try_from(json.len())
        .map_err(|_| "gltf error: JSON GLB demasiado grande".to_string())?;
    let rest = &bytes[json_end..declared_len];
    let total_len = 12usize
        .checked_add(8)
        .and_then(|n| n.checked_add(json.len()))
        .and_then(|n| n.checked_add(rest.len()))
        .ok_or_else(|| "gltf error: GLB demasiado grande".to_string())?;
    let total_len =
        u32::try_from(total_len).map_err(|_| "gltf error: GLB demasiado grande".to_string())?;
    let mut out = Vec::with_capacity(total_len as usize);
    out.extend_from_slice(&bytes[..8]);
    out.extend_from_slice(&total_len.to_le_bytes());
    out.extend_from_slice(&new_json_len.to_le_bytes());
    out.extend_from_slice(&GLB_CHUNK_JSON.to_le_bytes());
    out.extend_from_slice(&json);
    out.extend_from_slice(rest);
    Ok((out, removed))
}

fn sanitized_gltf_bytes(path: &Path) -> Result<(Vec<u8>, Vec<String>), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("gltf error: {e}"))?;
    if bytes.starts_with(b"glTF") {
        return sanitize_glb_bytes(bytes);
    }
    let mut value: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("gltf error: {e}"))?;
    let removed = strip_ignorable_required_extensions(&mut value);
    if removed.is_empty() {
        return Ok((bytes, removed));
    }
    let out = serde_json::to_vec(&value).map_err(|e| format!("gltf error: {e}"))?;
    Ok((out, removed))
}

pub fn import_gltf_uncached(path: &Path) -> Result<GltfFile, String> {
    let (bytes, ignored_extensions) = sanitized_gltf_bytes(path)?;
    if !ignored_extensions.is_empty() {
        log::warn!(
            "[model_asset] ignorando extensiones glTF requeridas no soportadas en {}: {}",
            path.display(),
            ignored_extensions.join(", ")
        );
    }
    let gltf = gltf::Gltf::from_slice(&bytes).map_err(|e| format!("gltf error: {e}"))?;
    let base = path.parent();
    let doc = gltf.document;
    let blob = gltf.blob;
    let buffers = gltf::import_buffers(&doc, base, blob)
        .map_err(|e| format!("error importando buffers glTF: {e}"))?;
    let model_path = path.display().to_string();
    let (material_smallest_albedos, material_textures) =
        import_gltf_texture_layers(&doc, &buffers, base, &model_path);
    Ok(GltfFile {
        path: model_path,
        doc,
        buffers,
        material_smallest_albedos,
        material_textures,
    })
}

/// Importa glTF/GLB una sola vez por ruta canónica (decode + resize + mips compartidos).
pub fn import_gltf(path: &Path) -> Result<Arc<GltfFile>, String> {
    let key = gltf_import_cache_key(path);
    if let Ok(cache) = gltf_import_cache().lock()
        && let Some(hit) = cache.get(&key)
    {
        return Ok(Arc::clone(hit));
    }
    let file = Arc::new(import_gltf_uncached(path)?);
    if let Ok(mut cache) = gltf_import_cache().lock() {
        cache.insert(key, Arc::clone(&file));
    }
    Ok(file)
}

/// Convierte `gltf::image::Data` a RGBA8 en CPU (malla / skinned).
pub fn gltf_image_data_to_rgba(img: &gltf::image::Data) -> (Vec<u8>, u32, u32) {
    use gltf::image::Format;
    let pixels = match img.format {
        Format::R8G8B8 => img
            .pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255u8])
            .collect(),
        Format::R8G8B8A8 => img.pixels.clone(),
        _ => vec![255, 255, 255, 255],
    };
    (pixels, img.width, img.height)
}

/// Props estáticos (p. ej. rocas) no necesitan `ModelAsset` (skinning/animación).
pub fn gltf_needs_model_asset(file: &GltfFile) -> bool {
    file.doc.skins().next().is_some() || file.doc.animations().next().is_some()
}

/// Metadatos de clips glTF/GLB sin cargar malla skinned.
pub fn list_gltf_clip_infos(path: &Path) -> Vec<ModelClipInfo> {
    let Ok(file) = import_gltf(path) else {
        return Vec::new();
    };
    list_gltf_clip_infos_from_file(file.as_ref())
}

pub fn list_gltf_clip_infos_from_file(file: &GltfFile) -> Vec<ModelClipInfo> {
    let doc = &file.doc;
    let buffers = &file.buffers;

    let mut out = Vec::new();
    for anim in doc.animations() {
        let name = anim
            .name()
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("Animation_{}", anim.index()));
        let mut max_t = 0.0f32;
        for channel in anim.channels() {
            let reader = channel.reader(|b| buffers.get(b.index()).map(|d| d.0.as_slice()));
            if let Some(inputs) = reader.read_inputs() {
                for t in inputs {
                    max_t = max_t.max(t);
                }
            }
        }
        out.push(ModelClipInfo {
            name,
            duration_s: max_t.max(1.0 / 30.0),
            fps: 30.0,
        });
    }
    out
}

/// Lista clips embebidos según extensión (glTF/GLB).
pub fn list_model_clip_infos(path: &Path) -> Vec<ModelClipInfo> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "glb" | "gltf" => list_gltf_clip_infos(path),
        _ => Vec::new(),
    }
}

pub fn load_model_asset(path: &Path, normalize_to_extent: Option<f32>) -> Option<Arc<ModelAsset>> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "glb" | "gltf" => import_gltf(path)
            .ok()
            .and_then(|file| load_gltf_asset_from_file(file.as_ref(), normalize_to_extent)),
        _ => None,
    }
}

pub fn load_model_asset_from_gltf(
    file: &GltfFile,
    normalize_to_extent: Option<f32>,
) -> Option<Arc<ModelAsset>> {
    load_gltf_asset_from_file(file, normalize_to_extent)
}

#[cfg(test)]
mod tests;
