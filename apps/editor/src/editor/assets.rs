//! Listas de recursos del proyecto (modelos, sprites, sonidos, fuentes, etc.).
//!
//! El motor es la fuente de verdad: al arrancar/cargar proyecto se piden las
//! listas y se mantienen al día con los eventos `*_loaded` / `*_removed`.

use std::collections::HashMap;

use rai_engine_core::texture_refs::owned_rel;
use serde_json::{Value, json};

/// Parte/grupo de un pack de modelos tal como la reporta `models_list`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackPartEntry {
    pub name: String,
    pub model_id: String,
    pub category: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetEntry {
    /// Stable id of the library resources (all but models, which use `model_id`).
    pub id: Option<String>,
    pub name: String,
    pub path: String,
    pub model_id: Option<String>,
    pub asset: Option<String>,
    pub category: Option<String>,
    /// Estado de carga (`importing` mientras el modelo aún no está listo).
    /// `None` para recursos que no exponen estado (sprites, sonidos, etc.).
    pub state: Option<String>,
    /// Escena dueña del modelo (`None` = biblioteca global). Solo modelos.
    pub scene_id: Option<u32>,
}

impl AssetEntry {
    /// `true` si el recurso se puede usar en la escena activa: es global
    /// (`scene_id == None`) o pertenece a ella. Los recursos de otras escenas
    /// solo se ofrecen en «Cargar desde otra escena» para globalizarlos.
    pub fn is_visible_in_scene(&self, active_scene_id: u64) -> bool {
        self.scene_id
            .is_none_or(|id| u64::from(id) == active_scene_id)
    }

    /// Id that commands use: `model_id` for models, `id` for the rest.
    pub fn resource_id(&self) -> &str {
        self.model_id
            .as_deref()
            .or(self.id.as_deref())
            .unwrap_or_default()
    }

