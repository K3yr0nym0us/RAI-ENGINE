//! Modelos empaquetados con el binario del motor (jugador por defecto, etc.).

use std::path::{Path, PathBuf};

use rai_engine_core::assets::{AssetState, RAI_IMPORTER_VERSION};
use rai_engine_core::bundled_models::{
    DEFAULT_PLAY_CHARACTER_MODEL_ID, DEFAULT_PLAY_CHARACTER_NAME, DEFAULT_PLAY_CHARACTER_RAIASSET,
    DEFAULT_PLAY_CHARACTER_SOURCE,
};

use crate::engine3d::engine::State;

use super::registry::{
    ImportedModelEntry, imported_models_dir, normalize_source_key, source_fingerprint,
};

/// `true` si `model_id` es un modelo bundled/demo que el motor embarca y
/// resuelve desde su propia carpeta `Models` al cargar: el jugador por
/// defecto ([`DEFAULT_PLAY_CHARACTER_MODEL_ID`]) y el raptor demo
/// ([`super::raptor_bake::DEMO_RAPTOR_MODEL_ID`]). No son assets del
/// proyecto del usuario: el guardado no debe empaquetarlos en el manifiesto.
pub fn is_bundled_demo_model_id(model_id: &str) -> bool {
    model_id == DEFAULT_PLAY_CHARACTER_MODEL_ID
        || model_id == super::raptor_bake::DEMO_RAPTOR_MODEL_ID
        || super::weapon_demo_models::is_weapon_demo_model_id(model_id)
}

/// Carpeta `models-library` del checkout de desarrollo, fijada al compilar.
pub(crate) fn dev_checkout_models_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/models-library")
}

/// `true` solo para la copia empaquetada/instalada de `models-library`: junto
/// al ejecutable (`<exe>/models-library` o `<exe>/assets/models-library`) o en
/// `<build_dir>/assets/models-library`, y nunca el checkout de desarrollo
/// (`CARGO_MANIFEST_DIR/../../assets/models-library`). Gobierna el borrado de
/// fuentes tras un bake.
pub(crate) fn is_installed_models_dir(models_dir: &Path) -> bool {
    let build_dir = rai_engine_core::startup_config::build_dir();
    let exe = std::env::current_exe().ok();
    let exe_parent = exe.as_deref().and_then(Path::parent);
    is_installed_models_dir_in(
        models_dir,
        &dev_checkout_models_dir(),
        build_dir.as_deref(),
        exe_parent,
    )
}

fn compare_path(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

pub(crate) fn is_installed_models_dir_in(
    models_dir: &Path,
    dev_models_dir: &Path,
    build_dir: Option<&Path>,
    exe_parent: Option<&Path>,
) -> bool {
    let models = compare_path(models_dir);
    let dev = compare_path(dev_models_dir);
    // El checkout de desarrollo nunca se considera instalado, aunque el
    // `build_dir` de pruebas/entorno apunte dentro del repo.
    if models == dev || models.starts_with(dev.as_path()) {
        return false;
    }
    let mut installed_roots = Vec::new();
    if let Some(build_dir) = build_dir {
        installed_roots.push(build_dir.join("assets").join("models-library"));
    }
    if let Some(parent) = exe_parent {
        installed_roots.push(parent.join("assets").join("models-library"));
        installed_roots.push(parent.join("models-library"));
    }
    installed_roots
        .iter()
        .any(|root| compare_path(root) == models)
}

/// Carpeta `models-library` junto al binario del motor (dev: `assets/models-library`,
/// empaquetado: `resources/engine/models-library` o `assets/models-library` junto al ejecutable).
pub fn resolve_engine_models_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok();
    let exe_parent = exe.as_deref().and_then(Path::parent);
    let cwd = std::env::current_dir().ok();
    resolve_engine_models_dir_in(
        rai_engine_core::startup_config::build_dir().as_deref(),
        exe_parent,
        cwd.as_deref(),
    )
}

fn is_engine_models_dir(path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    // Marcador robusto: la carpeta real de modelos del motor incluye assets de
    // entorno. Evita aceptar un directorio ajeno que exista antes en
    // el orden de búsqueda (el síntoma era "Environment" vacío en runtime).
    path.join("environment").is_dir()
        || path
            .join("environment/anthurium_botany_01/anthurium_botany_01_4k.gltf")
            .is_file()
}

