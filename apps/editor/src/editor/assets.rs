//! Listas de recursos del proyecto (modelos, sprites, sonidos, fuentes, etc.).
//!
//! El motor es la fuente de verdad: al arrancar/cargar proyecto se piden las
//! listas y se mantienen al día con los eventos `*_loaded` / `*_removed`.

use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetEntry {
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
            "sprite_removed" => remove_path(&mut self.sprites, event),
            "sound_removed" => remove_path(&mut self.sounds, event),
            "font_removed" => remove_path(&mut self.fonts, event),
            "hud_image_removed" => remove_path(&mut self.hud_images, event),
            "background_asset_removed" => remove_path(&mut self.backgrounds, event),
            "model_asset_removed" => remove_model_entry(&mut self.models, event),
            _ => {}
        }
        if name == "models_list" || name.starts_with("model_") {
            self.sort_models();
        }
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
            Self::Model => &["glb", "gltf", "fbx"],
            Self::Sprite | Self::HudImage | Self::Background => &["png", "jpg", "jpeg", "webp"],
            Self::Sound => &["wav", "ogg", "mp3", "flac", "aac", "m4a"],
            Self::Font => &["ttf", "otf"],
        }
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

fn remove_path(list: &mut Vec<AssetEntry>, event: &Value) {
    let Some(path) = event.get("path").and_then(Value::as_str) else {
        return;
    };
    list.retain(|item| item.path != path);
}

/// Elimina un modelo por `path` o por `model_id`. El motor emite
/// `model_asset_removed` con la clave canónica (`model_id`) mientras la fila
/// puede estar listada con la ruta fuente del GLB/FBX: emparejar solo por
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
            name: "Global".into(),
            path: "model_g".into(),
            model_id: Some("model_g".into()),
            asset: None,
            category: None,
            state: None,
            scene_id: None,
        };
        let scene_two = AssetEntry {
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
    fn reads_sprite_list_and_updates() {
        let mut assets = AssetLists::default();
        assets.apply_event(&json!({
            "event": "sprites_list",
            "sprites": [
                { "name": "Hero", "path": "C:/sprites/hero.png" },
                { "name": "Enemy", "path": "C:/sprites/enemy.png" }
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