    /// `true` si el modelo ya se puede elegir en el editor (mismo criterio que
    /// [`AssetLists::model_is_selectable`]).
    pub fn is_selectable(&self) -> bool {
        AssetLists::model_is_selectable(self.state.as_deref())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AssetLists {
    pub sprites: Vec<AssetEntry>,
    pub sounds: Vec<AssetEntry>,
    pub fonts: Vec<AssetEntry>,
    pub hud_images: Vec<AssetEntry>,
    pub backgrounds: Vec<AssetEntry>,
    pub models: Vec<AssetEntry>,
    /// Flag global autoritativo del último snapshot `models_list`: hay trabajo
    /// de texturas (bake, subida, repack o tier encolado). Bloquea el selector
    /// de resolución sin mirar el estado de cada modelo.
    pub texture_work_busy: bool,
    /// Trabajos pendientes en la cola global (sin el cambio de tier en vuelo).
    pub texture_work_pending: usize,
    /// Partes de cada pack de modelo (`pack_model_id` → partes).
    pub model_packs: HashMap<String, Vec<PackPartEntry>>,
    /// `part_model_id` → `pack_model_id` para las variantes de un pack.
    pub model_pack_parts: HashMap<String, String>,
}

impl AssetLists {
    /// Comandos para pedir todas las listas del tipo de proyecto.
    pub fn request_commands(is_3d: bool) -> Vec<Value> {
        let mut commands = vec![
            json!({ "cmd": "get_sounds_list" }),
            json!({ "cmd": "get_fonts_list" }),
            json!({ "cmd": "get_hud_images_list" }),
        ];
        if is_3d {
            commands.push(json!({ "cmd": "get_models_list" }));
        } else {
            commands.push(json!({ "cmd": "get_sprites_list" }));
            commands.push(json!({ "cmd": "get_backgrounds_list" }));
        }
        commands
    }

    pub fn apply_event(&mut self, event: &Value) {
        let name = event.get("event").and_then(Value::as_str).unwrap_or("");
        match name {
            "sprites_list" => self.sprites = parse_list(event.get("sprites")),
            "sounds_list" => self.sounds = parse_list(event.get("sounds")),
            "fonts_list" => self.fonts = parse_list(event.get("fonts")),
            "hud_images_list" => self.hud_images = parse_list(event.get("images")),
            "backgrounds_list" => self.backgrounds = parse_list(event.get("backgrounds")),
            "models_list" => {
                self.models = parse_list(event.get("models"));
                self.model_packs.clear();
                self.model_pack_parts.clear();
                if let Some(models) = event.get("models").and_then(Value::as_array) {
                    for model in models {
                        let Some(model_id) = model
                            .get("model_id")
                            .and_then(Value::as_str)
                            .filter(|id| !id.is_empty())
                        else {
                            continue;
                        };
                        let is_pack = model
                            .get("is_pack")
                            .and_then(Value::as_bool)
                            .unwrap_or(false)
                            || rai_engine_3d::assets::bundled_environment_models::is_model_pack_id(
                                model_id,
                            );
                        if is_pack {
                            let parts = model
                                .get("pack_parts")
                                .and_then(Value::as_array)
                                .map(|parts| {
                                    parts
                                        .iter()
                                        .filter_map(|part| {
                                            let model_id = part
                                                .get("model_id")
                                                .and_then(Value::as_str)
                                                .filter(|id| !id.is_empty())?
                                                .to_string();
                                            let name = part
                                                .get("name")
                                                .and_then(Value::as_str)
                                                .unwrap_or(&model_id)
                                                .to_string();
                                            Some(PackPartEntry {
                                                name,
                                                model_id,
                                                category: part
                                                    .get("category")
                                                    .and_then(Value::as_str)
                                                    .map(str::to_string),
                                            })
                                        })
                                        .collect::<Vec<_>>()
                                })
                                .unwrap_or_default();
                            self.model_packs.insert(model_id.to_string(), parts);
                        }
                        if let Some(parent) = model
                            .get("pack_model_id")
                            .and_then(Value::as_str)
                            .filter(|id| !id.is_empty())
                        {
                            self.model_pack_parts
                                .insert(model_id.to_string(), parent.to_string());
                        }
                    }
                }
                // El flag global viaja en el mismo snapshot que la lista: es la
                // única fuente de verdad del bloqueo del selector de tier.
                self.texture_work_busy = event
                    .get("texture_work_busy")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                self.texture_work_pending = event
                    .get("texture_work_pending")
                    .and_then(Value::as_u64)
                    .and_then(|pending| usize::try_from(pending).ok())
                    .unwrap_or(0);
            }
            "sprite_loaded" => upsert(&mut self.sprites, entry_from_event(event)),
            "sound_loaded" => upsert(&mut self.sounds, entry_from_event(event)),
            "font_loaded" => upsert(&mut self.fonts, entry_from_event(event)),
            "hud_image_loaded" => upsert(&mut self.hud_images, entry_from_event(event)),
            "background_asset_loaded" => upsert(&mut self.backgrounds, entry_from_event(event)),
            "model_asset_importing" => {
                upsert_state(&mut self.models, entry_from_event(event), Some("importing"))
            }
            "model_asset_imported" => {
                upsert_state(&mut self.models, entry_from_event(event), Some("importing"))
            }
            "model_asset_preload_started" => {
                upsert_state(&mut self.models, entry_from_event(event), Some("importing"))
            }
            "model_asset_loaded" => {
                let entry = entry_from_event(event);
                let state = loaded_state(&self.models, &entry);
                upsert_state(&mut self.models, entry, Some(state))
            }
            "model_asset_load_failed" => {
                upsert_state(&mut self.models, entry_from_event(event), Some("failed"))
            }
            "sprite_removed" => remove_id(&mut self.sprites, event),
            "sound_removed" => remove_id(&mut self.sounds, event),
            "font_removed" => remove_id(&mut self.fonts, event),
            "hud_image_removed" => remove_id(&mut self.hud_images, event),
            "background_asset_removed" => remove_id(&mut self.backgrounds, event),
            "model_asset_removed" => {
                remove_model_entry(&mut self.models, event);
                let live_ids: Vec<String> = self
                    .models
                    .iter()
                    .filter_map(|model| model.model_id.clone())
                    .collect();
                let live = |id: &str| live_ids.iter().any(|live| live == id);
                self.model_packs.retain(|id, _| live(id.as_str()));
                self.model_pack_parts
                    .retain(|part, parent| live(part.as_str()) && live(parent.as_str()));
            }
            _ => {}
        }
        if name == "models_list" || name.starts_with("model_") {
            self.sort_models();
        }
    }

    /// `true` si el modelo es un pack (manifiesto o modelo con varios grupos).
    pub fn is_model_pack(&self, model_id: &str) -> bool {
        self.model_packs.contains_key(model_id)
            || rai_engine_3d::assets::bundled_environment_models::is_model_pack_id(model_id)
    }

    /// Partes/grupos reportados por el motor para un pack de modelo.
    pub fn pack_parts(&self, model_id: &str) -> &[PackPartEntry] {
        self.model_packs
            .get(model_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    #[cfg(test)]
    pub fn pack_parent(&self, model_id: &str) -> Option<&str> {
        self.model_pack_parts.get(model_id).map(String::as_str)
    }

    pub fn is_pack_part(&self, model_id: &str) -> bool {
        self.model_pack_parts.contains_key(model_id)
    }

    /// `true` mientras el motor importa algún modelo. El estado `importing`
    /// cubre el parseo, el bake `.raiasset` y la subida a GPU, y solo pasa a
    /// `ready`/`failed` al terminar; con varios imports en curso sigue activo
    /// hasta que cierra el último.
    pub fn models_importing(&self) -> bool {
        self.models
            .iter()
            .any(|model| model.state.as_deref() == Some("importing"))
    }

    /// `true` si un modelo con ese estado ya se puede seleccionar. El criterio es
    /// el del motor: solo `importing` (aún no hay asset que instanciar) y
    /// `failed` lo impiden; `ready` y `baking_tiers` son seleccionables, porque
    /// `baking_tiers` significa que el tier activo ya está en disco y el modelo
    /// se dibuja mientras los tiers superiores se hornean en segundo plano.
    /// El selector de tier se decide aparte (`tier_selector_lock`), con el flag
    /// global de trabajo de texturas: son dos decisiones distintas.
    pub fn model_is_selectable(state: Option<&str>) -> bool {
        !matches!(state, Some("importing" | "failed"))
    }

    /// Motivo por el que el selector de resolución de texturas queda bloqueado.
    /// El bloqueo lo decide el flag global del último `models_list`
    /// (`texture_work_busy`), no el estado de cada modelo; `applying_tier` es el
    /// cambio de tier que el editor ya sigue con `texture_tier_apply`. El estado
    /// por modelo solo elige el texto (`Importing` frente a `BakingTiers`).
    pub fn tier_selector_lock(&self, applying_tier: bool) -> Option<TierSelectorLock> {
        if applying_tier {
            return Some(TierSelectorLock::ApplyingTier);
        }
        if !self.texture_work_busy {
            return None;
        }
        if self.models_importing() {
            Some(TierSelectorLock::Importing)
        } else {
            Some(TierSelectorLock::BakingTiers)
        }
    }

    /// Orden estable por nombre para que Recursos → Modelos, el combo
    /// «Crear entidad» y el selector «Reemplazar modelo» coincidan: el motor
    /// emite la lista desde un `HashMap`, cuyo orden no es determinista.
    fn sort_models(&mut self) {
        self.models
            .sort_by_cached_key(|model| (model.name.to_lowercase(), model.path.clone()));
    }

    pub fn assets(&self, kind: AssetKind) -> &[AssetEntry] {
        match kind {
            AssetKind::Model => &self.models,
            AssetKind::Sprite => &self.sprites,
            AssetKind::Sound => &self.sounds,
            AssetKind::Font => &self.fonts,
            AssetKind::HudImage => &self.hud_images,
            AssetKind::Background => &self.backgrounds,
        }
    }
}

/// Motivo del bloqueo del selector de resolución de texturas (ver
/// `AssetLists::tier_selector_lock`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TierSelectorLock {
    /// Import en curso: parseo, bake inicial o subida a GPU.
    Importing,
    /// Bake/repack de texturas en segundo plano; el modelo ya es usable.
    BakingTiers,
    /// Cambio de tier en curso o encolado: el motor re-sube texturas.
    ApplyingTier,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetKind {
    Model,
    Sprite,
    Sound,
    Font,
    HudImage,
    Background,
}

impl AssetKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Model => "res_models",
            Self::Sprite => "res_sprites",
            Self::Sound => "res_sounds",
            Self::Font => "res_fonts",
            Self::HudImage => "res_images",
            Self::Background => "res_backgrounds",
        }
    }

    pub fn load_command(self) -> &'static str {
        match self {
            Self::Model => "load_model_asset",
            Self::Sprite => "load_sprite",
            Self::Sound => "load_sound",
            Self::Font => "load_font",
            Self::HudImage => "load_hud_image",
            Self::Background => "load_background_asset",
        }
    }

    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Model => &["glb", "gltf"],
            Self::Sprite | Self::HudImage | Self::Background => &["png", "jpg", "jpeg", "webp"],
            Self::Sound => &["wav", "ogg", "mp3", "flac", "aac", "m4a"],
            Self::Font => &["ttf", "otf"],
        }
    }
}

