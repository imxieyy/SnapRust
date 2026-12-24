//! Packed DIB interchange. Always publish opaque bottom-up 32-bit BI_RGB.
//! Accept padded 24-bit and 32-bit rows in either direction, including
//! RGBA and BGRA bitfields. Never cast potentially unaligned headers.
use image::{ImageFormat, ImageReader, Limits, RgbaImage};
use std::{borrow::Cow, io::Cursor};

const MAX_SIDE: u32 = 16_384;
const MAX_PIXELS: u64 = 32 * 1024 * 1024;
const HEADER: usize = 40;

fn allowed(w: u32, h: u32) -> bool {
    (1..=MAX_SIDE).contains(&w)
        && (1..=MAX_SIDE).contains(&h)
        && u64::from(w) * u64::from(h) <= MAX_PIXELS
}

pub(super) fn size(image: &RgbaImage) -> Option<usize> {
    let (w, h) = image.dimensions();
    // A local PNG can have a larger pixel budget than a clipboard import.
    (w > 0 && h > 0 && w <= MAX_SIDE && h <= MAX_SIDE).then(|| HEADER + w as usize * h as usize * 4)
}

pub(super) fn write(image: &RgbaImage, out: &mut [u8]) {
    let (w, h) = image.dimensions();
    out[..HEADER].fill(0);
    out[..4].copy_from_slice(&(HEADER as u32).to_le_bytes());
    out[4..8].copy_from_slice(&w.to_le_bytes());
    out[8..12].copy_from_slice(&h.to_le_bytes());
    out[12..16].copy_from_slice(&[1, 0, 32, 0]);
    out[20..24].copy_from_slice(&(w * h * 4).to_le_bytes());
    let stride = w as usize * 4;
    for (src, dst) in image
        .as_raw()
        .rchunks_exact(stride)
        .zip(out[HEADER..].chunks_exact_mut(stride))
    {
        for (pixel, bgr) in src
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst.as_chunks_mut::<4>().0)
        {
            bgr.copy_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
        }
    }
}

pub(super) fn decode_owned(png: bool, bytes: Vec<u8>) -> Option<RgbaImage> {
    decode_buffer(png, Cow::Owned(bytes))
}

#[cfg(test)]
pub(super) fn decode(png: bool, bytes: &[u8]) -> Option<RgbaImage> {
    decode_buffer(png, Cow::Borrowed(bytes))
}

fn decode_buffer(png: bool, buffer: Cow<'_, [u8]>) -> Option<RgbaImage> {
    if !png {
        return decode_dib(buffer);
    }
    let bytes = buffer.as_ref();
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_PIXELS * 4);
    reader.limits(limits.clone());
    let (w, h) = reader.into_dimensions().ok()?;
    if !allowed(w, h) {
        return None;
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    // RGB and grayscale PNGs need a second buffer during RGBA conversion.
    // Release the encoded clipboard snapshot before allocating that buffer.
    drop(buffer);
    let mut image = decoded.into_rgba8();
    // Pins have an opaque source. Flatten transparent pixels against white.
    for pixel in image.pixels_mut() {
        flatten(pixel);
    }
    Some(image)
}

fn flatten(pixel: &mut image::Rgba<u8>) {
    if pixel[3] != 255 {
        let a = u16::from(pixel[3]);
        for c in &mut pixel.0[..3] {
            *c = (255 - ((255 - u16::from(*c)) * a + 127) / 255) as u8;
        }
        pixel[3] = 255;
    }
}

