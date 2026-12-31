//! Textures of figures and merged surfaces.
//!
//! Each project texture is uploaded once and keeps its `tex_idx`: tier changes
//! and library materials finishing in the background only swap the layer behind
//! it, so every mesh, ghost and blueprint follows. Flat colours do not allocate
//! layers at all: untextured figures sample the shared white fallback layer and
//! carry their colour per instance in `InstanceData::base_color_factor`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rai_engine_core::assets::{ChunkType, RtexData, TextureFormat};
use rai_engine_core::texture_library::{self, Material};

use crate::engine3d::assets::library_cook;
use crate::engine3d::engine::State;
use crate::engine3d::texture::{
    BlockArraySlot, EncodedMipChain, MaterialTextureKind, MaterialTextureRole, TextureChainSource,
    TextureLayer, layer_block_array_slot,
};

/// Cada cuánto se comprueba en disco que una textura de librería pendiente ya existe.
const PENDING_CHECK_INTERVAL: Duration = Duration::from_millis(250);

pub(crate) struct FigureTexture {
    tex_idx: usize,
    /// Base `.raiasset` or loose image of the figure.
    path: PathBuf,
    /// Library material still being prepared.
    pending: Option<&'static Material>,
    /// Última comprobación de `path` mientras la librería seguía cocinando.
    checked_at: Option<Instant>,
}

impl FigureTexture {
    fn check_due(&mut self, now: Instant) -> bool {
        if !check_interval_elapsed(self.checked_at, now) {
            return false;
        }
        self.checked_at = Some(now);
        true
    }
}

fn check_interval_elapsed(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|at| now.saturating_duration_since(at) >= PENDING_CHECK_INTERVAL)
}

#[derive(Clone, Copy)]
pub(crate) struct FigureMaps {
    pub normal_tex_idx: usize,
    pub mr_tex_idx: usize,
}

/// Colour, then optionally normal and metallic-roughness.
fn read_textures(path: &Path) -> Option<Vec<RtexData>> {
    let bytes = std::fs::read(path).ok()?;
    let file = rai_engine_core::assets::read_raiasset(bytes).ok()?;
    file.chunks_of_type(ChunkType::Texture)
        .into_iter()
        .take(3)
        .map(|entry| {
            let data = file.chunk_data(entry).ok()?;
            rai_engine_core::assets::read_rtex(&mut std::io::Cursor::new(data)).ok()
        })
        .collect()
}

/// Linear mean colour from the smallest mip, for the ray tracing materials.
fn mean_color(texture: &RtexData) -> Option<[f32; 3]> {
    let level = texture.mips.len().checked_sub(1)?;
    let (width, height) =
        rai_engine_core::assets::mip_dimensions(texture.width, texture.height, level);
    let smallest = RtexData {
        width,
        height,
        texture_format: texture.texture_format,
        compression_type: texture.compression_type,
        mips: vec![texture.mips[level].clone()],
    };
    let rgba = rai_engine_core::assets::decode_rtex_mips_rgba(&smallest)?;
    Some(crate::engine3d::texture::rgba_mip0_average_linear(
        rgba.first()?,
    ))
}

/// Absolute-ish cache key of a figure image, so two projects with the same
/// project-relative path never share a layer.
fn figure_cache_key(path: &Path) -> String {
    format!("figure:{}", path.to_string_lossy().replace('\\', "/"))
}

impl State {
    /// Shared white layer for every untextured figure. It uses the texture
    /// array's reserved white fallback layer (`0`), so it never consumes a
    /// layer and cannot allocate even when the array is full.
    pub(crate) fn ensure_shared_white_tex_idx(&mut self) -> usize {
        if let Some(idx) = self.shared_white_tex_idx {
            return idx;
        }
        let idx = self.push_tex_slot(self.fallback_layer);
        self.tex_layer_albedo[idx] = [1.0, 1.0, 1.0];
        self.flat_figure_tex_indices.insert(idx);
        self.shared_white_tex_idx = Some(idx);
        idx
    }

