//! Automatic discovery of texture folders and materials under
//! `texture-library/<category>/`.
//!
//! Each subfolder is a category and every base image in it becomes a
//! material. The file name carries its metadata: `<Name>-<tileMeters>` plus
//! optional `-` separated extras, with the `_normal`, `_roughness`,
//! `_metalness` and `_thumb` sidecars associated to the same base. The scan is
//! cached and only repeated when the directory signature changes, so callers
//! can keep asking for `&'static` slices without touching the disk on every
//! frame.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant, UNIX_EPOCH};

use super::{CHECKOUT_DIR, DIR_NAME, IMAGE_EXTENSIONS, Material};

/// How often implicit lookups (`materials()`) re-check the directory signature.
/// Explicit UI refreshes ignore this throttle.
const CHECK_EVERY: Duration = Duration::from_secs(1);
/// Tile size used when the file name has no valid size segment.
const DEFAULT_TILE_METERS: f32 = 1.0;

/// Files resolved at scan time for a discovered material.
#[derive(Debug, Clone)]
pub(crate) struct DiscoveredFiles {
    pub color: PathBuf,
    pub normal: Option<PathBuf>,
    pub roughness: Option<PathBuf>,
    pub metalness: Option<PathBuf>,
    pub thumb: Option<PathBuf>,
    pub source_key: String,
}

struct CatalogState {
    roots: Vec<PathBuf>,
    signature: u64,
    revision: u64,
    materials: &'static [Material],
    last_check: Instant,
}

impl CatalogState {
    fn new() -> Self {
        let roots = library_dirs();
        let materials = leak(discover_from(&roots));
        let signature = library_signature(&roots);
        Self {
            roots,
            signature,
            revision: 1,
            materials,
            last_check: Instant::now(),
        }
    }

    /// Re-scans only if the folder signature changed. Returns whether the
    /// catalog was rebuilt.
    fn refresh(&mut self) -> bool {
        self.last_check = Instant::now();
        let signature = library_signature(&self.roots);
        if signature == self.signature {
            return false;
        }
        self.signature = signature;
        self.materials = leak(discover_from(&self.roots));
        self.revision = self.revision.wrapping_add(1);
        true
    }
}

static CATALOG: OnceLock<Mutex<CatalogState>> = OnceLock::new();

fn with_catalog<R>(run: impl FnOnce(&mut CatalogState) -> R) -> R {
    let catalog = CATALOG.get_or_init(|| Mutex::new(CatalogState::new()));
    let mut guard = catalog.lock().unwrap_or_else(PoisonError::into_inner);
    run(&mut guard)
}

pub(super) fn materials() -> &'static [Material] {
    with_catalog(|state| {
        if state.last_check.elapsed() >= CHECK_EVERY {
            state.refresh();
        }
        state.materials
    })
}

/// Checks the library folders now, rebuilding the catalog if they changed.
pub(super) fn refresh() -> bool {
    with_catalog(CatalogState::refresh)
}

/// Increases whenever the discovered materials change.
pub(super) fn revision() -> u64 {
    with_catalog(|state| state.revision)
}

/// Library roots in lookup order: next to the executable first, then the
/// checkout.
fn library_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|parent| parent.join(DIR_NAME)))
    {
        dirs.push(dir);
    }
    let checkout = PathBuf::from(CHECKOUT_DIR);
    if !dirs.iter().any(|dir| dir == &checkout) {
        dirs.push(checkout);
    }
    dirs
}

fn leak(materials: Vec<Material>) -> &'static [Material] {
    Box::leak(materials.into_boxed_slice())
}

