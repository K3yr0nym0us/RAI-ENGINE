//! Real resolution and tier selection for figure `.raiasset` textures.
//!
//! Tier files are named `<stem>_t<side>.raiasset`, but the name is only a
//! convention: a 2K source baked for tier 4096 still stores 2K textures. All
//! decisions read the real side (`max(width, height)`) from the RTEX headers of
//! the file's texture chunks, using only the asset header, the chunk directory
//! and each texture's header.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use super::image_decode::MAX_IMAGE_SIDE;
use super::raiasset::{ASSET_HEADER_SIZE, CHUNK_ENTRY_SIZE, RAI_FORMAT_VERSION, RAIA_MAGIC};
use super::rtex::{RTEX_MAGIC, RTEX_VERSION};

/// Layout of the fixed `.rtex` header: magic, version, width, height and metadata.
const RTEX_HEADER_SIZE: usize = 19;
/// `AssetHeader` bytes 14..16 hold `bake_tier`; tier copies differ only there.
const BAKE_TIER_RANGE: std::ops::Range<usize> = 14..16;
const CHUNK_TYPE_TEXTURE: u32 = 1;

/// Splits a file stem ending in `_t<digits>` into its base stem and suffix.
pub fn split_tier_stem(stem: &str) -> Option<(&str, u32)> {
    let (base, suffix) = stem.rsplit_once("_t")?;
    if base.is_empty() || suffix.is_empty() || !suffix.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some((base, suffix.parse::<u32>().ok()?))
}

/// Real maximum side over all texture chunks of a `.raiasset`.
///
/// Reads only the 128-byte asset header, the chunk directory and each texture
/// chunk's 19-byte RTEX header. Missing, truncated, corrupt or compressed
/// texture chunks return `None` without panicking.
pub fn read_raiasset_texture_side(path: &Path) -> Option<u32> {
    let mut file = File::open(path).ok()?;
    let file_len = file.metadata().ok()?.len();
    let mut header = [0u8; ASSET_HEADER_SIZE];
    file.read_exact(&mut header).ok()?;
    if &header[0..4] != RAIA_MAGIC {
        return None;
    }
    if u16::from_le_bytes([header[4], header[5]]) != RAI_FORMAT_VERSION {
        return None;
    }
    let chunk_count = usize::from(u16::from_le_bytes([header[16], header[17]]));
    let directory_len = chunk_count.checked_mul(CHUNK_ENTRY_SIZE)?;
    let directory_end = u64::try_from(ASSET_HEADER_SIZE.checked_add(directory_len)?).ok()?;
    if file_len < directory_end {
        return None;
    }
    let mut directory = vec![0u8; directory_len];
    file.read_exact(&mut directory).ok()?;

    let mut max_side = 0u32;
    let mut texture_count = 0usize;
    for entry in directory.as_chunks::<CHUNK_ENTRY_SIZE>().0 {
        let chunk_type = u32::from_le_bytes(entry[0..4].try_into().ok()?);
        if chunk_type != CHUNK_TYPE_TEXTURE {
            continue;
        }
        let compressed = entry[8] != 0;
        if compressed {
            return None;
        }
        let offset = u64::from_le_bytes(entry[16..24].try_into().ok()?);
        let size = u64::from_le_bytes(entry[24..32].try_into().ok()?);
        if size < RTEX_HEADER_SIZE as u64 {
            return None;
        }
        let end = offset.checked_add(size)?;
        if end > file_len || offset < directory_end {
            return None;
        }
        file.seek(SeekFrom::Start(offset)).ok()?;
        let mut rtex = [0u8; RTEX_HEADER_SIZE];
        file.read_exact(&mut rtex).ok()?;
        if &rtex[0..4] != RTEX_MAGIC {
            return None;
        }
        if u16::from_le_bytes([rtex[4], rtex[5]]) != RTEX_VERSION {
            return None;
        }
        let width = u32::from_le_bytes(rtex[6..10].try_into().ok()?);
        let height = u32::from_le_bytes(rtex[10..14].try_into().ok()?);
        if width == 0 || height == 0 || width > MAX_IMAGE_SIDE || height > MAX_IMAGE_SIDE {
            return None;
        }
        let mip_count = usize::from(rtex[14]);
        let max_mips = (u32::BITS - width.max(height).leading_zeros()) as usize;
        if mip_count > max_mips {
            return None;
        }
        if rtex[15] > 4 || rtex[16] != 0 {
            return None;
        }
        max_side = max_side.max(width.max(height));
        texture_count += 1;
    }
    (texture_count > 0).then_some(max_side)
}

