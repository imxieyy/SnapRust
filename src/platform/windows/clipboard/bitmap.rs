//! Publish opaque, bottom-up 32-bit BI_RGB snapshots for Windows clients.
use image::RgbaImage;

const MAX_SIDE: u32 = 16_384;
const HEADER: usize = 40;

pub(super) fn size(image: &RgbaImage) -> Option<usize> {
    let (w, h) = image.dimensions();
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

// Inspect only the two formats SnapRust publishes from generated test data.
// HGLOBAL blocks may have extra allocator padding after the bitmap.
#[cfg(test)]
pub(super) fn matches_output(png: bool, data: &[u8], expected: &RgbaImage) -> bool {
    if png {
        return image::load_from_memory_with_format(data, image::ImageFormat::Png)
            .is_ok_and(|decoded| decoded.into_rgba8() == *expected);
    }
    let Some(bytes) = size(expected).and_then(|len| data.get(..len)) else {
        return false;
    };
    let (w, h) = expected.dimensions();
    if bytes[..4] != (HEADER as u32).to_le_bytes()
        || bytes[4..8] != w.to_le_bytes()
        || bytes[8..12] != h.to_le_bytes()
        || bytes[12..20] != [1, 0, 32, 0, 0, 0, 0, 0]
        || bytes[20..24] != (w * h * 4).to_le_bytes()
    {
        return false;
    }
    expected.enumerate_pixels().all(|(x, y, pixel)| {
        let offset = HEADER + ((h - 1 - y) * w + x) as usize * 4;
        bytes[offset..offset + 4] == [pixel[2], pixel[1], pixel[0], 255]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bottom_up_dib_uses_bgra_pixels_and_opaque_alpha() {
        let image = RgbaImage::from_fn(3, 2, |x, y| image::Rgba([x as u8, y as u8, 213, 0]));
        let mut bytes = vec![0; size(&image).unwrap()];
        write(&image, &mut bytes);
        assert_eq!(&bytes[HEADER..HEADER + 4], &[213, 1, 0, 255]);
        assert!(matches_output(false, &bytes, &image));
        assert!(!matches_output(false, &bytes[..bytes.len() - 1], &image));
        assert_eq!(size(&RgbaImage::new(0, 1)), None);
        assert_eq!(size(&RgbaImage::new(1, MAX_SIDE + 1)), None);
    }
}
