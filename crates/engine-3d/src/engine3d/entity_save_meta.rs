use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::engine3d::ecs::{
    EntityId, EntitySet, MeshComponent, NameComponent, NonSelectable, Transform,
};
use crate::engine3d::engine::State;

const ENTITY_MARKERS: &[&str] = &[
    "[ParkourCylinder]",
    "[ParkourWall]",
    "[EditorBox]",
    "[Box]",
    "[Merged]",
    "[Ground]",
    "[Player]",
    "[EditorCamera]",
    "[Sun]",
    "[Ball]",
    "[ReflectionProbe]",
    "[MatVal]",
    "[MatValLabel]",
    "[MatComparison]",
    "[ParticleDemoLabel]",
    "[InteractDemo]",
    "[InteractDemoLabel]",
    "[WeaponDemo]",
    "[Colisionador]",
    "[ExecutionArea]",
    "[DemoInvisibleWall]",
    "[DemoTriggerWall]",
];

/// Elementos DEMO/plantilla que elimina «Limpiar escena»: cajas de prueba
/// (muros/cubos demo), esfera de física demo, las pruebas de
/// materiales (esferas `[MatVal]`, escena `[MatComparison]` y letreros de
/// partículas), la fila demo de interacción con sus letreros y los muros demo
/// de esquina `[DemoInvisibleWall]` / `[DemoTriggerWall]` (construcción de las
/// herramientas de muro/trigger, marcador propio para que «Limpiar escena» los
/// borre sin tocar los `[Colisionador]` /
/// `[ExecutionArea]` del usuario).
/// No incluye primitivas creadas por comandos del editor/MCP (`[Box]`) ni sondas
/// de reflexión creadas por el usuario (`[ReflectionProbe]`): esas son contenido
/// de escena y deben persistir.
pub const DEMO_ENTITY_MARKERS: &[&str] = &[
    "[ParkourCylinder]",
    "[ParkourWall]",
    "[EditorBox]",
    "[Ball]",
    "[MatVal]",
    "[MatValLabel]",
    "[MatComparison]",
    "[ParticleDemoLabel]",
    "[InteractDemo]",
    "[InteractDemoLabel]",
    "[WeaponDemo]",
    "[DemoInvisibleWall]",
    "[DemoTriggerWall]",
];

/// `true` si la entidad es contenido DEMO de la escena (se puede limpiar).
pub fn is_demo_entity_path(path: &str) -> bool {
    entity_path_marker(path).is_some_and(|marker| DEMO_ENTITY_MARKERS.contains(&marker))
}

/// `.glb` / `.gltf` / `.fbx` en disco (no marcadores `[Player]`).
pub fn is_model_3d_asset_path(path: &str) -> bool {
    if entity_path_marker(path).is_some() {
        return false;
    }
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".glb") || lower.ends_with(".gltf") || lower.ends_with(".fbx")
}

/// Jugador / NPC animado: cápsula de movimiento (no collider Rapier de malla).
pub fn entity_category_uses_character_capsule(category: Option<&str>) -> bool {
    matches!(category, Some("player") | Some("character"))
}

/// Jugador con mesh importado (`model_id` en biblioteca o archivo `.fbx`/`.glb`).
pub fn is_play_character_visual_model_path(path: &str) -> bool {
    if is_model_3d_asset_path(path) {
        return true;
    }
    path.starts_with("model_")
}

/// Entorno y objetos estáticos: colisión por AABB de malla.
pub fn entity_category_uses_mesh_collision(category: Option<&str>) -> bool {
    matches!(
        category,
        Some("environment")
            | Some("object")
            | Some("weapon")
            | Some("projectile")
            | Some("animal")
            | Some("creature")
    )
}

/// Ruta simbólica de plantilla (`[Player]`, `[EditorBox]`, …), no un archivo en disco.
pub fn entity_path_marker(p: &str) -> Option<&'static str> {
    // Every marker ends with `]`; culling asks this of every entity on every frame.
    if !p.ends_with(']') {
        return None;
    }
    let marker = p.split(['/', '\\']).next_back().unwrap_or(p);
    ENTITY_MARKERS.iter().copied().find(|m| *m == marker)
}

