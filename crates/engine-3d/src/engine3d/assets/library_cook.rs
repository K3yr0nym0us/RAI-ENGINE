//! Prepares the built-in texture library off the main thread.
//!
//! Block-compressing a material takes seconds, so each one is cooked once into
//! a shared cache (`texture-library/cooked/`) and projects get a file copy. A
//! single worker does both; callers poll [`progress`], [`failed`] or the
//! existence of the project file, which is written last.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use rai_engine_core::assets::{
    BakeInput, MaterialDesc, RtexData, SourceExt, TextureCompressionProfile,
    compress_rtex_bc7_parallel, compress_rtex_image, mip_dimensions, read_raiasset_texture_side,
};
use rai_engine_core::texture_library::{self, Material, Sources};

use super::shape_texture::{TIERS, downscale_rgba_to_max_side, tier_path};

/// Bump when the cooked bytes change for the same source images.
const COOK_VERSION: u32 = 3;
/// The renderer never samples material maps above this side.
const MAX_MAP_SIDE: u32 = 2048;

struct Task {
    material: &'static Material,
    /// Project directory to copy into; `None` only fills the cache.
    project: Option<PathBuf>,
}

#[derive(Default)]
struct Queue {
    tasks: VecDeque<Task>,
    failed: HashSet<&'static str>,
    /// Cache-only tasks queued and finished since the worker was last idle.
    prepare_total: usize,
    prepare_done: usize,
    running: bool,
}

static QUEUE: Mutex<Option<Queue>> = Mutex::new(None);
/// Serializes encoding between the worker and [`install_now`].
static COOKING: Mutex<()> = Mutex::new(());

fn with_queue<R>(run: impl FnOnce(&mut Queue) -> R) -> R {
    let mut guard: MutexGuard<'_, Option<Queue>> =
        QUEUE.lock().unwrap_or_else(PoisonError::into_inner);
    run(guard.get_or_insert_default())
}

/// Queues every packaged material that is not cooked yet. Cheap to repeat.
pub fn prepare_all() {
    let pending: Vec<&'static Material> = texture_library::materials()
        .iter()
        .filter(|m| !cache_ready(&cache_dir(m), m) && m.sources().is_some())
        .collect();
    with_queue(|queue| {
        for material in pending {
            let queued = queue.tasks.iter().any(|t| t.material.id == material.id);
            if !queued && !queue.failed.contains(material.id.as_str()) {
                queue.tasks.push_back(Task {
                    material,
                    project: None,
                });
                queue.prepare_total += 1;
            }
        }
        start_worker(queue);
    });
}

/// Puts the material in `project` ahead of the background preparation.
pub fn request_install(material: &'static Material, project: &Path) {
    with_queue(|queue| {
        queue.failed.remove(material.id.as_str());
        let queued = queue
            .tasks
            .iter()
            .any(|t| t.material.id == material.id && t.project.as_deref() == Some(project));
        if !queued {
            queue.tasks.push_front(Task {
                material,
                project: Some(project.to_path_buf()),
            });
        }
        start_worker(queue);
    });
}

/// Blocking variant for saving and packaging.
pub fn install_now(material: &Material, project: &Path) -> Result<(), String> {
    if project.join(material.project_path()).is_file() {
        return Ok(());
    }
    install(material, &cooked(material)?, project)
}

/// `(done, total)` of the background preparation, while it is running.
pub fn progress() -> Option<(usize, usize)> {
    with_queue(|queue| {
        (queue.prepare_done < queue.prepare_total)
            .then_some((queue.prepare_done, queue.prepare_total))
    })
}

/// The last request for this material could not be completed.
pub fn failed(id: &str) -> bool {
    with_queue(|queue| queue.failed.contains(id))
}

