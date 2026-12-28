//! Demo 2D embebida en el binario (`assets/DEMO_2d.zip`): plantilla por defecto.

use std::fs::{self, File};
use std::io::{self, Cursor};
use std::path::{Path, PathBuf};

/// Bytes del proyecto demo (ZIP) incluidos en compile-time. Sin archivo externo en runtime.
const DEMO_SAVE_BYTES: &[u8] = include_bytes!("assets/DEMO_2d.zip");

const CACHE_DIR_NAME: &str = "rai-engine-bundled-demo-2d";
const STAMP_FILE: &str = ".demo_stamp";

/// Assets that must exist before the cache is considered usable. A manifest
/// and stamp are not enough: an interrupted/partial extraction would leave
/// a cache that renders every demo sprite as a placeholder.
const REQUIRED_ASSETS: &[&str] = &[
    "hud-images/primera-capa.png",
    "hud-images/pack_tilesheet.png",
    "hud-images/packpjmovements.png",
    "fonts/upheavtt.ttf",
];

fn content_stamp() -> String {
    // Longitud + FNV-1a de 64 bits: invalida caché si cambia el blob embebido.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in DEMO_SAVE_BYTES {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{}:{hash:016x}", DEMO_SAVE_BYTES.len())
}

fn cache_dir() -> Result<PathBuf, String> {
    let base = std::env::temp_dir().join(CACHE_DIR_NAME);
    fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    Ok(base)
}

fn extract_zip_bytes_to(bytes: &[u8], dest: &Path) -> Result<(), String> {
    let cursor = Cursor::new(bytes);
    let mut archive =
        zip::ZipArchive::new(cursor).map_err(|e| format!("zip embebido DEMO_2d: {e}"))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("entrada zip {i}: {e}"))?;
        let raw_name = entry
            .name()
            .map_err(|e| format!("nombre zip {i}: {e}"))?
            .replace('\\', "/");
        if raw_name.is_empty() || raw_name.contains("..") {
            continue;
        }
        let out_path = dest.join(Path::new(&raw_name));
        if raw_name.ends_with('/') {
            fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut outfile = File::create(&out_path).map_err(|e| e.to_string())?;
        io::copy(&mut entry, &mut outfile).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Extrae la demo embebida a un directorio de caché (idempotente) y devuelve su ruta.
pub fn ensure_bundled_demo_2d_extract_dir() -> Result<PathBuf, String> {
    if DEMO_SAVE_BYTES.is_empty() {
        return Err("DEMO_2d embebida vacía".into());
    }
    let dest = cache_dir()?;
    let stamp_path = dest.join(STAMP_FILE);
    let manifest_path = dest.join("manifest.json");
    let expected = content_stamp();

    let assets_ok = REQUIRED_ASSETS
        .iter()
        .all(|asset| dest.join(asset).is_file());
    let cache_ok = manifest_path.is_file()
        && stamp_path.is_file()
        && assets_ok
        && fs::read_to_string(&stamp_path).ok().as_deref() == Some(expected.as_str());
    if cache_ok {
        return Ok(dest);
    }

    if dest.exists() {
        log::warn!(
            "[demo_2d] caché incompleta o desactualizada en {}; reextrayendo plantilla",
            dest.display()
        );
        let _ = fs::remove_dir_all(&dest);
    }
    fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    log::info!(
        "[demo_2d] extrayendo plantilla embebida ({} bytes) → {}",
        DEMO_SAVE_BYTES.len(),
        dest.display()
    );
    extract_zip_bytes_to(DEMO_SAVE_BYTES, &dest)?;
    fs::write(&stamp_path, &expected).map_err(|e| e.to_string())?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use rai_engine_core::i18n::TextValue;
    use serde_json::Value;

    use super::DEMO_SAVE_BYTES;

    #[test]
    fn embedded_demo_uses_the_clean_i18n_and_text_value_contract() {
        let manifest = embedded_manifest();
        crate::i18n::validate_project_manifest(&manifest).expect("clean embedded demo manifest");
        let text: TextValue =
            serde_json::from_value(manifest["playerUiTextBoxes"][0]["text"].clone())
                .expect("embedded demo HUD text value");
        assert!(text.as_literal().is_some());
    }

    /// Manifiesto del proyecto embebido, ya decodificado con el formato versionado.
    fn embedded_manifest() -> Value {
        let cursor = std::io::Cursor::new(DEMO_SAVE_BYTES);
        let mut archive = zip::ZipArchive::new(cursor).expect("embedded demo zip");
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(
            &mut archive
                .by_name("manifest.json")
                .expect("embedded demo manifest"),
            &mut bytes,
        )
        .expect("read embedded demo manifest");
        rai_engine_core::save_format::decode_value(&bytes).expect("embedded demo manifest document")
    }

    /// Every string of the manifest, plus the ids of every animation in it.
    fn collect(value: &Value, strings: &mut Vec<String>, animation_ids: &mut Vec<String>) {
        match value {
            Value::String(text) => strings.push(text.clone()),
            Value::Array(items) => items
                .iter()
                .for_each(|item| collect(item, strings, animation_ids)),
            Value::Object(map) => {
                if let Some(animations) = map.get("animations").and_then(Value::as_array) {
                    animation_ids.extend(
                        animations
                            .iter()
                            .filter_map(|anim| anim["id"].as_str().map(str::to_string)),
                    );
                }
                map.values()
                    .for_each(|item| collect(item, strings, animation_ids));
            }
            _ => {}
        }
    }

    #[test]
    fn embedded_demo_scripts_play_existing_animation_ids() {
        let mut sources = Vec::new();
        let mut animation_ids = Vec::new();
        collect(&embedded_manifest(), &mut sources, &mut animation_ids);

        let cursor = std::io::Cursor::new(DEMO_SAVE_BYTES);
        let mut archive = zip::ZipArchive::new(cursor).expect("embedded demo zip");
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).expect("embedded demo entry");
            if !entry.name().expect("entry name").ends_with(".rhai") {
                continue;
            }
            let mut source = String::new();
            std::io::Read::read_to_string(&mut entry, &mut source).expect("demo script");
            sources.push(source);
        }

        let mut calls = 0;
        for source in &sources {
            for call in source.split("play_animation").skip(1) {
                let id = call.split('"').nth(1).expect("literal animation id");
                assert!(
                    animation_ids.iter().any(|known| known == id),
                    "unknown animation: {id}"
                );
                calls += 1;
            }
        }
        assert!(calls > 0);
    }

    #[test]
    fn embedded_demo_manifest_roundtrips_with_the_versioned_format() {
        let manifest = embedded_manifest();
        let bytes = rai_engine_core::save_format::encode(&manifest).expect("encode manifest");
        let decoded: Value = rai_engine_core::save_format::decode(&bytes).expect("decode manifest");
        assert_eq!(decoded, manifest);
    }
}