/// Referencia de asset de una entidad del mundo, tal como la espeja el editor
/// (escenas del proyecto, `entity_meta` y selección viva del motor). Una
/// entidad puede citar el asset por su `model_id`, su ruta fuente o su
/// `.raiasset`, así que guarda todas las formas vistas y el matching las
/// normaliza igual que `attach_model_ids` del guardado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityAssetRef {
    pub entity_id: u64,
    pub name: String,
    pub category: String,
    pub references: Vec<String>,
}

/// Une las tres fuentes editor-side en una referencia por entidad (escenas y
/// meta del `ProjectState`, más la entidad seleccionada si el motor la
/// reportó): es el espejo que ya mantiene el editor, sin IPC nuevo.
pub fn collect_entity_asset_refs(
    state: &crate::editor::project_state::ProjectState,
    selected: Option<&crate::editor::app::SelectedEntity>,
) -> Vec<EntityAssetRef> {
    use std::collections::BTreeMap;
    let mut by_id: BTreeMap<u64, EntityAssetRef> = BTreeMap::new();

    let mut upsert = |id: u64, name: Option<&str>, category: Option<&str>, references: &[&str]| {
        let entry = by_id.entry(id).or_insert_with(|| EntityAssetRef {
            entity_id: id,
            name: String::new(),
            category: String::new(),
            references: Vec::new(),
        });
        if entry.name.is_empty()
            && let Some(name) = name.map(str::trim).filter(|name| !name.is_empty())
        {
            entry.name = name.to_string();
        }
        if entry.category.is_empty()
            && let Some(category) = category.map(str::trim).filter(|c| !c.is_empty())
        {
            entry.category = category.to_string();
        }
        for reference in references {
            let reference = reference.trim();
            if !reference.is_empty() && !entry.references.iter().any(|r| r == reference) {
                entry.references.push(reference.to_string());
            }
        }
    };

    for scene in &state.scenes {
        let mut entities: Vec<&Value> = scene
            .get("entities")
            .and_then(Value::as_array)
            .map(|list| list.iter().collect())
            .unwrap_or_default();
        if let Some(player) = scene.get("player") {
            match player {
                Value::Array(list) => entities.extend(list.iter()),
                Value::Object(_) => entities.push(player),
                _ => {}
            }
        }
        for entity in entities {
            let Some(id) = entity.get("id").and_then(Value::as_u64) else {
                continue;
            };
            upsert(
                id,
                entity.get("name").and_then(Value::as_str),
                entity
                    .get("category")
                    .and_then(Value::as_str)
                    .or_else(|| kind_to_category(entity.get("kind").and_then(Value::as_str))),
                &[
                    entity.get("model").and_then(Value::as_str).unwrap_or(""),
                    entity.get("model_id").and_then(Value::as_str).unwrap_or(""),
                    entity.get("path").and_then(Value::as_str).unwrap_or(""),
                ],
            );
        }
    }

    for (key, meta) in &state.entity_meta {
        let Ok(id) = key.parse::<u64>() else {
            continue;
        };
        upsert(
            id,
            meta.get("name").and_then(Value::as_str),
            meta.get("entity3dCategory")
                .and_then(Value::as_str)
                .or_else(|| meta.get("entityCategory").and_then(Value::as_str))
                .or_else(|| kind_to_category(meta.get("kind").and_then(Value::as_str))),
            &[
                meta.get("visualModelPath")
                    .and_then(Value::as_str)
                    .unwrap_or(""),
                meta.get("path").and_then(Value::as_str).unwrap_or(""),
                meta.get("model_id").and_then(Value::as_str).unwrap_or(""),
                meta.get("modelId").and_then(Value::as_str).unwrap_or(""),
            ],
        );
    }

    if let Some(selected) = selected {
        upsert(
            selected.id,
            Some(&selected.name),
            selected
                .entity_category
                .as_deref()
                .or_else(|| kind_to_category(selected.entity_kind.as_deref())),
            &[selected.model_path.as_deref().unwrap_or("")],
        );
    }

    by_id
        .into_values()
        .map(|mut entity| {
            if entity.name.is_empty() {
                entity.name = format!("Entity {}", entity.entity_id);
            }
            if entity.category.is_empty() {
                entity.category = "object".to_string();
            }
            entity
        })
        .collect()
}

