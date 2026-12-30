//! Resolves figure/merged textures to real RGBA pixels and embeds them as PNG.
//!
//! Figure textures live as `.raiasset` files (usually BC7/BC5 baked chunks:
//! colour, then optional normal and metallic-roughness maps) or as loose
//! images. User textures keep their source image next to the baked `.raiasset`
//! in `textures/user/<id>/`; that source is preferred for full-quality colour.
//! Library materials may only have the baked chunks, which are decoded here.
//!
//! Colour space and normal convention follow `shaders/raster/forward.frag` and
//! the engine import path: albedo bytes stay sRGB (the PNG is declared as the
//! glTF sRGB base colour map), metallic-roughness bytes are linear (G =
//! roughness, B = metallic), and normals are linear +Y up (OpenGL, as glTF)
//! with BC5 z reconstructed from the linear-quantized x/y bytes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rai_engine_core::assets::image_decode;
use rai_engine_core::assets::{ChunkType, decode_bc_level, read_raiasset, read_rtex};
use rai_engine_core::texture_library::{self, Sources};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct TextureRefs {
    pub color: Option<u32>,
    pub normal: Option<u32>,
    pub mr: Option<u32>,
}

pub(crate) struct TextureStore {
    images: Vec<Vec<u8>>,
    by_png: HashMap<u64, Vec<u32>>,
    by_path: HashMap<String, Option<TextureRefs>>,
    pub warnings: Vec<String>,
}

impl Default for TextureStore {
    fn default() -> Self {
        Self::new()
    }
}

impl TextureStore {
    pub fn new() -> Self {
        Self {
            images: Vec::new(),
            by_png: HashMap::new(),
            by_path: HashMap::new(),
            warnings: Vec::new(),
        }
    }

    pub fn images(&self) -> &[Vec<u8>] {
        &self.images
    }

    pub fn resolve(&mut self, raw: &str, extract_dir: Option<&Path>) -> Option<TextureRefs> {
        let key = raw.trim().replace('\\', "/");
        if key.is_empty() {
            return None;
        }
        if let Some(cached) = self.by_path.get(&key) {
            return *cached;
        }
        let result = match load_textures(&key, extract_dir) {
            Ok(maps) => {
                self.warnings.extend(maps.warnings);
                // The engine only installs normal/MR maps as a pair.
                let (normal, mr) = match (maps.normal, maps.mr) {
                    (Some(normal), Some(mr)) => (Some(normal), Some(mr)),
                    _ => (None, None),
                };
                let color = self.intern(maps.color);
                let normal = normal.and_then(|img| self.intern(img));
                let mr = mr.and_then(|img| self.intern(img));
                if color.is_none() && normal.is_none() && mr.is_none() {
                    None
                } else {
                    Some(TextureRefs { color, normal, mr })
                }
            }
            Err(error) => {
                self.warnings.push(format!(
                    "Texture \"{raw}\": {error}; using the base colour instead"
                ));
                None
            }
        };
        self.by_path.insert(key, result);
        result
    }

    fn intern(&mut self, image: ImageRgba) -> Option<u32> {
        let png = match encode_png(image) {
            Ok(png) => png,
            Err(error) => {
                self.warnings
                    .push(format!("Texture could not be encoded as PNG: {error}"));
                return None;
            }
        };
        let hash = hash_bytes(&png);
        if let Some(bucket) = self.by_png.get(&hash) {
            for &index in bucket {
                if self.images[index as usize] == png {
                    return Some(index);
                }
            }
        }
        let index = self.images.len() as u32;
        self.images.push(png);
        self.by_png.entry(hash).or_default().push(index);
        Some(index)
    }
}