    /// Whether `tex_idx` currently samples the shared white layer (or a
    /// library's flat placeholder) and must take its colour from the instance.
    #[must_use]
    pub(crate) fn figure_tex_uses_flat_color(&self, tex_idx: usize) -> bool {
        self.flat_figure_tex_indices.contains(&tex_idx)
    }

    /// Forgets figure texture entries and their placeholder slots. GPU layers
    /// already uploaded stay reusable through `texture_path_layers` keyed by
    /// the resolved image path; the shared white slot survives because
    /// `tex_layers` itself is kept across scene loads.
    pub(crate) fn clear_figure_texture_cache(&mut self) {
        self.figure_textures.clear();
        self.figure_maps.clear();
        self.flat_figure_tex_indices.clear();
        if let Some(idx) = self.shared_white_tex_idx {
            self.flat_figure_tex_indices.insert(idx);
        }
    }

    pub(crate) fn load_box_texture_from_path(
        &mut self,
        path: &str,
        color: [f32; 4],
    ) -> Option<usize> {
        let key = path.replace('\\', "/");
        if let Some(entry) = self.figure_textures.get(&key) {
            return Some(entry.tex_idx);
        }
        let Some(file) = self.resolve_shape_texture_path(path) else {
            return self.pending_library_texture(key, color);
        };
        let is_raiasset = file
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("raiasset"));
        let tex_idx = self.push_tex_slot(self.fallback_layer);
        if !is_raiasset {
            if !self.upload_loose_figure_texture(&file, tex_idx) {
                return None;
            }
        } else if !self.upload_figure_texture(&key, &file, tex_idx) {
            return None;
        }
        self.figure_textures.insert(
            key,
            FigureTexture {
                tex_idx,
                path: file,
                pending: None,
                checked_at: None,
            },
        );
        Some(tex_idx)
    }

    /// Flat placeholder slot for a library material that is not in the
    /// project yet. It uses the shared white layer and the colour travels per
    /// instance until the real image is uploaded into the same slot.
    fn pending_library_texture(&mut self, key: String, color: [f32; 4]) -> Option<usize> {
        let material = texture_library::material_for_project_path(&key)?;
        if key != material.project_path() || material.sources().is_none() {
            return None;
        }
        let project = Self::shape_texture_project_dir()?;
        library_cook::request_install(material, &project);
        let tex_idx = self.push_tex_slot(self.fallback_layer);
        self.tex_layer_albedo[tex_idx] =
            crate::engine3d::mesh::figure_flat_base_color([color[0], color[1], color[2]]);
        self.flat_figure_tex_indices.insert(tex_idx);
        self.figure_textures.insert(
            key,
            FigureTexture {
                tex_idx,
                path: project.join(material.project_path()),
                pending: Some(material),
                checked_at: None,
            },
        );
        Some(tex_idx)
    }

    fn push_tex_slot(&mut self, layer: TextureLayer) -> usize {
        let idx = self.tex_layers.len();
        if self.tex_layer_albedo.len() < idx {
            self.tex_layer_albedo.resize(idx, [0.75; 3]);
        }
        self.tex_layers.push(layer);
        self.tex_layer_albedo.push([0.75; 3]);
        idx
    }

    /// Undoes the `tex_layers` slot that `pack_texture_layer_kind` appends on a
    /// cache miss: figure slots are owned by `FigureTexture`, which swaps the
    /// layer in place to keep one `tex_idx` per image.
    fn drop_packed_slot(&mut self, len_before: usize, albedo_before: usize) {
        if self.tex_layers.len() > len_before {
            self.tex_layers.truncate(len_before);
            self.tex_layer_albedo.truncate(albedo_before);
            self.hi_res_tex_indices.remove(&len_before);
            self.mid_res_tex_indices.remove(&len_before);
        }
    }

    fn set_tex_slot(&mut self, idx: usize, layer: TextureLayer) {
        self.tex_layers[idx] = layer;
        self.hi_res_tex_indices.remove(&idx);
        self.mid_res_tex_indices.remove(&idx);
        match layer_block_array_slot(layer) {
            Some(BlockArraySlot::Main) => {
                self.hi_res_tex_indices.insert(idx);
            }
            Some(BlockArraySlot::Mid) => {
                self.mid_res_tex_indices.insert(idx);
            }
            None => {}
        }
    }

    /// Uploads one texture of a figure for the current tier.
    fn upload_figure_chain(
        &mut self,
        cache_key: &str,
        texture: RtexData,
        kind: MaterialTextureKind,
        role: MaterialTextureRole,
    ) -> Option<TextureLayer> {
        if texture.texture_format == TextureFormat::Rgba8UnormSrgb {
            let mip0 = texture.mips.first()?;
            let layers_before = self.tex_layers.len();
            let albedo_before = self.tex_layer_albedo.len();
            let layer = self.pack_texture_layer_kind(
                Some(cache_key),
                mip0,
                texture.width,
                texture.height,
                kind,
                role,
            );
            self.drop_packed_slot(layers_before, albedo_before);
            return (layer != self.fallback_layer).then_some(layer);
        }
        let chain = EncodedMipChain::new(
            texture.width.max(texture.height),
            texture.texture_format,
            texture.mips,
        )?;
        let layer = self.pack_cached_chain(
            cache_key,
            TextureChainSource::Encoded(&chain),
            kind,
            role,
            crate::engine3d::engine::inner::ChainPackMode::TierSwitch,
        );
        (layer != self.fallback_layer).then_some(layer)
    }

    fn upload_loose_figure_texture(&mut self, file: &Path, tex_idx: usize) -> bool {
        let Some(img) = crate::engine3d::assets::image_decode::decode_image_file(file)
            .map(|img| img.to_rgba8())
        else {
            log::warn!("[textura] no se pudo leer la imagen {}", file.display());
            return false;
        };
        let (width, height) = img.dimensions();
        let cache_key = figure_cache_key(file);
        let layers_before = self.tex_layers.len();
        let albedo_before = self.tex_layer_albedo.len();
        let layer = self.pack_texture_layer_kind(
            Some(&cache_key),
            img.as_raw(),
            width,
            height,
            MaterialTextureKind::Color,
            MaterialTextureRole::Albedo,
        );
        self.drop_packed_slot(layers_before, albedo_before);
        if layer == self.fallback_layer {
            return false;
        }
        self.set_tex_slot(tex_idx, layer);
        if self.tex_layer_albedo.len() <= tex_idx {
            self.tex_layer_albedo.resize(tex_idx + 1, [0.75; 3]);
        }
        self.tex_layer_albedo[tex_idx] =
            crate::engine3d::texture::rgba_mip0_average_linear(img.as_raw());
        self.flat_figure_tex_indices.remove(&tex_idx);
        true
    }

    /// Fills `tex_idx` (and the material map slots) from the tier file.
    fn upload_figure_texture(&mut self, _key: &str, base: &Path, tex_idx: usize) -> bool {
        if !base
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("raiasset"))
        {
            return self.upload_loose_figure_texture(base, tex_idx);
        }
        let file = Self::resolve_shape_texture_tier_path(base, self.texture_source_cap());
        let Some(mut textures) = read_textures(&file) else {
            log::warn!("[textura] no se pudo leer {}", file.display());
            return false;
        };
        if textures.is_empty() {
            return false;
        }
        let maps: Vec<RtexData> = textures.split_off(1);
        let Some(color) = textures.pop() else {
            return false;
        };
        let mean = mean_color(&color);
        let cache_base = figure_cache_key(base);
        let Some(layer) = self.upload_figure_chain(
            &format!("{cache_base}#color"),
            color,
            MaterialTextureKind::Color,
            MaterialTextureRole::Albedo,
        ) else {
            return false;
        };
        self.set_tex_slot(tex_idx, layer);
        if self.tex_layer_albedo.len() <= tex_idx {
            self.tex_layer_albedo.resize(tex_idx + 1, [0.75; 3]);
        }
        self.tex_layer_albedo[tex_idx] = mean.unwrap_or([0.75; 3]);
        self.flat_figure_tex_indices.remove(&tex_idx);

        let [normal, mr] = <[RtexData; 2]>::try_from(maps)
            .map(|maps| maps.map(Some))
            .unwrap_or_default();
        let (Some(normal), Some(mr)) = (normal, mr) else {
            return true;
        };
        let normal = self.upload_figure_chain(
            &format!("{cache_base}#normal"),
            normal,
            MaterialTextureKind::Normal,
            MaterialTextureRole::Map,
        );
        let mr = self.upload_figure_chain(
            &format!("{cache_base}#mr"),
            mr,
            MaterialTextureKind::Color,
            MaterialTextureRole::Map,
        );
        let (Some(normal), Some(mr)) = (normal, mr) else {
            return true;
        };
        // A failed upload returns the checker, which is not a valid map.
        if normal == self.fallback_layer || mr == self.fallback_layer {
            return true;
        }
        let slots = match self.figure_maps.get(&tex_idx) {
            Some(slots) => *slots,
            None => FigureMaps {
                normal_tex_idx: self.push_tex_slot(normal),
                mr_tex_idx: self.push_tex_slot(mr),
            },
        };
        self.set_tex_slot(slots.normal_tex_idx, normal);
        self.set_tex_slot(slots.mr_tex_idx, mr);
        self.figure_maps.insert(tex_idx, slots);
        true
    }

    /// Re-uploads every figure texture after a quality tier change.
    pub(crate) fn reload_figure_textures(&mut self) {
        let loaded: Vec<(String, PathBuf, usize)> = self
            .figure_textures
            .iter()
            .filter(|(_, entry)| entry.pending.is_none())
            .map(|(key, entry)| (key.clone(), entry.path.clone(), entry.tex_idx))
            .collect();
        for (key, path, tex_idx) in loaded {
            self.upload_figure_texture(&key, &path, tex_idx);
        }
    }

    /// Swaps in one library material that finished preparing. Once per frame,
    /// checking the pending file on disk at most every [`PENDING_CHECK_INTERVAL`].
    pub(crate) fn poll_figure_textures(&mut self) {
        let now = Instant::now();
        let mut ready = None;
        for (key, entry) in self.figure_textures.iter_mut() {
            let Some(material) = entry.pending else {
                continue;
            };
            let failed = library_cook::failed(&material.id);
            if !failed && !entry.check_due(now) {
                continue;
            }
            let exists = entry.path.is_file();
            if !exists && !failed {
                continue;
            }
            ready = Some((
                key.clone(),
                material,
                entry.path.clone(),
                entry.tex_idx,
                exists,
            ));
            break;
        }
        let Some((key, material, path, tex_idx, exists)) = ready else {
            return;
        };
        if exists {
            self.upload_figure_texture(&key, &path, tex_idx);
        } else {
            log::warn!("Textura de librería no disponible: {}", material.id);
        }
        if let Some(entry) = self.figure_textures.get_mut(&key) {
            entry.pending = None;
            entry.checked_at = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_checks_are_throttled() {
        let start = Instant::now();
        assert!(check_interval_elapsed(None, start));
        assert!(!check_interval_elapsed(Some(start), start));
        assert!(!check_interval_elapsed(
            Some(start),
            start + PENDING_CHECK_INTERVAL - Duration::from_millis(1)
        ));
        assert!(check_interval_elapsed(
            Some(start),
            start + PENDING_CHECK_INTERVAL
        ));
    }
}
