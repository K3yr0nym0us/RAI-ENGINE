//! Detección y persistencia de packs de modelos.
//!
//! Un modelo estático `.glb`/`.gltf` cuyas piezas separadas forman más de un
//! grupo (ver `assets::split`) es un pack: cada grupo se hornea como variante
//! `.raiasset` independiente con su `model_id`. El registro del pack se guarda
//! junto a la fuente (`<stem>.pack.json`) para poder reconstruirlo en la app
//! instalada después de borrar la fuente.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::engine3d::assets::split::{ModelSplitAnalysis, is_model_pack_analysis};
use crate::engine3d::ipc::{ModelPackPartInfo, ModelSplitPart, normalize_model_library_category};

use super::paths::{generate_model_id, normalize_source_key, variant_source_key};

pub const MODEL_PACK_RECORD_VERSION: u32 = 1;
pub const PACK_SIDECAR_SUFFIX: &str = ".pack.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelPackPartRecord {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Índices de pieza (`ModelSplitPart.index`) que componen la variante.
    pub parts: Vec<u32>,
    /// Clave de origen sintética de la variante (`<archivo>#v<hash>`).
    pub variant_key: String,
    /// `model_id` estable con el que se registra la variante.
    pub model_id: String,
    /// Nombre del `.raiasset` persistido junto a la fuente en app instalada.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelPackRecord {
    pub version: u32,
    pub model_id: String,
    pub source_path: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    pub parts: Vec<ModelPackPartRecord>,
}

pub fn pack_sidecar_path(source: &Path) -> PathBuf {
    source.with_extension("pack.json")
}

pub fn is_pack_sidecar(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    name != "pack.json" && name.ends_with(PACK_SIDECAR_SUFFIX)
}

pub fn pack_part_asset_name(model_id: &str) -> String {
    format!("{model_id}.raiasset")
}

fn group_display_name(
    base_name: &str,
    group_index: usize,
    group: &[u32],
    parts: &[ModelSplitPart],
) -> String {
    let first_name = group
        .first()
        .and_then(|index| parts.iter().find(|part| part.index == *index))
        .map(|part| part.name.trim())
        .filter(|name| !name.is_empty());
    match first_name {
        Some(name) => name.to_string(),
        None => format!("{base_name} {}", group_index + 1),
    }
}

/// Construye el registro de pack a partir del análisis existente. Devuelve
/// `None` si el modelo es estático pero sus piezas forman un único grupo
/// (piezas conectadas = un solo modelo, no pack).
pub fn build_model_pack_record(
    source_key: &str,
    parent_model_id: &str,
    name: &str,
    category: Option<&str>,
    analysis: &ModelSplitAnalysis,
) -> Option<ModelPackRecord> {
    if !is_model_pack_analysis(analysis) {
        return None;
    }
    let normalized_category = normalize_model_library_category(category);
    // Las variantes no llevan pose jugador: no se registran como `character`.
    let variant_category = normalized_category
        .clone()
        .filter(|category| category != "character");
    let mut parts = Vec::with_capacity(analysis.groups.len());
    for (group_index, group) in analysis.groups.iter().enumerate() {
        let mut indices = group.clone();
        indices.sort_unstable();
        indices.dedup();
        if indices.is_empty() {
            continue;
        }
        let variant_key = variant_source_key(source_key, &indices);
        let model_id = generate_model_id(&variant_key);
        let part_name = group_display_name(name, group_index, &indices, &analysis.parts);
        parts.push(ModelPackPartRecord {
            name: part_name,
            category: variant_category.clone(),
            parts: indices,
            variant_key,
            model_id,
            asset: None,
        });
    }
    if parts.len() <= 1 {
        return None;
    }
    Some(ModelPackRecord {
        version: MODEL_PACK_RECORD_VERSION,
        model_id: parent_model_id.to_string(),
        source_path: normalize_source_key(source_key),
        name: name.to_string(),
        category: normalized_category,
        parts,
    })
}