/// Signature of everything discovery depends on: category folders and their
/// file names, sizes and modification times.
fn library_signature(roots: &[PathBuf]) -> u64 {
    let mut hasher = DefaultHasher::new();
    0u8.hash(&mut hasher);
    for root in roots {
        root.to_string_lossy().hash(&mut hasher);
        let Ok(entries) = std::fs::read_dir(root) else {
            0u8.hash(&mut hasher);
            continue;
        };
        let mut dirs: Vec<(String, PathBuf)> = entries
            .filter_map(|entry| {
                let entry = entry.ok()?;
                let path = entry.path();
                if !path.is_dir() {
                    return None;
                }
                let name = entry.file_name().into_string().ok()?;
                Some((name, path))
            })
            .collect();
        dirs.sort_by(|a, b| a.0.cmp(&b.0));
        1u8.hash(&mut hasher);
        dirs.len().hash(&mut hasher);
        for (name, dir) in dirs {
            name.hash(&mut hasher);
            if let Ok(metadata) = std::fs::metadata(&dir) {
                hash_metadata(&metadata, &mut hasher);
            }
            let Ok(files) = std::fs::read_dir(&dir) else {
                0u8.hash(&mut hasher);
                continue;
            };
            let mut names: Vec<(String, PathBuf)> = files
                .filter_map(|entry| {
                    let entry = entry.ok()?;
                    let path = entry.path();
                    let name = entry.file_name().into_string().ok()?;
                    Some((name, path))
                })
                .collect();
            names.sort_by(|a, b| a.0.cmp(&b.0));
            names.len().hash(&mut hasher);
            for (file_name, file_path) in names {
                file_name.hash(&mut hasher);
                if let Ok(metadata) = std::fs::metadata(&file_path) {
                    hash_metadata(&metadata, &mut hasher);
                }
            }
        }
    }
    hasher.finish()
}

fn hash_metadata(metadata: &std::fs::Metadata, hasher: &mut DefaultHasher) {
    metadata.len().hash(hasher);
    match metadata.modified() {
        Ok(modified) => {
            let since = modified.duration_since(UNIX_EPOCH).unwrap_or_default();
            since.as_secs().hash(hasher);
            since.subsec_nanos().hash(hasher);
        }
        Err(_) => 0u8.hash(hasher),
    }
}

/// Discovers every material in `roots/<category>/`. Exposed to tests with an
/// explicit roots list.
pub(super) fn discover_from(roots: &[PathBuf]) -> Vec<Material> {
    let mut used = HashSet::new();
    let mut materials = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        let mut dirs: Vec<(String, PathBuf)> = entries
            .filter_map(|entry| {
                let entry = entry.ok()?;
                let path = entry.path();
                if !path.is_dir() {
                    return None;
                }
                let name = entry.file_name().into_string().ok()?;
                if name.starts_with('.') {
                    return None;
                }
                Some((name, path))
            })
            .collect();
        dirs.sort_by(|a, b| a.0.cmp(&b.0));
        for (folder, path) in dirs {
            let category = sanitize_name(&folder);
            if category.is_empty() {
                continue;
            }
            discover_category(&path, &category, &mut used, &mut materials);
        }
    }
    materials
}

