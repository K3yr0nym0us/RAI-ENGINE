use super::*;

#[test]
fn material_map_layer_encoding_is_exact_and_distinguishes_arrays() {
    // Array estándar: la capa va directa y se recupera con el mismo float.
    for layer in [0u32, 7, 255] {
        let encoded = material_map_layer_f32(layer);
        assert_eq!(encoded, layer as f32);
        assert!(
            encoded >= -0.5,
            "un map del array estándar nunca es 'sin map'"
        );
    }
    // Array de modelos: el signo marca el array y la capa sale exacta.
    for layer in [0u32, 7, 255] {
        let encoded = material_map_layer_f32(crate::engine3d::texture::tag_hi_res_layer(layer));
        assert_eq!(encoded, -(layer as f32) - 2.0);
        assert!(encoded <= -1.5, "el shader lo trata como capa de modelos");
        assert_eq!(-encoded - 2.0, layer as f32);
    }
    // La etiqueta cruda (2^31 + capa) se redondearía a 2^31 en f32: se perdería
    // la capa y el shader leería siempre la capa 0.
    let tag = crate::engine3d::texture::HI_RES_LAYER_TAG;
    assert_eq!((tag + 7) as f32, tag as f32, "2^31 + capa no cabe en f32");
}

#[test]
fn instance_data_new_defaults_all_material_maps_to_no_map() {
    // Rust mirror of `has_material_map` in shaders/raster/forward.frag.
    fn has_material_map(encoded: f32) -> bool {
        encoded >= -0.5 || encoded <= -1.5
    }

    let inst = InstanceData::new(glam::Mat4::IDENTITY, 0.0, 0);
    for (idx, encoded) in inst.material_maps.iter().enumerate() {
        assert_eq!(*encoded, NO_MATERIAL_MAP, "component {idx}");
        assert!(
            *encoded < -0.5,
            "component {idx} must be below the standard-array branch"
        );
        assert!(
            !has_material_map(*encoded),
            "component {idx} must read as 'no map' in the shader"
        );
    }
}

#[test]
fn flat_figure_colour_matches_the_old_srgb_1x1_texture_path() {
    // Old path: quantize the colour to an RGBA8 texture byte, sample it as
    // UNORM and decode sRGB→linear in `forward.frag`; base_color_factor was 1.
    fn old_texture_path_linear(channel: f32) -> f32 {
        let byte = (channel.clamp(0.0, 1.0) * 255.0).round() as u8;
        figure_srgb_to_linear(f32::from(byte) / 255.0)
    }

    for color in [
        [0.82, 0.2, 0.1],
        [0.0, 0.5, 1.0],
        [0.999, 0.5, 0.001],
        [-1.0, 2.0, 0.25],
    ] {
        let flat = figure_flat_base_color(color);
        for axis in 0..3 {
            assert!(
                (flat[axis] - old_texture_path_linear(color[axis])).abs() < 1e-6,
                "colour {color:?} axis {axis}: flat {} vs old {}",
                flat[axis],
                old_texture_path_linear(color[axis])
            );
        }
        let top_step = figure_srgb_to_linear(1.0) - figure_srgb_to_linear(254.0 / 255.0);
        assert!(
            (flat[0] - figure_srgb_to_linear(color[0].clamp(0.0, 1.0))).abs() <= top_step,
            "quantization only loses the expected 8-bit step"
        );
    }

    // The shared white layer samples to 1.0 and decodes to 1.0, so the
    // instance factor alone is the linear colour.
    assert_eq!(figure_srgb_to_linear(1.0), 1.0);
    let white = figure_flat_base_color([1.0, 1.0, 1.0]);
    assert_eq!(white, [1.0, 1.0, 1.0]);
}

