use super::{TERRAIN_MATERIAL_FILES, terrain_material_dir};

#[test]
fn terrain_photos_are_on_disk_with_grass_first() {
    assert_eq!(TERRAIN_MATERIAL_FILES[0], "Grass.jpg");
    let dir = terrain_material_dir(None).expect("worldgen/assets/terrain/Grass.jpg");
    for name in TERRAIN_MATERIAL_FILES {
        assert!(
            dir.join(name).is_file(),
            "falta la foto de terreno {name} en {}",
            dir.display()
        );
    }
}

#[test]
fn grass_jpeg_decodes_green_not_a_checker() {
    let path = terrain_material_dir(None)
        .expect("worldgen/assets/terrain")
        .join("Grass.jpg");
    let image = image::open(&path).expect("Grass.jpg").to_rgba8();
    let (width, height) = image.dimensions();
    assert!(width >= 256 && height >= 256, "{width}x{height}");
    let pixels = image.as_raw();
    let mut r = 0u64;
    let mut g = 0u64;
    let mut b = 0u64;
    let mut n = 0u64;
    let step = (width / 32).max(1);
    let mut y = 0u32;
    while y < height {
        let mut x = 0u32;
        while x < width {
            let i = ((y * width + x) * 4) as usize;
            r += pixels[i] as u64;
            g += pixels[i + 1] as u64;
            b += pixels[i + 2] as u64;
            n += 1;
            x += step;
        }
        y += step;
    }
    let (ar, ag, ab) = (r / n, g / n, b / n);
    assert!(
        ag + 8 > ar && ag + 8 > ab,
        "Grass.jpg no decodifica a verde (avg {ar},{ag},{ab})"
    );
}

#[test]
fn una_foto_preparada_queda_reducida_al_lado_y_sigue_verde() {
    // La preparación en fondo debe entregar el mismo mip 0 que empaquetaba
    // `pack` en el hilo principal: lado pedido en ambos ejes y contenido
    // de la foto (Grass verde, no el relleno blanco de error). El resto
    // de la cadena son niveles reducidos del mismo mip 0.
    let dir = terrain_material_dir(None).expect("worldgen/assets/terrain");
    let chain = super::decode_terrain_layer(&dir.join("Grass.jpg"), 64, 64)
        .expect("Grass.jpg debe prepararse");
    let layer = &chain[0];
    assert_eq!(layer.len(), 64 * 64 * 4);
    let (mut r, mut g, mut b, mut n) = (0u64, 0u64, 0u64, 0u64);
    for px in layer.as_chunks::<4>().0 {
        r += px[0] as u64;
        g += px[1] as u64;
        b += px[2] as u64;
        n += 1;
    }
    let (ar, ag, ab) = (r / n, g / n, b / n);
    assert!(
        ag + 8 > ar && ag + 8 > ab,
        "Grass preparada no es verde (avg {ar},{ag},{ab})"
    );
}

#[test]
fn la_preparacion_entrega_la_cadena_completa_sin_rama_de_error() {
    // Entregar solo el mip 0 hacía que `pack_prepared_mips` leyera la
    // capa como «mip chain inválida (1 niveles)» y reconstruyera en
    // cada subida. La preparación debe entregar la cadena entera
    // (lado → … → 1×1), que es exactamente lo que el validador de
    // `pack_prepared_mips` acepta sin entrar en esa rama.
    let dir = terrain_material_dir(None).expect("worldgen/assets/terrain");
    let chain = super::decode_terrain_layer(&dir.join("Grass.jpg"), 64, 64)
        .expect("Grass.jpg debe prepararse");
    let expected_sides = [64u32, 32, 16, 8, 4, 2, 1];
    assert_eq!(chain.len(), expected_sides.len());
    for (mip, &side) in chain.iter().zip(expected_sides.iter()) {
        assert_eq!(
            mip.len(),
            (side * side * 4) as usize,
            "nivel de {side}×{side} con tamaño incorrecto"
        );
    }
    assert!(
        crate::engine3d::texture::layer_mip_chain_valid_for_array(&chain),
        "la cadena preparada debe validar para el array sin rama de error"
    );
    assert_eq!(
        crate::engine3d::texture::layer_mip_chain_base_side(&chain),
        Some(64)
    );
}

#[test]
fn la_base_empaquetada_no_relanza_ni_bloquea() {
    use super::{terrain_prep_pending, terrain_prep_should_launch};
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