fn discover_category(
    dir: &Path,
    category: &str,
    used: &mut HashSet<String>,
    materials: &mut Vec<Material>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .collect();
    paths.sort();

    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    for path in paths {
        if !path.is_file() {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if file_name.starts_with('.') {
            continue;
        }
        let Some(extension) = path.extension().and_then(|ext| ext.to_str()) else {
            continue;
        };
        let extension = extension.to_ascii_lowercase();
        let Some(priority) = IMAGE_EXTENSIONS
            .iter()
            .position(|allowed| *allowed == extension)
        else {
            continue;
        };
        let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        if stem.is_empty() {
            continue;
        }
        let (base, role) = classify(stem);
        if base.is_empty() {
            continue;
        }
        let group = groups.entry(base.to_ascii_lowercase()).or_default();
        match role {
            Role::Color => {
                if group.stem.is_none() {
                    group.stem = Some(base.to_string());
                }
                choose(&mut group.color, priority, path);
            }
            Role::Normal => choose(&mut group.normal, priority, path),
            Role::Roughness => choose(&mut group.roughness, priority, path),
            Role::Metalness => choose(&mut group.metalness, priority, path),
            Role::Thumb => choose(&mut group.thumb, priority, path),
        }
    }

    for group in groups.into_values() {
        let (Some(stem), Some(color)) = (group.stem, group.color) else {
            continue;
        };
        let parsed = parse_base_name(&stem);
        if parsed.id.is_empty() {
            continue;
        }
        let id = unique_id(&parsed.id, used);
        let mut files = DiscoveredFiles {
            color: color.path,
            normal: group.normal.map(|choice| choice.path),
            roughness: group.roughness.map(|choice| choice.path),
            metalness: group.metalness.map(|choice| choice.path),
            thumb: group.thumb.map(|choice| choice.path),
            source_key: String::new(),
        };
        files.source_key = discovered_source_key(&files);
        materials.push(Material {
            id,
            name: parsed.name,
            category: category.to_string(),
            tile_meters: parsed.tile_meters,
            files,
        });
    }
}

#[derive(Clone, Copy)]
enum Role {
    Color,
    Normal,
    Roughness,
    Metalness,
    Thumb,
}

fn classify(stem: &str) -> (&str, Role) {
    let lower = stem.to_ascii_lowercase();
    for (suffix, role) in [
        ("_normal", Role::Normal),
        ("_roughness", Role::Roughness),
        ("_metalness", Role::Metalness),
        ("_thumb", Role::Thumb),
    ] {
        if lower.ends_with(suffix) && stem.len() > suffix.len() {
            return (&stem[..stem.len() - suffix.len()], role);
        }
    }
    (stem, Role::Color)
}

struct FileChoice {
    priority: usize,
    path: PathBuf,
}

#[derive(Default)]
struct Group {
    stem: Option<String>,
    color: Option<FileChoice>,
    normal: Option<FileChoice>,
    roughness: Option<FileChoice>,
    metalness: Option<FileChoice>,
    thumb: Option<FileChoice>,
}

fn choose(slot: &mut Option<FileChoice>, priority: usize, path: PathBuf) {
    let better = match slot {
        None => true,
        Some(current) => {
            priority < current.priority || (priority == current.priority && path < current.path)
        }
    };
    if better {
        *slot = Some(FileChoice { priority, path });
    }
}

/// Metadata encoded in `<Name>-<tileMeters>[<extras>]`.
struct ParsedName {
    id: String,
    name: String,
    tile_meters: f32,
}

fn parse_base_name(base: &str) -> ParsedName {
    let trimmed = base.trim();
    let (name_part, rest) = match trimmed.split_once('-') {
        Some((name, rest)) => (name.trim(), Some(rest)),
        None => (trimmed, None),
    };
    let name = if name_part.is_empty() {
        trimmed.to_string()
    } else {
        name_part.to_string()
    };
    let tile_meters = rest
        .and_then(|rest| rest.split('-').next())
        .and_then(parse_tile_meters)
        .unwrap_or(DEFAULT_TILE_METERS);
    ParsedName {
        id: sanitize_name(&name),
        name,
        tile_meters,
    }
}

fn parse_tile_meters(segment: &str) -> Option<f32> {
    let segment = segment.trim();
    let numeric = segment
        .strip_suffix('m')
        .or_else(|| segment.strip_suffix('M'))
        .unwrap_or(segment)
        .trim();
    let value: f32 = numeric.parse().ok()?;
    (value.is_finite() && value > 0.0).then_some(value)
}

/// Normalizes a stem or folder name to `[a-z0-9_]+`.
fn sanitize_name(value: &str) -> String {
    let mut sanitized = String::new();
    let mut last_underscore = true;
    for ch in value.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() {
            sanitized.push(lower);
            last_underscore = false;
        } else if !sanitized.is_empty() && !last_underscore {
            sanitized.push('_');
            last_underscore = true;
        }
    }
    while sanitized.ends_with('_') {
        sanitized.pop();
    }
    sanitized
}

fn unique_id(base: &str, used: &mut HashSet<String>) -> String {
    if !used.contains(base) {
        used.insert(base.to_string());
        return base.to_string();
    }
    let mut counter = 2u32;
    loop {
        let candidate = format!("{base}_{counter}");
        if !used.contains(&candidate) {
            used.insert(candidate.clone());
            return candidate;
        }
        counter += 1;
    }
}

fn discovered_source_key(files: &DiscoveredFiles) -> String {
    let mut hasher = DefaultHasher::new();
    file_stamp(&files.color).hash(&mut hasher);
    for path in [
        &files.normal,
        &files.roughness,
        &files.metalness,
        &files.thumb,
    ] {
        match path {
            Some(path) => {
                1u8.hash(&mut hasher);
                file_stamp(path).hash(&mut hasher);
            }
            None => 0u8.hash(&mut hasher),
        }
    }
    format!("{:016x}", hasher.finish())
}

