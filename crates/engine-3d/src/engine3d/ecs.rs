// ---------------------------------------------------------------------------
// ECS â€” Entities, Components, Systems
//
// Arquitectura:
//   - Entity: solo un ID (u32)
//   - Component: cualquier tipo que implemente Component
//   - ComponentStorage<T>: Vec denso + mapa entidadâ†’Ã­ndice
//   - World: contiene todos los ComponentStorage registrados
// ---------------------------------------------------------------------------

use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::any::{Any, TypeId};
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

// â”€â”€ Tipos base â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
pub type EntityId = u32;

/// Fast hasher for random `EntityId` keys: the hot ECS lookups run per entity
/// every frame, where SipHash dominates the cost. Mixes with the Fx constant
/// so both low buckets and hashbrown's high control bytes are well distributed.
#[derive(Default, Clone, Copy)]
pub struct EntityHasher(u64);

impl EntityHasher {
    #[inline]
    fn mix(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Hasher for EntityHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.mix(u64::from(byte));
        }
    }

    #[inline]
    fn write_u8(&mut self, value: u8) {
        self.mix(u64::from(value));
    }

    #[inline]
    fn write_u32(&mut self, value: u32) {
        self.mix(u64::from(value));
    }

    #[inline]
    fn write_u64(&mut self, value: u64) {
        self.mix(value);
    }

    #[inline]
    fn write_u128(&mut self, value: u128) {
        self.mix(value as u64);
        self.mix((value >> 64) as u64);
    }

    #[inline]
    fn write_usize(&mut self, value: usize) {
        self.mix(value as u64);
    }
}

pub(crate) type EntityBuildHasher = BuildHasherDefault<EntityHasher>;
pub(crate) type EntityMap<V> = HashMap<EntityId, V, EntityBuildHasher>;
pub(crate) type EntitySet = HashSet<EntityId, EntityBuildHasher>;
pub(crate) type FastHashMap<K, V> = HashMap<K, V, EntityBuildHasher>;

/// Genera un EntityId aleatorio via CSPRNG (no secuencial, no predecible).
/// Reintenta si colisiona con un ID ya existente (probabilidad astronÃ³micamente baja).
fn new_entity_id(alive: &HashSet<EntityId>) -> EntityId {
    let mut buf = [0u8; 4];
    loop {
        getrandom::fill(&mut buf).expect("getrandom no disponible");
        let id = u32::from_ne_bytes(buf);
        if id != 0 && !alive.contains(&id) {
            return id;
        }
    }
}

// â”€â”€ Componentes estÃ¡ndar â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

/// PosiciÃ³n, rotaciÃ³n y escala de una entidad en el mundo.
#[derive(Debug, Clone)]
pub struct Transform {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }
}

impl Transform {
    pub fn to_matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.position)
    }
}

/// Referencia a la malla y capa de material que renderiza esta entidad 3D.
#[derive(Debug, Clone)]
pub struct MeshComponent {
    /// Ãndice en `State.meshes` (vÃ©rtices + Ã­ndices GPU).
    pub mesh_idx: usize,
    /// Ãndice en `State.tex_layers` â†’ capa del `TextureArray` compartido.
    pub tex_idx: usize,
}

/// Pieza de un modelo estÃ¡tico multiparte (glTF/GLB con varias primitivas o
/// materiales).
#[derive(Debug, Clone, Copy)]
pub struct StaticModelPart {
    /// Ãndice en `State.meshes` (vÃ©rtices + Ã­ndices GPU).
    pub mesh_idx: usize,
    /// Ãndice en `State.tex_layers` â†’ capa del `TextureArray` compartido.
    pub tex_idx: usize,
    /// Ãndice en `State.tex_layers` para metallic-roughness (glTF: G=roughness, B=metallic).
    pub mr_tex_idx: usize,
    /// Ãndice en `State.tex_layers` para oclusiÃ³n (R).
    pub ao_tex_idx: usize,
    /// Ãndice en `State.tex_layers` para emissive.
    pub emissive_tex_idx: usize,
    /// Índice en `State.tex_layers` para normal map.
    pub normal_tex_idx: usize,
    /// glTF `alphaMode`/`alphaCutoff` de la pieza; viajan en `alpha_params`.
    pub alpha_mode: u8,
    pub alpha_cutoff: f32,
    /// Roughness del material (`< 0` = usar el valor por defecto del shader).
    pub roughness: f32,
    pub metallic: f32,
    pub ior: f32,
    pub base_color_factor: [f32; 4],
    pub emissive_factor: [f32; 3],
    /// glTF `normalTexture.scale` (1.0 por defecto); viaja al shader en
    /// `emissive_factor.w` de `InstanceData`.
    pub normal_scale: f32,
}