#[test]
fn figure_part_base_colour_is_white_for_real_textures() {
    let color = [0.82, 0.2, 0.1, 0.35];
    let flat = figure_part_base_color(color, true);
    assert_eq!(flat, figure_flat_base_color([0.82, 0.2, 0.1]));
    assert_eq!(figure_part_base_color(color, false), [1.0, 1.0, 1.0]);

    let mut inst = InstanceData::new(glam::Mat4::IDENTITY, 0.0, 0);
    inst.base_color_factor[3] = 1.0;
    set_figure_flat_base_color(&mut inst, [0.2, 0.4, 0.6]);
    assert_eq!(
        [
            inst.base_color_factor[0],
            inst.base_color_factor[1],
            inst.base_color_factor[2]
        ],
        figure_flat_base_color([0.2, 0.4, 0.6])
    );
    assert_eq!(inst.base_color_factor[3], 1.0);
}

#[test]
fn generate_tangents_produces_orthonormal_basis() {
    let mut vertices = vec![
        Vertex {
            position: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 0.0],
            tangent: [0.0; 4],
        },
        Vertex {
            position: [1.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 0.0],
            tangent: [0.0; 4],
        },
        Vertex {
            position: [1.0, 1.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 1.0],
            tangent: [0.0; 4],
        },
        Vertex {
            position: [0.0, 1.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 1.0],
            tangent: [0.0; 4],
        },
    ];
    let indices = vec![0, 1, 2, 2, 3, 0];
    generate_tangents(&mut vertices, &indices);
    for v in &vertices {
        let n = glam::Vec3::from_array(v.normal);
        let t = glam::Vec3::from_array([v.tangent[0], v.tangent[1], v.tangent[2]]);
        assert!((t.length() - 1.0).abs() < 1e-3, "tangent not normalized");
        assert!(n.dot(t).abs() < 1e-3, "tangent not orthogonal to normal");
        assert!(v.tangent[3].abs() == 1.0);
        // For this quad, tangent should point along +X (U direction)
        assert!(t.x > 0.9, "expected +X tangent, got {t:?}");
    }
}

#[test]
fn generate_tangents_keeps_authored_tangents() {
    let authored = [0.0, 0.0, 1.0, -1.0];
    let mut vertices = vec![
        Vertex {
            position: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 0.0],
            tangent: authored,
        },
        Vertex {
            position: [1.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 0.0],
            tangent: MISSING_TANGENT,
        },
        Vertex {
            position: [1.0, 1.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 1.0],
            tangent: MISSING_TANGENT,
        },
        Vertex {
            position: [0.0, 1.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 1.0],
            tangent: MISSING_TANGENT,
        },
    ];
    let indices = vec![0, 1, 2, 2, 3, 0];

    generate_tangents(&mut vertices, &indices);

    assert_eq!(
        vertices[0].tangent, authored,
        "la tangente autoral no se pisa"
    );
    for vertex in &vertices[1..] {
        let t = glam::Vec3::from_array([vertex.tangent[0], vertex.tangent[1], vertex.tangent[2]]);
        assert!((t.length() - 1.0).abs() < 1e-3, "tangente sin rellenar");
    }
}