fn resolve_engine_models_dir_in(
    build_dir: Option<&Path>,
    exe_parent: Option<&Path>,
    cwd: Option<&Path>,
) -> Option<PathBuf> {
    // Build Android / build empaquetado: assets extraídos junto al build.
    if let Some(build_dir) = build_dir {
        let from_build = build_dir.join("assets").join("models-library");
        if is_engine_models_dir(&from_build) {
            return Some(from_build);
        }
    }
    if let Some(parent) = exe_parent {
        // Build de juego self-contained: <build>/assets/models-library junto al ejecutable.
        let next_to_exe = parent.join("assets").join("models-library");
        if is_engine_models_dir(&next_to_exe) {
            return Some(next_to_exe);
        }
        let packaged = parent.join("models-library");
        if is_engine_models_dir(&packaged) {
            return Some(packaged);
        }
        let dev = parent
            .parent()
            .and_then(Path::parent)
            .map(|p| p.join("assets/models-library"));
        if let Some(dev) = dev.filter(|p| is_engine_models_dir(p)) {
            return Some(dev);
        }
    }
    // Android/internal storage fallback: some launchers set cwd near assets.
    if let Some(cwd) = cwd {
        let p = cwd.join("assets").join("models-library");
        if is_engine_models_dir(&p) {
            return Some(p);
        }
    }
    None
}

#[cfg_attr(not(test), allow(dead_code))]
fn engine_models_dir_for_bake() -> PathBuf {
    resolve_engine_models_dir().unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/models-library")
    })
}

fn bundled_source_path() -> Option<PathBuf> {
    resolve_engine_models_dir().map(|d| d.join(DEFAULT_PLAY_CHARACTER_SOURCE))
}

/// Estado de un `.raiasset` precocido empaquetado frente a su fuente.
///
/// `Reuse` exige cabecera legible, versión actual del importador, mismo tamaño
/// de la fuente cuando existe y tabla de chunks íntegra. El `mtime` no cuenta:
/// git no lo conserva y cada checkout marcaría el precocido como obsoleto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BundledBakeState {
    /// El precocido sirve tal cual: no se vuelve a importar la fuente.
    Reuse,
    /// No hay archivo en la ruta precocida.
    Missing,
    /// Cabecera ilegible, estructura truncada o lectura fallida.
    Corrupt,
    /// Horneado con otra versión del importador.
    StaleVersion,
    /// La fuente cambió desde el horneado (tamaño distinto).
    StaleFingerprint,
}

fn bundled_bake_state_inner(precocido: &Path, source: &Path, structural: bool) -> BundledBakeState {
    if !precocido.is_file() {
        return BundledBakeState::Missing;
    }
    let Some(header) = super::load::read_raiasset_header(precocido) else {
        return BundledBakeState::Corrupt;
    };
    if header.importer_version != RAI_IMPORTER_VERSION {
        return BundledBakeState::StaleVersion;
    }
    if source.is_file() {
        let (size, _mtime) = source_fingerprint(source);
        if header.source_size != size {
            return BundledBakeState::StaleFingerprint;
        }
    }
    if structural {
        // Parse completo de la tabla de chunks: un archivo truncado tras una
        // cabecera válida no debe contar como reutilizable. Los cuerpos LZ4
        // se descomprimen al cargar, no aquí.
        let valid = std::fs::read(precocido)
            .map(|bytes| rai_engine_core::assets::read_raiasset(bytes).is_ok())
            .unwrap_or(false);
        if !valid {
            return BundledBakeState::Corrupt;
        }
    }
    BundledBakeState::Reuse
}

/// Decisión completa (cabecera + huella + estructura) para el arranque en frío.
pub(crate) fn bundled_bake_state(precocido: &Path, source: &Path) -> BundledBakeState {
    bundled_bake_state_inner(precocido, source, true)
}

/// Decisión barata (solo cabecera + huella) para entradas ya registradas:
/// la estructura ya se validó al registrarlas en esta sesión.
pub(crate) fn bundled_bake_header_state(precocido: &Path, source: &Path) -> BundledBakeState {
    bundled_bake_state_inner(precocido, source, false)
}

