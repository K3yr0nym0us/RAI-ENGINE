//! Download, verify and install plugin archives.

use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use sha2::{Digest, Sha256};

use crate::manifest::{MANIFEST_FILE, PluginManifest, PluginRelease};
use crate::state::{PluginHost, now_epoch};

/// Progress reported while installing a plugin.
#[derive(Debug, Clone, Copy)]
pub struct InstallProgress<'a> {
    pub plugin_id: &'a str,
    pub phase: &'a str,
    pub percent: u32,
    pub received: u64,
    pub total: u64,
}

/// Downloads, verifies and installs a plugin release.
///
/// # Errors
///
/// Returns a readable error for unavailable releases, download failures,
/// checksum mismatches, unsafe archives or invalid manifests.
pub fn install_release<F>(
    host: &PluginHost,
    release: &PluginRelease,
    cancel: &AtomicBool,
    mut progress: F,
) -> Result<PluginManifest, String>
where
    F: FnMut(InstallProgress<'_>),
{
    let Some(expected_sha256) = release.sha256 else {
        return Err(format!(
            "no trusted SHA-256 is configured for {}; refusing to download it",
            release.url
        ));
    };

    let dir = host.plugin_dir(release.id);
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let zip_path = dir.join(format!("{}-{}.zip", release.id, release.version));

    download(
        release,
        &zip_path,
        cancel,
        &mut |phase, percent, received, total| {
            progress(InstallProgress {
                plugin_id: release.id,
                phase,
                percent,
                received,
                total,
            });
        },
    )?;
    if cancel.load(Ordering::Relaxed) {
        let _ = fs::remove_file(&zip_path);
        return Err("__CANCELLED__".to_string());
    }
    verify_sha256(&zip_path, expected_sha256)?;
    progress(InstallProgress {
        plugin_id: release.id,
        phase: "extracting",
        percent: 100,
        received: release.size,
        total: release.size,
    });

    let result = install_archive(host, release, &zip_path);
    let _ = fs::remove_file(&zip_path);
    result
}

/// Installs an already downloaded and verified archive.
///
/// The caller is responsible for checksum verification; [`install_release`]
/// does it before calling this function.
///
/// # Errors
///
/// Returns a readable error for invalid manifests, unsafe entries or missing
/// libraries.
pub fn install_archive(
    host: &PluginHost,
    release: &PluginRelease,
    zip_path: &Path,
) -> Result<PluginManifest, String> {
    let archive = fs::File::open(zip_path).map_err(|error| error.to_string())?;
    let mut zip = zip::ZipArchive::new(archive).map_err(|error| error.to_string())?;

    let manifest = read_manifest(&mut zip)?.unwrap_or_else(|| release.manifest());
    if manifest.id != release.id {
        return Err(format!(
            "archive manifest id {:?} does not match release id {:?}",
            manifest.id, release.id
        ));
    }
    if manifest.api_version != release.api_version {
        return Err(format!(
            "archive manifest API v{} does not match release API v{}",
            manifest.api_version, release.api_version
        ));
    }

    let dir = host.plugin_dir(release.id);
    extract_archive(&mut zip, &dir)?;

    let library = dir.join(&manifest.library);
    if !library.is_file() {
        return Err(format!(
            "plugin library {} was not extracted from the archive",
            library.display()
        ));
    }

    let mut state = host.read_state();
    let installed = state
        .as_object_mut()
        .ok_or_else(|| "plugin state is not an object".to_string())?
        .entry("installed")
        .or_insert_with(|| serde_json::json!({}));
    installed
        .as_object_mut()
        .ok_or_else(|| "plugin state 'installed' is not an object".to_string())?
        .insert(
            manifest.id.clone(),
            serde_json::json!({
                "version": manifest.version,
                "libraryPath": library.to_string_lossy(),
                "installedAt": now_epoch(),
                "apiVersion": manifest.api_version,
                "capabilities": manifest.capabilities,
                "manifest": manifest,
            }),
        );
    let enabled = state
        .as_object_mut()
        .ok_or_else(|| "plugin state is not an object".to_string())?
        .entry("enabled")
        .or_insert_with(|| serde_json::json!([]));
    if let Some(list) = enabled.as_array_mut()
        && !list.iter().any(|value| value.as_str() == Some(release.id))
    {
        list.push(serde_json::json!(release.id));
    }
    host.write_state(&state)?;
    Ok(manifest)
}

fn read_manifest(zip: &mut zip::ZipArchive<fs::File>) -> Result<Option<PluginManifest>, String> {
    let Ok(mut entry) = zip.by_name(MANIFEST_FILE) else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    entry
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    // Una entrada presente pero sin contenido (vacía o solo BOM/espacios) no
    // aporta manifiesto: `install_archive` usa el fallback de
    // `PluginRelease::manifest` (metadatos confiables compilados + ZIP ya
    // verificado por SHA-256) en vez de fallar el parseo de un archivo vacío.
    let without_bom = bytes
        .strip_prefix(&[0xEF, 0xBB, 0xBF][..])
        .unwrap_or(&bytes);
    if without_bom.iter().all(|byte| byte.is_ascii_whitespace()) {
        return Ok(None);
    }
    PluginManifest::from_json(&bytes).map(Some)
}

fn extract_archive(zip: &mut zip::ZipArchive<fs::File>, dir: &Path) -> Result<(), String> {
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|error| format!("invalid zip entry {index}: {error}"))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry
            .name()
            .map_err(|error| format!("invalid zip entry name: {error}"))?
            .to_string();
        let relative = safe_relative_path(&name)?;
        let destination = dir.join(relative);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let mut output = fs::File::create(&destination).map_err(|error| error.to_string())?;
        std::io::copy(&mut entry, &mut output).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn safe_relative_path(name: &str) -> Result<PathBuf, String> {
    let normalized = name.replace('\\', "/");
    let path = Path::new(&normalized);
    if path.is_absolute() {
        return Err(format!("archive entry has an absolute path: {name}"));
    }
    let mut safe = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => safe.push(part),
            Component::CurDir => {}
            _ => {
                return Err(format!(
                    "archive entry escapes the plugin directory: {name}"
                ));
            }
        }
    }
    if safe.as_os_str().is_empty() {
        return Err(format!("archive entry has no file name: {name}"));
    }
    Ok(safe)
}