/// Piezas adicionales de un modelo estÃ¡tico. La pieza 0 se dibuja con
/// `MeshComponent` (compatibilidad/picking); este componente lista el resto para
/// que un GLB con varias primitivas se vea completo como una sola entidad.
#[derive(Debug, Clone, Default)]
pub struct StaticModelParts {
    pub parts: Vec<StaticModelPart>,
}

/// Marca una entidad como no seleccionable por el usuario (escenario/fondo).
/// Las funciones de picking ignoran entidades con este componente.
#[derive(Debug, Clone, Default)]
pub struct NonSelectable;

/// Not drawn nor interactable; set by `engine.set_visible` while playing.
#[derive(Debug, Clone, Copy, Default)]
pub struct Hidden;

/// AABB local de una malla que no pasa por la cachÃ© de modelos (chunks de terreno).
/// El culling y el picking usan esta caja; sin ella el motor asume un cubo de 1 m
/// en el origen del transform y descarta la malla entera.
#[derive(Debug, Clone, Copy)]
pub struct MeshLocalAabb {
    pub min: Vec3,
    pub max: Vec3,
}

/// CÃ¡mara orbital del editor 3D (entidad separada del jugador FP).
#[derive(Debug, Clone)]
pub struct EditorCamera {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
}

impl Default for EditorCamera {
    fn default() -> Self {
        Self {
            yaw: -std::f32::consts::FRAC_PI_4,
            pitch: 0.3,
            distance: 3.0,
        }
    }
}

/// Orden de dibujado para decals/UI en mundo (el depth buffer ordena opacos 3D).
#[derive(Debug, Clone, Copy, Default)]
pub struct RenderLayer {
    /// Reservado para ordenar capas de decals/UI en el futuro.
    #[allow(dead_code)]
    pub value: i32, // default 0; mayor = despuÃ©s
}

/// Nombre visible en el SceneTree.
#[derive(Debug, Clone)]
pub struct NameComponent {
    pub name: String,
}

/// Height in metres, at scale 1, of the lower part of a model that takes the
/// terrain material under it (see `config_3d/worldgen/ground_blend.rs`).
#[derive(Debug, Clone, Copy)]
pub struct GroundBlend {
    pub height: f32,
}

/// Roughness / metallic / IOR por entidad (G-buffer â†’ SSR / RT).
#[derive(Debug, Clone, Copy)]
pub struct SurfacePbr {
    pub roughness: f32,
    pub metallic: f32,
    /// 0 = no dielÃ©ctrico; >1 = Ã­ndice de refracciÃ³n (vidrio ~1.5).
    pub ior: f32,
    /// 1 = opaco; <1 â†’ semitransparente (`flag_pad.y` + fade en forward; SSR intacto).
    pub opacity: f32,
}

/// CÃ³mo se dispara la interacciÃ³n: una pulsaciÃ³n o mantener la tecla/click.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum InteractionTrigger {
    #[default]
    Press,
    Hold,
}

/// QuÃ© se ejecuta al interactuar. `Script` y `Node` comparten el hook `on_interact`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum InteractionAction {
    #[default]
    Script,
    Animation,
    Node,
}

