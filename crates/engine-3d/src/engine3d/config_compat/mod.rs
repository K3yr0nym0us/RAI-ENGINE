// Herramientas de editor 3D (quick-build, plane tools) y grid compartido con IPC de mundo.

pub mod mesh;
pub use mesh::GridConfig;

use rai_engine_core::terraform::{TerraformRotateHeld, TerraformShape};

use crate::engine3d::config_3d::cut::CutToolSettings;
use crate::engine3d::config_3d::plane_tools::PlaneToolKind;
use crate::engine3d::config_3d::sculpt::{SculptBrush, tool::SculptCursor};

#[derive(Debug, Default)]
pub enum ActiveTool {
    #[default]
    None,
    QuickBuildPlace {
        cursor_world: Option<[f32; 3]>,
    },
    PlacePlaneTool {
        kind: PlaneToolKind,
        size: [f32; 2],
        cursor_world: Option<[f32; 3]>,
        /// Rotación horizontal (rad) alrededor del eje Y; tecla E incrementa 90°.
        yaw: f32,
    },
    /// Ghost para colocar el emisor de partículas mientras su modal está abierta.
    PlaceParticleEmitter {
        cursor_world: Option<[f32; 3]>,
    },
    /// Terraforming: sculpt terrain by holding left (raise) / right (lower).
    Terraform {
        shape: TerraformShape,
        size: f32,
        /// Brush rotation about +Y (rad); held Q/E rotate it continuously.
        rotation: f32,
        /// Q/E keys currently held down (drives the continuous rotation).
        rotate_held: TerraformRotateHeld,
        cursor_world: Option<[f32; 3]>,
    },
    /// Sculpting figures and merged entities (right button inverts).
    ObjectSculpt {
        brush: SculptBrush,
        /// Q/E held: more / less strength.
        rotate_held: TerraformRotateHeld,
        cursor: Option<SculptCursor>,
    },
    /// Boolean cut tool: cutter volume ghost on a figure or merged surface.
    Cut {
        settings: CutToolSettings,
        cursor: Option<SculptCursor>,
        /// Q/E held: rotate the cutter continuously.
        rotate_held: TerraformRotateHeld,
        /// +/- held: grow/shrink the cutter proportionally.
        resize_held: TerraformRotateHeld,
    },
}

pub fn is_editor_placement_tool(tool: &ActiveTool) -> bool {
    matches!(
        tool,
        ActiveTool::QuickBuildPlace { .. }
            | ActiveTool::PlacePlaneTool { .. }
            | ActiveTool::PlaceParticleEmitter { .. }
            | ActiveTool::Terraform { .. }
            | ActiveTool::ObjectSculpt { .. }
            | ActiveTool::Cut { .. }
    )
}

pub fn is_plane_tool_active(tool: &ActiveTool) -> bool {
    matches!(tool, ActiveTool::PlacePlaneTool { .. })
}
