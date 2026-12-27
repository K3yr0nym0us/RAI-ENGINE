//! Object sculpt brush parameters shared by the editor, the 3D engine and
//! the MCP commands. The geometry lives in `rai-engine-3d`.

use serde::{Deserialize, Serialize};

/// Smallest brush radius (m).
pub const SCULPT_MIN_RADIUS: f32 = 0.02;
/// Largest brush radius (m).
pub const SCULPT_MAX_RADIUS: f32 = 50.0;
pub const SCULPT_DEFAULT_RADIUS: f32 = 0.35;
pub const SCULPT_DEFAULT_STRENGTH: f32 = 0.5;
pub const SCULPT_DEFAULT_FALLOFF: f32 = 0.75;
/// Caps of a sculpted mesh: subdivision stops here.
pub const SCULPT_MAX_VERTICES: usize = 60_000;
pub const SCULPT_MAX_TRIANGLES: usize = 80_000;
/// Largest batch of one `sculpt_object` command.
pub const SCULPT_MAX_STROKES: usize = 256;
/// Largest `repeat` of one stroke.
pub const SCULPT_MAX_REPEAT: u32 = 32;
/// Strength change per second while Q/E is held.
pub const SCULPT_STRENGTH_SPEED_PER_S: f32 = 0.5;

/// What a brush dab does to the surface.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SculptMode {
    Push,
    #[default]
    Pull,
    Smooth,
    Flatten,
    Inflate,
    Pinch,
}

impl SculptMode {
    pub const ALL: [Self; 6] = [
        Self::Push,
        Self::Pull,
        Self::Smooth,
        Self::Flatten,
        Self::Inflate,
        Self::Pinch,
    ];

    /// Modes that blend towards a target instead of displacing by metres.
    #[must_use]
    pub const fn is_blend(self) -> bool {
        matches!(self, Self::Smooth | Self::Flatten | Self::Pinch)
    }

    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Push => "push",
            Self::Pull => "pull",
            Self::Smooth => "smooth",
            Self::Flatten => "flatten",
            Self::Inflate => "inflate",
            Self::Pinch => "pinch",
        }
    }
}

/// How finely the brushed area is subdivided.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SculptDetail {
    Low,
    #[default]
    Medium,
    High,
}

impl SculptDetail {
    pub const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];

    /// Longest edge left inside a brush of `radius` metres.
    #[must_use]
    pub fn target_edge(self, radius: f32) -> f32 {
        let fraction = match self {
            Self::Low => 0.45,
            Self::Medium => 0.25,
            Self::High => 0.14,
        };
        (radius * fraction).max(0.01)
    }
}

/// One brush dab of the `sculpt_object` command, in world space.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SculptStroke {
    pub mode: SculptMode,
    /// World point on (or near) the surface.
    pub position: [f32; 3],
    /// Brush radius in metres.
    #[serde(default = "default_radius")]
    pub radius: f32,
    /// 0..1.
    #[serde(default = "default_strength")]
    pub strength: f32,
    /// Fraction of the radius over which the brush fades out, 0..1.
    #[serde(default = "default_falloff")]
    pub falloff: f32,
    /// World direction of push, pull and flatten; omitted = surface normal.
    #[serde(default)]
    pub direction: Option<[f32; 3]>,
    /// Inverts the mode, like the right mouse button.
    #[serde(default)]
    pub invert: bool,
    /// Times the dab is applied.
    #[serde(default = "default_repeat")]
    pub repeat: u32,
}

fn default_radius() -> f32 {
    SCULPT_DEFAULT_RADIUS
}

fn default_strength() -> f32 {
    SCULPT_DEFAULT_STRENGTH
}

fn default_falloff() -> f32 {
    SCULPT_DEFAULT_FALLOFF
}

fn default_repeat() -> u32 {
    1
}

/// Radius clamped to the accepted range; non-finite values take the default.
#[must_use]
pub fn sculpt_radius(radius: f32) -> f32 {
    if radius.is_finite() {
        radius.clamp(SCULPT_MIN_RADIUS, SCULPT_MAX_RADIUS)
    } else {
        SCULPT_DEFAULT_RADIUS
    }
}

/// Strength or falloff clamped to 0..1.
#[must_use]
pub fn sculpt_unit(value: f32, default: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        default
    }
}
