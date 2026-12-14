//! Port dari 9router `open-sse/executors/chatgpt-web/imageSniff.js` (93 baris).
//!
//! Sniffing format + dimensi gambar untuk validasi attachment chatgpt-web.
//! `Buffer.readUInt16/32LE/BE` JS diganti pembacaan byte manual persis asal.

#![allow(dead_code)]

/// `MAX_IMAGE_DECODE_EDGE` asal.
pub const MAX_IMAGE_DECODE_EDGE: u32 = 11264;
/// `MAX_IMAGE_PIXELS` asal.
pub const MAX_IMAGE_PIXELS: u64 = 40 * 1000 * 1000;

/// Dimensi gambar hasil sniff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageDimensions {
    pub width: u32,
    pub height: u32,
}

fn u32_be(bytes: &[u8], offset: usize) -> u32 {
    ((bytes[offset] as u32) << 24)
        | ((bytes[offset + 1] as u32) << 16)
        | ((bytes[offset + 2] as u32) << 8)
        | (bytes[offset + 3] as u32)
}

fn u16_be(bytes: &[u8], offset: usize) -> u16 {
    ((bytes[offset] as u16) << 8) | (bytes[offset + 1] as u16)
}

fn u16_le(bytes: &[u8], offset: usize) -> u16 {
    (bytes[offset] as u16) | ((bytes[offset + 1] as u16) << 8)
}

fn u32_le(bytes: &[u8], offset: usize) -> u32 {
    (bytes[offset] as u32)
        | ((bytes[offset + 1] as u32) << 8)
        | ((bytes[offset + 2] as u32) << 16)
        | ((bytes[offset + 3] as u32) << 24)
}

fn ascii_at(bytes: &[u8], offset: usize, len: usize) -> Option<&str> {
    bytes.get(offset..offset + len).and_then(|slice| std::str::from_utf8(slice).ok())
}

fn png_dimensions(bytes: &[u8]) -> Option<ImageDimensions> {
    if bytes.len() < 24 {
        return None;
    }
    if u32_be(bytes, 0) != 0x8950_4e47 {
        return None;
    }
    Some(ImageDimensions {
        width: u32_be(bytes, 16),
        height: u32_be(bytes, 20),
    })
}

fn gif_dimensions(bytes: &[u8]) -> Option<ImageDimensions> {
    if bytes.len() < 10 {
        return None;
    }
    if ascii_at(bytes, 0, 3) != Some("GIF") {
        return None;
    }
    Some(ImageDimensions {
        width: u16_le(bytes, 6) as u32,
        height: u16_le(bytes, 8) as u32,
    })
}

fn webp_dimensions(bytes: &[u8]) -> Option<ImageDimensions> {
    if bytes.len() < 30 {
        return None;
    }
    if ascii_at(bytes, 0, 4) != Some("RIFF") || ascii_at(bytes, 8, 4) != Some("WEBP") {
        return None;
    }
    let chunk = ascii_at(bytes, 12, 4)?;
    if chunk == "VP8X" {
        if bytes.len() < 30 {
            return None;
        }
        let width = 1 + ((bytes[24] as u32)
            | ((bytes[25] as u32) << 8)
            | ((bytes[26] as u32) << 16));
        let height = 1 + ((bytes[27] as u32)
            | ((bytes[28] as u32) << 8)
            | ((bytes[29] as u32) << 16));
        return Some(ImageDimensions { width, height });
    }
    if chunk == "VP8 " {
        if bytes.len() < 30 {
            return None;
        }
        return Some(ImageDimensions {
            width: (u16_le(bytes, 26) & 0x3fff) as u32,
            height: (u16_le(bytes, 28) & 0x3fff) as u32,
        });
    }
    if chunk == "VP8L" {
        if bytes.len() < 25 {
            return None;
        }
        let b = u32_le(bytes, 21);
        let width = (b & 0x3fff) + 1;
        let height = ((b >> 14) & 0x3fff) + 1;
        return Some(ImageDimensions { width, height });
    }
    None
}

fn jpeg_dimensions(bytes: &[u8]) -> Option<ImageDimensions> {
    if bytes.len() < 4 || bytes[0] != 0xff || bytes[1] != 0xd8 {
        return None;
    }
    let mut offset = 2usize;
    while offset + 9 < bytes.len() {
        if bytes[offset] != 0xff {
            offset += 1;
            continue;
        }
        let marker = bytes[offset + 1];
        let is_sof = (0xc0..=0xc3).contains(&marker)
            || (0xc5..=0xc7).contains(&marker)
            || (0xc9..=0xcb).contains(&marker)
            || (0xcd..=0xcf).contains(&marker);
        if is_sof {
            return Some(ImageDimensions {
                height: u16_be(bytes, offset + 5) as u32,
                width: u16_be(bytes, offset + 7) as u32,
            });
        }
        if marker == 0xd8 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            offset += 2;
            continue;
        }
        offset += 2 + u16_be(bytes, offset + 2) as usize;
    }
    None
}

/// `sniffImageFormat(bytes)` — `"png" | "jpeg" | "gif" | "webp"` atau `None`.
pub fn sniff_image_format(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 8 && u32_be(bytes, 0) == 0x8950_4e47 {
        return Some("png");
    }
    if bytes.len() >= 3 && bytes[0] == 0xff && bytes[1] == 0xd8 {
        return Some("jpeg");
    }
    if bytes.len() >= 3 && ascii_at(bytes, 0, 3) == Some("GIF") {
        return Some("gif");
    }
    if bytes.len() >= 12
        && ascii_at(bytes, 0, 4) == Some("RIFF")
        && ascii_at(bytes, 8, 4) == Some("WEBP")
    {
        return Some("webp");
    }
    None
}

/// `sniffImageDimensions(bytes)` — `None` bila tidak terdekode/didukung.
pub fn sniff_image_dimensions(bytes: &[u8]) -> Option<ImageDimensions> {
    png_dimensions(bytes)
        .or_else(|| jpeg_dimensions(bytes))
        .or_else(|| gif_dimensions(bytes))
        .or_else(|| webp_dimensions(bytes))
}

pub fn module_name() -> &'static str {
    "open-sse/executors/chatgpt-web/imageSniff.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniff_formats_and_dimensions() {
        let mut png = vec![0u8; 24];
        png[0..4].copy_from_slice(&0x8950_4e47u32.to_be_bytes());
        png[16..20].copy_from_slice(&640u32.to_be_bytes());
        png[20..24].copy_from_slice(&480u32.to_be_bytes());
        assert_eq!(sniff_image_format(&png), Some("png"));
        assert_eq!(
            sniff_image_dimensions(&png),
            Some(ImageDimensions { width: 640, height: 480 })
        );

        let mut gif = Vec::new();
        gif.extend_from_slice(b"GIF89a");
        gif.extend_from_slice(&320u16.to_le_bytes());
        gif.extend_from_slice(&200u16.to_le_bytes());
        assert_eq!(sniff_image_format(&gif), Some("gif"));
        assert_eq!(
            sniff_image_dimensions(&gif),
            Some(ImageDimensions { width: 320, height: 200 })
        );

        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xc0, 0x00, 0x11, 0x08, 0x01, 0x00, 0x02, 0x00];
        jpeg.extend_from_slice(&[0u8; 8]);
        assert_eq!(sniff_image_format(&jpeg), Some("jpeg"));
        assert_eq!(
            sniff_image_dimensions(&jpeg),
            Some(ImageDimensions { width: 512, height: 256 })
        );
        assert_eq!(sniff_image_format(&[1, 2, 3]), None);
    }
}
