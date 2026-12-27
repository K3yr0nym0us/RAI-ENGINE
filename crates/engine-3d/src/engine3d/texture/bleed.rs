//! Colour under transparent texels. Cutout sources often leave it black, and
//! mips and filtering would average it into the leaves.

/// Alpha below this counts as empty.
const EMPTY_ALPHA: u8 = 8;

/// Gives every empty texel the colour of its nearest covered surroundings
/// (pull-push over a half-size pyramid). Alpha is untouched.
pub(crate) fn bleed_transparent(rgba: &mut [u8], width: u32, height: u32) {
    let (w, h) = (width as usize, height as usize);
    if (w <= 1 && h <= 1) || rgba.len() != w * h * 4 {
        return;
    }
    let texels = rgba.as_chunks::<4>().0;
    if texels.iter().all(|p| p[3] >= EMPTY_ALPHA) || texels.iter().all(|p| p[3] < EMPTY_ALPHA) {
        return;
    }
    let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
    let mut half = vec![0u8; nw * nh * 4];
    for y in 0..nh {
        for x in 0..nw {
            let mut sum = [0u32; 3];
            let mut covered = 0;
            for (sx, sy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let at = (((y * 2 + sy).min(h - 1)) * w + (x * 2 + sx).min(w - 1)) * 4;
                if rgba[at + 3] >= EMPTY_ALPHA {
                    covered += 1;
                    for c in 0..3 {
                        sum[c] += u32::from(rgba[at + c]);
                    }
                }
            }
            let mean = sum.map(|channel| (channel + covered / 2).checked_div(covered));
            if let [Some(r), Some(g), Some(b)] = mean {
                let at = (y * nw + x) * 4;
                half[at..at + 4].copy_from_slice(&[r as u8, g as u8, b as u8, 255]);
            }
        }
    }
    bleed_transparent(&mut half, nw as u32, nh as u32);
    for y in 0..h {
        for x in 0..w {
            let at = (y * w + x) * 4;
            if rgba[at + 3] < EMPTY_ALPHA {
                let from = ((y / 2) * nw + x / 2) * 4;
                rgba[at..at + 3].copy_from_slice(&half[from..from + 3]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_texels_take_the_covered_colour_and_keep_their_alpha() {
        let mut rgba = [0u8; 8 * 8 * 4];
        rgba[..4].copy_from_slice(&[90, 120, 40, 255]);
        bleed_transparent(&mut rgba, 8, 8);
        for (index, texel) in rgba.as_chunks::<4>().0.iter().enumerate() {
            assert_eq!(texel[..3], [90, 120, 40]);
            assert_eq!(texel[3], if index == 0 { 255 } else { 0 });
        }
    }

    #[test]
    fn opaque_textures_are_untouched() {
        let mut rgba: Vec<u8> = (0..4 * 4).flat_map(|i| [i, i, i, 255]).collect();
        let before = rgba.clone();
        bleed_transparent(&mut rgba, 4, 4);
        assert_eq!(rgba, before);
    }
}
