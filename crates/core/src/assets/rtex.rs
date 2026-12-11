//! Textura bakeada `.rtex` — mips finales listos para GPU.

use std::io::{Read, Write};

pub const RTEX_MAGIC: &[u8; 4] = b"RTEX";
/// Versión que escribe [`write_rtex`]. La cabecera no cambia de tamaño respecto
/// a la v1: la v2 solo añade el `texture_format` 3 (BC1), que la v1 nunca
/// escribió (los ids 3..5 estaban retirados del formato).
pub const RTEX_VERSION: u16 = 2;
/// Versión más antigua que [`read_rtex`] sigue aceptando.
pub const RTEX_VERSION_MIN: u16 = 1;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureFormat {
    Rgba8UnormSrgb = 0,
    /// BC7 (bloques 4×4 de 16 B). Los mips del `.rtex` son bloques, no RGBA.
    Bc7Unorm = 1,
    /// BC5 (bloques 4×4 de 16 B, dos canales). Solo para normal maps: la `z` se
    /// reconstruye al decodificar.
    Bc5Unorm = 2,
    /// BC1/DXT1 (bloques 4×4 de 8 B, 4 bpp, sin canal alfa útil). Perfil de
    /// cook/build para texturas opacas donde BC7 no compensa; el editor nunca
    /// lo escribe en el `.raiasset` (hornea BC7/BC5/RGBA8).
    Bc1Unorm = 3,
}

impl TextureFormat {
    /// Bytes que ocupa un mip de `width`×`height` en este formato.
    pub fn mip_len(self, width: u32, height: u32) -> usize {
        match self {
            TextureFormat::Rgba8UnormSrgb => (width as usize) * (height as usize) * 4,
            // BC7 y BC5 comparten bloque: 4×4 texels en 16 B (8 bpp).
            TextureFormat::Bc7Unorm | TextureFormat::Bc5Unorm => {
                let blocks_x = (width.max(1) as usize).div_ceil(4);
                let blocks_y = (height.max(1) as usize).div_ceil(4);
                blocks_x * blocks_y * 16
            }
            // BC1: bloque 4×4 de 8 B (4 bpp).
            TextureFormat::Bc1Unorm => {
                let blocks_x = (width.max(1) as usize).div_ceil(4);
                let blocks_y = (height.max(1) as usize).div_ceil(4);
                blocks_x * blocks_y * 8
            }
        }
    }

    /// `true` si los mips son bloques BC (BC1/BC5/BC7) y no RGBA8.
    pub fn is_block_compressed(self) -> bool {
        !matches!(self, TextureFormat::Rgba8UnormSrgb)
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompressionType {
    None = 0,
}

#[derive(Clone, Debug)]
pub struct RtexData {
    pub width: u32,
    pub height: u32,
    pub texture_format: TextureFormat,
    pub compression_type: CompressionType,
    /// mip0 .. mipN consecutivos, en el formato de `texture_format` (RGBA8 o
    /// bloques BC1/BC5/BC7), cada uno con `texture_format.mip_len(w, h)`.
    pub mips: Vec<Vec<u8>>,
}

/// Cabecera fija de un `.rtex`: magic(4) + versión(2) + ancho(4) + alto(4) + meta(5).
const RTEX_HEADER_SIZE: usize = 19;

/// Tamaño exacto que ocupa `data` al escribirla con [`write_rtex`]. Permite
/// calcular el directorio de `.raiasset` sin materializar el bloque en memoria.
pub fn rtex_encoded_len(data: &RtexData) -> usize {
    RTEX_HEADER_SIZE + data.mips.iter().map(Vec::len).sum::<usize>()
}

pub fn write_rtex(w: &mut impl Write, data: &RtexData) -> std::io::Result<()> {
    w.write_all(RTEX_MAGIC)?;
    w.write_all(&RTEX_VERSION.to_le_bytes())?;
    w.write_all(&data.width.to_le_bytes())?;
    w.write_all(&data.height.to_le_bytes())?;
    let mip_count = u8::try_from(data.mips.len())
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "demasiados mips"))?;
    w.write_all(&[mip_count])?;
    w.write_all(&[data.texture_format as u8])?;
    w.write_all(&[data.compression_type as u8])?;
    // 2 bytes reservados — read_rtex consume los 5 bytes (mip_count + format + compression + reserved[2]).
    w.write_all(&[0u8; 2])?;
    for mip in &data.mips {
        w.write_all(mip)?;
    }
    Ok(())
}