/// ConfiguraciÃ³n de interacciÃ³n: prompt anclado a la entidad cuando se mira en play.
///
/// Se persiste en el manifiesto (`interactable`) y se edita en la pestaÃ±a "InteracciÃ³n".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Interactable {
    #[serde(default = "default_interact_enabled")]
    pub enabled: bool,
    /// Tooltip con nombre del proyecto al que estÃ¡ asociada esta entidad.
    #[serde(default)]
    pub tooltip_id: Option<String>,
    #[serde(default = "default_interact_key")]
    pub key: String,
    /// Si se consume tras la primera interacciÃ³n (no repetible).
    #[serde(default)]
    pub once: bool,
    /// Distancia mÃ¡xima a la que se puede interactuar.
    #[serde(default = "default_interact_max_distance")]
    pub max_distance: f32,
    /// Distancia a la que aparece el tooltip (desde el jugador).
    #[serde(default = "default_interact_tooltip_distance")]
    pub tooltip_distance: f32,
    #[serde(default)]
    pub trigger: InteractionTrigger,
    #[serde(default)]
    pub action: InteractionAction,
    /// Nombre del script/nodo/animaciÃ³n a ejecutar.
    #[serde(default)]
    pub action_name: String,
    /// Fuente Rhai del script/nodo asignado al tooltip.
    #[serde(default)]
    pub action_source: String,
    /// Resaltar la entidad con aura al estar a distancia de interacciÃ³n.
    #[serde(default)]
    pub highlight: bool,
    /// Color RGB del aura.
    #[serde(default)]
    pub highlight_color: [u8; 3],
}

fn default_interact_enabled() -> bool {
    true
}

fn default_interact_key() -> String {
    "E".to_string()
}

fn default_interact_max_distance() -> f32 {
    3.5
}

fn default_interact_tooltip_distance() -> f32 {
    5.0
}

impl Default for Interactable {
    fn default() -> Self {
        Self {
            enabled: default_interact_enabled(),
            tooltip_id: None,
            key: default_interact_key(),
            once: false,
            max_distance: default_interact_max_distance(),
            tooltip_distance: default_interact_tooltip_distance(),
            trigger: InteractionTrigger::default(),
            action: InteractionAction::default(),
            action_name: String::new(),
            action_source: String::new(),
            highlight: false,
            highlight_color: [31, 153, 224],
        }
    }
}

// â”€â”€ Almacenamiento de componentes â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

/// Almacenamiento denso para un tipo de componente.
/// Los accesos son O(1) a travÃ©s del mapa entityâ†’Ã­ndice.
pub struct ComponentStorage<T> {
    data: Vec<T>,
    entity_map: EntityMap<usize>, // entity â†’ Ã­ndice en data
    index_map: Vec<EntityId>,     // Ã­ndice â†’ entity (para iterar)
}

impl<T> Default for ComponentStorage<T> {
    fn default() -> Self {
        Self {
            data: Vec::new(),
            entity_map: EntityMap::default(),
            index_map: Vec::new(),
        }
    }
}

impl<T> ComponentStorage<T> {
    pub fn insert(&mut self, entity: EntityId, component: T) {
        if let Some(&idx) = self.entity_map.get(&entity) {
            self.data[idx] = component;
        } else {
            let idx = self.data.len();
            self.data.push(component);
            self.entity_map.insert(entity, idx);
            self.index_map.push(entity);
        }
    }

    pub fn get(&self, entity: EntityId) -> Option<&T> {
        self.entity_map.get(&entity).map(|&i| &self.data[i])
    }

    pub fn get_mut(&mut self, entity: EntityId) -> Option<&mut T> {
        self.entity_map.get(&entity).map(|&i| &mut self.data[i])
    }

    pub fn remove(&mut self, entity: EntityId) {
        self.take(entity);
    }

    fn take(&mut self, entity: EntityId) -> Option<T> {
        if let Some(&idx) = self.entity_map.get(&entity) {
            let last = self.data.len() - 1;
            // Swap-remove para mantener densidad
            self.data.swap(idx, last);
            let component = self.data.pop();
            let moved_entity = self.index_map[last];
            self.index_map.swap(idx, last);
            self.index_map.pop();
            self.entity_map.remove(&entity);
            if idx != last {
                self.entity_map.insert(moved_entity, idx);
            }
            return component;
        }
        None
    }

    /// Itera sobre todos los (EntityId, &T)
    #[allow(dead_code)]
    pub fn iter(&self) -> impl Iterator<Item = (EntityId, &T)> {
        self.index_map.iter().copied().zip(self.data.iter())
    }

