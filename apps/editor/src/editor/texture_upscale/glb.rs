use std::collections::HashMap;
use std::io::Cursor;
use std::path::Path;

use serde_json::{Value, json};

use super::pixels_are_all_transparent_black;
use super::types::ModelTextureInfo;

// ---------------------------------------------------------------------------
// GLB / glTF reading and replacement
// ---------------------------------------------------------------------------

struct GlbFile {
    json: Value,
    bin: Vec<u8>,
}

fn parse_glb(bytes: &[u8]) -> Result<GlbFile, String> {
    if bytes.len() < 12 || &bytes[0..4] != b"glTF" {
        return Err("el archivo no es un .glb (magic glTF ausente)".to_string());
    }
    let version = u32::from_le_bytes(bytes[4..8].try_into().expect("header"));
    if version != 2 {
        return Err(format!(
            "versión GLB {version} no soportada (se esperaba 2)"
        ));
    }
    let (mut json, mut bin) = (None, Vec::new());
    let mut offset = 12usize;
    while offset + 8 <= bytes.len() {
        let chunk_len =
            u32::from_le_bytes(bytes[offset..offset + 4].try_into().expect("chunk")) as usize;
        let chunk_type = u32::from_le_bytes(
            bytes[offset + 4..offset + 8]
                .try_into()
                .expect("chunk type"),
        );
        let start = offset + 8;
        let end = (start + chunk_len).min(bytes.len());
        match chunk_type {
            0x4E4F_534A => {
                json = Some(
                    serde_json::from_slice::<Value>(&bytes[start..end])
                        .map_err(|error| format!("JSON del GLB inválido: {error}"))?,
                );
            }
            0x004E_4942 => bin = bytes[start..end].to_vec(),
            _ => {}
        }
        offset = start + chunk_len;
    }
    let Some(json) = json else {
        return Err("el GLB no tiene chunk JSON".to_string());
    };
    Ok(GlbFile { json, bin })
}

pub(super) fn build_glb(json: &Value, bin: &[u8]) -> Vec<u8> {
    let mut json_bytes = serde_json::to_vec(json).expect("serializar JSON del GLB");
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }
    let mut bin_bytes = bin.to_vec();
    while !bin_bytes.len().is_multiple_of(4) {
        bin_bytes.push(0);
    }
    let total = 12 + 8 + json_bytes.len() + 8 + bin_bytes.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
    out.extend_from_slice(&json_bytes);
    out.extend_from_slice(&(bin_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
    out.extend_from_slice(&bin_bytes);
    out
}

fn image_format_from_mime(mime: &str) -> Option<image::ImageFormat> {
    match mime {
        "image/png" => Some(image::ImageFormat::Png),
        "image/jpeg" => Some(image::ImageFormat::Jpeg),
        "image/webp" => Some(image::ImageFormat::WebP),
        _ => None,
    }
}

fn image_dimensions(bytes: &[u8], mime: Option<&str>) -> Result<(u32, u32), String> {
    let reader = match mime.and_then(image_format_from_mime) {
        Some(format) => image::ImageReader::with_format(Cursor::new(bytes), format),
        None => image::ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|error| error.to_string())?,
    };
    reader
        .into_dimensions()
        .map_err(|error| format!("no se pudieron leer las dimensiones de la imagen: {error}"))
}

fn decode_rgba(bytes: &[u8], mime: Option<&str>) -> Result<(Vec<u8>, u32, u32), String> {
    let reader = match mime.and_then(image_format_from_mime) {
        Some(format) => image::ImageReader::with_format(Cursor::new(bytes), format),
        None => image::ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|error| error.to_string())?,
    };
    let image = reader
        .decode()
        .map_err(|error| format!("no se pudo decodificar la imagen: {error}"))?;
    let (w, h) = (image.width(), image.height());
    Ok((image.to_rgba8().into_raw(), w, h))
}

pub(super) fn encode_png_rgba(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let buffer = image::ImageBuffer::from_raw(width, height, rgba.to_vec())
        .ok_or_else(|| "los píxeles no coinciden con las dimensiones".to_string())?;
    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(buffer)
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .map_err(|error| format!("no se pudo codificar el PNG temporal: {error}"))?;
    Ok(out)
}

