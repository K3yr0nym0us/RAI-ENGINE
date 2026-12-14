//! Registro de modelos importados por `model_id`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rai_engine_core::assets::AssetState;

#[derive(Clone, Debug)]
pub struct ImportedModelEntry {
    pub model_id: String,
    pub name: String,
    pub category: Option<String>,
    pub state: AssetState,
    pub raiasset_path: PathBuf,
    pub source_path: String,
    pub source_size: u64,
    pub source_mtime_secs: u64,
    pub importer_version: u16,
}

impl ImportedModelEntry {
    /// `.raiasset` que sirve al tier pedido.
    ///
    /// Si el archivo al que ya apunta sirve (es de su tier, de uno superior o una
    /// cadena completa) se reutiliza sin tocar el disco. Si no, se resuelve entre
    /// los tiers horneados de la carpeta: no hornea ni encola nada.
    pub fn raiasset_for_tier(&self, tier: u32) -> PathBuf {
        let current = self
            .raiasset_path
            .file_name()
            .and_then(|name| tier_side_from_file_name(&self.model_id, &name.to_string_lossy()));
        match current {
            // Empaquetado o legado: cadena completa, sirve a cualquier tier.
            None => return self.raiasset_path.clone(),
            // El tier pedido ya está cubierto por la cadena de este archivo.
            Some(side) if side >= tier => return self.raiasset_path.clone(),
            Some(_) => {}
        }
        let dir = self
            .raiasset_path
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(imported_models_dir);
        pick_tier_asset(&dir, &self.model_id, tier)
            .map(|(_, path)| path)
            .unwrap_or_else(|| self.raiasset_path.clone())
    }
}

#[derive(Default)]
pub struct ImportedModelRegistry {
    by_id: HashMap<String, ImportedModelEntry>,
    path_to_id: HashMap<String, String>,
    /// `model_id`s cuyo aviso de progreso de importación ya se emitió en el
    /// intento actual. Se limpia al empezar otro intento (`insert`) y al
    /// terminar este (`mark_baked`, `set_state` final, `remove`).
    import_progress_notified: HashSet<String>,
}

impl ImportedModelRegistry {
    pub fn get(&self, model_id: &str) -> Option<&ImportedModelEntry> {
        self.by_id.get(model_id)
    }

    pub fn get_by_source_path(&self, path: &str) -> Option<&ImportedModelEntry> {
        let key = normalize_source_key(path);
        self.path_to_id.get(&key).and_then(|id| self.by_id.get(id))
    }

    pub fn model_id_for_path(&self, path: &str) -> Option<String> {
        self.get_by_source_path(path).map(|e| e.model_id.clone())
    }

    pub fn insert(&mut self, entry: ImportedModelEntry) {
        let model_id = entry.model_id.clone();
        let source_path = entry.source_path.clone();
        let raiasset_path = normalize_source_key(&entry.raiasset_path.to_string_lossy());
        // Entrada nueva = intento de importación nuevo: su aviso vuelve a emitirse.
        self.import_progress_notified.remove(&model_id);
        self.by_id.insert(model_id.clone(), entry);
        self.link_imported_model_aliases(&model_id, &source_path);
        // El `.raiasset` servido también resuelve a la entrada, igual que la
        // fuente: saves/blueprints antiguos que guardaron la ruta del
        // precocido (p. ej. el jugador empaquetado) siguen resolviendo.
        self.link_imported_model_aliases(&model_id, &raiasset_path);
    }

    /// Registra alias de path → `model_id` (basename, `source/models/…`, id).
    pub fn link_imported_model_aliases(&mut self, model_id: &str, source_path: &str) {
        if !self.by_id.contains_key(model_id) {
            return;
        }
        self.link_alias(model_id, source_path);
        self.link_alias(model_id, model_id);
        if let Some(base) = Path::new(source_path).file_name().and_then(|n| n.to_str()) {
            self.link_alias(model_id, base);
            self.link_alias(model_id, &relative_source_manifest_path(base));
        }
    }

    fn link_alias(&mut self, model_id: &str, alias_path: &str) {
        if alias_path.is_empty() {
            return;
        }
        self.path_to_id
            .insert(normalize_source_key(alias_path), model_id.to_string());
    }

    pub fn set_state(&mut self, model_id: &str, state: AssetState) {
        if let Some(e) = self.by_id.get_mut(model_id) {
            e.state = state;
        }
        if state != AssetState::Importing {
            self.import_progress_notified.remove(model_id);
        }
    }

    /// Cierra el bake del tier activo: `baking_tiers` mientras queden tiers
    /// superiores por hornear y `ready` cuando ya están todos en disco.
    pub fn mark_baked(
        &mut self,
        model_id: &str,
        raiasset_path: PathBuf,
        importer_version: u16,
        pending_upper_tiers: usize,
    ) {
        if let Some(e) = self.by_id.get_mut(model_id) {
            e.state =
                crate::engine3d::assets::tier_bake::state_with_pending_tiers(pending_upper_tiers);
            e.raiasset_path = raiasset_path;
            e.importer_version = importer_version;
        }
        // El bake del tier activo cerró el intento: otro posterior vuelve a avisar.
        self.import_progress_notified.remove(model_id);
    }