/// Hornea un modelo fuente (GLB/GLTF) a un `.raiasset` en `out` con el pipeline
/// de importación actual. La escritura es atómica (tmp + rename), así un
/// precocido corrupto previo se reemplaza entero, nunca parcialmente.
pub(crate) fn bake_model_source_to_raiasset(
    source: &Path,
    out: &Path,
    category: &str,
) -> Result<(), String> {
    use super::bake::{bake_to_raiasset, build_bake_input};
    use crate::engine3d::config_3d::mesh_3d::{ModelPreloadOptions, preload_model_cpu_bundle};

    if !source.is_file() {
        return Err(format!("fuente no encontrada: {}", source.display()));
    }
    let options = ModelPreloadOptions::library(Some(category));
    let (parts, anim_asset, play_parts) = preload_model_cpu_bundle(source, options)?;
    let mut input = build_bake_input(
        source,
        Some(category),
        &parts,
        play_parts.as_deref(),
        anim_asset.as_deref(),
    );
    // Misma fuente, mismos bytes: el `mtime` cambia en cada checkout.
    input.source_mtime_secs = 0;
    bake_to_raiasset(out, &input)
}

/// Devuelve el precocido empaquetado y, si no sirve, lo genera en la caché.
///
/// Se reutiliza el de `models_dir` (`assets/models-library` en dev o
/// `models-library` empaquetada) o, en su defecto, el de `cache_dir`. Si
/// ninguno sirve y la fuente existe, se hornea en `cache_dir`: `models_dir`
/// está versionada y solo la reescriben las herramientas de mantenimiento.
pub(crate) fn ensure_bundled_bake(
    models_dir: &Path,
    source_name: &str,
    precocido_name: &str,
    category: &str,
    cache_dir: &Path,
) -> Option<PathBuf> {
    let source = models_dir.join(source_name);
    // El precocido empaquetado vive junto a la fuente dentro de models-library;
    // `precocido_name` es el nombre plano (también usado como nombre de caché).
    let bundled = source.parent().unwrap_or(models_dir).join(precocido_name);
    let cached = cache_dir.join(precocido_name);

    for candidate in [&bundled, &cached] {
        if bundled_bake_state(candidate, &source) == BundledBakeState::Reuse {
            return Some(candidate.clone());
        }
    }

    if !source.is_file() {
        return None;
    }

    match bake_model_source_to_raiasset(&source, &cached, category) {
        Ok(()) if bundled_bake_state(&cached, &source) == BundledBakeState::Reuse => Some(cached),
        Ok(()) => {
            log::warn!(
                "[Assets] El precocido generado no es reutilizable: {}",
                cached.display()
            );
            None
        }
        Err(error) => {
            log::warn!(
                "[Assets] No se pudo generar el precocido en {}: {error}",
                cached.display()
            );
            None
        }
    }
}

/// Versión real con la que se horneó el `.raiasset` empaquetado.
///
/// No se sella con `RAI_IMPORTER_VERSION`: la entrada quedaría como «actual»
/// aunque el archivo sea de otra versión y el rehorneo de
/// [`ensure_bundled_default_player_model`] nunca se dispararía.
pub(super) fn bundled_bake_importer_version(raiasset_path: &Path) -> u16 {
    super::load::read_raiasset_header(raiasset_path).map_or(0, |header| header.importer_version)
}

/// Registra el precocido empaquetado con la misma semántica que un modelo
/// importado (y que el raptor demo): `source_path` es la fuente GLB
/// (normalizada como en `register_raptor_entry`), `raiasset_path` el
/// precocido servido y la huella es la de la fuente.
fn register_bundled_entry(state: &mut State, source: &Path, raiasset_path: PathBuf) -> String {
    let model_id = DEFAULT_PLAY_CHARACTER_MODEL_ID.to_string();
    let source_path = normalize_source_key(
        crate::engine3d::config_3d::static_model_cache::normalize_model_path(
            &source.to_string_lossy(),
        )
        .as_str(),
    );
    let (size, mtime) = source_fingerprint(source);
    let category = Some("character".to_string());

    state.imported_model_registry.insert(ImportedModelEntry {
        model_id: model_id.clone(),
        name: DEFAULT_PLAY_CHARACTER_NAME.to_string(),
        category: category.clone(),
        state: AssetState::Ready,
        raiasset_path: raiasset_path.clone(),
        source_path: source_path.clone(),
        source_size: size,
        source_mtime_secs: mtime,
        importer_version: bundled_bake_importer_version(&raiasset_path),
    });

    state.model_store.insert(
        source_path,
        crate::engine3d::ipc::ModelStoreEntry {
            name: DEFAULT_PLAY_CHARACTER_NAME.to_string(),
            category,
            model_id: Some(model_id.clone()),
            raiasset_path: Some(raiasset_path.to_string_lossy().into_owned()),
            ..Default::default()
        },
    );

    model_id
}