/// Analiza la fuente y construye su registro de pack si aplica.
pub fn detect_model_pack(
    path: &Path,
    source_key: &str,
    parent_model_id: &str,
    name: &str,
    category: Option<&str>,
) -> Option<ModelPackRecord> {
    let analysis = crate::engine3d::assets::split::analyze_model_file(path).ok()?;
    build_model_pack_record(source_key, parent_model_id, name, category, &analysis)
}

pub fn pack_part_infos(record: &ModelPackRecord) -> Vec<ModelPackPartInfo> {
    record
        .parts
        .iter()
        .map(|part| ModelPackPartInfo {
            name: part.name.clone(),
            model_id: part.model_id.clone(),
            category: part.category.clone(),
        })
        .collect()
}

pub fn save_pack_record(path: &Path, record: &ModelPackRecord) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(record)
        .map_err(|error| format!("pack record serialize failed: {error}"))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("no se pudo crear {}: {error}", parent.display()))?;
    }
    let temp = path.with_extension("pack.json.tmp");
    std::fs::write(&temp, &bytes)
        .map_err(|error| format!("no se pudo escribir {}: {error}", temp.display()))?;
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    std::fs::rename(&temp, path).map_err(|error| {
        let _ = std::fs::remove_file(&temp);
        format!("no se pudo renombrar {}: {error}", path.display())
    })
}

pub fn load_pack_record(path: &Path) -> Option<ModelPackRecord> {
    const MAX_PACK_RECORD_BYTES: u64 = 2 * 1024 * 1024;
    let metadata = std::fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_PACK_RECORD_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let record: ModelPackRecord = serde_json::from_slice(&bytes).ok()?;
    if record.version != MODEL_PACK_RECORD_VERSION
        || record.model_id.trim().is_empty()
        || record.source_path.trim().is_empty()
        || record.parts.is_empty()
    {
        return None;
    }
    if record
        .parts
        .iter()
        .any(|part| part.model_id.trim().is_empty() || part.variant_key.trim().is_empty())
    {
        return None;
    }
    Some(record)
}