struct ImageRgba {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

struct RawMaps {
    color: ImageRgba,
    normal: Option<ImageRgba>,
    mr: Option<ImageRgba>,
    warnings: Vec<String>,
}

fn load_textures(raw: &str, extract_dir: Option<&Path>) -> Result<RawMaps, String> {
    if let Some(material) = texture_library::material_for_reference(raw) {
        if let Some(path) = extract_dir
            .map(|dir| dir.join(material.project_path()))
            .and_then(resolve_with_tiers)
        {
            return load_raiasset_textures(&path, raw);
        }
        if let Some(sources) = material.sources() {
            return load_library_sources(&sources);
        }
        return Err(format!(
            "library material '{}' is not available",
            material.id
        ));
    }

    let resolved = resolve_existing_file(raw, extract_dir);
    let Some(path) = resolved else {
        if let Some(material) = texture_library::material_for_project_path(raw)
            && let Some(sources) = material.sources()
        {
            return load_library_sources(&sources);
        }
        return Err(format!("file not found: {raw}"));
    };
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("raiasset"))
    {
        return load_raiasset_textures(&path, raw);
    }
    Ok(RawMaps {
        color: decode_image_file(&path)?,
        normal: None,
        mr: None,
        warnings: Vec::new(),
    })
}

pub(crate) fn resolve_existing_file(raw: &str, extract_dir: Option<&Path>) -> Option<PathBuf> {
    let raw = raw.trim();
    if raw.is_empty() || raw.starts_with("library:") {
        return None;
    }
    let direct = Path::new(raw);
    if direct.is_absolute() {
        return resolve_with_tiers(direct.to_path_buf());
    }
    if let Some(dir) = extract_dir {
        let candidate = dir.join(raw.replace('/', std::path::MAIN_SEPARATOR_STR));
        if candidate.is_file() {
            return Some(candidate);
        }
        if let Some(found) = resolve_with_tiers(candidate) {
            return Some(found);
        }
    }
    let relative = PathBuf::from(raw);
    resolve_with_tiers(relative)
}

fn resolve_with_tiers(path: PathBuf) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path);
    }
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("raiasset"))
    {
        return None;
    }
    let stem = path.file_stem()?.to_str()?;
    if stem
        .rsplit_once("_t")
        .is_some_and(|(_, n)| n.parse::<u32>().is_ok())
    {
        return None;
    }
    let dir = path.parent()?;
    let mut best: Option<(u32, PathBuf)> = None;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let rest = name
            .strip_prefix(stem)
            .and_then(|rest| rest.strip_suffix(".raiasset"));
        let Some(side) = rest
            .and_then(|rest| rest.strip_prefix("_t"))
            .and_then(|side| side.parse::<u32>().ok())
        else {
            continue;
        };
        if best.as_ref().is_none_or(|(known, _)| side > *known) {
            best = Some((side, entry.path()));
        }
    }
    best.map(|(_, found)| found)
}

fn load_raiasset_textures(path: &Path, raw: &str) -> Result<RawMaps, String> {
    let bytes =
        std::fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let file = read_raiasset(bytes)
        .map_err(|error| format!("invalid .raiasset {}: {error}", path.display()))?;
    let mut images = Vec::new();
    for entry in file.chunks_of_type(ChunkType::Texture).into_iter().take(3) {
        let data = file
            .chunk_data(entry)
            .map_err(|error| format!("unreadable texture chunk: {error}"))?;
        let rtex = read_rtex(&mut std::io::Cursor::new(data))
            .map_err(|error| format!("invalid RTEX texture: {error}"))?;
        let mip0 = rtex
            .mips
            .first()
            .ok_or_else(|| "texture without mips".to_string())?;
        let expected = (rtex.width as usize)
            .checked_mul(rtex.height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| "texture size overflows".to_string())?;
        if expected as u64 > image_decode::MAX_IMAGE_ALLOC_BYTES {
            return Err("texture exceeds the image limits".to_string());
        }
        let rgba = decode_bc_level(rtex.texture_format, mip0, rtex.width, rtex.height)
            .ok_or_else(|| "cannot decode texture pixels".to_string())?;
        if rgba.len() != expected {
            return Err("decoded texture size mismatch".to_string());
        }
        images.push(ImageRgba {
            width: rtex.width,
            height: rtex.height,
            rgba,
        });
    }
    let mut iter = images.into_iter();
    let Some(mut color) = iter.next() else {
        return Err("the file has no texture data".to_string());
    };
    let normal = iter.next();
    let mr = iter.next();
    let mut warnings = Vec::new();

    if let Some(source) = user_source_image(path, raw) {
        match decode_image_file(&source) {
            Ok(image) => color = image,
            Err(error) => warnings.push(format!(
                "Texture \"{raw}\": source image {} unavailable ({error}); using the baked copy",
                source.display()
            )),
        }
    }

    let (normal, mr) = match (normal, mr) {
        (Some(normal), Some(mr)) => (Some(normal), Some(mr)),
        _ => (None, None),
    };
    Ok(RawMaps {
        color,
        normal,
        mr,
        warnings,
    })
}