fn file_stamp(path: &Path) -> u64 {
    let mut hasher = DefaultHasher::new();
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .hash(&mut hasher);
    if let Ok(metadata) = std::fs::metadata(path) {
        hash_metadata(&metadata, &mut hasher);
    }
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "rai-texture-discovery-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn write(path: PathBuf) -> PathBuf {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&path, b"x").unwrap();
        path
    }

    fn assert_tile(material: &Material, expected: f32) {
        assert!(
            (material.tile_meters - expected).abs() < 0.0001,
            "{}: {} != {expected}",
            material.id,
            material.tile_meters
        );
    }

    #[test]
    fn discovers_images_in_category_folders_and_ignores_other_files() {
        let root = temp_root("categories");
        write(root.join("wood/Oak Floor-1.5.png"));
        write(root.join("stone/Rock Wall.jpg"));
        write(root.join("glass/Mirror.webp"));
        write(root.join("wood/.hidden.png"));
        write(root.join("wood/notes.txt"));
        write(root.join("root_image.png"));
        write(root.join("wood/nested/deep.png"));

        let materials = discover_from(std::slice::from_ref(&root));
        let wood = materials
            .iter()
            .find(|m| m.id == "oak_floor")
            .expect("wood material");
        assert_eq!(wood.category, "wood");
        assert_eq!(wood.name, "Oak Floor");
        assert_tile(wood, 1.5);
        assert!(wood.color_path().is_some());

        let stone = materials
            .iter()
            .find(|m| m.id == "rock_wall")
            .expect("stone material");
        assert_eq!(stone.category, "stone");
        assert_eq!(stone.name, "Rock Wall");
        assert_tile(stone, 1.0);
        let glass = materials
            .iter()
            .find(|m| m.id == "mirror")
            .expect("new category");
        assert_eq!(glass.category, "glass");

        assert_eq!(materials.len(), 3);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn associated_sidecars_follow_the_name_and_tile_base() {
        let root = temp_root("sidecars");
        let color = write(root.join("masonry/Brick Wall-2.png"));
        let normal = write(root.join("masonry/Brick Wall-2_normal.jpg"));
        let roughness = write(root.join("masonry/Brick Wall-2_roughness.png"));
        let metalness = write(root.join("masonry/Brick Wall-2_metalness.webp"));
        let thumb = write(root.join("masonry/Brick Wall-2_thumb.webp"));
        write(root.join("masonry/Plain.webp"));

        let materials = discover_from(std::slice::from_ref(&root));
        let full = materials
            .iter()
            .find(|m| m.id == "brick_wall")
            .expect("brick wall");
        assert_eq!(full.name, "Brick Wall");
        assert_tile(full, 2.0);
        assert_eq!(full.color_path(), Some(color));
        assert_eq!(full.normal_path(), Some(normal.clone()));
        assert_eq!(full.roughness_path(), Some(roughness.clone()));
        assert_eq!(full.metalness_path(), Some(metalness.clone()));
        assert_eq!(full.thumbnail_path(), Some(thumb));
        let sources = full.sources().expect("pbr sources");
        assert_eq!(sources.color, root.join("masonry/Brick Wall-2.png"));
        assert_eq!(sources.normal, normal);
        assert_eq!(sources.roughness, roughness);
        assert_eq!(sources.metalness, Some(metalness));

        let plain = materials.iter().find(|m| m.id == "plain").expect("plain");
        assert_eq!(plain.name, "Plain");
        assert_tile(plain, 1.0);
        assert!(plain.color_path().is_some());
        assert!(plain.thumbnail_path().is_none());
        assert!(plain.sources().is_none());

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn parses_name_tile_extras_and_defaults() {
        let parsed = parse_base_name("Oak Wood-0.8");
        assert_eq!(parsed.id, "oak_wood");
        assert_eq!(parsed.name, "Oak Wood");
        assert!((parsed.tile_meters - 0.8).abs() < 0.0001);

        let parsed = parse_base_name("Name-2.5");
        assert_eq!(parsed.id, "name");
        assert_eq!(parsed.name, "Name");
        assert!((parsed.tile_meters - 2.5).abs() < 0.0001);

        let parsed = parse_base_name("Name-2.5m");
        assert!((parsed.tile_meters - 2.5).abs() < 0.0001);

        let parsed = parse_base_name("Name-2.5-extra");
        assert_eq!(parsed.name, "Name");
        assert!((parsed.tile_meters - 2.5).abs() < 0.0001);

        let parsed = parse_base_name("Oak   Wood!!-1");
        assert_eq!(parsed.id, "oak_wood");

        let parsed = parse_base_name("Name");
        assert_eq!(parsed.name, "Name");
        assert_eq!(parsed.tile_meters, 1.0);

        for base in ["Name-bad", "Name-0", "Name--2"] {
            let parsed = parse_base_name(base);
            assert_eq!(parsed.name, "Name", "{base}");
            assert_eq!(parsed.tile_meters, 1.0, "{base}");
        }
    }

    #[test]
    fn discovers_metadata_and_sidecars_from_file_names() {
        let root = temp_root("metadata");
        write(root.join("wood/Name-2.5.webp"));
        write(root.join("wood/Name-2.5_normal.jpg"));
        write(root.join("wood/Name-2.5_roughness.webp"));
        write(root.join("wood/Name-2.5_thumb.webp"));
        write(root.join("wood/Extra Name-1.5-extra.webp"));
        write(root.join("stone/No Size.webp"));
        write(root.join("metal/Bad Size-abc.webp"));

        let materials = discover_from(std::slice::from_ref(&root));
        let name = materials.iter().find(|m| m.id == "name").expect("Name-2.5");
        assert_eq!(name.name, "Name");
        assert_tile(name, 2.5);
        assert_eq!(
            name.normal_path(),
            Some(root.join("wood/Name-2.5_normal.jpg"))
        );
        assert_eq!(
            name.roughness_path(),
            Some(root.join("wood/Name-2.5_roughness.webp"))
        );
        assert_eq!(
            name.thumbnail_path(),
            Some(root.join("wood/Name-2.5_thumb.webp"))
        );

        let extra = materials
            .iter()
            .find(|m| m.id == "extra_name")
            .expect("Extra Name-1.5-extra");
        assert_eq!(extra.name, "Extra Name");
        assert_tile(extra, 1.5);

        let no_size = materials
            .iter()
            .find(|m| m.id == "no_size")
            .expect("No Size");
        assert_eq!(no_size.name, "No Size");
        assert_tile(no_size, 1.0);

        let bad_size = materials
            .iter()
            .find(|m| m.id == "bad_size")
            .expect("Bad Size-abc");
        assert_eq!(bad_size.name, "Bad Size");
        assert_tile(bad_size, 1.0);

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn ignores_sidecars_and_license_as_independent_textures() {
        let root = temp_root("ignore");
        write(root.join("wood/Planks-2.webp"));
        write(root.join("wood/Planks-2_normal.jpg"));
        write(root.join("wood/Planks-2_roughness.webp"));
        write(root.join("wood/Planks-2_metalness.webp"));
        write(root.join("wood/Planks-2_thumb.webp"));
        write(root.join("wood/orphan_normal.jpg"));
        write(root.join("wood/LICENSE.txt"));
        write(root.join("wood/.hidden.png"));

        let materials = discover_from(std::slice::from_ref(&root));
        assert_eq!(materials.len(), 1);
        assert_eq!(materials[0].id, "planks");
        assert_eq!(materials[0].name, "Planks");
        assert_tile(&materials[0], 2.0);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn sanitizes_names_and_suffixes_id_collisions() {
        let root = temp_root("sanitize");
        write(root.join("Stone Wall/My Texture-1.png"));
        write(root.join("Stone Wall/My Texture-2.jpg"));
        write(root.join("wood/rock@!!_wall-1.png"));

        let materials = discover_from(std::slice::from_ref(&root));
        let mut ids: Vec<&str> = materials.iter().map(|m| m.id.as_str()).collect();
        ids.sort_unstable();
        assert_eq!(ids, ["my_texture", "my_texture_2", "rock_wall"]);
        assert!(materials.iter().all(|m| {
            m.category
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
                && m.id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        }));
        assert!(materials.iter().any(|m| m.category == "stone_wall"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn signature_changes_when_files_change() {
        let root = temp_root("signature");
        let before = library_signature(std::slice::from_ref(&root));
        write(root.join("wood/new-1.png"));
        let added = library_signature(std::slice::from_ref(&root));
        assert_ne!(before, added);
        let path = root.join("wood/new-1.png");
        std::fs::remove_file(&path).unwrap();
        let removed = library_signature(std::slice::from_ref(&root));
        assert_ne!(added, removed);
        let _ = std::fs::remove_dir_all(root);
    }
}