    #[allow(dead_code)]
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (EntityId, &mut T)> {
        self.index_map.iter().copied().zip(self.data.iter_mut())
    }
}

// â”€â”€ Trait object para borrar tipo â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

trait AnyStorage: Any + Send {
    fn remove_entity(&mut self, entity: EntityId);
    fn take_entity(&mut self, entity: EntityId) -> Option<Box<dyn Any + Send>>;
    fn put_entity(&mut self, entity: EntityId, component: Box<dyn Any + Send>);
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl<T: 'static + Send> AnyStorage for ComponentStorage<T> {
    fn remove_entity(&mut self, entity: EntityId) {
        self.remove(entity);
    }
    fn take_entity(&mut self, entity: EntityId) -> Option<Box<dyn Any + Send>> {
        self.take(entity)
            .map(|component| Box::new(component) as Box<dyn Any + Send>)
    }
    fn put_entity(&mut self, entity: EntityId, component: Box<dyn Any + Send>) {
        if let Ok(component) = component.downcast::<T>() {
            self.insert(entity, *component);
        }
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

// â”€â”€ World â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

/// An entity held outside the world by [`World::suspend`].
pub struct SuspendedEntity {
    pub id: EntityId,
    components: Vec<(TypeId, Box<dyn Any + Send>)>,
}

/// Mundo ECS: contiene todas las entidades y sus componentes.
pub struct World {
    alive: Vec<EntityId>,
    alive_ids: HashSet<EntityId>,
    /// Ids of saved entities: never handed out at random.
    reserved_ids: HashSet<EntityId>,
    next_id: Option<EntityId>,
    storages: FastHashMap<TypeId, Box<dyn AnyStorage>>,
    /// Entities whose components may have changed since the last
    /// [`World::take_changes`]. Every mutable access goes through `World`, so
    /// whatever caches per-entity data cannot miss one.
    changed: EntitySet,
    /// The same ids for the script lookups, which read at their own pace.
    /// None until their first read, which has to take everything.
    script_changes: Option<EntitySet>,
    /// Ids whose removal somebody is waiting for.
    watched: EntitySet,
    /// One of them lost its transform since the last read.
    watched_removed: bool,
}

impl Default for World {
    fn default() -> Self {
        let mut w = Self {
            alive: Vec::new(),
            alive_ids: HashSet::new(),
            reserved_ids: HashSet::new(),
            next_id: None,
            storages: FastHashMap::default(),
            changed: EntitySet::default(),
            script_changes: None,
            watched: EntitySet::default(),
            watched_removed: false,
        };
        // Registrar almacenamientos estÃ¡ndar
        w.register::<Transform>();
        w.register::<MeshComponent>();
        w.register::<NameComponent>();
        w.register::<NonSelectable>();
        w.register::<EditorCamera>();
        w.register::<RenderLayer>();
        w.register::<SurfacePbr>();
        w.register::<Interactable>();
        w.register::<Hidden>();
        w.register::<GroundBlend>();
        w
    }
}

impl World {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registra un tipo de componente. Llamar antes de usar insert/get.
    pub fn register<T: 'static + Send>(&mut self) {
        self.storages
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(ComponentStorage::<T>::default()));
    }

    // â”€â”€ Entidades â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

    /// A removed entity's id is never recycled: what is recorded about it (undo,
    /// demo content left out of the project) must not apply to a new one.
    fn alloc_entity_id(&mut self) -> EntityId {
        if let Some(id) = self.next_id.take()
            && id != 0
            && !self.alive_ids.contains(&id)
        {
            return id;
        }
        loop {
            let id = new_entity_id(&self.alive_ids);
            if !self.reserved_ids.contains(&id) {
                return id;
            }
        }
    }

    /// Keeps saved ids free for the entities that own them.
    pub fn reserve_ids(&mut self, ids: impl IntoIterator<Item = EntityId>) {
        self.reserved_ids.extend(ids);
    }

    /// Id the next [`World::spawn`] takes if free, to rebuild a saved entity.
    pub fn set_next_id(&mut self, id: Option<EntityId>) {
        self.next_id = id;
    }

    /// Crea una nueva entidad con Transform por defecto y nombre opcional.
    pub fn spawn(&mut self, name: Option<&str>) -> EntityId {
        let id = self.alloc_entity_id();
        self.spawn_with_id(id, name);
        id
    }