/// Source image kept next to the baked `.raiasset` of a user texture.
fn user_source_image(path: &Path, raw: &str) -> Option<PathBuf> {
    let is_user_texture = rai_engine_core::texture_refs::user_texture_folder(raw).is_some()
        || rai_engine_core::texture_refs::user_texture_folder(&path.to_string_lossy()).is_some();
    if !is_user_texture {
        return None;
    }
    let dir = path.parent()?;
    let baked_stem = path.file_stem()?.to_str()?;
    let mut best: Option<(u8, PathBuf)> = None;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let candidate = entry.path();
        if !candidate.is_file() {
            continue;
        }
        let ext = candidate
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
            continue;
        }
        let same_stem = candidate
            .file_stem()
            .and_then(|stem| stem.to_str())
            .is_some_and(|stem| stem.eq_ignore_ascii_case(baked_stem));
        let priority = if same_stem { 0 } else { 1 };
        if best.as_ref().is_none_or(|(known, _)| priority < *known) {
            best = Some((priority, candidate));
        }
    }
    best.map(|(_, found)| found)
}

/// Fallback for library materials whose cooked `.raiasset` is not on disk yet:
/// combine the packaged colour/normal/roughness/metalness sources.
fn load_library_sources(sources: &Sources) -> Result<RawMaps, String> {
    let color = decode_image_file(&sources.color)?;
    let normal = decode_image_file(&sources.normal).ok();
    let roughness = decode_image_file(&sources.roughness)?;
    let metalness = sources
        .metalness
        .as_deref()
        .and_then(|path| decode_image_file(path).ok());
    let width = roughness.width;
    let height = roughness.height;
    let mut rgba = vec![255u8; roughness.rgba.len()];
    for (at, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = at % width.max(1) as usize;
        let y = at / width.max(1) as usize;
        pixel[1] = roughness.rgba.get(at * 4).copied().unwrap_or(255);
        pixel[2] = metalness
            .as_ref()
            .and_then(|metal| sample_red(metal, x, y, width.max(1), height.max(1)))
            .unwrap_or(0);
    }
    let mr = ImageRgba {
        width,
        height,
        rgba,
    };
    let (normal, mr) = match normal {
        Some(normal) => (Some(normal), Some(mr)),
        None => (None, None),
    };
    Ok(RawMaps {
        color,
        normal,
        mr,
        warnings: Vec::new(),
    })
}

fn sample_red(image: &ImageRgba, x: usize, y: usize, width: u32, height: u32) -> Option<u8> {
    let sx = ((x as u64 * image.width as u64) / u64::from(width.max(1))) as u32;
    let sy = ((y as u64 * image.height as u64) / u64::from(height.max(1))) as u32;
    let sx = sx.min(image.width.saturating_sub(1));
    let sy = sy.min(image.height.saturating_sub(1));
    let index = (sy as usize * image.width as usize + sx as usize) * 4;
    image.rgba.get(index).copied()
}

fn decode_image_file(path: &Path) -> Result<ImageRgba, String> {
    let decoded = image_decode::decode_image_file(path)
        .ok_or_else(|| format!("invalid image or over limits: {}", path.display()))?
        .to_rgba8();
    let (width, height) = decoded.dimensions();
    let bytes = width as u64 * height as u64 * 4;
    if width == 0
        || height == 0
        || width > image_decode::MAX_IMAGE_SIDE
        || height > image_decode::MAX_IMAGE_SIDE
        || bytes > image_decode::MAX_IMAGE_ALLOC_BYTES
    {
        return Err(format!("image exceeds the limits: {}", path.display()));
    }
    Ok(ImageRgba {
        width,
        height,
        rgba: decoded.into_raw(),
    })
}

fn encode_png(image: ImageRgba) -> Result<Vec<u8>, String> {
    let buffer = image::RgbaImage::from_raw(image.width, image.height, image.rgba)
        .ok_or_else(|| "invalid RGBA buffer".to_string())?;
    let mut out = Vec::new();
    buffer
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    Ok(out)
}

fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64 ^ bytes.len() as u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}
