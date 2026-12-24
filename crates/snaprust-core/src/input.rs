//! Load a local screenshot on a worker. The compositor expects opaque pixels.
use image::{
    ColorType, DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits, RgbaImage,
};
use std::path::Path;

const TOO_LARGE: &str = "图片尺寸过大，请先裁剪图片或降低分辨率。";
const MAX_PIXEL_BYTES: u64 = 256 * 1024 * 1024;

fn png_error(error: ImageError) -> &'static str {
    match error {
        ImageError::Limits(_) => TOO_LARGE,
        _ => "无法读取图片，请选择有效的 PNG 截图。",
    }
}

/// Apply the host's per-axis texture limit while parsing the header. Reserve
/// space for both the decoded buffer and any conversion to RGBA before
/// allocating either. An RGBA8 input reuses its decoded storage.
pub fn open_png(path: &Path, max_side: u32) -> Result<RgbaImage, &'static str> {
    let mut reader = ImageReader::open(path).map_err(|_| "无法打开文件，请检查文件位置和权限。")?;
    reader.set_format(ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(max_side);
    limits.max_image_height = Some(max_side);
    limits.max_alloc = Some(MAX_PIXEL_BYTES);
    reader.limits(limits.clone());

    let mut decoder = reader.into_decoder().map_err(png_error)?;
    limits.reserve(decoder.total_bytes()).map_err(png_error)?;
    if decoder.color_type() != ColorType::Rgba8 {
        let (width, height) = decoder.dimensions();
        limits
            .reserve_buffer(width, height, ColorType::Rgba8)
            .map_err(png_error)?;
    }
    decoder.set_limits(limits).map_err(png_error)?;
    let image = DynamicImage::from_decoder(decoder).map_err(png_error)?;

    // Check original alpha before a 16-bit channel can round up to 255.
    let transparent = match &image {
        DynamicImage::ImageLumaA8(i) => i.pixels().any(|p| p[1] != u8::MAX),
        DynamicImage::ImageLumaA16(i) => i.pixels().any(|p| p[1] != u16::MAX),
        DynamicImage::ImageRgba8(i) => i.pixels().any(|p| p[3] != u8::MAX),
        DynamicImage::ImageRgba16(i) => i.pixels().any(|p| p[3] != u16::MAX),
        _ => false,
    };
    if transparent {
        return Err("此编辑器仅支持不含透明像素的 PNG 截图。");
    }
    Ok(image.into_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};

    #[test]
    fn screenshot_pixels_round_trip_and_unsupported_input_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("区域截图.png");
        let mut pixels = RgbaImage::from_pixel(11, 7, Rgba([19, 88, 222, 255]));
        pixels.save(&path).unwrap();
        assert_eq!(open_png(&path, 11).unwrap(), pixels);
        assert_eq!(open_png(&path, 10).unwrap_err(), TOO_LARGE);
        pixels[(0, 0)][3] = 0;
        pixels.save(&path).unwrap();
        assert!(open_png(&path, 11).is_err());
        std::fs::write(&path, b"not a png").unwrap();
        assert!(open_png(&path, 11).is_err());
    }

    #[test]
    fn height_limit_and_16_bit_transparency_are_checked_before_conversion() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tall.png");
        let pixels = ImageBuffer::from_pixel(1, 12, Rgba([0u16, 0, 0, u16::MAX - 1]));
        pixels.save(&path).unwrap();
        assert_eq!(open_png(&path, 11).unwrap_err(), TOO_LARGE);
        assert!(open_png(&path, 12).unwrap_err().contains("透明"));
    }
}