/// Labels from material slots: image index -> "Material name (base color)".
fn material_labels(json: &Value) -> HashMap<usize, Vec<String>> {
    let mut labels: HashMap<usize, Vec<String>> = HashMap::new();
    let Some(textures) = json.get("textures").and_then(Value::as_array) else {
        return labels;
    };
    let Some(materials) = json.get("materials").and_then(Value::as_array) else {
        return labels;
    };
    let slot_names: &[(&str, &str)] = &[
        ("baseColorTexture", "base color"),
        ("metallicRoughnessTexture", "metallic roughness"),
    ];
    for (mat_idx, material) in materials.iter().enumerate() {
        let mat_name = material
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("Material {}", mat_idx + 1));
        let mut push_slot = |container: &Value, key: &str, slot: &str| {
            let Some(tex_idx) = container
                .get(key)
                .and_then(|t| t.get("index"))
                .and_then(Value::as_u64)
            else {
                return;
            };
            let Some(source) = textures
                .get(tex_idx as usize)
                .and_then(|t| t.get("source"))
                .and_then(Value::as_u64)
            else {
                return;
            };
            labels
                .entry(source as usize)
                .or_default()
                .push(format!("{mat_name} ({slot})"));
        };
        if let Some(pbr) = material.get("pbrMetallicRoughness") {
            for (key, slot) in slot_names {
                push_slot(pbr, key, slot);
            }
        }
        push_slot(material, "normalTexture", "normal");
        push_slot(material, "emissiveTexture", "emissive");
        push_slot(material, "occlusionTexture", "occlusion");
    }
    labels
}

fn texture_label(json: &Value, index: usize, labels: &HashMap<usize, Vec<String>>) -> String {
    if let Some(name) = json
        .get("images")
        .and_then(|images| images.get(index))
        .and_then(|image| image.get("name"))
        .and_then(Value::as_str)
        && !name.is_empty()
    {
        return name.to_string();
    }
    match labels.get(&index) {
        Some(entries) if !entries.is_empty() => entries[0].clone(),
        _ => format!("Texture {}", index + 1),
    }
}

/// Lists the textures of a model source (`.glb` embedded or `.gltf`).
///
/// # Errors
/// Unsupported containers (`.fbx`) and unreadable files return a readable
/// message for the window hint.
pub fn list_model_textures(source_path: &Path) -> Result<Vec<ModelTextureInfo>, String> {
    let extension = source_path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let bytes = std::fs::read(source_path)
        .map_err(|error| format!("no se pudo leer el modelo: {error}"))?;
    if extension == "glb" {
        let glb = parse_glb(&bytes)?;
        list_from_json(&glb.json, Some(source_path), Some(&glb.bin))
    } else if extension == "gltf" {
        let json: Value =
            serde_json::from_slice(&bytes).map_err(|error| format!("glTF inválido: {error}"))?;
        list_from_json(&json, Some(source_path), None)
    } else {
        Err(format!(
            "Formato «.{extension}» no soportado: solo .glb/.gltf exponen sus texturas a la ventana"
        ))
    }
}

fn list_from_json(
    json: &Value,
    source_path: Option<&Path>,
    bin: Option<&[u8]>,
) -> Result<Vec<ModelTextureInfo>, String> {
    let Some(images) = json.get("images").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let labels = material_labels(json);
    let mut out = Vec::new();
    for (index, image) in images.iter().enumerate() {
        let mime = image.get("mimeType").and_then(Value::as_str).unwrap_or("");
        let (width, height, embedded) = match (image.get("bufferView").and_then(Value::as_u64), bin)
        {
            (Some(view_idx), Some(bin)) => {
                let view = json
                    .get("bufferViews")
                    .and_then(|views| views.get(view_idx as usize))
                    .ok_or_else(|| format!("bufferView {view_idx} inexistente"))?;
                let offset = view.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
                let len = view.get("byteLength").and_then(Value::as_u64).unwrap_or(0) as usize;
                let slice = bin
                    .get(offset..offset + len)
                    .ok_or_else(|| "la imagen se sale del buffer BIN".to_string())?;
                let (w, h) = image_dimensions(slice, Some(mime))?;
                (w, h, true)
            }
            _ => match image.get("uri").and_then(Value::as_str) {
                Some(uri) if !uri.starts_with("data:") => {
                    let base = source_path
                        .and_then(Path::parent)
                        .unwrap_or_else(|| Path::new(""));
                    let file_bytes = std::fs::read(base.join(uri))
                        .map_err(|error| format!("no se pudo leer «{uri}»: {error}"))?;
                    let (w, h) = image_dimensions(&file_bytes, None)?;
                    (w, h, false)
                }
                _ => (0, 0, false),
            },
        };
        out.push(ModelTextureInfo {
            index,
            label: texture_label(json, index, &labels),
            width,
            height,
            tier_side: rai_plugin_api::texture_upscale::tier_covering(width.max(height)),
            embedded,
        });
    }
    Ok(out)
}