/// Registra y precarga el mesh base del jugador si aún no está en el registro.
/// Devuelve el `model_id` estable (`model_male_base_mesh`) cuando el asset existe en disco.
pub fn ensure_bundled_default_player_model(state: &mut State) -> Option<String> {
    let model_id = DEFAULT_PLAY_CHARACTER_MODEL_ID.to_string();
    if let Some(entry) = state.imported_model_registry.get(&model_id).cloned() {
        let source_path = bundled_source_path();
        let reusable = entry.state == AssetState::Ready
            && entry.raiasset_path.is_file()
            && entry.importer_version == RAI_IMPORTER_VERSION
            && source_path.as_deref().is_none_or(|source| {
                bundled_bake_header_state(&entry.raiasset_path, source) == BundledBakeState::Reuse
            });
        if reusable {
            use crate::engine3d::config_3d::static_model_cache::play_character_cache_key;
            let play_key = play_character_cache_key(&model_id);
            let needs_gpu = !state.static_model_cache.contains_key(&model_id)
                && !state.static_model_cache.contains_key(&play_key)
                && !state.model_preload_inflight.contains(&model_id);
            if needs_gpu {
                state.enqueue_gpu_from_raiasset(
                    &model_id,
                    &entry.raiasset_path,
                    DEFAULT_PLAY_CHARACTER_NAME,
                    true,
                );
            }
            let pack_source = source_path.unwrap_or_else(|| {
                engine_models_dir_for_bake().join(DEFAULT_PLAY_CHARACTER_SOURCE)
            });
            let source_key = normalize_source_key(
                crate::engine3d::config_3d::static_model_cache::normalize_model_path(
                    &pack_source.to_string_lossy(),
                )
                .as_str(),
            );
            let _ = state.ensure_model_pack(
                &source_key,
                &model_id,
                DEFAULT_PLAY_CHARACTER_NAME,
                Some("character"),
                Some(&entry.raiasset_path),
                None,
            );
            return Some(model_id);
        }
        // Entrada obsoleta, corrupta o con el archivo borrado: fuera, y el
        // precocido se regenera abajo (verify-or-generate en frío).
        log::info!("Modelo base del jugador: precocido registrado no reutilizable, regenerando");
        state.imported_model_registry.remove(&model_id);
    }

    // Arranque en frío: reutilizar el precocido si sirve; si falta o está
    // corrupto/obsoleto, hornearlo desde el GLB en la caché de importados. El `.raiasset` ya contiene malla, materiales y, si existen,
    // esqueleto y clips: es la fuente de runtime.
    let models_dir = engine_models_dir_for_bake();
    if let Some(raiasset_path) = ensure_bundled_bake(
        &models_dir,
        DEFAULT_PLAY_CHARACTER_SOURCE,
        DEFAULT_PLAY_CHARACTER_RAIASSET,
        "character",
        &imported_models_dir(),
    ) {
        let source = models_dir.join(DEFAULT_PLAY_CHARACTER_SOURCE);
        let id = register_bundled_entry(state, &source, raiasset_path.clone());
        state.enqueue_gpu_from_raiasset(&id, &raiasset_path, DEFAULT_PLAY_CHARACTER_NAME, true);
        let source_key = normalize_source_key(
            crate::engine3d::config_3d::static_model_cache::normalize_model_path(
                &source.to_string_lossy(),
            )
            .as_str(),
        );
        let _ = state.ensure_model_pack(
            &source_key,
            &id,
            DEFAULT_PLAY_CHARACTER_NAME,
            Some("character"),
            Some(&raiasset_path),
            None,
        );
        return Some(id);
    }

    // Fallback de desarrollo: solo si falta el bake, importar el GLB si existe.
    let Some(source_path) = bundled_source_path().filter(|p| p.is_file()) else {
        log::warn!("Modelo base del jugador no encontrado (.raiasset ni .glb)");
        return None;
    };
    let source_key = normalize_source_key(source_path.to_string_lossy().as_ref());

    log::info!("Modelo base del jugador: importando GLB (sin .raiasset precocido)");
    state.start_imported_model_pipeline(
        &source_key,
        DEFAULT_PLAY_CHARACTER_NAME,
        Some("character"),
    );
    state
        .imported_model_registry
        .model_id_for_path(&source_key)
        .or(Some(model_id))
}

/// Precocina el `.raiasset` del jugador junto al GLB empaquetado (herramienta de mantenimiento).
#[cfg_attr(not(test), allow(dead_code))]
pub fn bake_default_player_raiasset_to_disk() -> Result<(), String> {
    let models_dir = engine_models_dir_for_bake();
    let source = models_dir.join(DEFAULT_PLAY_CHARACTER_SOURCE);
    let out = source
        .parent()
        .unwrap_or(&models_dir)
        .join(DEFAULT_PLAY_CHARACTER_RAIASSET);
    bake_model_source_to_raiasset(&source, &out, "character")?;
    log::debug!(
        "Bake jugador base: {} ({} bytes)",
        out.display(),
        std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0)
    );
    Ok(())
}