    /// Marca el aviso de progreso de importación como emitido para el intento
    /// actual y devuelve `true` solo la primera vez.
    ///
    /// Los llamadores sondean la precarga en cada frame mientras el modelo se
    /// importa; sin esto el mismo mensaje se reenviaba en cada sondeo. Una
    /// entrada nueva (reimportación o reintento) reinicia el estado en `insert`.
    pub fn mark_import_progress_notified(&mut self, model_id: &str) -> bool {
        if !self.by_id.contains_key(model_id) {
            // Sin entrada registrada no hay intento que deduplicar: se mantiene
            // el aviso previo en vez de silenciarlo.
            return true;
        }
        self.import_progress_notified.insert(model_id.to_string())
    }

    /// Cambia el `.raiasset` servido (asset por tier) sin tocar el estado.
    pub fn set_raiasset_path(&mut self, model_id: &str, raiasset_path: PathBuf) {
        if let Some(e) = self.by_id.get_mut(model_id) {
            e.raiasset_path = raiasset_path;
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &ImportedModelEntry> {
        self.by_id.values()
    }

    /// Quita un modelo importado y todos sus alias de path.
    pub fn remove(&mut self, model_id: &str) -> Option<ImportedModelEntry> {
        self.import_progress_notified.remove(model_id);
        let entry = self.by_id.remove(model_id)?;
        self.path_to_id.retain(|_, id| id != model_id);
        Some(entry)
    }
}

pub fn normalize_source_key(path: &str) -> String {
    path.replace('\\', "/")
}

pub fn imported_models_dir() -> PathBuf {
    std::env::var("RAI_PROJECT_EXTRACT_DIR")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .map(|p| p.join("imported").join("models"))
        .unwrap_or_else(|| {
            std::env::temp_dir()
                .join("rai-engine-imported")
                .join("models")
        })
}

pub fn source_fingerprint(path: &Path) -> (u64, u64) {
    let Ok(meta) = std::fs::metadata(path) else {
        return (0, 0);
    };
    let size = meta.len();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    (size, mtime)
}

pub fn generate_model_id(display_name: &str, source_path: &str) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let slug: String = display_name
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect::<String>()
        .trim_matches('_')
        .chars()
        .take(32)
        .collect();
    let slug = if slug.is_empty() {
        "model".to_string()
    } else {
        slug
    };

    let mut hasher = DefaultHasher::new();
    normalize_source_key(source_path).hash(&mut hasher);
    let hash6 = format!("{:06x}", hasher.finish() & 0x00FF_FFFF);
    format!("model_{slug}_{hash6}")
}

/// Sufijo del `.glb` mejorado por Texture Upscale que vive en la caché de
/// importados: `<model_id>.enhanced.glb`. El nombre ancla la copia al mismo
/// `model_id` que el modelo original, para que reimportarla rehornee los
/// tiers de ese modelo en vez de registrar un duplicado.
pub const ENHANCED_GLB_SUFFIX: &str = ".enhanced.glb";

/// Nombre de archivo de la copia mejorada de un modelo.
pub fn enhanced_glb_file_name(model_id: &str) -> String {
    format!("{model_id}{ENHANCED_GLB_SUFFIX}")
}

/// Ruta de la copia mejorada de un modelo en la carpeta de importados.
pub fn enhanced_glb_path_for_id(model_id: &str) -> PathBuf {
    imported_models_dir().join(enhanced_glb_file_name(model_id))
}

/// `model_id` anclado en el nombre `<model_id>.enhanced.glb`, o `None` si la
/// ruta no es una copia mejorada de Texture Upscale.
pub fn model_id_from_enhanced_glb_path(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let stem = name
        .strip_suffix(ENHANCED_GLB_SUFFIX)
        .or_else(|| name.strip_suffix(".enhanced.GLB"))?;
    stem.starts_with("model_").then(|| stem.to_string())
}

/// Clave de origen sintética de una variante (`<archivo>#v<hash>`). Permite
/// registrar varias variantes del mismo archivo como modelos independientes.
pub fn variant_source_key(source_path: &str, parts: &[u32]) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let mut ordered = parts.to_vec();
    ordered.sort_unstable();
    let mut hasher = DefaultHasher::new();
    normalize_source_key(source_path).hash(&mut hasher);
    ordered.hash(&mut hasher);
    format!(
        "{}#v{:06x}",
        normalize_source_key(source_path),
        hasher.finish() & 0x00FF_FFFF
    )
}

