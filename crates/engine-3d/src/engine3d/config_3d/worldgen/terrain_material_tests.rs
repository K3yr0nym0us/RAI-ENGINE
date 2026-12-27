use rai_engine_core::texture_library::TERRAIN_LAYERS;

use super::{prepare_terrain_layer, terrain_prep_pending, terrain_prep_should_launch};
use super::{terrain_detail_fade, terrain_layer_code, terrain_normals_enabled};
use crate::engine3d::config_3d::texture_graphics::TextureGraphicsTier;

#[test]
fn every_layer_repeats_at_the_real_size_of_its_material() {
    let shader = include_str!("../../../../../../shaders/raster/forward.frag");
    for (index, layer) in TERRAIN_LAYERS.iter().enumerate() {
        let tile = layer.library_material().expect("material").tile_meters;
        for call in [
            format!("terrain_layer(ground_xz / {tile:.1}, base + {index}.0,"),
            format!("dy, {tile:.1}, normal_base + {index}.0, k[{index}])"),
        ] {
            assert!(shader.contains(&call), "{}: missing {call}", layer.name);
        }
    }
}

#[test]
fn a_prepared_layer_is_a_full_mip_chain_graded_to_its_colour() {
    for layer in &TERRAIN_LAYERS {
        let prepared = prepare_terrain_layer(layer, 64, 64, true).expect(layer.name);
        let normal = prepared.normal.expect("normal");
        let chain = prepared.colour;
        let sides = [64usize, 32, 16, 8, 4, 2, 1];
        for chain in [&chain, &normal] {
            assert_eq!(chain.len(), sides.len());
            for (mip, side) in chain.iter().zip(sides) {
                assert_eq!(mip.len(), side * side * 4, "{}", layer.name);
            }
            assert!(crate::engine3d::texture::layer_mip_chain_valid_for_array(
                chain
            ));
        }
        // Roughness travels in alpha; normals point out of the ground.
        assert!(chain[0].as_chunks::<4>().0.iter().any(|p| p[3] < 255));
        assert!(normal[0].as_chunks::<4>().0.iter().all(|p| p[2] > 127));
        for (channel, target) in layer.mean.iter().flatten().enumerate() {
            let sum: u64 = chain[0]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|pixel| u64::from(pixel[channel]))
                .sum();
            let mean = sum / (64 * 64);
            assert!(
                mean.abs_diff(u64::from(*target)) <= 4,
                "{} channel {channel}: {mean} instead of {target}",
                layer.name
            );
        }
    }
}

#[test]
fn only_the_light_tier_drops_relief() {
    assert!(!terrain_normals_enabled(TextureGraphicsTier::Low));
    assert!(terrain_normals_enabled(TextureGraphicsTier::Medium));
    let without = prepare_terrain_layer(&TERRAIN_LAYERS[6], 16, 16, false).expect("mud");
    assert!(without.normal.is_none());
    // The shader splits the code back into both base layers.
    assert_eq!(terrain_layer_code(Some(3), Some(200)), 3.0 + 256.0 * 200.0);
    assert_eq!(terrain_layer_code(Some(3), None), 3.0);
    assert_eq!(terrain_layer_code(None, Some(9)), 0.0);
}

#[test]
fn relief_fades_with_the_lod_distances_and_not_without_lod() {
    assert_eq!(terrain_detail_fade(true, 40.0, 100.0), [40.0, 100.0]);
    assert_eq!(terrain_detail_fade(true, 40.0, 40.0), [40.0, 50.0]);
    assert_eq!(terrain_detail_fade(false, 40.0, 100.0), [0.0, 0.0]);
}

#[test]
fn la_base_empaquetada_no_relanza_ni_bloquea() {
    // Sin base y sin hilo: toca lanzar; nada retiene las subidas.
    assert!(terrain_prep_should_launch(None, false));
    assert!(!terrain_prep_pending(None, false));
    // Hilo en curso: ni relanzar ni subir chunks antes de la base.
    assert!(!terrain_prep_should_launch(None, true));
    assert!(terrain_prep_pending(None, true));
    // Base ya en GPU: una segunda generación no repite el trabajo,
    // aunque quedara algún estado de preparación transitorio.
    assert!(!terrain_prep_should_launch(Some(3), false));
    assert!(!terrain_prep_pending(Some(3), false));
    assert!(!terrain_prep_should_launch(Some(3), true));
    assert!(!terrain_prep_pending(Some(3), true));
}