/// `true` si una referencia de entidad cita a este asset. Igualdad exacta tras
/// normalizar separadores: por `model_id`, ruta fuente o `.raiasset` completos,
/// o por la ruta dentro de la carpeta propia del recurso (relativa o absoluta).
/// El nombre de archivo no identifica nada.
pub fn asset_reference_matches(reference: &str, asset: &AssetEntry) -> bool {
    let reference = normalized_ref(reference);
    let marker = reference.rsplit('/').next().unwrap_or_default();
    if marker.is_empty() || marker.starts_with('[') {
        return false;
    }
    let owned = owned_rel(&reference);
    [
        Some(asset.path.as_str()),
        asset.model_id.as_deref(),
        asset.asset.as_deref(),
    ]
    .into_iter()
    .flatten()
    .any(|identity| {
        let identity = normalized_ref(identity);
        identity == reference || (owned.is_some() && owned_rel(&identity) == owned)
    })
}

/// Entidades (nombre, categoría) que usan este asset, en el orden de `refs`.
pub fn entities_using_asset(refs: &[EntityAssetRef], asset: &AssetEntry) -> Vec<(String, String)> {
    refs.iter()
        .filter(|entity| {
            entity
                .references
                .iter()
                .any(|reference| asset_reference_matches(reference, asset))
        })
        .map(|entity| (entity.name.clone(), entity.category.clone()))
        .collect()
}

fn normalized_ref(value: &str) -> String {
    value.trim().replace('\\', "/")
}

/// Mismo mapeo `kind` → categoría que usa el guardado (`kind_to_category`).
fn kind_to_category(kind: Option<&str>) -> Option<&'static str> {
    match kind {
        Some("character") => Some("character"),
        Some("scenario") => Some("environment"),
        Some("projectile") => Some("projectile"),
        Some("collider" | "execution_area" | "model") => Some("object"),
        _ => None,
    }
}

fn parse_list(value: Option<&Value>) -> Vec<AssetEntry> {
    value
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(entry_from_value).collect())
        .unwrap_or_default()
}

fn entry_from_event(event: &Value) -> AssetEntry {
    entry_from_value(event).unwrap_or(AssetEntry {
        id: None,
        name: String::new(),
        path: String::new(),
        model_id: None,
        asset: None,
        category: None,
        state: None,
        scene_id: None,
    })
}

fn entry_from_value(value: &Value) -> Option<AssetEntry> {
    let path = value.get("path")?.as_str()?.to_string();
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(&path)
        .to_string();
    Some(AssetEntry {
        id: value.get("id").and_then(Value::as_str).map(str::to_string),
        name,
        path,
        model_id: value
            .get("model_id")
            .and_then(Value::as_str)
            .map(str::to_string),
        asset: value
            .get("asset")
            .and_then(Value::as_str)
            .map(str::to_string),
        category: value
            .get("category")
            .and_then(Value::as_str)
            .map(str::to_string),
        state: value
            .get("state")
            .and_then(Value::as_str)
            .map(str::to_string),
        scene_id: value
            .get("scene_id")
            .and_then(Value::as_u64)
            .and_then(|id| u32::try_from(id).ok()),
    })
}

fn upsert(list: &mut Vec<AssetEntry>, entry: AssetEntry) {
    upsert_state(list, entry, None);
}

/// Estado que deja `model_asset_loaded`: el evento llega al subir el modelo a la
/// GPU y no conoce el horneado de tiers superiores, así que no debe adelantar el
/// `ready` de un modelo que la lista autoritativa reporta como `baking_tiers`.
fn loaded_state(list: &[AssetEntry], entry: &AssetEntry) -> &'static str {
    let baking = list.iter().any(|item| {
        (item.path == entry.path || (entry.model_id.is_some() && item.model_id == entry.model_id))
            && item.state.as_deref() == Some("baking_tiers")
    });
    if baking { "baking_tiers" } else { "ready" }
}