fn download<F>(
    release: &PluginRelease,
    destination: &Path,
    cancel: &AtomicBool,
    progress: &mut F,
) -> Result<(), String>
where
    F: FnMut(&'static str, u32, u64, u64),
{
    let response = ureq::get(release.url)
        .call()
        .map_err(|error| format!("Download failed: {error}"))?;
    let total = response
        .header("Content-Length")
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(release.size);
    let mut reader = response.into_reader();
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let mut file = fs::File::create(destination).map_err(|error| error.to_string())?;
    let mut buffer = [0u8; 64 * 1024];
    let mut received = 0u64;
    let mut last_report = Instant::now();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("__CANCELLED__".to_string());
        }
        let read = reader
            .read(&mut buffer)
            .map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])
            .map_err(|error| error.to_string())?;
        received += read as u64;
        if last_report.elapsed().as_millis() >= 120 {
            let percent = (received * 100).checked_div(total).unwrap_or(0).min(99) as u32;
            progress("artifact", percent, received, total.max(release.size));
            last_report = Instant::now();
        }
    }
    progress(
        "artifact",
        100,
        received.max(release.size),
        total.max(release.size),
    );
    Ok(())
}

/// Verifies a file against a lowercase hexadecimal SHA-256.
///
/// # Errors
///
/// Returns an error when the file cannot be read or the digest differs.
pub fn verify_sha256(path: &Path, expected: &str) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let actual = hex::encode(hasher.finalize());
    if actual != expected {
        let _ = fs::remove_file(path);
        return Err(format!(
            "SHA-256 mismatch: expected {expected}, got {actual}"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Write;

    use super::{PluginRelease, install_archive, safe_relative_path};
    use crate::state::PluginHost;

    fn temp_root(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("rai-plugin-host-{name}-{}", std::process::id()))
    }

    #[test]
    fn archive_manifest_installs_library_and_state() {
        let root = temp_root("install");
        let _ = fs::remove_dir_all(&root);
        let host = PluginHost::new(&root);
        let release = PluginRelease {
            id: "test-plugin",
            name: "Test Plugin",
            version: "1.0.0",
            api_version: rai_plugin_api::PLUGIN_API_VERSION,
            capabilities: &["worldgen"],
            library: "libtest.dll",
            url: "https://example.invalid/test.zip",
            sha256: None,
            size: 0,
        };
        let archive_path = root.join("test.zip");
        fs::create_dir_all(&root).expect("temp root");
        let file = fs::File::create(&archive_path).expect("archive");
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("plugin.json", options)
            .expect("manifest entry");
        zip.write_all(
            br#"{
                "id": "test-plugin",
                "name": "Test Plugin",
                "version": "1.0.0",
                "api_version": 1,
                "capabilities": ["worldgen"],
                "library": "libtest.dll"
            }"#,
        )
        .expect("manifest bytes");
        zip.start_file("libtest.dll", options)
            .expect("library entry");
        zip.write_all(b"not a real dll").expect("library bytes");
        zip.start_file("terrain/grass.jpg", options)
            .expect("terrain entry");
        zip.write_all(b"jpeg").expect("terrain bytes");
        zip.finish().expect("finish zip");

        let manifest = install_archive(&host, &release, &archive_path).expect("install");
        assert_eq!(manifest.id, "test-plugin");
        assert!(host.library_path("test-plugin").is_some());
        assert!(
            host.plugin_dir("test-plugin")
                .join("terrain/grass.jpg")
                .is_file()
        );
        let state = host.read_state();
        assert_eq!(state["installed"]["test-plugin"]["version"], "1.0.0");
        assert!(
            state["enabled"]
                .as_array()
                .unwrap()
                .iter()
                .any(|id| id == "test-plugin")
        );
        let _ = fs::remove_dir_all(&root);
    }

    fn test_release() -> PluginRelease {
        PluginRelease {
            id: "test-plugin",
            name: "Test Plugin",
            version: "1.0.0",
            api_version: rai_plugin_api::PLUGIN_API_VERSION,
            capabilities: &["worldgen"],
            library: "libtest.dll",
            url: "https://example.invalid/test.zip",
            sha256: None,
            size: 0,
        }
    }

    fn archive_with_manifest(root: &std::path::Path, manifest: &[u8]) -> std::path::PathBuf {
        let archive_path = root.join("test.zip");
        fs::create_dir_all(root).expect("temp root");
        let file = fs::File::create(&archive_path).expect("archive");
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("plugin.json", options)
            .expect("manifest entry");
        zip.write_all(manifest).expect("manifest bytes");
        zip.start_file("libtest.dll", options)
            .expect("library entry");
        zip.write_all(b"not a real dll").expect("library bytes");
        zip.finish().expect("finish zip");
        archive_path
    }

    #[test]
    fn archive_with_bom_manifest_installs() {
        // Reproducción del artefacto publicado: `plugin.json` con BOM UTF-8
        // (EF BB BF) de `Set-Content -Encoding utf8` en Windows PowerShell
        // 5.1. Antes de retirar el BOM, la instalación fallaba con
        // "invalid plugin.json: expected value at line 1 column 1".
        let root = temp_root("install-bom");
        let _ = fs::remove_dir_all(&root);
        let host = PluginHost::new(&root);
        let mut manifest = vec![0xEF, 0xBB, 0xBF];
        manifest.extend_from_slice(
            br#"{
                "id": "test-plugin",
                "name": "Test Plugin",
                "version": "1.0.0",
                "api_version": 1,
                "capabilities": ["worldgen"],
                "library": "libtest.dll"
            }"#,
        );
        let archive_path = archive_with_manifest(&root, &manifest);
        let manifest =
            install_archive(&host, &test_release(), &archive_path).expect("install with BOM");
        assert_eq!(manifest.id, "test-plugin");
        assert!(host.library_path("test-plugin").is_some());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn archive_with_empty_manifest_uses_release_fallback() {
        let root = temp_root("install-empty-manifest");
        let _ = fs::remove_dir_all(&root);
        let host = PluginHost::new(&root);
        let archive_path = archive_with_manifest(&root, b"");
        let manifest =
            install_archive(&host, &test_release(), &archive_path).expect("fallback install");
        assert_eq!(manifest.id, "test-plugin");
        assert_eq!(manifest.library, "libtest.dll");
        assert!(host.library_path("test-plugin").is_some());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn archive_paths_cannot_escape_the_plugin_directory() {
        assert!(safe_relative_path("../evil.dll").is_err());
        assert!(safe_relative_path("nested/../../evil.dll").is_err());
        assert!(safe_relative_path("nested/lib.dll").is_ok());
    }
}