/// `true` si la ruta es una variante sintética (`archivo.glb#v123abc`).
pub fn is_model_variant_key(path: &str) -> bool {
    let Some((base, variant)) = path.rsplit_once('#') else {
        return false;
    };
    if variant.is_empty() {
        return false;
    }
    let lower = base.to_ascii_lowercase();
    lower.ends_with(".glb") || lower.ends_with(".gltf") || lower.ends_with(".fbx")
}

pub fn relative_raiasset_manifest_path(model_id: &str) -> String {
    format!("imported/models/{model_id}.raiasset")
}

/// Ruta relativa del `.raiasset` que sirve al tier activo, tal como la guarda el
/// manifiesto (`imported/models/<archivo>.raiasset`). Con un asset por tier el
/// nombre lleva el sufijo `_t<lado>`: es el archivo que existe en disco.
pub fn relative_manifest_path_for(raiasset_path: &Path, model_id: &str) -> String {
    raiasset_path
        .file_name()
        .and_then(|name| name.to_str())
        .map(|name| format!("imported/models/{name}"))
        .unwrap_or_else(|| relative_raiasset_manifest_path(model_id))
}

/// Nombre del `.raiasset` de un modelo para un tier concreto. El lado se lee en
/// el propio nombre (`<model_id>_t1024.raiasset`) sin abrir otra estructura.
pub fn tier_raiasset_file_name(model_id: &str, side: u32) -> String {
    format!("{model_id}_t{side}.raiasset")
}

/// Ruta del asset de un tier en la carpeta de importados de la sesión.
pub fn raiasset_path_for_tier(model_id: &str, side: u32) -> PathBuf {
    imported_models_dir().join(tier_raiasset_file_name(model_id, side))
}

/// Lado del tier de un nombre `<model_id>_t<lado>.raiasset`; `None` si el archivo
/// no es un asset por tier (legado/empaquetado).
pub fn tier_side_from_file_name(model_id: &str, file_name: &str) -> Option<u32> {
    let suffix = file_name
        .strip_prefix(model_id)?
        .strip_prefix("_t")?
        .strip_suffix(".raiasset")?;
    suffix.parse::<u32>().ok()
}

/// Assets por tier que existen en `dir` para `model_id`, de menor a mayor lado.
pub fn available_tier_assets(dir: &Path, model_id: &str) -> Vec<(u32, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(u32, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let side = tier_side_from_file_name(model_id, &name)?;
            let path = entry.path();
            path.is_file().then_some((side, path))
        })
        .collect();
    out.sort_by_key(|(side, _)| *side);
    out.dedup_by_key(|(side, _)| *side);
    out
}

/// Elige el asset para `desired`: el exacto, si no el menor por encima (sus mips
/// ya cubren el tier) y si no el mayor por debajo (el array escala una cadena más
/// pequeña). Un `.raiasset` legado (`<model_id>.raiasset`, cadena completa) solo
/// entra cuando el modelo no tiene archivos por tier.
pub fn pick_tier_asset(dir: &Path, model_id: &str, desired: u32) -> Option<(u32, PathBuf)> {
    let available = available_tier_assets(dir, model_id);
    if let Some(exact) = available.iter().find(|(side, _)| *side == desired) {
        return Some(exact.clone());
    }
    if let Some(above) = available.iter().find(|(side, _)| *side > desired) {
        return Some(above.clone());
    }
    if let Some(below) = available.iter().rev().find(|(side, _)| *side < desired) {
        return Some(below.clone());
    }
    let legacy = dir.join(format!("{model_id}.raiasset"));
    legacy.is_file().then_some((0, legacy))
}

/// Lados de tier que faltan por hornear por encima de `from`, sin contar los que
/// ya cubre un asset igual o mayor.
pub fn missing_upper_tiers(dir: &Path, model_id: &str, from: u32) -> Vec<u32> {
    const TIER_SIDES: [u32; 4] = [512, 1024, 2048, 4096];
    let available = available_tier_assets(dir, model_id);
    TIER_SIDES
        .into_iter()
        .filter(|side| *side > from)
        .filter(|side| !available.iter().any(|(have, _)| *have >= *side))
        .collect()
}