/// Extracts one image of a model as RGBA8 pixels.
///
/// # Errors
/// Data-URI images and missing views return a readable unsupported error.
pub fn extract_rgba(source_path: &Path, image_index: usize) -> Result<(Vec<u8>, u32, u32), String> {
    let extension = source_path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let bytes = std::fs::read(source_path)
        .map_err(|error| format!("no se pudo leer el modelo: {error}"))?;
    if extension == "glb" {
        let glb = parse_glb(&bytes)?;
        extract_from_json(&glb.json, Some(source_path), Some(&glb.bin), image_index)
    } else if extension == "gltf" {
        let json: Value =
            serde_json::from_slice(&bytes).map_err(|error| format!("glTF inválido: {error}"))?;
        extract_from_json(&json, Some(source_path), None, image_index)
    } else {
        Err("solo se pueden extraer texturas de .glb/.gltf".to_string())
    }
}

fn extract_from_json(
    json: &Value,
    source_path: Option<&Path>,
    bin: Option<&[u8]>,
    image_index: usize,
) -> Result<(Vec<u8>, u32, u32), String> {
    let image = json
        .get("images")
        .and_then(|images| images.get(image_index))
        .ok_or_else(|| format!("imagen {image_index} inexistente"))?;
    let mime = image.get("mimeType").and_then(Value::as_str);
    if let (Some(view_idx), Some(bin)) = (image.get("bufferView").and_then(Value::as_u64), bin) {
        let view = json
            .get("bufferViews")
            .and_then(|views| views.get(view_idx as usize))
            .ok_or_else(|| format!("bufferView {view_idx} inexistente"))?;
        let offset = view.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
        let len = view.get("byteLength").and_then(Value::as_u64).unwrap_or(0) as usize;
        let slice = bin
            .get(offset..offset + len)
            .ok_or_else(|| "la imagen se sale del buffer BIN".to_string())?;
        return decode_rgba(slice, mime);
    }
    match image.get("uri").and_then(Value::as_str) {
        Some(uri) if !uri.starts_with("data:") => {
            let base = source_path
                .and_then(Path::parent)
                .unwrap_or_else(|| Path::new(""));
            let file_bytes = std::fs::read(base.join(uri))
                .map_err(|error| format!("no se pudo leer «{uri}»: {error}"))?;
            decode_rgba(&file_bytes, mime)
        }
        Some(_) => Err("las imágenes data:URI no están soportadas".to_string()),
        None => Err("la imagen no tiene bufferView ni uri".to_string()),
    }
}

/// The append-only rewrite below assumes exactly one BIN-backed buffer and
/// rebuilds the file with a single JSON+BIN pair of chunks, dropping any
/// other chunk. Validate that shape BEFORE any write; multi-buffer or
/// compressed-buffer GLBs are rejected instead of being silently mangled.
///
/// # Errors
/// Zero or multiple buffers, an external (URI) buffer, or a known
/// compressed-buffer extension (`KHR_draco_mesh_compression`,
/// `EXT_meshopt_compression`) in `extensionsUsed`/`extensionsRequired`.
fn validate_single_buffer_glb(json: &Value) -> Result<(), String> {
    let buffers = json
        .get("buffers")
        .and_then(Value::as_array)
        .ok_or_else(|| "el GLB no declara buffers; no se puede reescribir".to_string())?;
    if buffers.len() != 1 {
        return Err(format!(
            "el GLB tiene {} buffers; solo se soporta la reescritura con un único buffer",
            buffers.len()
        ));
    }
    if buffers[0].get("uri").is_some() {
        return Err(
            "el buffer del GLB es externo (uri); solo se soporta el buffer BIN embebido"
                .to_string(),
        );
    }
    for key in ["extensionsUsed", "extensionsRequired"] {
        let names = json
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str);
        for name in names {
            if matches!(
                name,
                "KHR_draco_mesh_compression" | "EXT_meshopt_compression"
            ) {
                return Err(format!(
                    "el GLB usa {name}; no se puede reescribir sin descomprimir el buffer"
                ));
            }
        }
    }
    Ok(())
}