/// Tras `replace_entity_model`: conserva `path` marcador y guarda el mesh real en `visual_model_path`.
pub fn set_visual_model_on_meta(meta: &mut EntitySaveMeta, visual_path: &str) {
    meta.visual_model_path = Some(visual_path.to_string());
    if entity_path_marker(&meta.path).is_none() {
        meta.path = visual_path.to_string();
    }
}

/// Metadatos de persistencia por entidad (ruta, tipo). El transform vive en ECS.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EntitySaveMeta {
    pub kind: String,
    pub path: String,
    pub visual_model_path: Option<String>,
    /// `environment` | `object` | etc. (solo entidades `model` con mesh 3D).
    pub entity_category: Option<String>,
    /// Procedural box/shape config for `[Box]` entities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_shape: Option<crate::engine3d::ipc::BoxShapeSnapshot>,
    /// Baked geometry of [Merged] entities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_mesh: Option<crate::engine3d::merge::SharedMergedMesh>,
}

impl EntitySaveMeta {
    /// Ruta de modelo utilizable (visual si existe; si no, `path` cuando no es
    /// un marcador interno como `[Player]`).
    pub fn model_path(&self) -> Option<String> {
        self.visual_model_path
            .as_ref()
            .filter(|path| !path.trim().is_empty())
            .cloned()
            .or_else(|| {
                (!self.path.trim().is_empty() && entity_path_marker(&self.path).is_none())
                    .then(|| self.path.clone())
            })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScriptSourceRecord {
    pub id: String,
    pub name: String,
    pub source: String,
}

/// Save metadata by entity. Reads go through `Deref`; the only ways to write
/// are the methods below, which record the entity for the render cache.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MetaMap {
    map: crate::engine3d::ecs::EntityMap<EntitySaveMeta>,
    #[serde(skip)]
    changed: EntitySet,
    /// Probe ids, sorted; rebuilt after any write.
    #[serde(skip)]
    probes: OnceLock<Vec<EntityId>>,
    /// Characters, animals and creatures; rebuilt after any write.
    #[serde(skip)]
    walkers: OnceLock<Vec<EntityId>>,
}

impl std::ops::Deref for MetaMap {
    type Target = crate::engine3d::ecs::EntityMap<EntitySaveMeta>;

    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

impl PartialEq for MetaMap {
    fn eq(&self, other: &Self) -> bool {
        self.map == other.map
    }
}

impl MetaMap {
    fn touch(&mut self, id: EntityId) {
        self.changed.insert(id);
        self.probes.take();
        self.walkers.take();
    }

    pub fn get_mut(&mut self, id: &EntityId) -> Option<&mut EntitySaveMeta> {
        self.touch(*id);
        self.map.get_mut(id)
    }

    pub fn insert(&mut self, id: EntityId, meta: EntitySaveMeta) -> Option<EntitySaveMeta> {
        self.touch(id);
        self.map.insert(id, meta)
    }

    pub fn remove(&mut self, id: &EntityId) -> Option<EntitySaveMeta> {
        self.touch(*id);
        self.map.remove(id)
    }

    pub fn clear(&mut self) {
        self.changed.extend(self.map.keys().copied());
        self.probes.take();
        self.walkers.take();
        self.map.clear();
    }

    /// Moves the ids written since the last call into `into`.
    pub(crate) fn take_changes(&mut self, into: &mut EntitySet) {
        if !self.changed.is_empty() {
            into.extend(std::mem::take(&mut self.changed));
        }
    }

    /// Entities whose category walks by default.
    pub(crate) fn walker_ids(&self) -> &[EntityId] {
        self.walkers.get_or_init(|| {
            self.map
                .iter()
                .filter(|(_, meta)| {
                    matches!(
                        meta.entity_category.as_deref(),
                        Some("character" | "animal" | "creature")
                    )
                })
                .map(|(id, _)| *id)
                .collect()
        })
    }

