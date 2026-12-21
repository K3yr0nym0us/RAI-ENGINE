use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rai_engine_core::assets::AssetState;

use super::paths::{
    imported_models_dir, normalize_source_key, pick_tier_asset, relative_source_manifest_path,
    tier_side_from_file_name,
};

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
    pub(super) import_progress_notified: HashSet<String>,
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
