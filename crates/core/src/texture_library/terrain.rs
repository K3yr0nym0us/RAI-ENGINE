//! Ground layers of generated worlds, taken from the built-in library.

use super::{Material, materials};

/// One ground layer of the terrain shader.
#[derive(Debug)]
pub struct TerrainLayer {
    /// Name used in logs and matched by the splat documentation.
    pub name: &'static str,
    /// Library material that supplies the colour map.
    pub material: &'static str,
    /// Mean colour the layer is graded to; `None` keeps the colour of the
    /// material. The terrain shader reads these bytes without sRGB decoding,
    /// so graded means are calibrated, not photographic.
    pub mean: Option<[u8; 3]>,
}

const fn layer(name: &'static str, material: &'static str, mean: Option<[u8; 3]>) -> TerrainLayer {
    TerrainLayer {
        name,
        material,
        mean,
    }
}

/// In the order of `terrain_materials` in `forward.frag`.
pub const TERRAIN_LAYERS: [TerrainLayer; 8] = [
    layer("Grass", "grass", Some([43, 63, 8])),
    layer("Dirt", "dirt", Some([135, 114, 92])),
    layer("Clay", "clay", None),
    layer("Sand", "sand", Some([143, 108, 64])),
    layer("Stone", "rock", Some([117, 114, 103])),
    layer("Snow", "snow", Some([221, 221, 221])),
    layer("Mud", "mud", None),
    layer("Forest", "forest_floor", None),
];

impl TerrainLayer {
    pub fn library_material(&self) -> Option<&'static Material> {
        materials()
            .iter()
            .find(|material| material.id == self.material)
    }

    /// Scales each channel of an RGBA image so its mean becomes [`Self::mean`].
    pub fn grade(&self, rgba: &mut [u8]) {
        let Some(target) = self.mean else {
            return;
        };
        let pixels = rgba.as_chunks_mut::<4>().0;
        let mut sum = [0u64; 3];
        for pixel in pixels.iter() {
            for (total, value) in sum.iter_mut().zip(pixel) {
                *total += u64::from(*value);
            }
        }
        let count = pixels.len() as u64;
        let tables: [[u8; 256]; 3] = std::array::from_fn(|channel| {
            let mean = sum[channel] as f32 / count.max(1) as f32;
            let gain = f32::from(target[channel]) / mean.max(1.0);
            std::array::from_fn(|value| (value as f32 * gain).round().min(255.0) as u8)
        });
        for pixel in pixels {
            for (value, table) in pixel.iter_mut().zip(&tables) {
                *value = table[usize::from(*value)];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_layer_names_a_library_material() {
        for layer in &TERRAIN_LAYERS {
            assert!(layer.library_material().is_some(), "{}", layer.name);
        }
    }

    #[test]
    fn grading_moves_the_mean_and_keeps_alpha() {
        let mut rgba = [100, 100, 100, 7, 200, 200, 200, 9];
        layer("x", "grass", Some([75, 150, 0])).grade(&mut rgba);
        assert_eq!(rgba, [50, 100, 0, 7, 100, 200, 0, 9]);
        layer("x", "grass", None).grade(&mut rgba);
        assert_eq!(rgba, [50, 100, 0, 7, 100, 200, 0, 9]);
    }
}