    /// Reflection probe entities in id order, without walking the registry
    /// while it does not change.
    pub(crate) fn probe_ids(&self) -> &[EntityId] {
        self.probes.get_or_init(|| {
            let mut ids: Vec<EntityId> = self
                .map
                .iter()
                .filter(|(_, meta)| crate::engine3d::probe_registry::is_probe_meta(meta))
                .map(|(id, _)| *id)
                .collect();
            ids.sort_unstable();
            ids
        })
    }
}

#[derive(Serialize, Deserialize)]
pub struct EntitySaveRegistry {
    pub meta: MetaMap,
    pub script_sources: HashMap<EntityId, Vec<ScriptSourceRecord>>,
}

impl EntitySaveRegistry {
    pub fn new() -> Self {
        Self {
            meta: MetaMap::default(),
            script_sources: HashMap::new(),
        }
    }

    pub fn register_meta(&mut self, id: EntityId, meta: EntitySaveMeta) {
        self.meta.insert(id, meta);
    }

    pub fn remove_entity(&mut self, id: EntityId) {
        self.meta.remove(&id);
        self.script_sources.remove(&id);
    }

    pub fn clear(&mut self) {
        self.meta.clear();
        self.script_sources.clear();
    }
}

impl State {
    /// Ruta del archivo 3D para caché / AABB de física (respeta `visual_model_path` en marcadores).
    pub fn entity_asset_path_for_bounds(&self, id: EntityId) -> Option<String> {
        self.entity_asset_path_ref(id).map(str::to_owned)
    }

    pub(crate) fn entity_asset_path_ref(&self, id: EntityId) -> Option<&str> {
        let m = self.save_registry.meta.get(&id)?;
        if let Some(visual) = m.visual_model_path.as_ref().filter(|p| !p.is_empty()) {
            return Some(visual);
        }
        entity_path_marker(&m.path)
            .is_none()
            .then_some(m.path.as_str())
    }

    pub fn register_or_update_visual_model_meta(
        &mut self,
        id: EntityId,
        visual_path: &str,
        is_play_character: bool,
    ) {
        if is_play_character {
            if let Some(m) = self.save_registry.meta.get_mut(&id) {
                set_visual_model_on_meta(m, visual_path);
            } else {
                self.save_registry.register_meta(
                    id,
                    EntitySaveMeta {
                        kind: "character".to_string(),
                        path: "[Player]".to_string(),
                        visual_model_path: Some(visual_path.to_string()),
                        entity_category: None,
                        box_shape: None,
                        merged_mesh: None,
                    },
                );
            }
            return;
        }

        if let Some(m) = self.save_registry.meta.get_mut(&id) {
            set_visual_model_on_meta(m, visual_path);
            return;
        }

        let kind = if self.character_entities.contains(&id) {
            "character"
        } else {
            "model"
        };
        let path = if self.scenario_entities.contains(&id) {
            "[EditorBox]".to_string()
        } else {
            visual_path.to_string()
        };
        self.save_registry.register_meta(
            id,
            EntitySaveMeta {
                kind: kind.to_string(),
                path,
                visual_model_path: Some(visual_path.to_string()),
                entity_category: None,
                box_shape: None,
                merged_mesh: None,
            },
        );
    }

    /// Metadatos de persistencia: registro explícito o inferencia desde listas del runtime.
    pub fn resolve_entity_save_meta(&self, id: EntityId) -> Option<EntitySaveMeta> {
        if self.background_entity == Some(id) {
            return None;
        }
        if self.quick_build_ghost_id == Some(id) {
            return None;
        }
        self.world.get::<Transform>(id)?;

        if let Some(m) = self.save_registry.meta.get(&id) {
            return Some(m.clone());
        }

        if self.world.get::<NonSelectable>(id).is_some() {
            return None;
        }

        if Some(id) == self.play_character_entity {
            let visual = self
                .save_registry
                .meta
                .get(&id)
                .and_then(|m| m.visual_model_path.clone());
            return Some(EntitySaveMeta {
                kind: "character".to_string(),
                path: "[Player]".to_string(),
                visual_model_path: visual,
                entity_category: None,
                box_shape: None,
                merged_mesh: None,
            });
        }

        if Some(id) == self.sun_entity {
            return Some(EntitySaveMeta {
                kind: "directional_light".to_string(),
                path: "[Sun]".to_string(),
                visual_model_path: None,
                entity_category: None,
                box_shape: None,
                merged_mesh: None,
            });
        }

        if self.collider_entities.contains(&id) {
            return Some(EntitySaveMeta {
                kind: "collider".to_string(),
                path: "[Colisionador]".to_string(),
                visual_model_path: None,
                entity_category: None,
                box_shape: None,
                merged_mesh: None,
            });
        }

        if self.execution_area_entities.contains(&id) {
            return Some(EntitySaveMeta {
                kind: "execution_area".to_string(),
                path: "[ExecutionArea]".to_string(),
                visual_model_path: None,
                entity_category: None,
                box_shape: None,
                merged_mesh: None,
            });
        }

        if self.scenario_entities.contains(&id) {
            return Some(EntitySaveMeta {
                kind: "model".to_string(),
                path: "[EditorBox]".to_string(),
                visual_model_path: None,
                entity_category: None,
                box_shape: None,
                merged_mesh: None,
            });
        }

        if self.world.get::<MeshComponent>(id).is_some() {
            return Some(EntitySaveMeta {
                kind: "model".to_string(),
                path: "[EditorBox]".to_string(),
                visual_model_path: None,
                entity_category: None,
                box_shape: None,
                merged_mesh: None,
            });
        }

        None
    }