/// Persiste junto a la fuente (solo layout instalado) el `.raiasset` del pack,
/// el de cada variante, el descriptor `<stem>.pack.json` y borra la fuente y
/// recursos propios. En dev es un no-op: nunca escribe ni borra assets.
pub fn persist_pack_installed_assets(
    source: &Path,
    parent_model_id: &str,
    parent_raiasset: &Path,
    variant_assets: &[(String, PathBuf)],
    record: &ModelPackRecord,
) {
    let Some(models_dir) = super::super::bundled::resolve_engine_models_dir() else {
        return;
    };
    if !super::super::bundled::is_installed_models_dir(&models_dir) {
        return;
    }
    let dev_models_dir = super::super::bundled::dev_checkout_models_dir();
    let build_dir = rai_engine_core::startup_config::build_dir();
    let exe = std::env::current_exe().ok();
    let exe_parent = exe.as_deref().and_then(Path::parent);
    if let Err(error) = persist_pack_installed_assets_in(
        source,
        parent_model_id,
        parent_raiasset,
        variant_assets,
        record,
        &models_dir,
        &dev_models_dir,
        build_dir.as_deref(),
        exe_parent,
    ) {
        log::warn!(
            "[model-pack] no se pudo persistir el pack {} tras el bake: {error}",
            source.display()
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub fn persist_pack_installed_assets_in(
    source: &Path,
    parent_model_id: &str,
    parent_raiasset: &Path,
    variant_assets: &[(String, PathBuf)],
    record: &ModelPackRecord,
    models_dir: &Path,
    dev_models_dir: &Path,
    build_dir: Option<&Path>,
    exe_parent: Option<&Path>,
) -> Result<bool, String> {
    use super::super::asset_discovery::{
        contains_model_source, copy_file_atomic, extension_is, path_has_pack_manifest,
        remove_bin_resources, remove_textures_dirs,
    };
    use super::super::bundled::{
        BundledBakeState, bundled_bake_header_state, is_installed_models_dir_in,
    };

    if !is_installed_models_dir_in(models_dir, dev_models_dir, build_dir, exe_parent) {
        return Ok(false);
    }
    if !source.is_file() || !extension_is(source, &["glb", "gltf"]) {
        return Ok(false);
    }
    let original_source_path = source.to_path_buf();
    let original_source_key = normalize_source_key(original_source_path.to_string_lossy().as_ref());
    let source = std::fs::canonicalize(source)
        .map_err(|error| format!("no se pudo resolver {}: {error}", source.display()))?;
    let models_dir = std::fs::canonicalize(models_dir)
        .map_err(|error| format!("no se pudo resolver {}: {error}", models_dir.display()))?;
    let Ok(relative) = source.strip_prefix(&models_dir) else {
        return Ok(false);
    };
    let components: Vec<String> = relative
        .components()
        .filter_map(|component| match component {
            std::path::Component::Normal(part) => Some(part.to_string_lossy().to_ascii_lowercase()),
            _ => None,
        })
        .collect();
    if components.len() < 2 {
        return Ok(false);
    }
    if normalize_model_library_category(Some(components[0].as_str())).is_none() {
        return Ok(false);
    }
    if components
        .iter()
        .any(|component| component.as_str() == "packs")
    {
        return Ok(false);
    }
    let Some(model_dir) = source.parent() else {
        return Ok(false);
    };
    if path_has_pack_manifest(model_dir, &models_dir) {
        return Ok(false);
    }
    let Some(stem) = source.file_stem().and_then(|stem| stem.to_str()) else {
        return Ok(false);
    };
    let parent_canon = std::fs::canonicalize(parent_raiasset).map_err(|error| {
        format!(
            "no se pudo resolver el bake del pack {}: {error}",
            parent_raiasset.display()
        )
    })?;
    let persisted_parent = model_dir.join(format!("{stem}.raiasset"));
    let same_parent = persisted_parent.exists()
        && std::fs::canonicalize(&persisted_parent)
            .map(|path| path == parent_canon)
            .unwrap_or(false);
    if !same_parent {
        copy_file_atomic(&parent_canon, &persisted_parent)?;
    }
    if bundled_bake_header_state(&persisted_parent, &source) != BundledBakeState::Reuse {
        if !same_parent {
            let _ = std::fs::remove_file(&persisted_parent);
        }
        return Err("el .raiasset del pack persistido no es reutilizable".to_string());
    }

    let mut saved_record = record.clone();
    saved_record.model_id = parent_model_id.to_string();
    for (model_id, raiasset) in variant_assets {
        let variant_canon = std::fs::canonicalize(raiasset).map_err(|error| {
            format!(
                "no se pudo resolver la variante {}: {error}",
                raiasset.display()
            )
        })?;
        let persisted = model_dir.join(pack_part_asset_name(model_id));
        let same_variant = persisted.exists()
            && std::fs::canonicalize(&persisted)
                .map(|path| path == variant_canon)
                .unwrap_or(false);
        if !same_variant {
            copy_file_atomic(&variant_canon, &persisted)?;
        }
        if bundled_bake_header_state(&persisted, &source) != BundledBakeState::Reuse {
            return Err(format!(
                "el .raiasset persistido de la parte {model_id} no es reutilizable"
            ));
        }
        if let Some(part) = saved_record
            .parts
            .iter_mut()
            .find(|part| part.model_id == *model_id)
        {
            part.asset = Some(pack_part_asset_name(model_id));
        }
    }
    if saved_record.parts.iter().any(|part| part.asset.is_none()) {
        return Err("faltan variantes por persistir para el pack".to_string());
    }
    let sidecar = pack_sidecar_path(&original_source_path);
    saved_record.source_path = original_source_key;
    save_pack_record(&sidecar, &saved_record)?;

    std::fs::remove_file(&source)
        .map_err(|error| format!("no se pudo borrar {}: {error}", source.display()))?;
    log::info!(
        "[model-pack] Fuente eliminada tras hornear pack en app instalada: {} ({} partes)",
        source.display(),
        saved_record.parts.len()
    );
    let dedicated_model_folder = components.len() >= 3;
    if dedicated_model_folder && !contains_model_source(model_dir) {
        remove_bin_resources(model_dir);
        remove_textures_dirs(model_dir);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(index: u32, name: &str, min: [f32; 3], max: [f32; 3]) -> ModelSplitPart {
        ModelSplitPart {
            index,
            name: name.to_string(),
            node: name.to_string(),
            material: None,
            triangles: 100,
            min,
            max,
        }
    }

    #[test]
    fn multi_group_analysis_builds_pack_record_with_variant_models() {
        let analysis = ModelSplitAnalysis {
            is_static: true,
            parts: vec![
                part(0, "trunk_a", [35.0, -2.5, -5.0], [43.0, 15.0, 5.0]),
                part(1, "trunk_b", [-4.0, -1.8, -5.0], [2.0, 14.0, 5.0]),
            ],
            groups: vec![vec![1], vec![0]],
        };
        let record = build_model_pack_record(
            "C:/models/trees.glb",
            "model_trees",
            "Trees",
            Some("environment"),
            &analysis,
        )
        .expect("pack record");
        assert_eq!(record.model_id, "model_trees");
        assert_eq!(record.parts.len(), 2);
        assert_eq!(record.parts[0].name, "trunk_b");
        assert_eq!(record.parts[1].name, "trunk_a");
        for part in &record.parts {
            assert_eq!(
                part.variant_key,
                variant_source_key("C:/models/trees.glb", &part.parts)
            );
            assert_eq!(part.model_id, generate_model_id(&part.variant_key));
            assert_eq!(part.category.as_deref(), Some("environment"));
        }
        assert_eq!(
            pack_part_infos(&record)
                .into_iter()
                .map(|part| part.model_id)
                .collect::<Vec<_>>(),
            record
                .parts
                .iter()
                .map(|part| part.model_id.clone())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn connected_single_group_model_is_not_a_pack() {
        let analysis = ModelSplitAnalysis {
            is_static: true,
            parts: vec![part(0, "body", [-1.0, 0.0, -1.0], [1.0, 2.0, 1.0])],
            groups: vec![vec![0]],
        };
        assert!(
            build_model_pack_record(
                "C:/models/chair.glb",
                "model_chair",
                "Chair",
                Some("object"),
                &analysis
            )
            .is_none()
        );
    }

    fn write_minimal_raiasset(path: &Path, source_size: u64) {
        use rai_engine_core::assets::{
            BakeInput, BakeMeshPart, SourceExt, StaticMeshVertex, write_raiasset_atomic,
        };

        let vertex = StaticMeshVertex {
            position: [0.0, 1.0, 0.0],
            normal: [0.0, 1.0, 0.0],
            uv: [0.25, 0.75],
            tangent: [1.0, 0.0, 0.0, 1.0],
        };
        let input = BakeInput {
            category: 2,
            source_ext: SourceExt::Glb,
            source_size,
            source_mtime_secs: 0,
            source_sha256: None,
            bake_tier: 0,
            textures: Vec::new(),
            materials: Vec::new(),
            editor_parts: vec![BakeMeshPart {
                part_index: 0,
                material_index: 0,
                forward_xz: [0.0, 1.0],
                local_bounds: ([-1.0, 0.0, -1.0], [1.0, 2.0, 1.0]),
                vertices: vec![vertex],
                indices: vec![0],
                lods: [None, None],
            }],
            play_parts: None,
            skinned_parts: None,
            skeleton: None,
            clips: Vec::new(),
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create raiasset dirs");
        }
        write_raiasset_atomic(path, &input).expect("write minimal raiasset");
    }

    #[test]
    fn installed_pack_persists_variants_sidecar_and_removes_source_only_in_installed_layout() {
        let root = std::env::temp_dir().join(format!("rai_pack_persist_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dev_models = root.join("repo/assets/models-library");
        let exe_parent = root.join("dist");
        let models = exe_parent.join("models-library");
        let source = models.join("environment/trees/trees.glb");
        std::fs::create_dir_all(source.parent().expect("source dir")).expect("mkdir");
        std::fs::write(&source, b"source bytes").expect("write source");
        let source_size = std::fs::metadata(&source).expect("metadata").len();
        let parent_cache = root.join("cache/model_trees_t1024.raiasset");
        write_minimal_raiasset(&parent_cache, source_size);
        let variant_cache = root.join("cache/model_part_t1024.raiasset");
        write_minimal_raiasset(&variant_cache, source_size);
        let record = ModelPackRecord {
            version: MODEL_PACK_RECORD_VERSION,
            model_id: "model_trees".to_string(),
            source_path: normalize_source_key(source.to_string_lossy().as_ref()),
            name: "Trees".to_string(),
            category: Some("environment".to_string()),
            parts: vec![ModelPackPartRecord {
                name: "Trunk".to_string(),
                category: Some("environment".to_string()),
                parts: vec![0],
                variant_key: format!("{}#v000001", source.to_string_lossy()),
                model_id: "model_part".to_string(),
                asset: None,
            }],
        };

        // Dev: no toca los assets de la fuente.
        assert!(
            !persist_pack_installed_assets_in(
                &source,
                "model_trees",
                &parent_cache,
                &[("model_part".to_string(), variant_cache.clone())],
                &record,
                &dev_models,
                &dev_models,
                None,
                Some(&root.join("dist")),
            )
            .expect("dev decision")
        );
        assert!(source.is_file());

        assert!(
            persist_pack_installed_assets_in(
                &source,
                "model_trees",
                &parent_cache,
                &[("model_part".to_string(), variant_cache)],
                &record,
                &models,
                &dev_models,
                None,
                Some(&exe_parent),
            )
            .expect("installed persist")
        );
        assert!(!source.exists(), "la fuente se borra en layout instalado");
        let model_dir = models.join("environment/trees");
        assert!(model_dir.join("model_part.raiasset").is_file());
        assert!(model_dir.join("trees.raiasset").is_file());
        let sidecar = load_pack_record(&pack_sidecar_path(&source)).expect("sidecar persistido");
        assert_eq!(
            sidecar.parts[0].asset.as_deref(),
            Some("model_part.raiasset")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn sidecar_roundtrip_and_cleanup_preserves_it() {
        let root = std::env::temp_dir().join(format!("rai_pack_record_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let source = root.join("environment/trees/trees.glb");
        let sidecar = pack_sidecar_path(&source);
        assert!(is_pack_sidecar(&sidecar));
        let record = ModelPackRecord {
            version: MODEL_PACK_RECORD_VERSION,
            model_id: "model_trees".to_string(),
            source_path: "C:/models/trees.glb".to_string(),
            name: "Trees".to_string(),
            category: Some("environment".to_string()),
            parts: vec![ModelPackPartRecord {
                name: "trunk".to_string(),
                category: Some("environment".to_string()),
                parts: vec![0],
                variant_key: "C:/models/trees.glb#v000001".to_string(),
                model_id: "model_part".to_string(),
                asset: Some("model_part.raiasset".to_string()),
            }],
        };
        save_pack_record(&sidecar, &record).expect("save sidecar");
        assert_eq!(load_pack_record(&sidecar).as_ref(), Some(&record));
        let _ = std::fs::remove_dir_all(&root);
    }
}