fn start_worker(queue: &mut Queue) {
    if queue.running || queue.tasks.is_empty() {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("texture-library".to_string())
        .spawn(work);
    match spawned {
        Ok(_) => queue.running = true,
        Err(err) => log::error!("[textures] no se pudo lanzar la preparación: {err}"),
    }
}

fn work() {
    loop {
        let task = with_queue(|queue| {
            let task = queue.tasks.pop_front();
            if task.is_none() {
                queue.running = false;
                queue.prepare_total = 0;
                queue.prepare_done = 0;
            }
            task
        });
        let Some(task) = task else {
            return;
        };
        let started = std::time::Instant::now();
        let result = cooked(task.material).and_then(|cache| match &task.project {
            Some(project) => install(task.material, &cache, project),
            None => Ok(()),
        });
        match &result {
            Ok(()) => log::info!(
                "[textures] {} preparada en {:.1} s",
                task.material.id,
                started.elapsed().as_secs_f32()
            ),
            Err(err) => log::warn!("[textures] {}: {err}", task.material.id),
        }
        with_queue(|queue| {
            if result.is_err() {
                queue.failed.insert(task.material.id.as_str());
            }
            if task.project.is_none() {
                queue.prepare_done += 1;
            }
        });
    }
}

fn cache_dir(material: &Material) -> PathBuf {
    texture_library::cooked_dir().join(format!(
        "{}-v{COOK_VERSION}-{}",
        material.id,
        material.source_key()
    ))
}

/// Base file of a cooked cache: the current `<name>.raiasset` or, for caches
/// written before it existed, the legacy largest tier file.
fn cache_base_file(dir: &Path, material: &Material) -> Option<PathBuf> {
    let base = dir.join(base_name(material));
    if base.is_file() {
        return Some(base);
    }
    let legacy = tier_path(&base, TIERS[TIERS.len() - 1].into());
    legacy.is_file().then_some(legacy)
}

fn cache_ready(dir: &Path, material: &Material) -> bool {
    dir.is_dir() && cache_base_file(dir, material).is_some()
}

/// Cache directory of a material, cooking it first if needed.
fn cooked(material: &Material) -> Result<PathBuf, String> {
    let dir = cache_dir(material);
    let _cooking = COOKING.lock().unwrap_or_else(PoisonError::into_inner);
    if cache_ready(&dir, material) {
        return Ok(dir);
    }
    if dir.exists() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    let sources = material
        .sources()
        .ok_or_else(|| "library images are missing".to_string())?;
    let partial = dir.with_extension(format!("part{}", std::process::id()));
    std::fs::create_dir_all(&partial).map_err(|e| e.to_string())?;
    let result = cook(&sources, &partial.join(base_name(material)), &TIERS)
        .and_then(|()| std::fs::rename(&partial, &dir).map_err(|e| e.to_string()));
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&partial);
    }
    // Another process may have finished the same material first.
    if cache_ready(&dir, material) {
        Ok(dir)
    } else {
        result.map(|()| dir)
    }
}

fn base_name(material: &Material) -> String {
    format!("lib_{}_pbr.raiasset", material.id)
}

/// Copies the base and the tier copies strictly smaller than its real side
/// into the project; the base goes last.
fn install(material: &Material, cache: &Path, project: &Path) -> Result<(), String> {
    let base = project.join(material.project_path());
    let shapes = base.parent().ok_or("invalid project directory")?;
    std::fs::create_dir_all(shapes).map_err(|e| e.to_string())?;
    let cached_base = cache.join(base_name(material));
    let source_base = cache_base_file(cache, material)
        .ok_or_else(|| format!("cooked texture missing in {}", cache.display()))?;
    let base_real_side = read_raiasset_texture_side(&source_base)
        .ok_or_else(|| format!("invalid cooked texture {}", source_base.display()))?;
    let mut copies: Vec<(PathBuf, PathBuf)> = TIERS
        .iter()
        .filter(|&&tier| u32::from(tier) < base_real_side)
        .filter_map(|&tier| {
            let from = tier_path(&cached_base, tier.into());
            from.is_file()
                .then(|| (from, tier_path(&base, tier.into())))
        })
        .collect();
    copies.push((source_base, base));
    for (from, to) in copies {
        let partial = to.with_extension("part");
        std::fs::copy(&from, &partial)
            .and_then(|_| std::fs::rename(&partial, &to))
            .map_err(|e| format!("{}: {e}", to.display()))?;
    }
    Ok(())
}

struct Image {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Image {
    fn open(path: &Path) -> Result<Self, String> {
        let img = rai_engine_core::assets::image_decode::decode_image_file(path)
            .ok_or_else(|| format!("invalid image or out of limits: {}", path.display()))?
            .to_rgba8();
        let (width, height) = img.dimensions();
        Ok(Self {
            width,
            height,
            pixels: img.into_raw(),
        })
    }