    pub fn entity_display_name(&self, id: EntityId) -> Option<String> {
        self.world.get::<NameComponent>(id).map(|c| c.name.clone())
    }
}

impl Default for EntitySaveRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod demo_marker_tests {
    use super::*;

    #[test]
    fn every_marker_is_found_past_the_bracket_shortcut() {
        for marker in ENTITY_MARKERS {
            assert_eq!(entity_path_marker(marker), Some(*marker));
            assert_eq!(
                entity_path_marker(&format!("C:\\project\\{marker}")),
                Some(*marker)
            );
        }
        assert_eq!(entity_path_marker("C:/models/tree.glb"), None);
    }

    #[test]
    fn demo_markers_cover_scene_test_content() {
        for marker in [
            "[EditorBox]",
            "[Ball]",
            "[MatVal]",
            "[MatValLabel]",
            "[MatComparison]",
            "[ParticleDemoLabel]",
            "[InteractDemo]",
            "[InteractDemoLabel]",
            "[WeaponDemo]",
            "[DemoInvisibleWall]",
            "[DemoTriggerWall]",
        ] {
            assert!(is_demo_entity_path(marker), "falta {marker}");
        }

        // Infraestructura y contenido del usuario no son DEMO: un muro dibujado
        // con las herramientas (`[Colisionador]` / `[ExecutionArea]`) nunca se
        // borra con «Limpiar escena» ni se excluye del guardado.
        // `[Box]` y `[ReflectionProbe]` pueden venir de comandos editor/MCP: son
        // contenido de escena y deben persistir/restaurar.
        assert!(!is_demo_entity_path("[Ground]"));
        assert!(!is_demo_entity_path("[Player]"));
        assert!(!is_demo_entity_path("[Sun]"));
        assert!(!is_demo_entity_path("[Colisionador]"));
        assert!(!is_demo_entity_path("[ExecutionArea]"));
        assert!(!is_demo_entity_path("[Box]"));
        assert!(!is_demo_entity_path("[ReflectionProbe]"));
        assert!(!is_demo_entity_path("model_hero"));
    }

    #[test]
    fn save_registry_roundtrips_with_meta_and_script_sources() {
        let mut registry = EntitySaveRegistry::new();
        registry.register_meta(
            7,
            EntitySaveMeta {
                kind: "character".to_string(),
                path: "[Player]".to_string(),
                visual_model_path: Some("imported/models/model_hero.raiasset".to_string()),
                entity_category: Some("character".to_string()),
                box_shape: None,
                merged_mesh: None,
            },
        );
        registry.script_sources.insert(
            7,
            vec![ScriptSourceRecord {
                id: "scr_move".to_string(),
                name: "move.rhai".to_string(),
                source: "fn tick() { move_forward(); }".to_string(),
            }],
        );

        let bytes = rai_engine_core::save_format::encode(&registry).expect("encode registry");
        let decoded: EntitySaveRegistry =
            rai_engine_core::save_format::decode(&bytes).expect("decode registry");
        assert_eq!(decoded.meta, registry.meta);
        assert_eq!(decoded.script_sources, registry.script_sources);
    }
}