    /// Reinserta una entidad con un id ya usado (p. ej. redo de RemoveEntity).
    pub fn spawn_with_id(&mut self, id: EntityId, name: Option<&str>) -> bool {
        if id == 0 || self.alive_ids.contains(&id) {
            return false;
        }
        self.alive.push(id);
        self.alive_ids.insert(id);
        self.insert(id, Transform::default());
        if let Some(n) = name {
            self.insert(id, NameComponent { name: n.to_owned() });
        }
        true
    }

    /// Destruye una entidad y elimina todos sus componentes.
    pub fn despawn(&mut self, entity: EntityId) {
        if self.alive_ids.remove(&entity) {
            self.alive.retain(|&e| e != entity);
        }
        self.note_removal(entity);
        for storage in self.storages.values_mut() {
            storage.remove_entity(entity);
        }
        self.mark_changed(entity);
    }

    /// Reports the removal of `entity` in [`World::take_watched_removal`], so
    /// whatever refers to it does not have to look for it every frame.
    pub(crate) fn watch_removal(&mut self, entity: EntityId) {
        self.watched.insert(entity);
    }

    /// Whether a watched entity was removed since the last call.
    pub(crate) fn take_watched_removal(&mut self) -> bool {
        std::mem::take(&mut self.watched_removed)
    }

    fn note_removal(&mut self, entity: EntityId) {
        self.watched_removed |= self.watched.contains(&entity);
    }

    /// Records a change of data derived from the entity but kept outside its
    /// components.
    pub(crate) fn mark_changed(&mut self, entity: EntityId) {
        self.changed.insert(entity);
        if let Some(changes) = &mut self.script_changes {
            changes.insert(entity);
        }
    }

    /// Ids changed since the last call, or `None` when the reader has nothing
    /// yet and must take every entity.
    pub(crate) fn take_script_changes(&mut self) -> Option<EntitySet> {
        self.script_changes.replace(EntitySet::default())
    }

    /// The script lookups were emptied: the next read takes every entity.
    pub(crate) fn restart_script_changes(&mut self) {
        self.script_changes = None;
    }

    /// Moves the ids changed since the last call into `into`.
    pub(crate) fn take_changes(&mut self, into: &mut EntitySet) {
        // Taking the set also drops the capacity left by a bulk load, so later
        // calls do not walk its empty buckets.
        if !self.changed.is_empty() {
            into.extend(std::mem::take(&mut self.changed));
        }
    }

    pub fn entities(&self) -> &[EntityId] {
        &self.alive
    }

    /// Takes the entity and its components out of the world, keeping the id
    /// reserved so [`World::resume`] can put it back unchanged.
    pub fn suspend(&mut self, entity: EntityId) -> Option<SuspendedEntity> {
        if !self.alive_ids.remove(&entity) {
            return None;
        }
        self.alive.retain(|&e| e != entity);
        self.note_removal(entity);
        self.mark_changed(entity);
        let components = self
            .storages
            .iter_mut()
            .filter_map(|(&kind, storage)| Some((kind, storage.take_entity(entity)?)))
            .collect();
        Some(SuspendedEntity {
            id: entity,
            components,
        })
    }

    pub fn resume(&mut self, suspended: SuspendedEntity) {
        let SuspendedEntity { id, components } = suspended;
        if !self.alive_ids.insert(id) {
            return;
        }
        self.alive.push(id);
        self.mark_changed(id);
        for (kind, component) in components {
            if let Some(storage) = self.storages.get_mut(&kind) {
                storage.put_entity(id, component);
            }
        }
    }

    pub fn clear(&mut self) {
        let ids: Vec<_> = self.alive.clone();
        for id in ids {
            self.despawn(id);
        }
        self.alive.clear();
        self.alive_ids.clear();
        self.reserved_ids.clear();
        self.next_id = None;
    }

    // â”€â”€ Componentes â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