/// Whether two `.raiasset` files carry the same content.
///
/// Only the `bake_tier` header field (bytes 14..16) is ignored, so an old tier
/// copy identical to the base except for its tier label counts as the same
/// content. Files are compared in streaming chunks, never loaded whole.
pub fn raiasset_same_content(a: &Path, b: &Path) -> bool {
    let (Ok(mut file_a), Ok(mut file_b)) = (File::open(a), File::open(b)) else {
        return false;
    };
    let (Ok(meta_a), Ok(meta_b)) = (file_a.metadata(), file_b.metadata()) else {
        return false;
    };
    let len = meta_a.len();
    if len != meta_b.len() {
        return false;
    }
    let mut buf_a = vec![0u8; 64 * 1024];
    let mut buf_b = vec![0u8; 64 * 1024];
    let mut pos = 0u64;
    while pos < len {
        let remaining = len - pos;
        let Some(n) = usize::try_from(remaining.min(buf_a.len() as u64)).ok() else {
            return false;
        };
        if file_a.read_exact(&mut buf_a[..n]).is_err()
            || file_b.read_exact(&mut buf_b[..n]).is_err()
        {
            return false;
        }
        let mut start = 0usize;
        if pos < BAKE_TIER_RANGE.end as u64 && pos + n as u64 > BAKE_TIER_RANGE.start as u64 {
            let cut_start = usize::try_from((BAKE_TIER_RANGE.start as u64).saturating_sub(pos))
                .unwrap_or(n)
                .min(n);
            let cut_end = usize::try_from((BAKE_TIER_RANGE.end as u64).saturating_sub(pos))
                .unwrap_or(n)
                .min(n);
            if buf_a[..cut_start] != buf_b[..cut_start] || buf_a[cut_end..] != buf_b[cut_end..] {
                return false;
            }
            start = n;
        }
        if start < n && buf_a[start..n] != buf_b[start..n] {
            return false;
        }
        pos += n as u64;
    }
    true
}

struct Candidate {
    side: u32,
    path: PathBuf,
    is_base: bool,
}

fn is_raiasset(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("raiasset"))
}