#[cfg(test)]
pub mod bake_tests {
    use super::bake_default_player_raiasset_to_disk;

    /// Genera/actualiza el `.raiasset` del jugador base.
    /// `cargo test -p rai-engine-3d bake_default_player_raiasset -- --ignored --nocapture`
    #[test]
    #[ignore = "herramienta de mantenimiento: precocina .raiasset del jugador base"]
    fn bake_default_player_raiasset() {
        bake_default_player_raiasset_to_disk().expect("bake jugador base");
    }
}

#[cfg(test)]
mod bake_load_tests {
    //! El `.raiasset` del jugador se sirve entero desde disco: cargarlo no puede
    //! volver a importar el GLB/GLTF de origen.

    use super::*;
    use crate::engine3d::assets::bake::{bake_to_raiasset, build_bake_input};
    use crate::engine3d::assets::load::{load_raiasset_cpu, read_raiasset_header};
    use crate::engine3d::assets::test_log::{captured_lines, start_capture};
    use crate::engine3d::config_3d::mesh_3d::{ModelPreloadOptions, preload_model_cpu_bundle};

    #[test]
    fn shipped_player_bake_is_current() {
        // Si sube `RAI_IMPORTER_VERSION` hay que rehornear el asset empaquetado
        // (`bake_default_player_raiasset`): un bake de otra versión no se regenera solo.
        let models_dir = engine_models_dir_for_bake();
        let source = models_dir.join(DEFAULT_PLAY_CHARACTER_SOURCE);
        let path = source
            .parent()
            .unwrap_or(&models_dir)
            .join(DEFAULT_PLAY_CHARACTER_RAIASSET);
        if !path.is_file() {
            eprintln!(
                "skip shipped_player_bake_is_current: bake no versionado {}",
                path.display()
            );
            return;
        }
        let header = read_raiasset_header(&path).expect("cabecera del bake empaquetado");
        assert_eq!(
            header.importer_version,
            rai_engine_core::assets::RAI_IMPORTER_VERSION,
            "rehornea el jugador con bake_default_player_raiasset"
        );
        let source = models_dir.join(DEFAULT_PLAY_CHARACTER_SOURCE);
        let (size, _mtime) = source_fingerprint(&source);
        // El mtime no es comparable entre checkouts de git/CI (se reescribe al clonar).
        // El tamaño sí es estable para el mismo contenido.
        assert_eq!(
            header.source_size, size,
            "la huella (tamaño) del precocido debe coincidir con el GLB horneado"
        );
    }

    #[test]
    fn shipped_player_bake_is_skinned_humanoid() {
        use crate::engine3d::config_3d::model_asset::humanoid::HumanoidMap;
        use rai_engine_core::assets::AssetFlags;

        let source = engine_models_dir_for_bake().join(DEFAULT_PLAY_CHARACTER_SOURCE);
        let path = source
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .join(DEFAULT_PLAY_CHARACTER_RAIASSET);
        if !path.is_file() {
            eprintln!(
                "skip shipped_player_bake_is_skinned_humanoid: bake no versionado {}",
                path.display()
            );
            return;
        }
        let header = read_raiasset_header(&path).expect("cabecera del bake empaquetado");
        assert!(
            header.flags.contains(AssetFlags::HAS_SKINNED),
            "el bake del jugador debe traer las piezas skinned"
        );

        let loaded = load_raiasset_cpu(&path).expect("carga del bake del jugador");
        let anim = loaded
            .anim_asset
            .as_ref()
            .expect("el jugador por defecto debe traer esqueleto skinned");
        assert_eq!(
            anim.joint_names.len(),
            65,
            "esqueleto humanoide completo (Mixamo: 52 articulaciones + 13 marcadores de fin): {:?}",
            anim.joint_names
        );
        let map = HumanoidMap::resolve_asset(anim);
        assert_eq!(
            map.resolved_count(),
            52,
            "los 52 huesos canónicos (cuerpo + Spine1 + 30 dedos) deben resolverse: {:?}",
            anim.joint_names
        );
        assert!(
            map.is_retargetable(),
            "el jugador por defecto debe poder recibir retargets"
        );

        let clips: Vec<&str> = anim.clips.iter().map(|clip| clip.name.as_str()).collect();
        assert_eq!(
            clips,
            [
                "Walk_Loop",
                "Jog_Fwd_Loop",
                "Sprint_Loop",
                "Jump_Start",
                "Jump_Loop",
                "Jump_Land",
                "Crouch_Idle_Loop",
                "Crouch_Fwd_Loop",
                "Pistol_Aim_Neutral",
                "Pistol_Aim_Up",
                "Pistol_Aim_Down",
                "Hit_Chest",
                "Hit_Head",
                "PickUp_Table",
                "Hit_Knockback",
                "Idle_Loop",
            ],
            "ver assets/models-library/character/player_demo_model.LICENSE.txt"
        );
    }

