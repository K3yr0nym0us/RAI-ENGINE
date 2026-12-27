use rai_engine_core::texture_library::TERRAIN_LAYERS;

use super::{prepare_terrain_layer, terrain_prep_pending, terrain_prep_should_launch};

#[test]
fn every_layer_repeats_at_the_real_size_of_its_material() {
    let shader = include_str!("../../../../../../shaders/raster/forward.frag");
    for (index, layer) in TERRAIN_LAYERS.iter().enumerate() {
        let tile = layer.library_material().expect("material").tile_meters;
        let call = format!("terrain_layer(ground_xz / {tile:.1}, base + {index}.0,");
        assert!(shader.contains(&call), "{}: missing {call}", layer.name);
    }
}

#[test]
fn a_prepared_layer_is_a_full_mip_chain_graded_to_its_colour() {
    for layer in &TERRAIN_LAYERS {
        let chain = prepare_terrain_layer(layer, 64, 64).expect(layer.name);
        let sides = [64usize, 32, 16, 8, 4, 2, 1];
        assert_eq!(chain.len(), sides.len());
        for (mip, side) in chain.iter().zip(sides) {
            assert_eq!(mip.len(), side * side * 4, "{}", layer.name);
        }
        assert!(crate::engine3d::texture::layer_mip_chain_valid_for_array(
            &chain
        ));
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
