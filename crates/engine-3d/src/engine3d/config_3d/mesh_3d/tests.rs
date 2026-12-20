use super::*;

#[test]
fn group_normalization_shares_factor_between_parts() {
    // Personaje con dos mallas de alturas distintas: el cuerpo mide 3.4 y el
    // arma 1.7. Antes cada parte se normalizaba a 1.7 por separado; ahora el
    // grupo comparte factor y pivote, así que las proporciones se mantienen.
    let (scale, offset) = uniform_height_feet_pivot([0.0, 0.0, 0.0], [4.0, 3.4, 2.0], 1.7);
    assert!((scale - 0.5).abs() < 1e-6, "scale = {scale}");
    assert!((offset[0] + 2.0).abs() < 1e-6, "centro X");
    assert!((offset[2] + 1.0).abs() < 1e-6, "centro Z");
    assert!(offset[1].abs() < 1e-6, "pies en Y=0");

    // El techo acaba en la altura objetivo y la mitad del cuerpo en 0.85.
    let top = (3.4 + offset[1]) * scale;
    let mid = (1.7 + offset[1]) * scale;
    assert!((top - 1.7).abs() < 1e-6);
    assert!((mid - 0.85).abs() < 1e-6);
}

#[test]
fn pbr_data_maps_keep_source_bytes_and_normal_scale_is_read() {
    // Los mapas de datos (MR/AO/normales) ya no se reescriben a sRGB al
    // importar: los bytes de la fuente pasan intactos a la cadena de mips.
    // Y `normalTexture.scale` del glTF llega a `MaterialPbrMaps`.
    let source = [64u8, 128, 192, 255];
    let img = image::RgbaImage::from_pixel(4, 4, image::Rgba(source));
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("codificar PNG de prueba");
    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":{len}}}] ,"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":{len}}}],"images":[{{"bufferView":0,"mimeType":"image/png"}}],"textures":[{{"source":0}},{{"source":0}},{{"source":0}}],"materials":[{{"pbrMetallicRoughness":{{"metallicRoughnessTexture":{{"index":0}}}},"occlusionTexture":{{"index":0}},"emissiveTexture":{{"index":1}},"emissiveFactor":[1,1,1],"normalTexture":{{"index":2,"scale":2.5}}}}]}}"#,
        len = png.len()
    );
    let doc = gltf::Gltf::from_slice(json.as_bytes())
        .expect("glTF mínimo")
        .document;
    let file = model_asset::GltfFile {
        path: "prueba.gltf".to_string(),
        doc,
        buffers: vec![gltf::buffer::Data(png)],
        material_smallest_albedos: HashMap::new(),
        material_textures: HashMap::new(),
    };
    let mut cache: HashMap<usize, Arc<MaterialTextureCpu>> = HashMap::new();
    let maps = gltf_material_pbr_maps(&file, 0, &mut cache);
    assert_eq!(maps.normal_scale, 2.5, "normalTexture.scale del material");
    for (label, tex) in [
        ("MR", maps.metallic_roughness.as_ref()),
        ("AO", maps.occlusion.as_ref()),
        ("emisivo", maps.emissive.as_ref()),
        ("normal", maps.normal.as_ref()),
    ] {
        let tex = tex.unwrap_or_else(|| panic!("falta el mapa {label}"));
        let mip0 = tex.effective_rgba();
        assert!(
            mip0.as_chunks::<4>().0.iter().all(|px| px == &source),
            "{label} debe conservar los bytes de la fuente: {mip0:?}"
        );
    }
    // Sin normal map el factor vale 1.0 (MaterialPbrMaps::default).
    assert_eq!(MaterialPbrMaps::default().normal_scale, 1.0);
}

#[test]
fn skinned_editor_parts_stay_upright_under_rotated_scene_root() {
    // GLB de Sketchfab: raíz de escena con rotación -90�X y mallas skinned
    // colgando de ella. Sus piezas estáticas del editor deben quedar en el
    // espacio de la malla (verticales), no tumbadas por el mundo acumulado.
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../dev/3D Models/GLB/Characters/swat_operator_4k_followers_special_remaster.glb");
    if !path.is_file() {
        return;
    }
    let (parts, _anim, _play) =
        preload_model_cpu_bundle(&path, ModelPreloadOptions::library(None)).expect("precarga swat");
    assert!(!parts.is_empty(), "swat sin piezas del editor");
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for part in &parts {
        for i in 0..3 {
            min[i] = min[i].min(part.local_bounds.0[i]);
            max[i] = max[i].max(part.local_bounds.1[i]);
        }
    }
    let span = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
    assert!(
        span[1] > span[2],
        "el cuerpo debe quedar vertical (Y dominante): span={span:?} min={min:?} max={max:?}"
    );
}

#[test]
fn centered_normalization_centers_all_axes() {
    let (scale, offset) = uniform_height_centered([0.0, 0.0, 0.0], [2.0, 2.0, 2.0], 1.7);
    let center = [1.0f32, 1.0, 1.0];
    for (value, shift) in center.iter().zip(offset.iter()) {
        assert!(((value + shift) * scale).abs() < 1e-6);
    }
}