/// Inserta o actualiza un recurso. Los eventos de modelo alternan entre el
/// path fuente (`model_asset_importing/imported`) y el `model_id`
/// (`model_asset_loaded/preload_started`): se emparejan también por `model_id`
/// para no duplicar filas ni dejar el spinner encendido.
fn upsert_state(list: &mut Vec<AssetEntry>, entry: AssetEntry, state: Option<&str>) {
    if entry.path.is_empty() {
        return;
    }
    let existing = list.iter_mut().find(|item| {
        if entry.id.is_some() {
            return item.id == entry.id;
        }
        item.path == entry.path || (entry.model_id.is_some() && item.model_id == entry.model_id)
    });
    if let Some(existing) = existing {
        if !entry.name.is_empty() {
            existing.name = entry.name;
        }
        if entry.model_id.is_some() {
            existing.model_id = entry.model_id;
        }
        if entry.asset.is_some() {
            existing.asset = entry.asset;
        }
        if entry.category.is_some() {
            existing.category = entry.category;
        }
        if entry.state.is_some() {
            existing.state = entry.state;
        }
        if entry.scene_id.is_some() {
            existing.scene_id = entry.scene_id;
        }
        if let Some(state) = state {
            existing.state = Some(state.to_string());
        }
    } else {
        let mut entry = entry;
        if let Some(state) = state {
            entry.state = Some(state.to_string());
        }
        list.push(entry);
    }
}

fn remove_id(list: &mut Vec<AssetEntry>, event: &Value) {
    let Some(id) = event.get("id").and_then(Value::as_str) else {
        return;
    };
    list.retain(|item| item.id.as_deref() != Some(id));
}

