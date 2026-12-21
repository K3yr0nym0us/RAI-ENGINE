use std::io::Write;

use bytemuck::Pod;

use super::types::MaterialDesc;

pub fn write_string(w: &mut impl Write, s: &str) -> std::io::Result<()> {
    let bytes = s.as_bytes();
    let len = u16::try_from(bytes.len()).map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "string demasiado largo")
    })?;
    w.write_all(&len.to_le_bytes())?;
    w.write_all(bytes)
}

/// Copia un bloque Pod a un `Vec<T>` con un único `memcpy`: sin buffer intermedio
/// ni copia elemento a elemento. No exige que `data` esté alineado.
pub(super) fn read_pod_vec<T: Pod>(data: &[u8]) -> std::io::Result<Vec<T>> {
    let elem = std::mem::size_of::<T>();
    if elem == 0 || !data.len().is_multiple_of(elem) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "tamaño de chunk no alineado",
        ));
    }
    let mut out = vec![T::zeroed(); data.len() / elem];
    bytemuck::cast_slice_mut::<T, u8>(&mut out).copy_from_slice(data);
    Ok(out)
}

pub(super) fn write_mesh_part_meta(
    w: &mut impl Write,
    part_index: u16,
    variant: u8,
    material_index: u32,
    forward_xz: [f32; 2],
    bounds: ([f32; 3], [f32; 3]),
    name: &str,
) -> std::io::Result<()> {
    w.write_all(&part_index.to_le_bytes())?;
    w.write_all(&[variant, 0])?;
    w.write_all(&material_index.to_le_bytes())?;
    for f in forward_xz {
        w.write_all(&f.to_le_bytes())?;
    }
    for f in bounds.0 {
        w.write_all(&f.to_le_bytes())?;
    }
    for f in bounds.1 {
        w.write_all(&f.to_le_bytes())?;
    }
    write_string(w, name)
}

pub(super) fn write_material_chunk(w: &mut impl Write, mat: &MaterialDesc) -> std::io::Result<()> {
    w.write_all(&mat.material_index.to_le_bytes())?;
    w.write_all(&mat.texture_chunk_index.to_le_bytes())?;
    w.write_all(&mat.metallic_roughness_texture_chunk_index.to_le_bytes())?;
    w.write_all(&mat.occlusion_texture_chunk_index.to_le_bytes())?;
    w.write_all(&mat.emissive_texture_chunk_index.to_le_bytes())?;
    w.write_all(&mat.normal_texture_chunk_index.to_le_bytes())?;
    for v in mat.base_color_factor {
        w.write_all(&v.to_le_bytes())?;
    }
    for v in mat.emissive_factor {
        w.write_all(&v.to_le_bytes())?;
    }
    write_string(w, &mat.name)?;
    // Tras el nombre: un lector viejo ignora el sufijo y uno nuevo puede leer
    // chunks v12 sin él (defecto 1.0).
    w.write_all(&mat.normal_scale.to_le_bytes())?;
    // Sufijo v14: alphaMode + alphaCutoff (los chunks v13 acaban en normal_scale).
    w.write_all(&[mat.alpha_mode])?;
    w.write_all(&mat.alpha_cutoff.to_le_bytes())
}

pub fn read_material_chunk(data: &[u8]) -> std::io::Result<MaterialDesc> {
    if data.len() < 24 + 16 + 12 + 2 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "material chunk incompleto",
        ));
    }
    let material_index = u32::from_le_bytes(data[0..4].try_into().unwrap());
    let texture_chunk_index = u32::from_le_bytes(data[4..8].try_into().unwrap());
    let metallic_roughness_texture_chunk_index =
        u32::from_le_bytes(data[8..12].try_into().unwrap());
    let occlusion_texture_chunk_index = u32::from_le_bytes(data[12..16].try_into().unwrap());
    let emissive_texture_chunk_index = u32::from_le_bytes(data[16..20].try_into().unwrap());
    let normal_texture_chunk_index = u32::from_le_bytes(data[20..24].try_into().unwrap());
    let mut off = 24usize;
    let read_f32 = |off: &mut usize| -> std::io::Result<f32> {
        let bytes: [u8; 4] = data
            .get(*off..*off + 4)
            .ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, "material truncado")
            })?
            .try_into()
            .unwrap();
        *off += 4;
        Ok(f32::from_le_bytes(bytes))
    };
    let base_color_factor = [
        read_f32(&mut off)?,
        read_f32(&mut off)?,
        read_f32(&mut off)?,
        read_f32(&mut off)?,
    ];
    let emissive_factor = [
        read_f32(&mut off)?,
        read_f32(&mut off)?,
        read_f32(&mut off)?,
    ];
    let name_len = u16::from_le_bytes(
        data.get(off..off + 2)
            .ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, "material sin nombre")
            })?
            .try_into()
            .unwrap(),
    ) as usize;
    off += 2;
    let name =
        std::str::from_utf8(data.get(off..off + name_len).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "nombre truncado")
        })?)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "nombre utf8 inválido"))?
        .to_string();
    off += name_len;
    // Sufijo v13 opcional: chunks anteriores no lo traen y valen 1.0.
    let normal_scale = data
        .get(off..off + 4)
        .and_then(|bytes| bytes.try_into().ok())
        .map(f32::from_le_bytes)
        .filter(|scale| scale.is_finite())
        .unwrap_or(1.0);
    // Sufijo v14 opcional (mode: u8 + cutoff: f32 tras normal_scale): los
    // chunks v13 no lo traen y valen OPAQUE/0.5 (comportamiento histórico).
    let alpha_mode = data
        .get(off + 4)
        .copied()
        .filter(|mode| *mode <= 2)
        .unwrap_or(0);
    let alpha_cutoff = data
        .get(off + 5..off + 9)
        .and_then(|bytes| bytes.try_into().ok())
        .map(f32::from_le_bytes)
        .filter(|cutoff| cutoff.is_finite())
        .unwrap_or(0.5);
    Ok(MaterialDesc {
        material_index,
        texture_chunk_index,
        metallic_roughness_texture_chunk_index,
        occlusion_texture_chunk_index,
        emissive_texture_chunk_index,
        normal_texture_chunk_index,
        name,
        base_color_factor,
        emissive_factor,
        normal_scale,
        alpha_mode,
        alpha_cutoff,
    })
}