    #[test]
    fn bundled_player_entry_resolves_by_its_source_only() {
        // Paridad con un importado: `source_path` es el GLB (huella del GLB,
        // clave de `model_store`/`model_library_path_for`) y el precocido es
        // `raiasset_path`, que no es una clave de búsqueda.
        let models_dir = engine_models_dir_for_bake();
        let source = models_dir.join(DEFAULT_PLAY_CHARACTER_SOURCE);
        let precocido = source
            .parent()
            .unwrap_or(&models_dir)
            .join(DEFAULT_PLAY_CHARACTER_RAIASSET);
        assert!(
            source.is_file(),
            "falta el GLB del jugador: {}",
            source.display()
        );
        if !precocido.is_file() {
            eprintln!(
                "skip bundled_player_entry_resolves_by_its_source_only: bake no versionado {}",
                precocido.display()
            );
            return;
        }

        let source_path = normalize_source_key(
            crate::engine3d::config_3d::static_model_cache::normalize_model_path(
                &source.to_string_lossy(),
            )
            .as_str(),
        );
        let (size, mtime) = source_fingerprint(&source);
        let mut registry = super::super::registry::ImportedModelRegistry::default();
        registry.insert(ImportedModelEntry {
            model_id: DEFAULT_PLAY_CHARACTER_MODEL_ID.to_string(),
            name: DEFAULT_PLAY_CHARACTER_NAME.to_string(),
            category: Some("character".to_string()),
            state: AssetState::Ready,
            raiasset_path: precocido.clone(),
            source_path: source_path.clone(),
            source_size: size,
            source_mtime_secs: mtime,
            importer_version: bundled_bake_importer_version(&precocido),
        });

        let entry = registry
            .get(DEFAULT_PLAY_CHARACTER_MODEL_ID)
            .expect("entrada bundled registrada");
        assert!(
            entry.source_path.ends_with(DEFAULT_PLAY_CHARACTER_SOURCE),
            "source_path debe ser el GLB, no el precocido: {}",
            entry.source_path
        );
        assert_eq!(entry.raiasset_path, precocido);
        assert_eq!(
            (entry.source_size, entry.source_mtime_secs),
            source_fingerprint(&source),
            "la huella registrada debe ser la del GLB fuente"
        );

        assert_eq!(
            registry.model_id_for_path(&entry.source_path).as_deref(),
            Some(DEFAULT_PLAY_CHARACTER_MODEL_ID),
            "debe resolver a la entrada bundled"
        );
        // A file name alone identifies nothing.
        for path in [
            DEFAULT_PLAY_CHARACTER_SOURCE,
            &*precocido.to_string_lossy(),
            DEFAULT_PLAY_CHARACTER_RAIASSET,
        ] {
            assert_eq!(registry.model_id_for_path(path), None, "{path}");
        }
    }

    /// Escribe un `.raiasset` mínimo con la huella indicada en `dir`.
    fn write_minimal_precocido(dir: &Path, name: &str, size: u64, mtime: u64) -> PathBuf {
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
            source_size: size,
            source_mtime_secs: mtime,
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
        let out = dir.join(name);
        write_raiasset_atomic(&out, &input).expect("escribir precocido mínimo");
        out
    }