/// Replaces one embedded GLB image with new PNG bytes (append-only BIN:
/// the old bytes stay as dead space, the image view is repointed).
///
/// # Errors
/// Non-GLB input, missing views, a non-embedded image or an unsupported
/// buffer shape are rejected.
pub fn replace_glb_embedded_image(
    glb_bytes: &[u8],
    image_index: usize,
    new_image_bytes: &[u8],
) -> Result<Vec<u8>, String> {
    let mut glb = parse_glb(glb_bytes)?;
    validate_single_buffer_glb(&glb.json)?;
    let declared_len = glb
        .json
        .get("buffers")
        .and_then(|buffers| buffers.get(0))
        .and_then(|buffer| buffer.get("byteLength"))
        .and_then(Value::as_u64)
        .unwrap_or(glb.bin.len() as u64) as usize;
    glb.bin.truncate(declared_len.min(glb.bin.len()));
    // Align the appended view to 4 bytes.
    while !glb.bin.len().is_multiple_of(4) {
        glb.bin.push(0);
    }
    let new_offset = glb.bin.len() as u64;
    glb.bin.extend_from_slice(new_image_bytes);

    let views = glb
        .json
        .get_mut("bufferViews")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "el GLB no tiene bufferViews".to_string())?;
    views.push(json!({
        "buffer": 0,
        "byteOffset": new_offset,
        "byteLength": new_image_bytes.len(),
    }));
    let new_view = views.len() - 1;

    let images = glb
        .json
        .get_mut("images")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "el GLB no tiene images".to_string())?;
    let image = images
        .get_mut(image_index)
        .ok_or_else(|| format!("imagen {image_index} inexistente"))?;
    if image.get("bufferView").is_none() {
        return Err(
            "la imagen no está embebida (sin bufferView); no se puede reemplazar".to_string(),
        );
    }
    image["bufferView"] = json!(new_view);
    image["mimeType"] = json!("image/png");
    if let Some(obj) = image.as_object_mut() {
        obj.remove("uri");
    }
    if let Some(buffer) = glb
        .json
        .get_mut("buffers")
        .and_then(|buffers| buffers.get_mut(0))
        .and_then(Value::as_object_mut)
    {
        buffer.insert("byteLength".to_string(), json!(glb.bin.len() as u64));
    }
    Ok(build_glb(&glb.json, &glb.bin))
}

/// Pack accept path: builds the enhanced GLB in memory from
/// `source_glb_path` (read-only — its bytes and mtime never change) and
/// writes it to `enhanced_copy_path` via a sibling temp file + rename.
/// Every replacement is validated (decodable, non-zero content) and the
/// GLB shape is validated (single BIN buffer) BEFORE anything is written,
/// so a failure leaves both files untouched. No backup is written next to
/// the source. When source and copy are the same file (a later enhance run
/// compounding on the copy), the source bytes are fully read first, so the
/// rename-over-copy is still safe.
pub fn apply_pack_to_glb(
    source_glb_path: &Path,
    enhanced_copy_path: &Path,
    replacements: &[(usize, &[u8])],
) -> Result<(), String> {
    let original = std::fs::read(source_glb_path)
        .map_err(|error| format!("no se pudo leer el GLB del modelo: {error}"))?;
    // Shape first, before any per-image work or write.
    validate_single_buffer_glb(&parse_glb(&original)?.json)?;
    let mut replaced = original;
    for (image_index, png_bytes) in replacements {
        // Last-line zero guard at embed time: the worker already rejects
        // all-zero output, but a temp PNG could still come from an older
        // plugin binary or be stale on disk. Decoding here is cheap
        // relative to the bake it protects.
        let (rgba, _, _) = decode_rgba(png_bytes, Some("image/png"))?;
        if pixels_are_all_transparent_black(&rgba) {
            return Err(format!(
                "la textura mejorada de la imagen {image_index} es transparente negra en todos los píxeles; no se escribió nada"
            ));
        }
        replaced = super::replace_glb_embedded_image(&replaced, *image_index, png_bytes)?;
    }
    if let Some(parent) = enhanced_copy_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent).map_err(|error| {
            format!("no se pudo crear la carpeta de la copia mejorada: {error}")
        })?;
    }
    let tmp = enhanced_copy_path.with_file_name(format!(
        "{}.tmp-upscale",
        enhanced_copy_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "model.enhanced.glb".to_string())
    ));
    // The sibling temp lives in the copy's own directory (imported cache,
    // never beside the source) so the rename below stays atomic on the
    // same filesystem; a failed write must not leave the partial file.
    if let Err(error) = std::fs::write(&tmp, &replaced) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("no se pudo escribir la copia mejorada: {error}"));
    }
    std::fs::rename(&tmp, enhanced_copy_path).map_err(|error| {
        let _ = std::fs::remove_file(&tmp);
        format!("no se pudo sustituir la copia mejorada: {error}")
    })
}