/// Elimina un modelo por `path` o por `model_id`. El motor emite
/// `model_asset_removed` con la clave canónica (`model_id`) mientras la fila
/// puede estar listada con la ruta fuente del GLB/GLTF: emparejar solo por
/// `path` dejaba el modelo borrado en Recursos y en el combo «Crear entidad».
fn remove_model_entry(list: &mut Vec<AssetEntry>, event: &Value) {
    let Some(path) = event.get("path").and_then(Value::as_str) else {
        return;
    };
    let model_id = event.get("model_id").and_then(Value::as_str);
    list.retain(|item| {
        item.path != path
            && item.model_id.as_deref() != Some(path)
            && model_id.is_none_or(|id| item.model_id.as_deref() != Some(id))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_model_loading_until_loaded() {
        let mut assets = AssetLists::default();
        assets.apply_event(&json!({
            "event": "model_asset_importing",
            "model_id": "model_hero",
            "name": "Hero",
            "path": "C:/models/hero.glb",
            "category": "character"
        }));
        assert_eq!(assets.models[0].state.as_deref(), Some("importing"));
        assert_eq!(assets.models[0].category.as_deref(), Some("character"));

        assets.apply_event(&json!({
            "event": "model_asset_imported",
            "model_id": "model_hero",
            "name": "Hero",
            "path": "C:/models/hero.glb",
            "asset": "imported/models/model_hero.raiasset",
            "category": "character"
        }));
        assert_eq!(assets.models[0].state.as_deref(), Some("importing"));

        // El evento de GPU llega con el `model_id` como path: no debe duplicar
        // la fila ni dejar el spinner encendido.
        assets.apply_event(&json!({
            "event": "model_asset_loaded",
            "path": "model_hero",
            "name": "Hero",
            "model_id": "model_hero"
        }));
        assert_eq!(assets.models.len(), 1);
        assert_eq!(assets.models[0].path, "C:/models/hero.glb");
        assert_eq!(assets.models[0].state.as_deref(), Some("ready"));
        assert_eq!(assets.models[0].category.as_deref(), Some("character"));
    }

    #[test]
    fn only_importing_and_failed_models_are_not_selectable() {
        // Contrato con el motor: `baking_tiers` es usable (tier activo en disco)
        // y seleccionable igual que `ready`.
        for state in [None, Some("ready"), Some("baking_tiers")] {
            assert!(
                AssetLists::model_is_selectable(state),
                "estado {state:?} debe ser seleccionable"
            );
        }
        for state in [Some("importing"), Some("failed")] {
            assert!(
                !AssetLists::model_is_selectable(state),
                "estado {state:?} no debe ser seleccionable"
            );
        }
    }

    #[test]
    fn reports_imports_in_progress_until_the_last_one_finishes() {
        let mut assets = AssetLists::default();
        assets.apply_event(&json!({
            "event": "model_asset_importing",
            "model_id": "model_a",
            "name": "A",
            "path": "C:/models/a.glb"
        }));
        assets.apply_event(&json!({
            "event": "model_asset_importing",
            "model_id": "model_b",
            "name": "B",
            "path": "C:/models/b.glb"
        }));
        assert!(assets.models_importing());

        // Termina el bake de A: sin la lista autoritativa del motor sigue en
        // curso; B mantiene el bloqueo.
        assets.apply_event(&json!({
            "event": "model_asset_imported",
            "model_id": "model_a",
            "name": "A",
            "path": "C:/models/a.glb",
            "asset": "imported/models/model_a.raiasset"
        }));
        assets.apply_event(&json!({
            "event": "models_list",
            "models": [
                { "path": "C:/models/a.glb", "name": "A", "model_id": "model_a", "state": "ready" },
                { "path": "C:/models/b.glb", "name": "B", "model_id": "model_b", "state": "importing" }
            ]
        }));
        assert!(assets.models_importing());

        // Un import que falla no puede dejar el bloqueo encendido.
        assets.apply_event(&json!({
            "event": "model_asset_load_failed",
            "model_id": "model_b",
            "path": "C:/models/b.glb",
            "message": "bake roto"
        }));
        assert!(!assets.models_importing());
        assert_eq!(assets.tier_selector_lock(false), None);
    }

    #[test]
    fn baking_tiers_keeps_the_tier_selector_locked_until_the_global_flag_clears() {
        let mut assets = AssetLists::default();
        assets.apply_event(&json!({
            "event": "models_list",
            "models": [
                { "path": "C:/models/a.glb", "name": "A", "model_id": "model_a", "state": "baking_tiers" }
            ],
            "texture_work_busy": true,
            "texture_work_pending": 1
        }));
        // El modelo ya es usable, pero no se puede cambiar de tier.
        assert!(!assets.models_importing());
        assert_eq!(
            assets.tier_selector_lock(false),
            Some(TierSelectorLock::BakingTiers)
        );

        // El evento de GPU (`model_asset_loaded`) no adelanta el `ready`: el
        // horneado de los tiers superiores sigue en marcha.
        assets.apply_event(&json!({
            "event": "model_asset_loaded",
            "path": "model_a",
            "name": "A",
            "model_id": "model_a"
        }));
        assert_eq!(
            assets.tier_selector_lock(false),
            Some(TierSelectorLock::BakingTiers)
        );

        // Si otro modelo aún importa, ese motivo manda en el texto.
        assets.apply_event(&json!({
            "event": "models_list",
            "models": [
                { "path": "C:/models/a.glb", "name": "A", "model_id": "model_a", "state": "baking_tiers" },
                { "path": "C:/models/b.glb", "name": "B", "model_id": "model_b", "state": "importing" }
            ],
            "texture_work_busy": true
        }));
        assert_eq!(
            assets.tier_selector_lock(false),
            Some(TierSelectorLock::Importing)
        );

        // El flag global cerrado libera aunque el estado por modelo se quede
        // atrás: el snapshot es la única fuente de verdad del bloqueo.
        assets.apply_event(&json!({
            "event": "models_list",
            "models": [
                { "path": "C:/models/a.glb", "name": "A", "model_id": "model_a", "state": "baking_tiers" },
                { "path": "C:/models/b.glb", "name": "B", "model_id": "model_b", "state": "ready" }
            ],
            "texture_work_busy": false,
            "texture_work_pending": 0
        }));
        assert_eq!(assets.tier_selector_lock(false), None);
    }

    #[test]
    fn tier_selector_lock_covers_every_busy_and_apply_combination() {
        let mut assets = AssetLists::default();
        // Libre: sin trabajo global ni aplicación en vuelo.
        assert_eq!(assets.tier_selector_lock(false), None);
        // Aplicación en vuelo: bloquea aunque el snapshot aún no marque busy.
        assert_eq!(
            assets.tier_selector_lock(true),
            Some(TierSelectorLock::ApplyingTier)
        );

        // El flag global bloquea sin ningún modelo importando.
        assets.apply_event(&json!({
            "event": "models_list",
            "models": [
                { "path": "C:/models/a.glb", "name": "A", "model_id": "model_a", "state": "ready" }
            ],
            "texture_work_busy": true,
            "texture_work_pending": 3
        }));
        assert_eq!(assets.texture_work_pending, 3);
        assert_eq!(
            assets.tier_selector_lock(false),
            Some(TierSelectorLock::BakingTiers)
        );
        // Aplicación y trabajo global a la vez: manda el motivo explícito.
        assert_eq!(
            assets.tier_selector_lock(true),
            Some(TierSelectorLock::ApplyingTier)
        );

        // El snapshot con el flag a false libera las dos vías.
        assets.apply_event(&json!({
            "event": "models_list",
            "models": [
                { "path": "C:/models/a.glb", "name": "A", "model_id": "model_a", "state": "ready" }
            ],
            "texture_work_busy": false,
            "texture_work_pending": 0
        }));
        assert_eq!(assets.tier_selector_lock(false), None);
        assert_eq!(
            assets.tier_selector_lock(true),
            Some(TierSelectorLock::ApplyingTier)
        );
    }

    #[test]
    fn removes_model_listed_by_source_path_when_event_uses_model_id() {
        let mut assets = AssetLists::default();
        assets.apply_event(&json!({
            "event": "model_asset_importing",
            "model_id": "model_hero",
            "name": "Hero",
            "path": "C:/models/hero.glb",
            "category": "character"
        }));
        assert_eq!(assets.models.len(), 1);

        // El motor borra por clave canónica (`model_id`) mientras la fila está
        // listada con la ruta fuente del GLB: debe desaparecer igualmente.
        assets.apply_event(&json!({
            "event": "model_asset_removed",
            "path": "model_hero"
        }));
        assert!(assets.models.is_empty());
    }

    #[test]
    fn sorts_models_by_name() {
        let mut assets = AssetLists::default();
        for (id, name) in [
            ("model_zeta", "Zeta"),
            ("model_alfa", "Alfa"),
            ("model_media", "Media"),
        ] {
            assets.apply_event(&json!({
                "event": "model_asset_loaded",
                "path": id,
                "name": name,
                "model_id": id
            }));
        }
        let names: Vec<&str> = assets.models.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["Alfa", "Media", "Zeta"]);
    }

    #[test]
    fn hides_models_from_other_scenes() {
        let global = AssetEntry {
            id: None,
            name: "Global".into(),
            path: "model_g".into(),
            model_id: Some("model_g".into()),
            asset: None,
            category: None,
            state: None,
            scene_id: None,
        };
        let scene_two = AssetEntry {
            id: None,
            name: "SceneTwo".into(),
            path: "model_s2".into(),
            model_id: Some("model_s2".into()),
            asset: None,
            category: None,
            state: None,
            scene_id: Some(2),
        };

        assert!(global.is_visible_in_scene(1));
        assert!(global.is_visible_in_scene(2));
        assert!(!scene_two.is_visible_in_scene(1));
        assert!(scene_two.is_visible_in_scene(2));
    }

    #[test]
    fn resources_that_share_a_name_are_told_apart_by_id() {
        let mut assets = AssetLists::default();
        for id in ["fnt_1", "fnt_2"] {
            assets.apply_event(&json!({
                "event": "font_loaded",
                "id": id,
                "name": "Inter",
                "path": format!("library/{id}/Inter.ttf"),
            }));
        }
        assets.apply_event(&json!({
            "event": "font_removed",
            "id": "fnt_1",
            "path": "library/fnt_1/Inter.ttf"
        }));
        assert_eq!(assets.fonts.len(), 1);
        assert_eq!(assets.fonts[0].id.as_deref(), Some("fnt_2"));
    }

    #[test]
    fn renaming_a_sound_or_a_library_asset_keeps_the_same_resource() {
        let mut assets = AssetLists::default();
        for (event, id) in [("sound_loaded", "snd_1"), ("font_loaded", "fnt_1")] {
            for name in ["Before", "After"] {
                assets.apply_event(&json!({
                    "event": event, "id": id, "name": name, "path": format!("library/{id}/file"),
                }));
            }
        }
        for (list, id) in [(&assets.sounds, "snd_1"), (&assets.fonts, "fnt_1")] {
            assert_eq!(list.len(), 1);
            assert_eq!(list[0].resource_id(), id);
            assert_eq!(list[0].name, "After");
        }
    }

    #[test]
    fn reads_sprite_list_and_updates() {
        let mut assets = AssetLists::default();
        assets.apply_event(&json!({
            "event": "sprites_list",
            "sprites": [
                { "name": "Hero", "path": "C:/sprites/hero.png" },
                { "id": "spr_2", "name": "Enemy", "path": "C:/sprites/enemy.png" }
            ]
        }));
        assert_eq!(assets.sprites.len(), 2);

        assets.apply_event(&json!({
            "event": "sprite_loaded",
            "name": "Boss",
            "path": "C:/sprites/boss.png"
        }));
        assert_eq!(assets.sprites.len(), 3);

        assets.apply_event(&json!({
            "event": "sprite_removed",
            "id": "spr_2",
            "path": "C:/sprites/enemy.png"
        }));
        assert_eq!(assets.sprites.len(), 2);
        assert!(!assets.sprites.iter().any(|item| item.name == "Enemy"));
    }

    #[test]
    fn upserts_models_by_path() {
        let mut assets = AssetLists::default();
        assets.apply_event(&json!({
            "event": "model_asset_importing",
            "model_id": "model_hero",
            "name": "Hero",
            "path": "C:/models/hero.glb"
        }));
        assets.apply_event(&json!({
            "event": "model_asset_imported",
            "model_id": "model_hero",
            "name": "Hero",
            "path": "C:/models/hero.glb",
            "asset": "imported/models/model_hero.raiasset"
        }));
        assert_eq!(assets.models.len(), 1);
        assert_eq!(
            assets.models[0].asset.as_deref(),
            Some("imported/models/model_hero.raiasset")
        );
    }

    fn entry(path: &str, model_id: Option<&str>, asset: Option<&str>) -> AssetEntry {
        AssetEntry {
            id: None,
            name: "Hero".to_string(),
            path: path.to_string(),
            model_id: model_id.map(str::to_string),
            asset: asset.map(str::to_string),
            category: Some("character".to_string()),
            state: Some("ready".to_string()),
            scene_id: None,
        }
    }

    fn state_with_scene_entity() -> crate::editor::project_state::ProjectState {
        crate::editor::project_state::ProjectState::from_value(&json!({
            "scenes": [{
                "id": 1,
                "entities": [
                    { "id": 7, "name": "Hero", "category": "character", "model": "model_hero" },
                    { "id": 8, "name": "Tree", "category": "environment", "model": "C:\\models\\tree.glb" }
                ],
                "player": { "id": 9, "name": "Player", "category": "player", "model": "[Player]" }
            }],
            "entityMeta": {
                "7": { "kind": "character", "path": "C:/models/hero.glb", "visualModelPath": "C:/models/hero.glb" },
                "10": { "name": "MetaOnly", "entity3dCategory": "weapon", "path": "imported/models/model_sword.raiasset" }
            }
        }))
    }

    #[test]
    fn entity_using_asset_matches_by_model_id_path_and_raiasset() {
        let refs = collect_entity_asset_refs(&state_with_scene_entity(), None);
        let hero = entry(
            "C:/models/hero.glb",
            Some("model_hero"),
            Some("imported/models/model_hero.raiasset"),
        );
        // La misma entidad aparece en la escena y en el meta: una sola vez.
        assert_eq!(
            entities_using_asset(&refs, &hero),
            vec![("Hero".to_string(), "character".to_string())]
        );

        let tree = entry("C:/models/tree.glb", Some("model_tree"), None);
        assert_eq!(
            entities_using_asset(&refs, &tree),
            vec![("Tree".to_string(), "environment".to_string())]
        );

        let sword = entry(
            "C:/models/sword.glb",
            Some("model_sword"),
            Some("imported/models/model_sword.raiasset"),
        );
        assert_eq!(
            entities_using_asset(&refs, &sword),
            vec![("MetaOnly".to_string(), "weapon".to_string())]
        );
    }

    #[test]
    fn a_relative_library_path_matches_the_absolute_asset_path() {
        let sprite = entry("C:\\game\\library\\spr_1\\hero.png", None, None);
        assert!(asset_reference_matches("library/spr_1/hero.png", &sprite));
        assert!(!asset_reference_matches("library/spr_2/hero.png", &sprite));
    }

    #[test]
    fn a_file_name_does_not_identify_a_model() {
        let other = entry("C:/other/hero.glb", Some("model_other"), None);
        assert!(!asset_reference_matches("C:/models/hero.glb", &other));
        assert!(!asset_reference_matches("hero.glb", &other));
        assert!(asset_reference_matches("model_other", &other));
    }

    #[test]
    fn entity_using_asset_ignores_other_assets_markers_and_empty_refs() {
        let refs = collect_entity_asset_refs(&state_with_scene_entity(), None);
        let unused = entry("C:/models/unused.glb", Some("model_unused"), None);
        assert!(entities_using_asset(&refs, &unused).is_empty());
        // El marcador `[Player]` del jugador nunca bloquea un asset.
        assert!(!asset_reference_matches(
            "[Player]",
            &entry("[Player]", None, None)
        ));
        assert!(!asset_reference_matches("", &unused));
        assert!(!asset_reference_matches("   ", &unused));
    }

    #[test]
    fn entity_using_asset_lists_every_entity_sharing_the_asset() {
        let mut state = state_with_scene_entity();
        state.entity_meta.insert(
            "11".to_string(),
            json!({ "name": "Sidekick", "entity3dCategory": "character", "visualModelPath": "model_hero" }),
        );
        let refs = collect_entity_asset_refs(&state, None);
        let hero = entry("C:/models/hero.glb", Some("model_hero"), None);
        assert_eq!(
            entities_using_asset(&refs, &hero),
            vec![
                ("Hero".to_string(), "character".to_string()),
                ("Sidekick".to_string(), "character".to_string()),
            ]
        );
    }

    #[test]
    fn selected_entity_counts_as_using_its_model() {
        let selected = crate::editor::app::SelectedEntity {
            box_shape: None,
            npc_ai: None,
            is_npc: false,
            ground_blend: None,
            id: 42,
            name: "Placed".to_string(),
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            physics_enabled: true,
            physics_type: "static".to_string(),
            entity_category: Some("creature".to_string()),
            entity_kind: None,
            model_path: Some("C:/models/hero.glb".to_string()),
            blueprint_id: None,
            tooltip_id: None,
            interactable_enabled: false,
        };
        let refs = collect_entity_asset_refs(
            &crate::editor::project_state::ProjectState::default(),
            Some(&selected),
        );
        let hero = entry("C:/models/hero.glb", Some("model_hero"), None);
        assert_eq!(
            entities_using_asset(&refs, &hero),
            vec![("Placed".to_string(), "creature".to_string())]
        );
    }

    #[test]
    fn models_list_reports_model_pack_parts_and_parent_links() {
        let mut assets = AssetLists::default();
        assets.apply_event(&json!({
            "event": "models_list",
            "models": [
                {
                    "path": "C:/models/trees.glb",
                    "name": "Trees",
                    "model_id": "model_trees",
                    "is_pack": true,
                    "pack_parts": [
                        { "name": "Trunk A", "model_id": "model_part_a", "category": "environment" }
                    ]
                },
                {
                    "path": "C:/models/trees.glb#v1",
                    "name": "Trunk A",
                    "model_id": "model_part_a",
                    "pack_model_id": "model_trees",
                    "category": "environment"
                }
            ]
        }));
        assert!(assets.is_model_pack("model_trees"));
        assert_eq!(assets.pack_parts("model_trees").len(), 1);
        assert_eq!(assets.pack_parts("model_trees")[0].model_id, "model_part_a");
        assert_eq!(assets.pack_parent("model_part_a"), Some("model_trees"));
        assert!(assets.is_pack_part("model_part_a"));
        assert!(!assets.is_model_pack("model_part_a"));
    }

    #[test]
    fn request_commands_depend_on_project_type() {
        let two_d = AssetLists::request_commands(false);
        assert!(
            two_d
                .iter()
                .any(|cmd| cmd["cmd"] == json!("get_sprites_list"))
        );
        let three_d = AssetLists::request_commands(true);
        assert!(
            three_d
                .iter()
                .any(|cmd| cmd["cmd"] == json!("get_models_list"))
        );
        assert!(
            !three_d
                .iter()
                .any(|cmd| cmd["cmd"] == json!("get_sprites_list"))
        );
    }
}
