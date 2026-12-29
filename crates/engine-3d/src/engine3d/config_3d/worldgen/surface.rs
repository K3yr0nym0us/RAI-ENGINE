//! Snow and mud of generated ground: surfaces, not biomes. They have their own
//! photo and footstep sound and are read from the chunk splat.

use std::path::{Path, PathBuf};

/// A surface that overrides the biome under a foot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Snow,
    Mud,
}

/// Share of the splat (of 255) from which a texel counts as its surface.
const HALF: u32 = 128;

/// Snow and mud texels of one chunk column, row 0 at the low z edge.
#[derive(Clone, Debug)]
pub struct SurfaceColumn {
    dim: usize,
    texels: Vec<Option<Surface>>,
}

impl SurfaceColumn {
    /// From the splat `[grass, rock, sand, snow]` and the forest weight in the
    /// red channel of `forest`. Mud is what no layer covers. `None` when the
    /// buffer is short.
    #[must_use]
    pub fn from_splat(splat: &[u8], forest: Option<&[u8]>, dim: u32) -> Option<Self> {
        let dim = dim as usize;
        let bytes = dim.checked_mul(dim)?.checked_mul(4)?;
        if dim == 0 || splat.len() < bytes {
            return None;
        }
        let texels = splat[..bytes]
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .map(|(i, texel)| {
                let trees = forest.and_then(|f| f.get(i * 4)).copied().unwrap_or(0);
                let covered: u32 =
                    texel.iter().map(|w| u32::from(*w)).sum::<u32>() + u32::from(trees);
                if 255u32.saturating_sub(covered) >= HALF {
                    Some(Surface::Mud)
                } else {
                    (u32::from(texel[3]) >= HALF).then_some(Surface::Snow)
                }
            })
            .collect();
        Some(Self { dim, texels })
    }

    /// Texels per side.
    #[must_use]
    pub fn dim(&self) -> usize {
        self.dim
    }

    /// Surface at `(x, z)`, in fractions `0..1` of the column.
    #[must_use]
    pub fn at(&self, x: f32, z: f32) -> Option<Surface> {
        let index = |v: f32| ((v * self.dim as f32) as usize).min(self.dim - 1);
        self.texels.get(index(z) * self.dim + index(x)).copied()?
    }
}

/// Own photos of the snow and mud terrain layers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SurfaceTextures {
    snow: Option<PathBuf>,
    mud: Option<PathBuf>,
}

impl SurfaceTextures {
    /// Empty paths mean the library texture.
    #[must_use]
    pub fn new(snow: Option<String>, mud: Option<String>) -> Self {
        let path = |value: Option<String>| {
            value
                .filter(|path| !path.trim().is_empty())
                .map(PathBuf::from)
        };
        Self {
            snow: path(snow),
            mud: path(mud),
        }
    }

    /// Whether the terrain layer `name` can have an own photo.
    #[must_use]
    pub fn covers(name: &str) -> bool {
        matches!(name, "Snow" | "Mud")
    }

    /// Own photo of the terrain layer `name`.
    #[must_use]
    pub fn path(&self, name: &str) -> Option<&Path> {
        match name {
            "Snow" => self.snow.as_deref(),
            "Mud" => self.mud.as_deref(),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splat_texels_tell_snow_and_mud_apart() {
        // 2×2: grass, snow, bare mud and forest.
        let splat = [255, 0, 0, 0, 0, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0];
        let forest = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 0, 0, 0];
        let column = SurfaceColumn::from_splat(&splat, Some(&forest), 2).expect("column");
        assert_eq!(column.at(0.1, 0.1), None);
        assert_eq!(column.at(0.9, 0.1), Some(Surface::Snow));
        assert_eq!(column.at(0.1, 0.9), Some(Surface::Mud));
        assert_eq!(column.at(0.9, 0.9), None);
        assert_eq!(column.at(1.0, 0.0), Some(Surface::Snow));
        assert!(SurfaceColumn::from_splat(&splat, None, 3).is_none());
    }

    #[test]
    fn empty_paths_keep_the_library_texture() {
        let own = SurfaceTextures::new(Some(String::new()), Some("mud.png".to_string()));
        assert_eq!(own.path("Snow"), None);
        assert_eq!(own.path("Mud"), Some(Path::new("mud.png")));
        assert_eq!(own.path("Grass"), None);
    }
}
