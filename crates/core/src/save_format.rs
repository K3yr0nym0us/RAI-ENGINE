//! Framed binary form of the manifest document that the engines load (project session and game builds).
//!
//! The manifest is a serde document encoded with MessagePack (`rmp-serde`)
//! behind a short header: magic + format version. The editor keeps the
//! document in memory as [`serde_json::Value`] while the engines deserialize
//! it into their typed save schema; MessagePack is self-describing, so both
//! read the same bytes and a type mismatch is a real error instead of a
//! silently reinterpreted field.
//!
//! Layout: `[magic: 8][version: u16 little-endian][MessagePack payload]`.
//! The magic check rejects foreign files whole, so nothing loads partially.

use serde::{Serialize, de::DeserializeOwned};

/// Magic header of the manifest document (`RAISAVE` + NUL).
pub const SAVE_MAGIC: [u8; 8] = *b"RAISAVE\0";
/// Current manifest format version.
pub const SAVE_FORMAT_VERSION: u16 = 1;
/// Header length: magic + version.
pub const SAVE_HEADER_LEN: usize = SAVE_MAGIC.len() + 2;

/// Serializes a save document with the versioned header.
pub fn encode<T: Serialize>(document: &T) -> Result<Vec<u8>, String> {
    let payload = rmp_serde::to_vec_named(document)
        .map_err(|error| format!("no se pudo serializar el manifiesto: {error}"))?;
    let mut bytes = Vec::with_capacity(SAVE_HEADER_LEN + payload.len());
    bytes.extend_from_slice(&SAVE_MAGIC);
    bytes.extend_from_slice(&SAVE_FORMAT_VERSION.to_le_bytes());
    bytes.extend_from_slice(&payload);
    Ok(bytes)
}

/// Deserializes a manifest document, rejecting foreign files whole.
pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    rmp_serde::from_slice(payload(bytes)?).map_err(|error| format!("manifiesto inválido: {error}"))
}

/// [`decode`] into the editor's untyped document.
pub fn decode_value(bytes: &[u8]) -> Result<serde_json::Value, String> {
    decode(bytes)
}

fn payload(bytes: &[u8]) -> Result<&[u8], String> {
    if bytes.len() < SAVE_HEADER_LEN || bytes[..SAVE_MAGIC.len()] != SAVE_MAGIC {
        return Err(
            "El archivo no es un manifiesto RAI válido (falta la cabecera RAISAVE)".to_string(),
        );
    }
    let version = u16::from_le_bytes([bytes[SAVE_MAGIC.len()], bytes[SAVE_MAGIC.len() + 1]]);
    if version != SAVE_FORMAT_VERSION {
        return Err(format!(
            "Formato de manifiesto no soportado: versión {version} (se esperaba {SAVE_FORMAT_VERSION})"
        ));
    }
    Ok(&bytes[SAVE_HEADER_LEN..])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn representative_manifest() -> serde_json::Value {
        json!({
            "type": "3D",
            "gameStyle": "third-person",
            "i18n": {
                "defaultLanguage": "en",
                "fallbackLanguage": "en",
                "catalogPaths": []
            },
            "scenes": [{
                "id": 1,
                "name": "Scene-01",
                "entities": [{
                    "id": 7,
                    "name": "Hero",
                    "category": "character",
                    "model": "[Player]",
                    "position": [1.0, 2.0, 3.0],
                    "rotation": [0.0, 0.0, 0.0, 1.0],
                    "scale": [1.0, 1.0, 1.0],
                    "scripts": [{ "name": "move.rhai", "source": "fn tick() {}" }]
                }],
                "meta": { "7": { "category": "character" } }
            }]
        })
    }

    #[test]
    fn roundtrips_a_manifest_with_entities_meta_and_scripts() {
        let manifest = representative_manifest();
        let bytes = encode(&manifest).expect("encode manifest");
        let decoded: serde_json::Value = decode(&bytes).expect("decode manifest");
        assert_eq!(decoded, manifest);
    }

    #[test]
    fn rejects_an_unknown_format_version() {
        let mut bytes = encode(&representative_manifest()).expect("encode manifest");
        bytes[SAVE_MAGIC.len()..SAVE_HEADER_LEN]
            .copy_from_slice(&(SAVE_FORMAT_VERSION + 1).to_le_bytes());
        let error = decode_value(&bytes).expect_err("unknown version must be rejected");
        assert!(error.contains("versión"), "{error}");
    }

    #[test]
    fn rejects_a_foreign_or_truncated_file() {
        for bytes in [&b"not a save"[..], &b"RAISAVE\0"[..], &[]] {
            let error = decode_value(bytes).expect_err("foreign file must be rejected");
            assert!(error.contains("RAISAVE"), "{error}");
        }
    }
}