#[test]
fn tangent_from_bitangent_derives_handedness() {
    let right = tangent_from_bitangent([2.0, 0.0, 0.0], [0.0, 3.0, 0.0], [0.0, 0.0, 1.0]);
    assert!(
        (right[0] - 1.0).abs() < 1e-6,
        "la tangente debe normalizarse"
    );
    assert_eq!(right[3], 1.0);

    let mirrored = tangent_from_bitangent([1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]);
    assert_eq!(mirrored[3], -1.0);

    assert_eq!(
        tangent_from_bitangent([0.0; 3], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        MISSING_TANGENT
    );
}

#[test]
fn gpu_vertex_layouts_are_half_the_cpu_ones() {
    // CPU (autoría y carga): 48 / 80 B.
    assert_eq!(std::mem::size_of::<Vertex>(), 48);
    assert_eq!(std::mem::size_of::<SkinnedVertex>(), 80);
    // GPU: la mitad, que es el objetivo del cambio.
    assert_eq!(std::mem::size_of::<GpuVertex>(), 24);
    assert_eq!(std::mem::size_of::<GpuSkinnedVertex>(), 40);
}

/// Offsets de cada atributo dentro del bloque compacto. Un campo que se mueva sin tocar
/// `pipelines::static_vertex()` / `skinned_vertex()` dibuja basura sin que falle la capa
/// de validación (ya pasó con la tangente skinned: raptor invisible).
#[test]
fn gpu_vertex_offsets_are_packed() {
    use std::mem::offset_of;

    assert_eq!(offset_of!(GpuVertex, position), 0);
    assert_eq!(offset_of!(GpuVertex, normal_oct), 12);
    assert_eq!(offset_of!(GpuVertex, tangent_oct), 16);
    assert_eq!(offset_of!(GpuVertex, uv), 20);

    assert_eq!(offset_of!(GpuSkinnedVertex, position), 0);
    assert_eq!(offset_of!(GpuSkinnedVertex, normal_oct), 12);
    assert_eq!(offset_of!(GpuSkinnedVertex, tangent_oct), 16);
    assert_eq!(offset_of!(GpuSkinnedVertex, uv), 20);
    assert_eq!(offset_of!(GpuSkinnedVertex, joints), 24);
    assert_eq!(offset_of!(GpuSkinnedVertex, weights), 32);
}

/// `assets::load` reutiliza la asignación del `.raiasset` con `bytemuck::cast_vec`,
/// que reinterpreta los bytes: los dos tipos de CPU tienen que compartir tamaño y offset
/// de cada campo, no solo "parecerse". Si alguien añade un campo a uno solo, la malla
/// se dibuja con posiciones y atributos desplazados.
///
/// El chunk del asset NO cambia con la cuantización: la conversión a [`GpuVertex`] /
/// [`GpuSkinnedVertex`] ocurre después, en `upload` / `upload_skinned`.
#[test]
fn serialized_vertex_layouts_match_the_cpu_ones() {
    use rai_engine_core::assets::{SkinnedMeshVertex, StaticMeshVertex};
    use std::mem::{offset_of, size_of};

    assert_eq!(size_of::<StaticMeshVertex>(), size_of::<Vertex>());
    assert_eq!(
        offset_of!(StaticMeshVertex, position),
        offset_of!(Vertex, position)
    );
    assert_eq!(
        offset_of!(StaticMeshVertex, normal),
        offset_of!(Vertex, normal)
    );
    assert_eq!(offset_of!(StaticMeshVertex, uv), offset_of!(Vertex, uv));
    assert_eq!(
        offset_of!(StaticMeshVertex, tangent),
        offset_of!(Vertex, tangent)
    );

    assert_eq!(size_of::<SkinnedMeshVertex>(), size_of::<SkinnedVertex>());
    assert_eq!(
        offset_of!(SkinnedMeshVertex, position),
        offset_of!(SkinnedVertex, position)
    );
    assert_eq!(
        offset_of!(SkinnedMeshVertex, normal),
        offset_of!(SkinnedVertex, normal)
    );
    assert_eq!(
        offset_of!(SkinnedMeshVertex, uv),
        offset_of!(SkinnedVertex, uv)
    );
    assert_eq!(
        offset_of!(SkinnedMeshVertex, tangent),
        offset_of!(SkinnedVertex, tangent)
    );
    assert_eq!(
        offset_of!(SkinnedMeshVertex, joints),
        offset_of!(SkinnedVertex, joints)
    );
    assert_eq!(
        offset_of!(SkinnedMeshVertex, weights),
        offset_of!(SkinnedVertex, weights)
    );
}

/// Direcciones de prueba deterministas (fibonacci esfera) + las direcciones "difíciles"
/// del octaédrico: polos, aristas y las cuatro esquinas del rombo.
fn sample_directions() -> Vec<[f32; 3]> {
    let mut directions = vec![
        [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
        [0.577_350_26, 0.577_350_26, 0.577_350_26],
        [-0.577_350_26, 0.577_350_26, -0.577_350_26],
        [0.707_106_77, 0.0, -0.707_106_77],
    ];
    let golden = std::f32::consts::PI * (3.0 - 5.0_f32.sqrt());
    for index in 0..4096 {
        let y = 1.0 - (index as f32 / 4095.0) * 2.0;
        let radius = (1.0 - y * y).max(0.0).sqrt();
        let theta = golden * index as f32;
        directions.push([radius * theta.cos(), y, radius * theta.sin()]);
    }
    directions
}

fn max_angular_error_degrees(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dot = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).clamp(-1.0, 1.0);
    dot.acos().to_degrees()
}

/// Error angular medido de la normal octaédrica. Con 16 bits el error máximo cae en el
/// entorno de 0.03° (la zona doblada del hemisferio inferior es la que más pierde), unas
/// 20 veces por debajo de los ~0.7° que ya impone un normal map de 8 bits.
#[test]
fn octahedral_normal_error_is_bounded() {
    let mut max_error: f32 = 0.0;
    let mut mean_error: f64 = 0.0;
    let directions = sample_directions();
    for direction in &directions {
        let decoded = oct_decode(oct_encode(*direction));
        let error = max_angular_error_degrees(*direction, decoded);
        mean_error += f64::from(error);
        max_error = max_error.max(error);
    }
    println!(
        "[vertex-layout] normal oct snorm16: error angular máx {max_error:.6}°, medio {:.6}°",
        mean_error / directions.len() as f64
    );
    assert!(
        max_error < 0.05,
        "el error angular de la normal se disparó: {max_error}°"
    );
}

/// Transcripción **literal** de `oct_to_direction` de `forward.vert` / `skinned.vert` /
/// `shadow_skinned.vert` (misma secuencia y mismos literales), para detectar que una de
/// las dos implementaciones se separó de la otra — igual que la `z` de BC5.
fn glsl_oct_to_direction(raw: [i16; 2]) -> [f32; 3] {
    let e = [f32::from(raw[0]) / 32767.0, f32::from(raw[1]) / 32767.0];
    let mut n = [e[0], e[1], 1.0 - e[0].abs() - e[1].abs()];
    let fold = (-n[2]).max(0.0);
    if n[0] >= 0.0 {
        n[0] += -fold;
    } else {
        n[0] += fold;
    }
    if n[1] >= 0.0 {
        n[1] += -fold;
    } else {
        n[1] += fold;
    }
    let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    [n[0] / length, n[1] / length, n[2] / length]
}

#[test]
fn oct_decode_matches_the_glsl_formula() {
    for direction in sample_directions() {
        let raw = oct_encode(direction);
        let cpu = oct_decode(raw);
        let glsl = glsl_oct_to_direction(raw);
        for axis in 0..3 {
            assert_eq!(
                cpu[axis].to_bits(),
                glsl[axis].to_bits(),
                "eje {axis} de {raw:?}: {cpu:?} != {glsl:?}"
            );
        }
    }
    // Los valores extremos del `snorm16` también tienen que coincidir bit a bit.
    for raw in [[-32768i16, 0], [32767, 0], [0, -32768], [0, 32767]] {
        let cpu = oct_decode(raw);
        let glsl = glsl_oct_to_direction(raw);
        for axis in 0..3 {
            assert_eq!(cpu[axis].to_bits(), glsl[axis].to_bits());
        }
    }
}

/// La handedness viaja en el bit 0 de la segunda componente: se pierde 1 bit de los 16
/// (15 efectivos) y el signo tiene que sobrevivir a la ida y vuelta.
#[test]
fn tangent_handedness_and_direction_survive_the_packed_bit() {
    let mut max_error: f32 = 0.0;
    for direction in sample_directions() {
        for handedness in [1.0_f32, -1.0_f32] {
            let tangent = [direction[0], direction[1], direction[2], handedness];
            let decoded = oct_decode_tangent(oct_encode_tangent(tangent));
            assert_eq!(decoded[3], handedness, "handedness perdida: {tangent:?}");
            max_error = max_error.max(max_angular_error_degrees(
                [tangent[0], tangent[1], tangent[2]],
                [decoded[0], decoded[1], decoded[2]],
            ));
        }
    }
    println!(
        "[vertex-layout] tangente oct snorm16 (15 bits): error angular máximo {max_error:.6}°"
    );
    assert!(
        max_error < 0.05,
        "error angular de la tangente: {max_error}°"
    );
}

/// Las UV se guardan en `f16`: el error es relativo (2^-11) y hay que dejarlo medido,
/// porque el terreno y el suelo escalan las UV más allá de 1.0.
#[test]
fn half_float_uv_error_is_bounded() {
    let mut worst_abs: f32 = 0.0;
    let mut worst_relative: f32 = 0.0;
    let mut values = vec![0.0_f32, 1.0, -1.0, 0.5, 1.0 / 3.0, 2.3, 62.5];
    for step in 0..4096 {
        values.push(step as f32 * 0.015_259);
    }
    for value in values {
        let decoded = f16_value(f16_bits(value));
        let abs = (decoded - value).abs();
        worst_abs = worst_abs.max(abs);
        if abs > 0.0 {
            worst_relative = worst_relative.max(abs / value.abs());
        }
    }
    println!(
        "[vertex-layout] uv f16: error absoluto máx {worst_abs:.6}, relativo máx {worst_relative:.6}"
    );
    // 2^-11 = 4.883e-4; se deja el doble de margen por el redondeo al par más cercano.
    assert!(
        worst_relative <= 2.0 * 4.882_813e-4,
        "uv relativo: {worst_relative}"
    );
}

/// Pesos en `f16` y renormalización en el shader: el error que se cuela en la deformación
/// es, como mucho, un par de ulps de `f16` sobre pesos que ya suman 1.
#[test]
fn half_float_weights_renormalized_stay_within_budget() {
    let mut worst: f32 = 0.0;
    let cases: [[f32; 4]; 6] = [
        [1.0, 0.0, 0.0, 0.0],
        [0.25, 0.25, 0.25, 0.25],
        [1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0, 0.0],
        [0.7, 0.2, 0.07, 0.03],
        [0.5, 0.5, 0.0, 0.0],
        [0.999_9, 0.000_1, 0.0, 0.0],
    ];
    for weights in cases {
        let gpu = GpuSkinnedVertex {
            position: [0.0; 3],
            normal_oct: oct_encode([0.0, 1.0, 0.0]),
            tangent_oct: oct_encode_tangent([1.0, 0.0, 0.0, 1.0]),
            uv: [0, 0],
            joints: [0, 1, 2, 3],
            weights: weights.map(f16_bits),
        };
        let decoded = gpu.weights();
        let sum: f32 = decoded.iter().sum();
        assert!((sum - 1.0).abs() < 1e-6, "los pesos no suman 1: {sum}");
        for (got, want) in decoded.iter().zip(weights) {
            worst = worst.max((got - want).abs());
        }
    }
    println!("[vertex-layout] pesos f16 renormalizados: error máx por componente {worst:.8}");
    assert!(worst < 2.0 / 1024.0, "error de pesos: {worst}");
}

/// La posición va en `f32` sin tocar (es lo que usa el BVH/BLAS y la silueta) y los
/// joints salen exactos para cualquier paleta que quepa en `u16`.
#[test]
fn positions_are_lossless_and_joints_are_exact() {
    let vertex = SkinnedVertex {
        position: [12.345_679, -0.000_123_456_79, 987.654_3],
        normal: [0.0, 1.0, 0.0],
        uv: [0.3, 0.7],
        tangent: [1.0, 0.0, 0.0, 1.0],
        joints: [0, 1, 254, 4095],
        weights: [1.0, 0.0, 0.0, 0.0],
    };
    let gpu = GpuSkinnedVertex::from(&vertex);
    assert_eq!(gpu.position, vertex.position);
    assert_eq!(gpu.joints, [0, 1, 254, 4095]);
}