pub fn read_rtex(r: &mut impl Read) -> std::io::Result<RtexData> {
    let mut magic = [0u8; 4];
    r.read_exact(&mut magic)?;
    if &magic != RTEX_MAGIC {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "magic RTEX inválido",
        ));
    }
    let mut ver = [0u8; 2];
    r.read_exact(&mut ver)?;
    let version = u16::from_le_bytes(ver);
    if !(RTEX_VERSION_MIN..=RTEX_VERSION).contains(&version) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("versión RTEX no soportada: {version}"),
        ));
    }
    let mut u32buf = [0u8; 4];
    r.read_exact(&mut u32buf)?;
    let width = u32::from_le_bytes(u32buf);
    r.read_exact(&mut u32buf)?;
    let height = u32::from_le_bytes(u32buf);
    let mut meta = [0u8; 5];
    r.read_exact(&mut meta)?;
    let mip_count = meta[0] as usize;
    let texture_format = match meta[1] {
        0 => TextureFormat::Rgba8UnormSrgb,
        1 => TextureFormat::Bc7Unorm,
        2 => TextureFormat::Bc5Unorm,
        3 => TextureFormat::Bc1Unorm,
        other => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("texture_format desconocido: {other}"),
            ));
        }
    };
    let compression_type = match meta[2] {
        0 => CompressionType::None,
        other => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("compression_type desconocido: {other}"),
            ));
        }
    };

    let mut mips = Vec::with_capacity(mip_count);
    let mut w = width;
    let mut h = height;
    for _ in 0..mip_count {
        let byte_len = texture_format.mip_len(w, h);
        let mut buf = vec![0u8; byte_len];
        r.read_exact(&mut buf)?;
        mips.push(buf);
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }

    Ok(RtexData {
        width,
        height,
        texture_format,
        compression_type,
        mips,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rtex_roundtrip_bc7_uses_block_sizes() {
        let data = RtexData {
            width: 8,
            height: 8,
            texture_format: TextureFormat::Bc7Unorm,
            compression_type: CompressionType::None,
            // 8×8 = 2×2 bloques; 4×4, 2×2 y 1×1 = un bloque cada uno.
            mips: vec![vec![7u8; 64], vec![8u8; 16], vec![9u8; 16], vec![10u8; 16]],
        };
        assert_eq!(TextureFormat::Bc7Unorm.mip_len(8, 8), 64);
        assert_eq!(TextureFormat::Bc7Unorm.mip_len(2, 2), 16);

        let mut buf = Vec::new();
        write_rtex(&mut buf, &data).unwrap();
        assert_eq!(buf.len(), rtex_encoded_len(&data));

        let back = read_rtex(&mut std::io::Cursor::new(buf)).unwrap();
        assert_eq!(back.texture_format, TextureFormat::Bc7Unorm);
        assert_eq!(back.mips.len(), 4);
        assert_eq!(back.mips[1], vec![8u8; 16]);
        assert_eq!(back.mips[3], vec![10u8; 16]);
    }

    #[test]
    fn rtex_roundtrip_bc5_uses_block_sizes() {
        let data = RtexData {
            width: 8,
            height: 8,
            texture_format: TextureFormat::Bc5Unorm,
            compression_type: CompressionType::None,
            // Mismo reparto de bloques que BC7: 2×2, luego 1×1 por mip.
            mips: vec![vec![3u8; 64], vec![4u8; 16], vec![5u8; 16], vec![6u8; 16]],
        };
        // BC5 tiene el bloque de 16 B y, por tanto, el mismo tamaño de mip.
        assert_eq!(TextureFormat::Bc5Unorm.mip_len(8, 8), 64);
        assert_eq!(TextureFormat::Bc5Unorm.mip_len(1, 1), 16);
        assert_eq!(
            TextureFormat::Bc5Unorm.mip_len(8, 8),
            TextureFormat::Bc7Unorm.mip_len(8, 8)
        );

        let mut buf = Vec::new();
        write_rtex(&mut buf, &data).unwrap();
        assert_eq!(buf.len(), rtex_encoded_len(&data));

        let back = read_rtex(&mut std::io::Cursor::new(buf)).unwrap();
        assert_eq!(back.texture_format, TextureFormat::Bc5Unorm);
        assert_eq!(back.mips.len(), 4);
        assert_eq!(back.mips[1], vec![4u8; 16]);
        assert_eq!(back.mips[3], vec![6u8; 16]);
    }

    #[test]
    fn rtex_roundtrip() {
        let mut mip0 = vec![255u8; 64];
        mip0[0..4].copy_from_slice(&[15, 15, 15, 255]);
        let data = RtexData {
            width: 4,
            height: 4,
            texture_format: TextureFormat::Rgba8UnormSrgb,
            compression_type: CompressionType::None,
            mips: vec![mip0, vec![128u8; 16]],
        };
        let mut buf = Vec::new();
        write_rtex(&mut buf, &data).unwrap();
        let mut cursor = std::io::Cursor::new(buf);
        let back = read_rtex(&mut cursor).unwrap();
        assert_eq!(back.width, 4);
        assert_eq!(back.mips.len(), 2);
        assert_eq!(back.mips[0].len(), 64);
        assert_eq!(&back.mips[0][0..4], &[15, 15, 15, 255]);
    }

    #[test]
    fn rtex_roundtrip_bc1_uses_block_sizes() {
        let data = RtexData {
            width: 8,
            height: 8,
            texture_format: TextureFormat::Bc1Unorm,
            compression_type: CompressionType::None,
            // 8×8 = 2×2 bloques de 8 B; 4×4, 2×2 y 1×1 = un bloque cada uno.
            mips: vec![vec![7u8; 32], vec![8u8; 8], vec![9u8; 8], vec![10u8; 8]],
        };
        assert_eq!(TextureFormat::Bc1Unorm.mip_len(8, 8), 32);
        assert_eq!(TextureFormat::Bc1Unorm.mip_len(2, 2), 8);
        assert!(TextureFormat::Bc1Unorm.is_block_compressed());
        assert!(!TextureFormat::Rgba8UnormSrgb.is_block_compressed());

        let mut buf = Vec::new();
        write_rtex(&mut buf, &data).unwrap();
        assert_eq!(u16::from_le_bytes([buf[4], buf[5]]), RTEX_VERSION);

        let back = read_rtex(&mut std::io::Cursor::new(buf)).unwrap();
        assert_eq!(back.texture_format, TextureFormat::Bc1Unorm);
        assert_eq!(back.mips, data.mips);
    }

    #[test]
    fn rtex_reads_version_1_files() {
        // Cabecera v1 escrita a mano (mismo layout): los `.raiasset` actuales
        // llevan versión 1 y deben seguir leyendo igual tras el salto a v2.
        let mut buf = Vec::new();
        buf.extend_from_slice(RTEX_MAGIC);
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&4u32.to_le_bytes());
        buf.extend_from_slice(&4u32.to_le_bytes());
        buf.extend_from_slice(&[2, 1, 0, 0, 0]); // 2 mips BC7, compression 0
        buf.extend_from_slice(&[7u8; 16]);
        buf.extend_from_slice(&[8u8; 16]);

        let back = read_rtex(&mut std::io::Cursor::new(buf)).unwrap();
        assert_eq!(back.texture_format, TextureFormat::Bc7Unorm);
        assert_eq!(back.mips, vec![vec![7u8; 16], vec![8u8; 16]]);
    }
}