/// Borra los assets por tier de `model_id` en `dir` salvo el lado `keep`
/// (recién horneado). Se usa al reimportar con la fuente cambiada: sin esto,
/// `missing_upper_tiers` ve los archivos viejos y salta tiers obsoletos.
/// Devuelve cuántos archivos se quitaron; ignora errores de borrado.
pub fn remove_tier_assets_except(dir: &Path, model_id: &str, keep: u32) -> usize {
    let mut removed = 0;
    for (side, path) in available_tier_assets(dir, model_id) {
        if side != keep && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// `true` si algún tier existente de `model_id` en `dir` no se horneó desde la
/// fuente indicada (tamaño + `mtime`) o con la versión actual del importador.
///
/// La huella viaja en la cabecera de cada `.raiasset`, así que una sesión nueva
/// reconoce tiers de otra fuente —p. ej. horneados desde la copia mejorada y
/// abandonados sin guardar— aunque el registro en memoria nazca vacío y los
/// archivos existan. Cabecera ausente o ilegible también cuenta como obsoleto.
/// Sin archivos no hay nada que invalidar (`false`): los tiers que falten ya
/// los calcula `missing_upper_tiers`.
pub fn tier_headers_stale(
    dir: &Path,
    model_id: &str,
    source_size: u64,
    source_mtime_secs: u64,
    current_importer_version: u16,
) -> bool {
    let mut candidates: Vec<PathBuf> = available_tier_assets(dir, model_id)
        .into_iter()
        .map(|(_, path)| path)
        .collect();
    let legacy = dir.join(format!("{model_id}.raiasset"));
    if legacy.is_file() {
        candidates.push(legacy);
    }
    candidates
        .iter()
        .any(|path| match super::load::read_raiasset_header(path) {
            Some(header) => {
                header.source_size != source_size
                    || header.source_mtime_secs != source_mtime_secs
                    || header.importer_version < current_importer_version
            }
            None => true,
        })
}

/// Artefactos escritos por esta sesión en la caché compartida (tiers horneados
/// y copias mejoradas). Al cerrar limpio se borran solo estos: nunca los de
/// otras sesiones ni los bundles empaquetados, que no se registran aquí.
static SESSION_ARTIFACTS: std::sync::LazyLock<std::sync::Mutex<HashSet<PathBuf>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(HashSet::new()));

/// Registra un archivo recién escrito para borrarlo al cerrar la sesión.
pub fn track_session_artifact(path: &Path) {
    if let Ok(mut artifacts) = SESSION_ARTIFACTS.lock() {
        artifacts.insert(path.to_path_buf());
    }
}

/// Vacía el registro de la sesión y devuelve sus rutas.
pub fn drain_session_artifacts() -> Vec<PathBuf> {
    SESSION_ARTIFACTS
        .lock()
        .map(|mut artifacts| std::mem::take(&mut *artifacts).into_iter().collect())
        .unwrap_or_default()
}

/// Borra los artefactos registrados en esta sesión (best-effort: un archivo
/// bloqueado en Windows o ya ausente se salta en silencio).
pub fn cleanup_session_artifacts() {
    let artifacts = drain_session_artifacts();
    let mut removed = 0;
    for path in &artifacts {
        if std::fs::remove_file(path).is_ok() {
            removed += 1;
        }
    }
    if !artifacts.is_empty() {
        log::debug!(
            "[cache] limpieza al cerrar: {removed}/{} artefactos de la sesión borrados",
            artifacts.len()
        );
    }
}

pub fn relative_source_manifest_path(basename: &str) -> String {
    format!("source/models/{basename}")
}

pub fn raiasset_path_for_id(model_id: &str) -> PathBuf {
    imported_models_dir().join(format!("{model_id}.raiasset"))
}

pub fn resolve_raiasset_on_disk(extract_dir: &Path, model_id: &str) -> PathBuf {
    if extract_dir.as_os_str().is_empty() {
        raiasset_path_for_id(model_id)
    } else {
        extract_dir.join(relative_raiasset_manifest_path(model_id))
    }
}

/// Resuelve `resources.models[].asset` (relativo al extract dir) a path en disco.
/// Acepta rutas globales (`imported/models/{id}.raiasset`) y por escena
/// (`scene-{id}/assets/{id}.raiasset`); ver `Save_Proyect_Model.yaml`.
pub fn resolve_manifest_asset_path(asset: &str, extract_dir: &Path, model_id: &str) -> PathBuf {
    let normalized = normalize_source_key(asset);
    let candidate = if !asset.is_empty() && !Path::new(asset).is_absolute() {
        if extract_dir.as_os_str().is_empty() {
            // Sin extract dir (sesión sin `.save`): los imports nuevos viven en temp.
            if normalized.starts_with("imported/") {
                raiasset_path_for_id(model_id)
            } else {
                std::env::temp_dir().join(asset.replace('/', std::path::MAIN_SEPARATOR_STR))
            }
        } else {
            extract_dir.join(asset.replace('/', std::path::MAIN_SEPARATOR_STR))
        }
    } else if Path::new(asset).is_absolute() {
        PathBuf::from(asset)
    } else {
        resolve_raiasset_on_disk(extract_dir, model_id)
    };
    if candidate.is_file() {
        return candidate;
    }
    // Un `.save` guarda la ruta sin tier (`imported/models/{id}.raiasset`); el
    // asset real es `<id>_t<lado>.raiasset`. Se devuelve cualquiera que exista y
    // el motor elige después el del tier activo.
    let dir = candidate
        .parent()
        .filter(|dir| dir.is_dir())
        .map(Path::to_path_buf)
        .unwrap_or_else(imported_models_dir);
    available_tier_assets(&dir, model_id)
        .into_iter()
        .map(|(_, path)| path)
        .next()
        .unwrap_or(candidate)
}

pub fn source_models_dir() -> PathBuf {
    std::env::var("RAI_PROJECT_EXTRACT_DIR")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .map(|p| p.join("source").join("models"))
        .unwrap_or_else(|| {
            std::env::temp_dir()
                .join("rai-engine-source")
                .join("models")
        })
}

/// Copia el archivo fuente a `source/models/` (solo sesión de editor con extract dir).
pub fn mirror_source_file(source_path: &Path) -> Option<PathBuf> {
    let extract = std::env::var("RAI_PROJECT_EXTRACT_DIR")
        .ok()
        .filter(|s| !s.is_empty())?;
    if extract.is_empty() {
        return None;
    }
    let dir = source_models_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let name = source_path.file_name()?.to_os_string();
    let dest = dir.join(name);
    std::fs::copy(source_path, &dest).ok()?;
    Some(dest)
}

#[cfg(test)]
mod variant_key_tests {
    use super::*;

    #[test]
    fn variant_keys_are_stable_across_part_order() {
        let a = variant_source_key("C:/models/pack.glb", &[3, 1, 2]);
        let b = variant_source_key("C:/models/pack.glb", &[1, 2, 3]);
        assert_eq!(a, b);
        assert!(is_model_variant_key(&a));
    }

    #[test]
    fn different_groups_get_different_keys() {
        let a = variant_source_key("C:/models/pack.glb", &[0, 1]);
        let b = variant_source_key("C:/models/pack.glb", &[2, 3]);
        assert_ne!(a, b);
    }

    #[test]
    fn plain_model_paths_are_not_variants() {
        assert!(!is_model_variant_key("C:/models/pack.glb"));
        assert!(!is_model_variant_key("model_pack_123"));
    }

    #[test]
    fn enhanced_glb_names_round_trip_the_model_id() {
        let model_id = "model_fsb_operator_0abc12";
        assert_eq!(
            enhanced_glb_file_name(model_id),
            "model_fsb_operator_0abc12.enhanced.glb"
        );
        let copy = Path::new("imported/models").join(enhanced_glb_file_name(model_id));
        assert_eq!(
            model_id_from_enhanced_glb_path(&copy).as_deref(),
            Some(model_id),
            "la copia mejorada debe anclar al mismo model_id"
        );
        // Una reimportación desde la copia reutiliza el id aunque el registro
        // nazca vacío: el ancla viaja en el nombre, no en la sesión.
        let fresh = ImportedModelRegistry::default();
        assert!(fresh.get(model_id).is_none());
        assert_eq!(
            model_id_from_enhanced_glb_path(&copy).as_deref(),
            Some(model_id)
        );
    }

    #[test]
    fn plain_glb_names_do_not_anchor_a_model_id() {
        assert_eq!(
            model_id_from_enhanced_glb_path(Path::new("C:/models/fsb_operator.glb")),
            None
        );
        assert_eq!(
            model_id_from_enhanced_glb_path(Path::new("imported/models/model_x_1.glb")),
            None
        );
        assert_eq!(
            model_id_from_enhanced_glb_path(Path::new("imported/models/otro.enhanced.glb")),
            None
        );
    }
}

#[cfg(test)]
mod tier_asset_tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static NEXT_DIR: AtomicU32 = AtomicU32::new(0);

    fn temp_dir() -> PathBuf {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rai_tier_assets_{}_{id}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn touch(dir: &Path, model_id: &str, side: u32) -> PathBuf {
        let path = dir.join(tier_raiasset_file_name(model_id, side));
        std::fs::write(&path, b"x").expect("write asset");
        path
    }

    #[test]
    fn tier_of_tier_file_name_is_parsed_without_reading_the_file() {
        assert_eq!(
            tier_side_from_file_name(
                "model_fsb_operator_0abc12",
                "model_fsb_operator_0abc12_t1024.raiasset"
            ),
            Some(1024)
        );
        assert_eq!(
            tier_side_from_file_name(
                "model_fsb_operator_0abc12",
                "model_fsb_operator_0abc12.raiasset"
            ),
            None
        );
        assert_eq!(
            tier_side_from_file_name("model_fsb_operator_0abc12", "otro_modelo_t1024.raiasset"),
            None
        );
    }

    #[test]
    fn tier_resolution_prefers_exact_then_lower_asset() {
        let dir = temp_dir();
        let model = "model_tier_abcdef";
        let t512 = touch(&dir, model, 512);
        let t1024 = touch(&dir, model, 1024);

        assert_eq!(
            pick_tier_asset(&dir, model, 1024),
            Some((1024, t1024.clone()))
        );
        // Falta 2048: se sirve el inferior más cercano (la cadena ya trae esos
        // niveles). No se hornea ni se encola nada al cambiar de tier.
        assert_eq!(pick_tier_asset(&dir, model, 2048), Some((1024, t1024)));
        assert_eq!(pick_tier_asset(&dir, model, 512), Some((512, t512)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tier_resolution_uses_a_bigger_asset_before_upscaling() {
        let dir = temp_dir();
        let model = "model_tier_abcdef";
        touch(&dir, model, 2048);
        // Con un asset mayor disponible, bajar de tier no reescala: sus mips ya sirven.
        assert_eq!(
            pick_tier_asset(&dir, model, 1024).map(|(side, _)| side),
            Some(2048)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_tiers_skip_what_a_bigger_bake_already_covers() {
        let dir = temp_dir();
        let model = "model_tier_abcdef";
        touch(&dir, model, 1024);
        assert_eq!(missing_upper_tiers(&dir, model, 1024), vec![2048, 4096]);
        touch(&dir, model, 4096);
        assert!(missing_upper_tiers(&dir, model, 1024).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn removing_stale_tiers_keeps_only_the_fresh_side() {
        let dir = temp_dir();
        let model = "model_tier_abcdef";
        touch(&dir, model, 512);
        let fresh = touch(&dir, model, 1024);
        touch(&dir, model, 2048);
        touch(&dir, model, 4096);

        assert_eq!(remove_tier_assets_except(&dir, model, 1024), 3);
        assert!(fresh.is_file());
        assert_eq!(
            available_tier_assets(&dir, model),
            vec![(1024, fresh.clone())]
        );
        // Y el cálculo de tiers faltantes ya no salta los obsoletos quitados.
        assert_eq!(missing_upper_tiers(&dir, model, 1024), vec![2048, 4096]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_full_chain_asset_is_the_last_resort() {
        let dir = temp_dir();
        let model = "model_tier_abcdef";
        let legacy = dir.join(format!("{model}.raiasset"));
        std::fs::write(&legacy, b"x").expect("write legacy");
        assert_eq!(pick_tier_asset(&dir, model, 1024), Some((0, legacy)));
        // Al aparecer un asset por tier, el legado deja de usarse.
        touch(&dir, model, 512);
        assert_eq!(
            pick_tier_asset(&dir, model, 1024).map(|(side, _)| side),
            Some(512)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn entry_with_path(model_id: &str, path: &str) -> ImportedModelEntry {
        ImportedModelEntry {
            model_id: model_id.to_string(),
            name: "modelo".to_string(),
            category: None,
            state: AssetState::Ready,
            raiasset_path: PathBuf::from(path),
            source_path: "modelo.glb".to_string(),
            source_size: 0,
            source_mtime_secs: 0,
            importer_version: 1,
        }
    }

    #[test]
    fn a_higher_tier_asset_serves_a_lower_tier_without_touching_disk() {
        // La carpeta no existe: si tocara el disco, esta resolución fallaría.
        let entry = entry_with_path(
            "model_tier_abcdef",
            "no/existe/model_tier_abcdef_t2048.raiasset",
        );
        assert_eq!(
            entry.raiasset_for_tier(1024).file_name().unwrap(),
            "model_tier_abcdef_t2048.raiasset"
        );
        // Cadena completa (empaquetado o legado): sirve a cualquier tier.
        let legacy = entry_with_path("model_tier_abcdef", "no/existe/model_tier_abcdef.raiasset");
        assert_eq!(
            legacy.raiasset_for_tier(4096).file_name().unwrap(),
            "model_tier_abcdef.raiasset"
        );
    }

    #[test]
    fn manifest_path_points_at_the_tier_file_that_exists_on_disk() {
        assert_eq!(
            relative_manifest_path_for(
                Path::new("C:/tmp/imported/models/model_tier_abcdef_t1024.raiasset"),
                "model_tier_abcdef"
            ),
            "imported/models/model_tier_abcdef_t1024.raiasset"
        );
        // Sin sufijo de tier (empaquetado) conserva el nombre real del archivo.
        assert_eq!(
            relative_manifest_path_for(Path::new("C:/tmp/models/player.raiasset"), "model_player"),
            "imported/models/player.raiasset"
        );
    }
}

#[cfg(test)]
mod provenance_and_tracking_tests {
    use super::*;
    use rai_engine_core::assets::{
        BakeInput, BakeMeshPart, CompressionType, MaterialDesc, RAI_IMPORTER_VERSION, RtexData,
        SourceExt, StaticMeshVertex, TextureFormat, write_raiasset,
    };
    use std::sync::atomic::{AtomicU32, Ordering};

    static NEXT_DIR: AtomicU32 = AtomicU32::new(0);

    fn temp_dir() -> PathBuf {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("rai_provenance_assets_{}_{id}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    /// Escribe un `.raiasset` mínimo con la huella indicada; la versión del
    /// importador se parchea en la cabecera cuando difiere de la actual
    /// (mismo recurso que los tests de `load.rs`).
    fn write_baked(
        dir: &Path,
        file_name: &str,
        source_size: u64,
        source_mtime_secs: u64,
        importer_version: u16,
    ) -> PathBuf {
        let input = BakeInput {
            category: 0,
            source_ext: SourceExt::Glb,
            source_size,
            source_mtime_secs,
            source_sha256: None,
            bake_tier: 1024,
            textures: vec![RtexData {
                width: 1,
                height: 1,
                texture_format: TextureFormat::Rgba8UnormSrgb,
                compression_type: CompressionType::None,
                mips: vec![vec![255u8; 4]],
            }],
            materials: vec![MaterialDesc {
                material_index: 0,
                texture_chunk_index: 0,
                metallic_roughness_texture_chunk_index: u32::MAX,
                occlusion_texture_chunk_index: u32::MAX,
                emissive_texture_chunk_index: u32::MAX,
                normal_texture_chunk_index: u32::MAX,
                name: "mat".to_string(),
                base_color_factor: [1.0; 4],
                emissive_factor: [0.0; 3],
                normal_scale: 1.0,
                alpha_mode: 0,
                alpha_cutoff: 0.5,
            }],
            editor_parts: vec![BakeMeshPart {
                part_index: 0,
                material_index: 0,
                forward_xz: [0.0, 1.0],
                local_bounds: ([0.0; 3], [1.0; 3]),
                vertices: vec![StaticMeshVertex {
                    position: [0.0, 0.0, 0.0],
                    normal: [0.0, 1.0, 0.0],
                    uv: [0.0, 0.0],
                    tangent: [1.0, 0.0, 0.0, 1.0],
                }],
                indices: vec![0],
                lods: [None, None],
            }],
            play_parts: None,
            skinned_parts: None,
            skeleton: None,
            clips: vec![],
        };
        let mut bytes = Vec::new();
        write_raiasset(&mut bytes, &input).expect("bake fixture");
        if importer_version != RAI_IMPORTER_VERSION {
            bytes[6..8].copy_from_slice(&importer_version.to_le_bytes());
        }
        let path = dir.join(file_name);
        std::fs::write(&path, &bytes).expect("write baked fixture");
        path
    }

    const SIZE: u64 = 100;
    const MTIME: u64 = 2_000;

    #[test]
    fn matching_header_fingerprints_are_not_stale() {
        let dir = temp_dir();
        let model = "model_tier_abcdef";
        write_baked(
            &dir,
            &tier_raiasset_file_name(model, 512),
            SIZE,
            MTIME,
            RAI_IMPORTER_VERSION,
        );
        write_baked(
            &dir,
            &tier_raiasset_file_name(model, 1024),
            SIZE,
            MTIME,
            RAI_IMPORTER_VERSION,
        );
        assert!(!tier_headers_stale(
            &dir,
            model,
            SIZE,
            MTIME,
            RAI_IMPORTER_VERSION
        ));
        // Sin archivos no hay nada que invalidar.
        assert!(!tier_headers_stale(
            &dir,
            "model_inexistente",
            SIZE,
            MTIME,
            RAI_IMPORTER_VERSION
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_source_fingerprint_mismatch_makes_tiers_stale() {
        // F1 horneado, F2 cargado: los tiers muestran la huella de F1.
        let dir = temp_dir();
        let model = "model_tier_abcdef";
        write_baked(
            &dir,
            &tier_raiasset_file_name(model, 1024),
            SIZE,
            MTIME,
            RAI_IMPORTER_VERSION,
        );
        assert!(tier_headers_stale(
            &dir,
            model,
            999,
            MTIME,
            RAI_IMPORTER_VERSION
        ));
        assert!(tier_headers_stale(
            &dir,
            model,
            SIZE,
            MTIME + 1,
            RAI_IMPORTER_VERSION
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unreadable_header_is_stale() {
        let dir = temp_dir();
        let model = "model_tier_abcdef";
        std::fs::write(dir.join(tier_raiasset_file_name(model, 1024)), b"x").expect("write junk");
        assert!(tier_headers_stale(
            &dir,
            model,
            SIZE,
            MTIME,
            RAI_IMPORTER_VERSION
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_old_importer_version_is_stale_even_with_a_matching_fingerprint() {
        let dir = temp_dir();
        let model = "model_tier_abcdef";
        write_baked(
            &dir,
            &tier_raiasset_file_name(model, 1024),
            SIZE,
            MTIME,
            RAI_IMPORTER_VERSION - 1,
        );
        assert!(tier_headers_stale(
            &dir,
            model,
            SIZE,
            MTIME,
            RAI_IMPORTER_VERSION
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_legacy_full_chain_file_follows_the_same_provenance_rules() {
        let dir = temp_dir();
        let model = "model_tier_abcdef";
        write_baked(
            &dir,
            &format!("{model}.raiasset"),
            SIZE,
            MTIME,
            RAI_IMPORTER_VERSION,
        );
        assert!(!tier_headers_stale(
            &dir,
            model,
            SIZE,
            MTIME,
            RAI_IMPORTER_VERSION
        ));
        assert!(tier_headers_stale(
            &dir,
            model,
            SIZE + 1,
            MTIME,
            RAI_IMPORTER_VERSION
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_tracking_adds_drains_and_cleans_only_tracked_files() {
        let dir = temp_dir();
        let first = dir.join("primero.raiaset");
        let second = dir.join("segundo.raiaset");
        let untracked = dir.join("no_registrado.raiaset");
        for path in [&first, &second, &untracked] {
            std::fs::write(path, b"x").expect("write tracked fixture");
        }

        track_session_artifact(&first);
        track_session_artifact(&second);
        let drained = drain_session_artifacts();
        assert!(
            drained.contains(&first),
            "drain devuelve lo registrado: {drained:?}"
        );
        assert!(
            drained.contains(&second),
            "drain devuelve lo registrado: {drained:?}"
        );
        assert!(!drained.contains(&untracked));
        assert!(first.is_file(), "drain no borra, solo vacía el registro");

        track_session_artifact(&first);
        // Una ruta ya ausente no rompe la limpieza (best-effort).
        track_session_artifact(&dir.join("ausente.raiaset"));
        cleanup_session_artifacts();
        assert!(
            !first.exists(),
            "la limpieza borra lo registrado en la sesión"
        );
        assert!(second.is_file(), "lo drenado antes ya no es de la sesión");
        assert!(untracked.is_file(), "lo no registrado nunca se toca");
        assert!(drain_session_artifacts().is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod import_progress_tests {
    use super::*;

    fn entry(model_id: &str, state: AssetState) -> ImportedModelEntry {
        ImportedModelEntry {
            model_id: model_id.to_string(),
            name: "modelo".to_string(),
            category: None,
            state,
            raiasset_path: PathBuf::from(format!("{model_id}.raiasset")),
            source_path: format!("{model_id}.glb"),
            source_size: 0,
            source_mtime_secs: 0,
            importer_version: 1,
        }
    }

    #[test]
    fn progress_notice_is_sent_once_per_import_attempt() {
        let mut registry = ImportedModelRegistry::default();
        registry.insert(entry("model_a", AssetState::Importing));
        assert!(registry.mark_import_progress_notified("model_a"));
        // Sondeos posteriores mientras la importación sigue: sin repetir aviso.
        assert!(!registry.mark_import_progress_notified("model_a"));
        assert!(!registry.mark_import_progress_notified("model_a"));
    }

    #[test]
    fn a_reimport_of_the_same_model_notifies_again() {
        let mut registry = ImportedModelRegistry::default();
        registry.insert(entry("model_a", AssetState::Importing));
        assert!(registry.mark_import_progress_notified("model_a"));
        assert!(!registry.mark_import_progress_notified("model_a"));
        // Reimportación: entrada nueva para el mismo id.
        registry.insert(entry("model_a", AssetState::Importing));
        assert!(registry.mark_import_progress_notified("model_a"));
        assert!(!registry.mark_import_progress_notified("model_a"));
    }

    #[test]
    fn a_failed_import_notifies_again_on_the_next_attempt() {
        let mut registry = ImportedModelRegistry::default();
        registry.insert(entry("model_a", AssetState::Importing));
        assert!(registry.mark_import_progress_notified("model_a"));
        registry.set_state("model_a", AssetState::Failed);
        // Reintento que reutiliza la entrada sin insertar una nueva.
        registry.set_state("model_a", AssetState::Importing);
        assert!(registry.mark_import_progress_notified("model_a"));
    }

    #[test]
    fn a_finished_import_notifies_again() {
        let mut registry = ImportedModelRegistry::default();
        registry.insert(entry("model_a", AssetState::Importing));
        assert!(registry.mark_import_progress_notified("model_a"));
        registry.mark_baked("model_a", PathBuf::from("a.raiasset"), 1, 0);
        // `mark_baked` cierra el intento: sin reinsertar, el aviso vuelve a salir.
        assert!(registry.import_progress_notified.is_empty());
        assert!(registry.mark_import_progress_notified("model_a"));
    }

    #[test]
    fn removed_models_do_not_keep_stale_notifications() {
        let mut registry = ImportedModelRegistry::default();
        registry.insert(entry("model_a", AssetState::Importing));
        assert!(registry.mark_import_progress_notified("model_a"));
        registry.remove("model_a");
        // `remove` debe limpiar el aviso; el fallback de id desconocido lo ocultaría.
        assert!(registry.import_progress_notified.is_empty());
    }

    #[test]
    fn unknown_models_keep_the_previous_notice_behavior() {
        // Sin entrada no hay intento de importación que deduplicar: se avisa.
        let mut registry = ImportedModelRegistry::default();
        assert!(registry.mark_import_progress_notified("ruta/sin/registro.glb"));
        assert!(registry.mark_import_progress_notified("ruta/sin/registro.glb"));
    }
}