    /// Pixels no larger than `side`.
    fn fit(&self, side: u32) -> (u32, u32, Vec<u8>) {
        downscale_rgba_to_max_side(&self.pixels, self.width, self.height, side)
    }
}

/// The mip chain of `full` starting at its first level that fits in `side`.
fn tail(full: &RtexData, side: u32) -> RtexData {
    let size = |level| mip_dimensions(full.width, full.height, level);
    let first = (0..full.mips.len())
        .find(|&level| {
            let (w, h) = size(level);
            w.max(h) <= side
        })
        .unwrap_or(0);
    let (width, height) = size(first);
    RtexData {
        width,
        height,
        texture_format: full.texture_format,
        compression_type: full.compression_type,
        mips: full.mips[first..].to_vec(),
    }
}

/// glTF packing: G = roughness, B = metalness.
fn metallic_roughness(roughness: &Image, metalness: Option<&Image>) -> Result<Image, String> {
    if metalness.is_some_and(|m| (m.width, m.height) != (roughness.width, roughness.height)) {
        return Err("roughness and metalness sizes differ".into());
    }
    let mut pixels = vec![255u8; roughness.pixels.len()];
    for (at, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        pixel[1] = roughness.pixels[at * 4];
        pixel[2] = metalness.map_or(0, |m| m.pixels[at * 4]);
    }
    Ok(Image {
        width: roughness.width,
        height: roughness.height,
        pixels,
    })
}

fn join<T>(handle: std::thread::ScopedJoinHandle<'_, Result<T, String>>) -> Result<T, String> {
    handle
        .join()
        .unwrap_or_else(|_| Err("texture encoder panicked".into()))
}

/// Writes the base `.raiasset` (largest version) and only the requested tiers
/// strictly below its real side, holding colour, normal and MR in that order.
/// Only the largest tier is encoded; the others reuse its smaller mips.
fn cook(sources: &Sources, base: &Path, tiers: &[u16]) -> Result<(), String> {
    let (color, normal, roughness, metalness) = std::thread::scope(|scope| {
        let normal = scope.spawn(|| Image::open(&sources.normal));
        let roughness = scope.spawn(|| Image::open(&sources.roughness));
        let metalness = sources
            .metalness
            .as_deref()
            .map(|path| scope.spawn(move || Image::open(path)));
        let color = Image::open(&sources.color);
        Ok::<_, String>((
            color?,
            join(normal)?,
            join(roughness)?,
            metalness.map(join).transpose()?,
        ))
    })?;
    let mr = metallic_roughness(&roughness, metalness.as_ref())?;
    drop((roughness, metalness));

    let largest = u32::from(tiers.iter().copied().max().unwrap_or(0));
    let map_side = largest.min(MAX_MAP_SIDE);
    let (color, normal, mr) = std::thread::scope(|scope| {
        let normal = scope.spawn(|| {
            let (w, h, pixels) = normal.fit(map_side);
            compress_rtex_image(&pixels, w, h, TextureCompressionProfile::Bc5)
        });
        let (w, h, pixels) = color.fit(largest);
        let color = compress_rtex_bc7_parallel(&pixels, w, h);
        let (w, h, pixels) = mr.fit(map_side);
        let mr = compress_rtex_bc7_parallel(&pixels, w, h);
        Ok::<_, String>((color?, join(normal)?, mr?))
    })?;

    let base_textures = vec![
        tail(&color, largest),
        tail(&normal, largest.min(MAX_MAP_SIDE)),
        tail(&mr, largest.min(MAX_MAP_SIDE)),
    ];
    let base_real_side = base_textures
        .iter()
        .map(|texture| texture.width.max(texture.height))
        .max()
        .unwrap_or(0);
    for &tier in tiers {
        let side = u32::from(tier);
        if side >= base_real_side {
            continue;
        }
        let map_side = side.min(MAX_MAP_SIDE);
        let textures = vec![
            tail(&color, side),
            tail(&normal, map_side),
            tail(&mr, map_side),
        ];
        write_cooked_asset(&tier_path(base, side), tier, textures)?;
    }
    write_cooked_asset(base, largest as u16, base_textures)?;
    Ok(())
}

fn write_cooked_asset(path: &Path, tier: u16, textures: Vec<RtexData>) -> Result<(), String> {
    let input = BakeInput {
        category: 0,
        source_ext: SourceExt::Unknown,
        source_size: 0,
        source_mtime_secs: 0,
        source_sha256: None,
        bake_tier: tier,
        textures,
        // Names the role of each texture for the build cook.
        materials: vec![MaterialDesc {
            material_index: 0,
            texture_chunk_index: 0,
            normal_texture_chunk_index: 1,
            metallic_roughness_texture_chunk_index: 2,
            occlusion_texture_chunk_index: u32::MAX,
            emissive_texture_chunk_index: u32::MAX,
            name: "library".to_string(),
            base_color_factor: [1.0; 4],
            emissive_factor: [0.0; 3],
            normal_scale: 1.0,
            alpha_mode: 0,
            alpha_cutoff: 0.5,
        }],
        editor_parts: Vec::new(),
        play_parts: None,
        skinned_parts: None,
        skeleton: None,
        clips: Vec::new(),
    };
    rai_engine_core::assets::write_raiasset_atomic(path, &input).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rai_engine_core::assets::{
        ChunkType, CompressionType, PlatformTextureProfile, TextureFormat, read_raiasset,
        read_rtex, transcode_raiasset_textures, write_raiasset,
    };

    fn textures(bytes: Vec<u8>) -> Vec<(u32, RtexData)> {
        let file = read_raiasset(bytes).unwrap();
        file.chunks_of_type(ChunkType::Texture)
            .into_iter()
            .map(|entry| {
                let data = file.chunk_data(entry).unwrap();
                let rtex = read_rtex(&mut std::io::Cursor::new(data)).unwrap();
                (entry.chunk_index, rtex)
            })
            .collect()
    }

    /// Timing of the whole library on this machine:
    /// `cargo test --release -p rai-engine-3d cooks_the_library -- --ignored --nocapture`.
    #[test]
    #[ignore = "slow; needs the packaged library"]
    fn cooks_the_library_in_reasonable_time() {
        let dir = std::env::temp_dir().join(format!("rai-lib-all-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let total = std::time::Instant::now();
        for material in texture_library::materials() {
            let started = std::time::Instant::now();
            let sources = material.sources().expect("packaged material");
            cook(&sources, &dir.join(base_name(material)), &TIERS).unwrap();
            println!("{}: {:.2} s", material.id, started.elapsed().as_secs_f32());
        }
        println!("total: {:.1} s", total.elapsed().as_secs_f32());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cooks_the_three_maps_with_their_roles() {
        let dir = std::env::temp_dir().join(format!("rai-lib-cook-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, color: [u8; 3]| {
            let path = dir.join(name);
            image::RgbImage::from_pixel(64, 64, image::Rgb(color))
                .save(&path)
                .unwrap();
            path
        };
        let sources = Sources {
            color: write("c.png", [200, 40, 40]),
            normal: write("n.png", [128, 128, 255]),
            roughness: write("r.png", [90, 90, 90]),
            metalness: Some(write("m.png", [255, 255, 255])),
        };
        let base = dir.join("lib_x_pbr.raiasset");

        cook(&sources, &base, &TIERS).unwrap();

        assert!(base.is_file(), "base file must exist");
        assert!(!tier_path(&base, 4096).exists());
        assert!(!tier_path(&base, 512).exists());
        let bytes = std::fs::read(&base).unwrap();
        let baked = textures(bytes.clone());
        let formats: Vec<_> = baked.iter().map(|(i, t)| (*i, t.texture_format)).collect();
        assert_eq!(
            formats,
            [
                (0, TextureFormat::Bc7Unorm),
                (1, TextureFormat::Bc5Unorm),
                (2, TextureFormat::Bc7Unorm)
            ]
        );
        let mr = rai_engine_core::assets::decode_rtex_mips_rgba(&baked[2].1).unwrap();
        assert!(mr[0][1].abs_diff(90) <= 2 && mr[0][2] >= 253);

        let android =
            transcode_raiasset_textures(&bytes, PlatformTextureProfile::AndroidAstc).unwrap();
        assert!(
            textures(android)
                .iter()
                .all(|(_, t)| t.texture_format == TextureFormat::Astc6x6Unorm)
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn write_source_set(dir: &Path, side: u32) -> Sources {
        let write = |name: &str, color: [u8; 3]| {
            let path = dir.join(name);
            image::RgbImage::from_pixel(side, side, image::Rgb(color))
                .save(&path)
                .unwrap();
            path
        };
        Sources {
            color: write("c.png", [200, 40, 40]),
            normal: write("n.png", [128, 128, 255]),
            roughness: write("r.png", [90, 90, 90]),
            metalness: Some(write("m.png", [255, 255, 255])),
        }
    }

    #[test]
    fn cook_skips_tiers_at_or_above_the_real_base_side() {
        let dir = std::env::temp_dir().join(format!("rai-lib-cook-520-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sources = write_source_set(&dir, 520);
        let base = dir.join("lib_x_pbr.raiasset");
        cook(&sources, &base, &TIERS).unwrap();
        assert_eq!(read_raiasset_texture_side(&base), Some(520));
        let tier_512 = tier_path(&base, 512);
        assert!(
            read_raiasset_texture_side(&tier_512).is_some_and(|side| side < 520),
            "512 tier exists and is strictly smaller"
        );
        for side in [1024u32, 2048, 4096] {
            assert!(!tier_path(&base, side).exists(), "unexpected tier {side}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn write_side_file(path: &Path, side: u32, bake_tier: u16) {
        let input = BakeInput {
            category: 0,
            source_ext: SourceExt::Unknown,
            source_size: 1,
            source_mtime_secs: 0,
            source_sha256: None,
            bake_tier,
            textures: vec![RtexData {
                width: side,
                height: side,
                texture_format: TextureFormat::Bc7Unorm,
                compression_type: CompressionType::None,
                mips: Vec::new(),
            }],
            materials: Vec::new(),
            editor_parts: Vec::new(),
            play_parts: None,
            skinned_parts: None,
            skeleton: None,
            clips: Vec::new(),
        };
        let mut bytes = Vec::new();
        write_raiasset(&mut bytes, &input).unwrap();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn install_copies_base_and_strictly_smaller_tiers_without_t4096() {
        let material = texture_library::materials()
            .first()
            .expect("packaged material");
        let root = std::env::temp_dir().join(format!("rai-lib-install-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let cache = root.join("cache");
        let project = root.join("project");
        let cached_base = cache.join(base_name(material));
        write_side_file(&cached_base, 2048, 4096);
        write_side_file(&tier_path(&cached_base, 1024), 1024, 1024);
        write_side_file(&tier_path(&cached_base, 512), 512, 512);
        std::fs::create_dir_all(&project).unwrap();

        install(material, &cache, &project).unwrap();

        let base = project.join(material.project_path());
        assert_eq!(read_raiasset_texture_side(&base), Some(2048));
        assert!(tier_path(&base, 1024).is_file());
        assert!(tier_path(&base, 512).is_file());
        assert!(!tier_path(&base, 2048).exists());
        assert!(!tier_path(&base, 4096).exists());
        assert!(cache_ready(&cache, material));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cache_ready_accepts_the_base_without_t4096_and_legacy_caches() {
        let material = texture_library::materials()
            .first()
            .expect("packaged material");
        let dir = std::env::temp_dir().join(format!("rai-lib-ready-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!cache_ready(&dir, material));
        let base = dir.join(base_name(material));
        write_side_file(&base, 2048, 4096);
        assert!(cache_ready(&dir, material));
        assert!(!tier_path(&base, 4096).exists());
        std::fs::remove_file(&base).unwrap();
        assert!(!cache_ready(&dir, material));
        write_side_file(&tier_path(&base, 4096), 2048, 4096);
        assert!(cache_ready(&dir, material));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_accepts_legacy_cache_and_skips_its_redundant_copies() {
        let material = texture_library::materials()
            .first()
            .expect("packaged material");
        let root = std::env::temp_dir().join(format!("rai-lib-legacy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let cache = root.join("cache");
        let project = root.join("project");
        let cached_base = cache.join(base_name(material));
        write_side_file(&tier_path(&cached_base, 4096), 2048, 4096);
        write_side_file(&tier_path(&cached_base, 2048), 2048, 2048);
        write_side_file(&tier_path(&cached_base, 1024), 1024, 1024);
        write_side_file(&tier_path(&cached_base, 512), 512, 512);
        std::fs::create_dir_all(&project).unwrap();

        install(material, &cache, &project).unwrap();

        let base = project.join(material.project_path());
        assert_eq!(read_raiasset_texture_side(&base), Some(2048));
        assert!(tier_path(&base, 1024).is_file());
        assert!(tier_path(&base, 512).is_file());
        assert!(!tier_path(&base, 2048).exists());
        assert!(!tier_path(&base, 4096).exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
