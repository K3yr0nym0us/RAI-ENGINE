//! Editor spawn, shape and blueprint commands.

use serde::Deserialize;

use super::EdgeRadiusTargets;
use super::defaults::*;
use crate::engine3d::ipc::{BlueprintPlacementMeta, EntityMaterialSource};

fn deserialize_optional_texture<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<String>::deserialize(deserializer)?;
    Ok(Some(value))
}

pub(super) const COMMANDS: &[&str] = &[
    "spawn_quick_build_instance",
    "place_quick_build_at_cursor",
    "register_blueprint",
    "list_blueprints",
    "update_blueprint",
    "spawn_editor_box",
    "set_box_shape",
    "set_entity_material",
    "set_edge_radius",
    "spawn_plane_area",
    "spawn_sun",
    "spawn_ground",
    "capture_blueprint_geometry",
    "capture_blueprint_group",
    "spawn_blueprint_instance",
    "set_blueprint_collision",
];

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum BuildCommand {
    SpawnQuickBuildInstance {
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    },
    PlaceQuickBuildAtCursor {
        #[serde(default)]
        pixel_x: Option<f32>,
        #[serde(default)]
        pixel_y: Option<f32>,
    },
    RegisterBlueprint {
        blueprint: Box<BlueprintPlacementMeta>,
    },
    /// Lists the engine blueprint registry (answer: `engine_blueprints`).
    ListBlueprints,
    /// Edits a blueprint in the engine registry and applies the change to its
    /// queued jobs and already-spawned instances.
    UpdateBlueprint {
        blueprint_id: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        category: Option<String>,
        #[serde(default)]
        colision: Option<bool>,
        #[serde(default)]
        physics_enabled: Option<bool>,
        #[serde(default)]
        physics_type: Option<String>,
        #[serde(default)]
        scale: Option<[f32; 3]>,
        #[serde(default)]
        rotation: Option<[f32; 4]>,
        #[serde(default)]
        scripts: Option<Vec<crate::engine3d::ipc::SaveScriptSnapshot>>,
        #[serde(default)]
        ground_blend: Option<f32>,
    },
    SpawnEditorBox {
        /// Entity name; empty/omitted picks the next numbered default.
        #[serde(default)]
        name: String,
        #[serde(default)]
        position: [f32; 3],
        #[serde(default = "default_unit_scale")]
        scale: [f32; 3],
        /// "cube" | "cylinder" | "sphere" | "ramp" | "stairs" | "cone" | "pyramid" | "triangular_prism" | "hexagonal_prism" | "capsule" | "hemisphere" | "torus" | "tube" | "arch"
        #[serde(default)]
        shape: Option<String>,
        /// Quaternion [x,y,z,w]. Defaults to identity.
        #[serde(default)]
        rotation: Option<[f32; 4]>,
        /// RGBA color 0..1.
        #[serde(default)]
        color: Option<[f32; 4]>,
        /// Image texture path used as skin.
        #[serde(default)]
        texture_path: Option<String>,
        /// UV repeat/tiling [u,v].
        #[serde(default)]
        texture_repeat: Option<[f32; 2]>,
        /// Step count for stairs.
        #[serde(default)]
        steps: Option<u32>,
        /// Collision enabled (default true).
        #[serde(default)]
        collision: Option<bool>,
        /// Physics body override (default: collider from `collision`).
        #[serde(default)]
        physics_enabled: Option<bool>,
        /// Physics body type when physics is enabled (default "static").
        #[serde(default)]
        physics_type: Option<String>,
        /// Optional interaction setup (same fields as set_interactable).
        #[serde(default)]
        interactable: Option<crate::engine3d::ipc::InteractableConfig>,
        /// Per-edge cube fillet radii in world metres (12 edges, see
        /// BoxShapeSnapshot::edge_radii).
        #[serde(default)]
        edge_radii: Option<[f32; 12]>,
    },
    /// Updates a procedural shape entity in place (mesh/collider/meta) and supports undo.
    SetBoxShape {
        id: u32,
        shape: crate::engine3d::ipc::BoxShapeSnapshot,
    },
    /// Applies a material to a figure or merged entity (chosen material
    /// indices or all), explicitly or copied from another entity; undoable.
    SetEntityMaterial {
        id: u32,
        /// Texture path (`library:<id>` or project/importable image); null
        /// clears it, omitted keeps it.
        #[serde(default, deserialize_with = "deserialize_optional_texture")]
        texture_path: Option<Option<String>>,
        #[serde(default)]
        color: Option<[f32; 4]>,
        #[serde(default)]
        texture_repeat: Option<[f32; 2]>,
        /// Material indices from entity_list material.materials (default all).
        #[serde(default)]
        material_indices: Option<Vec<u32>>,
        /// Copy texture, color and repeat from another entity (and material).
        #[serde(default)]
        copy_material: Option<EntityMaterialSource>,
    },
    /// Sets rounding radii on cube figure edges (0 removes); undoable.
    SetEdgeRadius {
        id: u32,
        /// Edge names array, or a preset: "all" | "vertical" | "top" | "bottom".
        edges: EdgeRadiusTargets,
        /// Radius in world metres.
        radius: f32,
    },
    /// Creates an invisible wall or a trigger area as the viewport tools do
    /// (answers `collider_created` / `execution_area_created`).
    SpawnPlaneArea {
        /// `wall` or `trigger` (default wall).
        #[serde(default = "default_plane_kind")]
        kind: String,
        /// Centre of the plane in world metres.
        #[serde(default)]
        position: [f32; 3],
        /// Width and height in metres.
        #[serde(default = "default_plane_area_size")]
        size: [f32; 2],
        /// Turn about +Y in degrees; ignored when `rotation` is given.
        #[serde(default)]
        yaw_degrees: f32,
        /// Quaternion [x,y,z,w].
        #[serde(default)]
        rotation: Option<[f32; 4]>,
        #[serde(default)]
        name: Option<String>,
        /// Physics body override (default: static wall collider, none on triggers).
        #[serde(default)]
        physics_enabled: Option<bool>,
        /// Physics body type when physics is enabled (default "static").
        #[serde(default)]
        physics_type: Option<String>,
        /// Optional interaction setup (same fields as set_interactable).
        #[serde(default)]
        interactable: Option<crate::engine3d::ipc::InteractableConfig>,
    },
    SpawnSun {
        name: String,
        position: [f32; 3],
        scale: [f32; 3],
    },
    SpawnGround {
        position: [f32; 3],
        scale: [f32; 3],
    },
    /// Asks for the geometry of a figure or merged entity turned into a blueprint.
    CaptureBlueprintGeometry {
        id: u32,
        blueprint_id: String,
    },
    /// Captures the relative layout, geometry and metadata of several entities
    /// for a group blueprint.
    CaptureBlueprintGroup {
        blueprint_id: String,
        ids: Vec<u32>,
    },
    /// Instantiates a single or group blueprint at the given world position
    /// without activating the quick build tool.
    SpawnBlueprintInstance {
        blueprint: Box<BlueprintPlacementMeta>,
        #[serde(default)]
        position: [f32; 3],
        #[serde(default)]
        rotation: Option<[f32; 4]>,
        #[serde(default)]
        scale: Option<[f32; 3]>,
        /// Root entity name override; omitted keeps the blueprint's numbered label.
        #[serde(default)]
        name: Option<String>,
        /// Collision override for every created part (same as set_entity_colision).
        #[serde(default)]
        collision: Option<bool>,
        /// Physics override for every created part (same as set_physics).
        #[serde(default)]
        physics_enabled: Option<bool>,
        #[serde(default)]
        physics_type: Option<String>,
        /// Optional interaction setup on the root entity (same fields as set_interactable).
        #[serde(default)]
        interactable: Option<crate::engine3d::ipc::InteractableConfig>,
    },
    /// Scatter: enables or disables the static collider of a blueprint's
    /// instances ("With collision").
    SetBlueprintCollision {
        blueprint_id: String,
        collision: bool,
    },
}

fn default_plane_area_size() -> [f32; 2] {
    [
        crate::engine3d::config_3d::plane_tools::DEFAULT_PLANE_WIDTH,
        crate::engine3d::config_3d::plane_tools::DEFAULT_PLANE_HEIGHT,
    ]
}

fn default_plane_kind() -> String {
    "wall".to_string()
}