    #[test]
    fn bundled_bake_state_covers_reuse_missing_and_stale() {
        let dir = std::env::temp_dir().join(format!("rai_bake_state_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("crear dir temporal");
        let source = dir.join("fuente.glb");
        std::fs::write(&source, b"fuente de prueba").expect("escribir fuente");
        let (size, mtime) = source_fingerprint(&source);
        let precocido = dir.join("model.raiasset");

        assert_eq!(
            bundled_bake_state(&precocido, &source),
            BundledBakeState::Missing
        );

        write_minimal_precocido(&dir, "model.raiasset", size, mtime);
        assert_eq!(
            bundled_bake_state(&precocido, &source),
            BundledBakeState::Reuse
        );

        // Versión distinta del importador: no reutilizable.
        let mut bytes = std::fs::read(&precocido).expect("leer precocido");
        let valid = bytes.clone();
        bytes[6..8].copy_from_slice(&12u16.to_le_bytes());
        std::fs::write(&precocido, &bytes).expect("parchear versión");
        assert_eq!(
            bundled_bake_state(&precocido, &source),
            BundledBakeState::StaleVersion
        );

        // Huella de otra fuente: no reutilizable.
        let mut bytes = valid.clone();
        bytes[24..32].copy_from_slice(&(size + 1).to_le_bytes());
        std::fs::write(&precocido, &bytes).expect("parchear huella");
        assert_eq!(
            bundled_bake_state(&precocido, &source),
            BundledBakeState::StaleFingerprint
        );

        // Truncado a la mitad (cabecera válida): corrupto, no reutilizable.
        let half = valid.len() / 2;
        std::fs::write(&precocido, &valid[..half]).expect("truncar precocido");
        assert_eq!(
            bundled_bake_state(&precocido, &source),
            BundledBakeState::Corrupt
        );

        std::fs::write(&precocido, b"basura").expect("corromper precocido");
        assert_eq!(
            bundled_bake_state(&precocido, &source),
            BundledBakeState::Corrupt
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ensure_bundled_bake_generates_missing_and_replaces_corrupt() {
        let shipped_source = engine_models_dir_for_bake().join(DEFAULT_PLAY_CHARACTER_SOURCE);
        assert!(
            shipped_source.is_file(),
            "falta el GLB del jugador: {}",
            shipped_source.display()
        );

        let root = std::env::temp_dir().join(format!("rai_ensure_bake_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let models_dir = root.join("models-library");
        let fallback_dir = root.join("imported");
        std::fs::create_dir_all(&models_dir).expect("crear models-library temporal");
        let source = models_dir.join(DEFAULT_PLAY_CHARACTER_SOURCE);
        if let Some(parent) = source.parent() {
            std::fs::create_dir_all(parent).expect("crear subcarpeta de fuente");
        }
        std::fs::copy(&shipped_source, &source).expect("copiar GLB a temporal");
        let precocido = fallback_dir.join(DEFAULT_PLAY_CHARACTER_RAIASSET);
        let beside_source = source
            .parent()
            .unwrap_or(&models_dir)
            .join(DEFAULT_PLAY_CHARACTER_RAIASSET);

        // Sin precocido: se genera en la caché, nunca junto a la fuente.
        let generated = ensure_bundled_bake(
            &models_dir,
            DEFAULT_PLAY_CHARACTER_SOURCE,
            DEFAULT_PLAY_CHARACTER_RAIASSET,
            "character",
            &fallback_dir,
        )
        .expect("generar precocido ausente");
        assert_eq!(generated, precocido);
        assert!(!beside_source.exists());
        let first_bytes = std::fs::read(&precocido).expect("leer precocido");
        assert_eq!(
            bundled_bake_state(&precocido, &source),
            BundledBakeState::Reuse
        );

        // Válido: la segunda pasada reutiliza sin reescribir el archivo.
        let mtime_before = std::fs::metadata(&precocido)
            .expect("metadatos del precocido")
            .modified()
            .expect("mtime del precocido");
        let reused = ensure_bundled_bake(
            &models_dir,
            DEFAULT_PLAY_CHARACTER_SOURCE,
            DEFAULT_PLAY_CHARACTER_RAIASSET,
            "character",
            &fallback_dir,
        )
        .expect("reutilizar precocido válido");
        assert_eq!(reused, precocido);
        assert_eq!(
            std::fs::metadata(&precocido)
                .expect("metadatos del precocido")
                .modified()
                .expect("mtime del precocido"),
            mtime_before,
            "un precocido válido no se rehornea"
        );

        // Corrupto en disco: se reemplaza entero, no se reutiliza la basura.
        std::fs::write(&precocido, b"basura corrupta").expect("corromper precocido");
        let regenerated = ensure_bundled_bake(
            &models_dir,
            DEFAULT_PLAY_CHARACTER_SOURCE,
            DEFAULT_PLAY_CHARACTER_RAIASSET,
            "character",
            &fallback_dir,
        )
        .expect("regenerar precocido corrupto");
        assert_eq!(regenerated, precocido);
        assert!(
            std::fs::read(&precocido).expect("leer precocido") == first_bytes,
            "el bake debe ser determinista"
        );
        assert_eq!(
            bundled_bake_state(&precocido, &source),
            BundledBakeState::Reuse
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn player_bake_loads_from_disk() {
        let source = engine_models_dir_for_bake().join(DEFAULT_PLAY_CHARACTER_SOURCE);
        assert!(
            source.is_file(),
            "falta el GLB del jugador: {}",
            source.display()
        );

        let (parts, anim_asset, play_parts) =
            preload_model_cpu_bundle(&source, ModelPreloadOptions::library(Some("character")))
                .expect("precarga del GLB del jugador");
        assert!(
            anim_asset.is_some(),
            "el GLB del jugador debe precargar como skinned (esqueleto humanoide)"
        );
        let input = build_bake_input(
            &source,
            Some("character"),
            &parts,
            play_parts.as_deref(),
            anim_asset.as_deref(),
        );
        let out =
            std::env::temp_dir().join(format!("rai_player_bake_{}.raiasset", std::process::id()));
        bake_to_raiasset(&out, &input).expect("bake del jugador");

        start_capture();
        let loaded = load_raiasset_cpu(&out).expect("carga del bake");
        let lines = captured_lines();
        let _ = std::fs::remove_file(&out);

        assert!(!loaded.editor_parts.is_empty());
        assert!(
            lines.iter().any(|line| line.contains("[raiasset]")),
            "sin línea [raiasset] no hay nada que demostrar: {lines:?}"
        );
        assert!(
            !lines.iter().any(|line| line.contains("[GLTF]")),
            "el jugador se carga desde el .raiasset, sin reimportar: {lines:?}"
        );
    }

    #[test]
    fn resolve_engine_models_dir_prefers_exe_assets_layout() {
        let root = std::env::temp_dir().join(format!("rai_models_resolve_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let exe_parent = root.join("build");
        let models = exe_parent.join("assets").join("models-library");
        std::fs::create_dir_all(models.join("environment")).expect("create models dir");

        let resolved = super::resolve_engine_models_dir_in(None, Some(&exe_parent), None);
        assert_eq!(resolved.as_deref(), Some(models.as_path()));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn resolve_engine_models_dir_prefers_build_dir_assets() {
        let root = std::env::temp_dir().join(format!("rai_models_builddir_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let build_dir = root.join("build-root");
        let exe_parent = root.join("bin");
        let build_models = build_dir.join("assets").join("models-library");
        let exe_models = exe_parent.join("assets").join("models-library");
        std::fs::create_dir_all(build_models.join("environment")).expect("create build models dir");
        std::fs::create_dir_all(exe_models.join("environment")).expect("create exe models dir");

        let resolved =
            super::resolve_engine_models_dir_in(Some(&build_dir), Some(&exe_parent), None);
        assert_eq!(resolved.as_deref(), Some(build_models.as_path()));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn resolve_engine_models_dir_skips_invalid_candidate_and_uses_valid_one() {
        let root =
            std::env::temp_dir().join(format!("rai_models_skip_invalid_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let build_dir = root.join("build-root");
        let exe_parent = root.join("bin");
        // Earlier candidate exists but is not a real engine models dir (no environment marker).
        let invalid_models = build_dir.join("assets").join("models-library");
        std::fs::create_dir_all(&invalid_models).expect("create invalid models dir");
        std::fs::write(invalid_models.join("readme.txt"), b"not engine models")
            .expect("write invalid marker");

        // Later candidate is valid; empty environment/ dir is enough as marker.
        let valid_models = exe_parent.join("assets").join("models-library");
        std::fs::create_dir_all(valid_models.join("environment"))
            .expect("create valid models dir with empty environment marker");

        let resolved =
            super::resolve_engine_models_dir_in(Some(&build_dir), Some(&exe_parent), None);
        assert_eq!(resolved.as_deref(), Some(valid_models.as_path()));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn is_engine_models_dir_accepts_empty_environment_marker() {
        let root =
            std::env::temp_dir().join(format!("rai_models_empty_env_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let models = root.join("models-library");
        std::fs::create_dir_all(models.join("environment")).expect("create empty environment dir");

        assert!(super::is_engine_models_dir(&models));
        assert!(!super::is_engine_models_dir(&root.join("missing")));

        let no_marker = root.join("NoMarker");
        std::fs::create_dir_all(&no_marker).expect("create dir without marker");
        assert!(!super::is_engine_models_dir(&no_marker));

        let _ = std::fs::remove_dir_all(&root);
    }
}