fn collect_candidates(base_path: &Path) -> Vec<Candidate> {
    let mut candidates = Vec::new();
    let Some(stem) = base_path.file_stem().and_then(|stem| stem.to_str()) else {
        return candidates;
    };
    let root_stem = split_tier_stem(stem).map_or(stem, |(base, _)| base);
    if let Some(side) = read_raiasset_texture_side(base_path) {
        candidates.push(Candidate {
            side,
            path: base_path.to_path_buf(),
            is_base: true,
        });
    }
    let Some(dir) = base_path.parent() else {
        return candidates;
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return candidates;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path == base_path || !path.is_file() || !is_raiasset(&path) {
            continue;
        }
        let Some(other_stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let is_base = other_stem == root_stem;
        let is_tier = split_tier_stem(other_stem).is_some_and(|(base, _)| base == root_stem);
        if !is_base && !is_tier {
            continue;
        }
        let Some(side) = read_raiasset_texture_side(&path) else {
            continue;
        };
        candidates.push(Candidate {
            side,
            path,
            is_base,
        });
    }
    candidates
}

/// Resolves the best available file for the requested source side.
///
/// With a valid base, the largest available version is the base; asking for
/// its side or more uses it. Otherwise, the smallest version at or above the
/// requested side wins, while an unavailable higher side never drops below the
/// largest quality on disk. The suffix only finds siblings; selection uses the
/// real side read from each file.
pub fn resolve_texture_tier_path(base_path: &Path, desired: u32) -> PathBuf {
    let candidates = collect_candidates(base_path);
    if candidates.is_empty() {
        return base_path.to_path_buf();
    }
    let base = candidates
        .iter()
        .filter(|candidate| candidate.is_base)
        .max_by(|a, b| a.side.cmp(&b.side).then_with(|| a.path.cmp(&b.path)));
    if let Some(base) = base
        && desired >= base.side
    {
        return base.path.clone();
    }
    let at_least = candidates
        .iter()
        .filter(|candidate| candidate.side >= desired)
        .min_by(|a, b| {
            a.side
                .cmp(&b.side)
                .then_with(|| b.is_base.cmp(&a.is_base))
                .then_with(|| a.path.cmp(&b.path))
        });
    if let Some(candidate) = at_least {
        return candidate.path.clone();
    }
    candidates
        .iter()
        .max_by(|a, b| {
            a.side
                .cmp(&b.side)
                .then_with(|| a.is_base.cmp(&b.is_base))
                .then_with(|| b.path.cmp(&a.path))
        })
        .map_or_else(
            || base_path.to_path_buf(),
            |candidate| candidate.path.clone(),
        )
}

/// Resolves the highest-quality valid file of a texture family (base or tier).
///
/// Prefers the base on equal real sides. If no file has a readable texture
/// header but the base path exists, returns it so callers report the real
/// corruption error from the full reader.
pub fn resolve_largest_texture_file(base_path: &Path) -> Option<PathBuf> {
    let candidates = collect_candidates(base_path);
    if let Some(candidate) = candidates.iter().max_by(|a, b| {
        a.side
            .cmp(&b.side)
            .then_with(|| a.is_base.cmp(&b.is_base))
            .then_with(|| b.path.cmp(&a.path))
    }) {
        return Some(candidate.path.clone());
    }
    base_path.is_file().then(|| base_path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::raiasset::{BakeInput, SourceExt};
    use crate::assets::{CompressionType, RtexData, TextureFormat, write_raiasset};
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "rai-texture-tiers-{label}-{}-{id}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write_asset(path: &Path, side: u32, bake_tier: u16, marker: u64) {
        let input = BakeInput {
            category: 0,
            source_ext: SourceExt::Unknown,
            source_size: marker,
            source_mtime_secs: 7,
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

    fn family(dir: &Path, base_side: u32, sides: &[u32]) -> PathBuf {
        let base = dir.join("base.raiasset");
        write_asset(&base, base_side, 4096, 1);
        for &side in sides {
            write_asset(
                &dir.join(format!("base_t{side}.raiasset")),
                side,
                side as u16,
                1,
            );
        }
        base
    }

    #[test]
    fn reads_real_side_from_rtex_header_not_bake_tier_or_name() {
        let dir = TempDir::new("header");
        let path = dir.0.join("tex_t4096.raiasset");
        write_asset(&path, 2048, 4096, 1);
        assert_eq!(read_raiasset_texture_side(&path), Some(2048));
        assert_eq!(resolve_texture_tier_path(&path, 4096), path);
    }

    #[test]
    fn reads_max_side_of_non_square_texture() {
        let dir = TempDir::new("nonsquare");
        let path = dir.0.join("wide.raiasset");
        let input = BakeInput {
            category: 0,
            source_ext: SourceExt::Unknown,
            source_size: 1,
            source_mtime_secs: 0,
            source_sha256: None,
            bake_tier: 4096,
            textures: vec![RtexData {
                width: 3000,
                height: 1500,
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
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(read_raiasset_texture_side(&path), Some(3000));
    }

    #[test]
    fn selects_by_real_side_for_4k_2k_1k_and_3000() {
        let dir = TempDir::new("select");
        let cases = [
            (4096, vec![2048, 1024, 512], 4096),
            (2048, vec![1024, 512], 2048),
            (1024, vec![512], 1024),
            (3000, vec![2048, 1024, 512], 3000),
        ];
        for (index, (base_side, tiers, _)) in cases.iter().enumerate() {
            let folder = dir.0.join(format!("case{index}"));
            let base = family(&folder, *base_side, tiers);
            let expect = |desired: u32, side: u32| {
                let chosen = resolve_texture_tier_path(&base, desired);
                assert_eq!(
                    read_raiasset_texture_side(&chosen),
                    Some(side),
                    "base {base_side} desired {desired} chose {}",
                    chosen.display()
                );
            };
            // Asking for the base side or more always serves the base.
            expect(*base_side, *base_side);
            expect(4096, *base_side);
            expect(8192, *base_side);
            // Smaller sides get the smallest file at or above the request.
            for (i, &tier) in tiers.iter().enumerate() {
                expect(tier, tier);
                if i > 0 {
                    let above = tiers[i - 1];
                    expect((tier + above) / 2, above);
                }
            }
            if let Some(&top_tier) = tiers.first()
                && *base_side > top_tier
            {
                expect(top_tier + 1, *base_side);
            }
            expect(1, *tiers.last().unwrap());
        }
    }

    #[test]
    fn exact_tier_missing_uses_next_larger_never_lower() {
        let dir = TempDir::new("never-lower");
        let base = family(&dir.0, 2048, &[1024, 512]);
        assert_eq!(
            read_raiasset_texture_side(&resolve_texture_tier_path(&base, 1500)),
            Some(2048)
        );
        assert_eq!(
            read_raiasset_texture_side(&resolve_texture_tier_path(&base, 800)),
            Some(1024)
        );
        assert_eq!(
            read_raiasset_texture_side(&resolve_texture_tier_path(&base, 100)),
            Some(512)
        );
    }

    #[test]
    fn old_redundant_tiers_do_not_beat_the_base() {
        let dir = TempDir::new("old-2k");
        let base = family(&dir.0, 2048, &[2048, 4096, 1024, 512]);
        for desired in [2048u32, 4096, 8192] {
            assert_eq!(
                resolve_texture_tier_path(&base, desired),
                base,
                "desired {desired}"
            );
        }
        assert_eq!(
            read_raiasset_texture_side(&resolve_texture_tier_path(&base, 1024)),
            Some(1024)
        );
    }

    #[test]
    fn missing_base_uses_best_real_tier_never_downgrades() {
        let dir = TempDir::new("missing-base");
        let base = dir.0.join("missing.raiasset");
        write_asset(&dir.0.join("missing_t4096.raiasset"), 1024, 4096, 1);
        write_asset(&dir.0.join("missing_t2048.raiasset"), 2048, 2048, 1);
        write_asset(&dir.0.join("missing_t1024.raiasset"), 1024, 1024, 1);
        assert_eq!(
            read_raiasset_texture_side(&resolve_texture_tier_path(&base, 4096)),
            Some(2048),
            "the real side beats the misleading _t4096 name"
        );
        assert_eq!(
            read_raiasset_texture_side(&resolve_texture_tier_path(&base, 2048)),
            Some(2048)
        );
        assert_eq!(
            read_raiasset_texture_side(&resolve_texture_tier_path(&base, 1500)),
            Some(2048)
        );
        assert_eq!(
            read_raiasset_texture_side(&resolve_largest_texture_file(&base).unwrap()),
            Some(2048)
        );
    }

    #[test]
    fn corrupt_files_return_none_without_panicking() {
        let dir = TempDir::new("corrupt");
        let cases = [
            ("empty.raiasset", Vec::new()),
            ("short.raiasset", b"RAIA".to_vec()),
            ("random.raiasset", vec![0xAB; 256]),
        ];
        for (name, bytes) in cases {
            let path = dir.0.join(name);
            std::fs::write(&path, bytes).unwrap();
            assert_eq!(read_raiasset_texture_side(&path), None);
            assert_eq!(resolve_texture_tier_path(&path, 1024), path);
            assert_eq!(resolve_largest_texture_file(&path), Some(path));
        }
        let missing = dir.0.join("missing.raiasset");
        assert_eq!(read_raiasset_texture_side(&missing), None);
        assert_eq!(resolve_largest_texture_file(&missing), None);
        assert!(!raiasset_same_content(&missing, &missing));
    }

    #[test]
    fn same_content_ignores_only_the_tier_label() {
        let dir = TempDir::new("content");
        let base = dir.0.join("tex.raiasset");
        let same = dir.0.join("tex_t2048.raiasset");
        let other = dir.0.join("tex_t1024.raiasset");
        write_asset(&base, 2048, 4096, 1);
        write_asset(&same, 2048, 2048, 1);
        write_asset(&other, 1024, 1024, 1);
        assert!(raiasset_same_content(&base, &same));
        assert!(!raiasset_same_content(&base, &other));
        let different_same_side = dir.0.join("tex_t4096.raiasset");
        write_asset(&different_same_side, 2048, 4096, 2);
        assert!(!raiasset_same_content(&base, &different_same_side));
    }

    #[test]
    fn splits_tier_stems() {
        assert_eq!(split_tier_stem("tex_t4096"), Some(("tex", 4096)));
        assert_eq!(split_tier_stem("lib_brick_pbr"), None);
        assert_eq!(split_tier_stem("tex_t"), None);
        assert_eq!(split_tier_stem("_t512"), None);
    }
}
