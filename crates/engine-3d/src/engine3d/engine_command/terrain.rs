//! Terrain sculpting and cutting commands.

use serde::Deserialize;

pub(super) const COMMANDS: &[&str] = &[
    "terraform_ground",
    "set_sculpt_tool",
    "sculpt_object",
    "reset_sculpt",
    "cut_entity",
    "set_cut_tool",
];

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum TerrainCommand {
    /// Terraforming: one signed sculpt segment (`delta_height` in metres,
    /// already scaled by duration). Applied as a standalone stroke.
    TerraformGround {
        shape: rai_engine_core::terraform::TerraformShape,
        center_x: f32,
        center_z: f32,
        size: f32,
        delta_height: f32,
        /// Brush rotation about +Y (rad); older senders omit it.
        #[serde(default)]
        rotation: f32,
    },
    /// Activates the sculpt tool with a brush (viewport: left applies, right
    /// inverts, wheel resizes, Q/E strength, Esc exits).
    SetSculptTool {
        mode: rai_engine_core::sculpt::SculptMode,
        #[serde(default)]
        radius: Option<f32>,
        #[serde(default)]
        strength: Option<f32>,
        #[serde(default)]
        falloff: Option<f32>,
        #[serde(default)]
        detail: rai_engine_core::sculpt::SculptDetail,
        /// Mirror per local axis.
        #[serde(default)]
        symmetry: [bool; 3],
    },
    /// Sculpts a figure or merged entity: all strokes are one undo step.
    SculptObject {
        id: u32,
        strokes: Vec<rai_engine_core::sculpt::SculptStroke>,
        #[serde(default)]
        detail: rai_engine_core::sculpt::SculptDetail,
        #[serde(default)]
        symmetry: [bool; 3],
    },
    /// Brings a sculpted entity back to its original shape.
    ResetSculpt { id: u32 },
    /// Boolean subtraction of a shape from a figure or merged entity. The
    /// result is one undo step and triggers `entity_cut`.
    CutEntity {
        id: u32,
        /// circle | square | rectangle | triangle
        shape: String,
        /// World position of the cut centre on the surface.
        position: [f32; 3],
        /// Cut direction, pointing into the object.
        normal: [f32; 3],
        /// Width in metres (diameter for circle, side for square).
        width: f32,
        /// Height in metres; ignored for circle and square.
        height: f32,
        /// Depth in metres; absent cuts through.
        #[serde(default)]
        depth: Option<f32>,
        /// Rotation about the cut normal in degrees.
        #[serde(default)]
        rotation_degrees: f32,
    },
    /// Activates or updates the interactive viewport cut tool (raycast on
    /// figures/merged entities, outline preview, left click cuts, Esc exits).
    SetCutTool {
        active: bool,
        #[serde(default = "default_cut_shape")]
        shape: String,
        #[serde(default = "default_cut_size")]
        width: f32,
        #[serde(default = "default_cut_size")]
        height: f32,
        #[serde(default)]
        depth: Option<f32>,
        #[serde(default)]
        rotation_degrees: f32,
        /// Vertical offset of the cutter ghost in metres.
        #[serde(default)]
        height_offset: f32,
    },
}

fn default_cut_shape() -> String {
    "circle".to_string()
}

fn default_cut_size() -> f32 {
    1.0
}