    pub fn remove<T: 'static + Send>(&mut self, entity: EntityId) {
        if TypeId::of::<T>() == TypeId::of::<Transform>() {
            self.note_removal(entity);
        }
        self.mark_changed(entity);
        if let Some(storage) = self.storages.get_mut(&TypeId::of::<T>()) {
            storage.remove_entity(entity);
        }
    }

    pub fn insert<T: 'static + Send>(&mut self, entity: EntityId, component: T) {
        self.register::<T>();
        self.mark_changed(entity);
        let storage = self
            .storages
            .get_mut(&TypeId::of::<T>())
            .unwrap()
            .as_any_mut()
            .downcast_mut::<ComponentStorage<T>>()
            .unwrap();
        storage.insert(entity, component);
    }

    pub fn get<T: 'static + Send>(&self, entity: EntityId) -> Option<&T> {
        self.storage::<T>()?.get(entity)
    }

    /// Typed component storage for a loop that looks up many entities: resolve
    /// it once instead of hashing the `TypeId` on every `get`.
    pub(crate) fn storage<T: 'static + Send>(&self) -> Option<&ComponentStorage<T>> {
        self.storages
            .get(&TypeId::of::<T>())?
            .as_any()
            .downcast_ref::<ComponentStorage<T>>()
    }

    pub fn get_mut<T: 'static + Send>(&mut self, entity: EntityId) -> Option<&mut T> {
        self.mark_changed(entity);
        self.storages
            .get_mut(&TypeId::of::<T>())?
            .as_any_mut()
            .downcast_mut::<ComponentStorage<T>>()?
            .get_mut(entity)
    }

    #[allow(dead_code)]
    pub fn remove_component<T: 'static + Send>(&mut self, entity: EntityId) {
        if TypeId::of::<T>() == TypeId::of::<Transform>() {
            self.note_removal(entity);
        }
        self.mark_changed(entity);
        if let Some(s) = self.storages.get_mut(&TypeId::of::<T>()) {
            s.remove_entity(entity);
        }
    }

    /// Itera sobre todos los (EntityId, &T) de un tipo de componente.
    #[allow(dead_code)]
    pub fn query<T: 'static + Send>(&self) -> impl Iterator<Item = (EntityId, &T)> {
        self.storages
            .get(&TypeId::of::<T>())
            .and_then(|s| s.as_any().downcast_ref::<ComponentStorage<T>>())
            .map(|cs| cs.iter().collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
    }

    /// Nombre de una entidad (None si no tiene NameComponent).
    pub fn name(&self, entity: EntityId) -> Option<&str> {
        self.get::<NameComponent>(entity).map(|n| n.name.as_str())
    }

    // â”€â”€ Queries multi-componente â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

    /// Itera sobre entidades que tienen **ambos** componentes A y B.
    /// Recorre el storage de A y hace lookup O(1) de B por cada entidad.
    /// MÃ¡s eficiente que filtrar `entities()` cuando A es el componente menos frecuente.
    pub fn query2<A: 'static + Send, B: 'static + Send>(
        &self,
    ) -> impl Iterator<Item = (EntityId, &A, &B)> + '_ {
        let storage_a = self
            .storages
            .get(&TypeId::of::<A>())
            .and_then(|s| s.as_any().downcast_ref::<ComponentStorage<A>>());
        let storage_b = self
            .storages
            .get(&TypeId::of::<B>())
            .and_then(|s| s.as_any().downcast_ref::<ComponentStorage<B>>());
        storage_a.into_iter().flat_map(move |storage_a| {
            storage_a
                .index_map
                .iter()
                .copied()
                .zip(storage_a.data.iter())
                .filter_map(move |(id, a)| storage_b.and_then(|sb| sb.get(id)).map(|b| (id, a, b)))
        })
    }

    /// Itera sobre entidades que tienen los tres componentes A, B y C.
    /// Recorre el storage de A y hace lookup O(1) de B y C por cada entidad.
    #[allow(dead_code)]
    pub fn query3<A: 'static + Send, B: 'static + Send, C: 'static + Send>(
        &self,
    ) -> impl Iterator<Item = (EntityId, &A, &B, &C)> + '_ {
        let storage_a = self
            .storages
            .get(&TypeId::of::<A>())
            .and_then(|s| s.as_any().downcast_ref::<ComponentStorage<A>>());
        let storage_b = self
            .storages
            .get(&TypeId::of::<B>())
            .and_then(|s| s.as_any().downcast_ref::<ComponentStorage<B>>());
        let storage_c = self
            .storages
            .get(&TypeId::of::<C>())
            .and_then(|s| s.as_any().downcast_ref::<ComponentStorage<C>>());
        storage_a.into_iter().flat_map(move |storage_a| {
            storage_a
                .index_map
                .iter()
                .copied()
                .zip(storage_a.data.iter())
                .filter_map(move |(id, a)| {
                    let b = storage_b.and_then(|sb| sb.get(id))?;
                    let c = storage_c.and_then(|sc| sc.get(id))?;
                    Some((id, a, b, c))
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removed_ids_are_not_recycled() {
        let mut world = World::new();
        let removed = world.spawn(None);
        world.despawn(removed);
        assert_ne!(world.spawn(None), removed);
        assert!(world.spawn_with_id(removed, None), "undo takes it back");
    }

    #[test]
    fn saved_ids_survive_a_reload() {
        let mut world = World::new();
        let stale = world.spawn(None);
        world.despawn(stale);
        world.reserve_ids([stale, 42]);
        assert_ne!(world.spawn(None), stale, "kept for its owner");
        world.set_next_id(Some(42));
        assert_eq!(world.spawn(Some("Box")), 42);
        assert_ne!(world.spawn(None), 42);
    }

    #[test]
    fn script_changes_start_with_everything_and_then_accumulate() {
        let mut world = World::new();
        let id = world.spawn(Some("Tree"));
        assert!(world.take_script_changes().is_none());
        assert!(world.take_script_changes().unwrap().is_empty());
        world.despawn(id);
        world.take_changes(&mut EntitySet::default());
        assert!(world.take_script_changes().unwrap().contains(&id));
        world.restart_script_changes();
        assert!(world.take_script_changes().is_none());
    }

    #[test]
    fn only_the_removal_of_a_watched_entity_is_reported() {
        let mut world = World::new();
        let watched = world.spawn(Some("Tree"));
        let other = world.spawn(Some("Rock"));
        world.watch_removal(watched);
        world.despawn(other);
        assert!(!world.take_watched_removal());
        let suspended = world.suspend(watched).unwrap();
        assert!(world.take_watched_removal());
        assert!(!world.take_watched_removal());
        world.resume(suspended);
        world.remove::<Transform>(watched);
        assert!(world.take_watched_removal());
    }

    #[test]
    fn every_mutable_access_is_reported_once() {
        let mut world = World::new();
        let id = world.spawn(Some("Tree"));
        let other = world.spawn(None);
        let mut changes = EntitySet::default();
        world.take_changes(&mut changes);
        assert!(changes.contains(&id) && changes.contains(&other));

        let mut drained = |world: &mut World| {
            changes.clear();
            world.take_changes(&mut changes);
            changes.iter().copied().collect::<Vec<_>>()
        };
        assert!(drained(&mut world).is_empty());
        assert!(world.get::<Transform>(id).is_some());
        assert!(drained(&mut world).is_empty(), "reads do not count");
        world.get_mut::<Transform>(id).unwrap().position.x = 1.0;
        assert_eq!(drained(&mut world), [id]);
        world.insert(id, Hidden);
        assert_eq!(drained(&mut world), [id]);
        world.remove::<Hidden>(id);
        assert_eq!(drained(&mut world), [id]);
        world.despawn(id);
        assert_eq!(drained(&mut world), [id]);
    }

    #[test]
    fn suspended_entity_resumes_with_its_components_and_keeps_its_id() {
        let mut world = World::new();
        let id = world.spawn(Some("Door"));
        world.insert(id, NonSelectable);
        let other = world.spawn(None);

        let held = world.suspend(id).expect("entity is alive");
        assert!(!world.entities().contains(&id));
        assert!(world.get::<Transform>(id).is_none());
        assert_ne!(world.spawn(None), id, "the id stays reserved");

        world.resume(held);
        assert!(world.entities().contains(&id));
        assert_eq!(world.name(id), Some("Door"));
        assert!(world.get::<NonSelectable>(id).is_some());
        assert!(world.get::<Transform>(other).is_some());
    }
}