fn decode_dib(bytes: Cow<'_, [u8]>) -> Option<RgbaImage> {
    let field = |i: usize| Some(u32::from_le_bytes(bytes.get(i..i + 4)?.try_into().ok()?));
    let mut offset = field(0)? as usize;
    let w = field(4)?;
    let height = field(8)? as i32;
    let h = height.unsigned_abs();
    if !matches!(offset, 40 | 52 | 56 | 108 | 124) || !allowed(w, h) || field(32)? != 0 {
        return None;
    }
    let step = match field(12)? {
        0x180001 => 3,
        0x200001 => 4,
        _ => return None,
    };
    let [red, blue] = match field(16)? {
        0 => [2, 0],
        3 if step == 4 => {
            // A 40-byte header has three trailing masks. Later headers
            // include them. Only accept disjoint, byte-aligned RGB channels.
            offset = offset.max(52);
            match [field(40)?, field(44)?, field(48)?] {
                [0xff0000, 0xff00, 0xff] => [2, 0],
                [0xff, 0xff00, 0xff0000] => [0, 2],
                _ => return None,
            }
        }
        _ => return None,
    };
    // V5 profiles can change the location of the pixel data.
    if offset == 124 && field(116)? != 0 {
        return None;
    }
    let alpha = if offset >= 56 && step == 4 {
        match field(52)? {
            0 => false,
            0xff000000 => true,
            _ => return None,
        }
    } else {
        false
    };
    let stride = (w as usize * step).next_multiple_of(4);
    let len = (h as usize).checked_mul(stride)?;
    let end = offset.checked_add(len)?;
    if end > bytes.len() {
        return None;
    }
    let rgba = |src: &[u8]| {
        let mut pixel = image::Rgba([src[red], src[1], src[blue], 255]);
        if alpha {
            pixel[3] = src[3];
            flatten(&mut pixel);
        }
        pixel
    };
    if step == 4
        && let Cow::Owned(mut bytes) = bytes
    {
        // Packed 32-bit rows need no expansion. Slide past the header and
        // discard allocator padding before swapping rows in the same buffer.
        bytes.copy_within(offset..end, 0);
        bytes.truncate(len);
        // A tiny bitmap in a huge clipboard block should not pin that block.
        if bytes.capacity() > len.saturating_mul(2).max(4096) {
            bytes.shrink_to_fit();
        }
        if height > 0 {
            let mut rows = bytes.chunks_exact_mut(stride);
            while let (Some(top), Some(bottom)) = (rows.next(), rows.next_back()) {
                top.swap_with_slice(bottom);
            }
        }
        for pixel in bytes.as_chunks_mut::<4>().0 {
            *pixel = rgba(pixel).0;
        }
        return RgbaImage::from_raw(w, h, bytes);
    }
    let pixels = &bytes[offset..end];
    Some(RgbaImage::from_fn(w, h, |x, y| {
        let row = if height > 0 { h - 1 - y } else { y };
        let i = row as usize * stride + x as usize * step;
        rgba(&pixels[i..i + step])
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn dib(bytes: &[u8]) -> Option<RgbaImage> {
        let reference = decode(false, bytes);
        assert_eq!(decode_owned(false, bytes.to_vec()), reference);
        reference
    }

    fn bitfields(header: u32, red: u32, blue: u32) -> Vec<u8> {
        let mut data = vec![0u8; header.max(52) as usize + 4];
        for (i, v) in [
            (0, header),
            (4, 1),
            (8, 1),
            (12, 0x200001),
            (16, 3),
            (40, red),
            (44, 0xff00),
            (48, blue),
        ] {
            data[i..i + 4].copy_from_slice(&v.to_le_bytes());
        }
        data
    }

    #[test]
    fn bitfields_follow_masks_and_only_flatten_explicit_straight_alpha() {
        for header in [40, 52, 56, 108, 124] {
            for (red, blue, pixel) in [
                (0xff0000, 0xff, [255, 120, 0, 0]),
                (0xff, 0xff0000, [0, 120, 255, 0]),
            ] {
                let mut data = bitfields(header, red, blue);
                let i = data.len() - 4;
                data[i..].copy_from_slice(&pixel);
                assert_eq!(dib(&data).unwrap()[(0, 0)], Rgba([0, 120, 255, 255]));
                assert!(dib(&data[..i + 3]).is_none());
                if header >= 56 {
                    data[55] = 0xff;
                    assert_eq!(dib(&data).unwrap()[(0, 0)], Rgba([255; 4]));
                    data[i + 3] = 128;
                    assert_eq!(dib(&data).unwrap()[(0, 0)], Rgba([127, 187, 255, 255]));
                    data[i + 3] = 255;
                    assert_eq!(dib(&data).unwrap()[(0, 0)], Rgba([0, 120, 255, 255]));
                }
            }
        }
    }

    #[test]
    fn bitfields_reject_overlapping_or_partial_channels() {
        for red in [0, 0xff, 0xff00, 0x0f0000, 0xffff00] {
            assert!(dib(&bitfields(40, red, 0xff)).is_none());
        }
        let mut data = bitfields(124, 0xff, 0xff0000);
        for alpha in [0xffu32, 0x0f000000, 0xffff0000] {
            data[52..56].copy_from_slice(&alpha.to_le_bytes());
            assert!(dib(&data).is_none());
        }
    }

    #[test]
    fn owned_dib_reuses_storage_and_discards_header_and_padding() {
        for height in [1i32, 2, 3, -1, -2, -3] {
            for (red, blue) in [(0xff, 0xff0000), (0xff0000, 0xff)] {
                let mut data = bitfields(124, red, blue);
                data[4..8].copy_from_slice(&3u32.to_le_bytes());
                data[8..12].copy_from_slice(&height.to_le_bytes());
                data[55] = 0xff;
                data.truncate(124);
                for y in 0..height.unsigned_abs() as u8 {
                    for a in [0, 128, 255] {
                        data.extend_from_slice(&[23 + y, 99, 220 - y, a]);
                    }
                }
                data.extend_from_slice(&[0xa5; 13]);
                let expected = decode(false, &data).unwrap();
                let ptr = data.as_ptr();
                let actual = decode_owned(false, data).unwrap();
                assert_eq!(actual.as_raw().as_ptr(), ptr);
                assert_eq!(actual.as_raw().len(), 12 * height.unsigned_abs() as usize);
                assert_eq!(actual, expected);
            }
        }
    }

    #[test]
    fn owned_dib_validates_headers_and_pixel_bounds_before_conversion() {
        let data = bitfields(124, 0xff, 0xff0000);
        for end in 0..data.len() {
            assert!(dib(&data[..end]).is_none());
        }
        for (i, value) in [
            (0, 123u32),
            (4, MAX_SIDE + 1),
            (8, i32::MIN as u32),
            (12, 0x200002),
            (16, 1),
            (32, 1),
            (116, 4),
        ] {
            let mut bad = data.clone();
            bad[i..i + 4].copy_from_slice(&value.to_le_bytes());
            assert!(dib(&bad).is_none());
        }
    }

    #[test]
    fn dib_bottom_up_and_padded_top_down_are_equivalent() {
        let image = RgbaImage::from_fn(3, 2, |x, y| Rgba([x as u8, y as u8, 213, 255]));
        let mut data = vec![0; size(&image).unwrap()];
        write(&image, &mut data);
        assert_eq!(dib(&data).unwrap(), image);
        let owned = data.clone();
        let ptr = owned.as_ptr();
        let decoded = decode_owned(false, owned).unwrap();
        assert_eq!(decoded.as_raw().as_ptr(), ptr);
        assert_eq!(&data[40..44], &[213, 1, 0, 255]);
        data[8..12].copy_from_slice(&(-2i32).to_le_bytes());
        data[14] = 24;
        for y in 0..2 {
            for x in 0..3 {
                let i = 40 + y * 12 + x * 3;
                data[i..i + 3].copy_from_slice(&[213, y as u8, x as u8]);
            }
        }
        assert_eq!(dib(&data).unwrap(), image);
        for end in 0..data.len() {
            assert!(dib(&data[..end]).is_none());
        }
        for i in [0, 4, 8, 12, 16, 32] {
            let mut bad = data.clone();
            // A height of -1 is a valid one-row top-down DIB.
            bad[i..i + 4].copy_from_slice(&i32::MIN.to_le_bytes());
            assert!(dib(&bad).is_none());
        }
    }

    #[test]
    fn owned_rgb_png_converts_without_alpha() {
        let mut bytes = Cursor::new(Vec::new());
        image::RgbImage::from_pixel(11, 3, image::Rgb([0, 120, 255]))
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        let decoded = decode_owned(true, bytes.into_inner()).unwrap();
        assert_eq!(
            decoded,
            RgbaImage::from_pixel(11, 3, Rgba([0, 120, 255, 255]))
        );
    }

    #[test]
    fn png_alpha_is_flattened_and_invalid_payload_rejected() {
        let mut bytes = Cursor::new(Vec::new());
        RgbaImage::from_pixel(3, 1, Rgba([0, 120, 255, 128]))
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        assert_eq!(
            decode(true, bytes.get_ref()).unwrap()[(0, 0)],
            Rgba([127, 187, 255, 255])
        );
        assert_eq!(
            decode(true, bytes.get_ref()),
            decode_owned(true, bytes.into_inner())
        );
        assert!(decode(true, b"not a png").is_none());
    }
}
