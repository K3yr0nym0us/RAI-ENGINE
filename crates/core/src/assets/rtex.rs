//! Textura bakeada `.rtex` — mips finales listos para GPU.

use std::io::{Read, Write};

pub const RTEX_MAGIC: &[u8; 4] = b"RTEX";
/// Versión que escribe [`write_rtex`]. La cabecera no cambia de tamaño respecto
/// a la v1/v2: v2 añadió BC1 (`texture_format` 3) y v3 añade ASTC 6x6
/// (`texture_format` 4, perfil de cook Android).
pub const RTEX_VERSION: u16 = 3;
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
    /// ASTC 6×6 LDR (bloques 6×6 de 16 B, 128 bits). Perfil de cook para
    /// Android. El editor/PC no lo hornea ni el runtime de escritorio lo
    /// sube directo a GPU; se expone por la CLI de cook y se verifica por
    /// inspección del payload.
    Astc6x6Unorm = 4,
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
            // ASTC 6×6: bloque 6×6 de 16 B (128 bits).
            TextureFormat::Astc6x6Unorm => {
                let blocks_x = (width.max(1) as usize).div_ceil(6);
                let blocks_y = (height.max(1) as usize).div_ceil(6);
                blocks_x * blocks_y * 16
            }
        }
    }

    /// Como [`Self::mip_len`], pero devuelve `None` si la aritmética desborda.
    pub fn checked_mip_len(self, width: u32, height: u32) -> Option<usize> {
        match self {
            TextureFormat::Rgba8UnormSrgb => (width as usize)
                .checked_mul(height as usize)?
                .checked_mul(4),
            TextureFormat::Bc7Unorm | TextureFormat::Bc5Unorm => {
                let blocks_x = (width.max(1) as usize).div_ceil(4);
                let blocks_y = (height.max(1) as usize).div_ceil(4);
                blocks_x.checked_mul(blocks_y)?.checked_mul(16)
            }
            TextureFormat::Bc1Unorm => {
                let blocks_x = (width.max(1) as usize).div_ceil(4);
                let blocks_y = (height.max(1) as usize).div_ceil(4);
                blocks_x.checked_mul(blocks_y)?.checked_mul(8)
            }
            TextureFormat::Astc6x6Unorm => {
                let blocks_x = (width.max(1) as usize).div_ceil(6);
                let blocks_y = (height.max(1) as usize).div_ceil(6);
                blocks_x.checked_mul(blocks_y)?.checked_mul(16)
            }
        }
    }

    /// `true` si los mips son bloques comprimidos (BC/ASTC) y no RGBA8.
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
        4 => TextureFormat::Astc6x6Unorm,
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

    if width == 0 || height == 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "dimensiones RTEX inválidas: ancho/alto no puede ser 0",
        ));
    }
    let max_side = super::image_decode::MAX_IMAGE_SIDE;
    if width > max_side || height > max_side {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("dimensiones RTEX inválidas: {width}x{height} supera el límite de {max_side}"),
        ));
    }
    let max_mips = (u32::BITS - width.max(height).leading_zeros()) as usize;
    if mip_count > max_mips {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "mip_count RTEX inválido: {mip_count} supera el máximo {max_mips} para {width}x{height}"
            ),
        ));
    }

    let mut mip_lens = Vec::with_capacity(mip_count);
    let mut total_bytes: u64 = 0;
    let mut w = width;
    let mut h = height;
    for _ in 0..mip_count {
        let byte_len = texture_format.checked_mip_len(w, h).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "tamaño de mip RTEX desborda al calcular",
            )
        })?;
        total_bytes = total_bytes.checked_add(byte_len as u64).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "tamaño total de mips RTEX desborda",
            )
        })?;
        if total_bytes > super::image_decode::MAX_IMAGE_ALLOC_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "tamaño total de mips RTEX excede el límite de {} bytes",
                    super::image_decode::MAX_IMAGE_ALLOC_BYTES
                ),
            ));
        }
        mip_lens.push(byte_len);
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }

    let mut mips = Vec::with_capacity(mip_count);
    for byte_len in mip_lens {
        let mut buf = vec![0u8; byte_len];
        r.read_exact(&mut buf)?;
        mips.push(buf);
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
    fn rtex_roundtrip_astc6x6_uses_block_sizes() {
        let data = RtexData {
            width: 12,
            height: 12,
            texture_format: TextureFormat::Astc6x6Unorm,
            compression_type: CompressionType::None,
            // 12×12 = 2×2 bloques de 16 B; 6×6, 3×3, 1×1 = un bloque cada uno.
            mips: vec![vec![1u8; 64], vec![2u8; 16], vec![3u8; 16], vec![4u8; 16]],
        };
        assert_eq!(TextureFormat::Astc6x6Unorm.mip_len(12, 12), 64);
        assert_eq!(TextureFormat::Astc6x6Unorm.mip_len(6, 6), 16);
        assert_eq!(TextureFormat::Astc6x6Unorm.mip_len(1, 1), 16);
        assert!(TextureFormat::Astc6x6Unorm.is_block_compressed());

        let mut buf = Vec::new();
        write_rtex(&mut buf, &data).unwrap();
        let back = read_rtex(&mut std::io::Cursor::new(buf)).unwrap();
        assert_eq!(back.texture_format, TextureFormat::Astc6x6Unorm);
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

    fn rtex_header(width: u32, height: u32, mip_count: u8, format: u8) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(RTEX_MAGIC);
        buf.extend_from_slice(&RTEX_VERSION.to_le_bytes());
        buf.extend_from_slice(&width.to_le_bytes());
        buf.extend_from_slice(&height.to_le_bytes());
        buf.extend_from_slice(&[mip_count, format, 0, 0, 0]);
        buf
    }

    #[test]
    fn rtex_rejects_zero_dimensions() {
        for (w, h) in [(0u32, 4u32), (4, 0), (0, 0)] {
            let buf = rtex_header(w, h, 1, 0);
            let err = read_rtex(&mut std::io::Cursor::new(buf)).unwrap_err();
            assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
        }
    }

    #[test]
    fn rtex_rejects_oversized_dimensions() {
        let over = super::super::image_decode::MAX_IMAGE_SIDE + 1;
        for (w, h) in [(over, 1u32), (1, over)] {
            let buf = rtex_header(w, h, 1, 0);
            let err = read_rtex(&mut std::io::Cursor::new(buf)).unwrap_err();
            assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
        }
    }

    #[test]
    fn rtex_rejects_mip_count_larger_than_dimensions_allow() {
        // 4x4 permite como máximo 3 mips (4, 2, 1).
        let buf = rtex_header(4, 4, 4, 0);
        let err = read_rtex(&mut std::io::Cursor::new(buf)).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn rtex_accepts_zero_mip_count() {
        let buf = rtex_header(4, 4, 0, 0);
        let back = read_rtex(&mut std::io::Cursor::new(buf)).unwrap();
        assert_eq!(back.width, 4);
        assert_eq!(back.height, 4);
        assert!(back.mips.is_empty());
    }

    #[test]
    fn rtex_rejects_total_mips_over_limit() {
        // 16384x16384 RGBA8: mip0 solo son 1 GiB, por encima del límite de 512 MiB.
        let side = super::super::image_decode::MAX_IMAGE_SIDE;
        let buf = rtex_header(side, side, 1, 0);
        let err = read_rtex(&mut std::io::Cursor::new(buf)).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }
}
