//! Bind the shared compositor to the platform's text renderer.
use crate::{frame::FrozenFrame, platform};
use image::RgbaImage;
pub use snaprust_core::paint::{Mark, Rect, Tool};

fn draw_text(image: &mut RgbaImage, anchor: [f32; 2], mark: &Mark) {
    // Text marks can only be created when the native editor is available.
    let text = platform::SERVICES
        .text
        .as_ref()
        .expect("text mark needs a renderer");
    (text.draw)(image, anchor, mark.font_size(), mark.color, &mark.text);
}

pub fn render(image: &FrozenFrame, crop: Rect, marks: &[Mark]) -> RgbaImage {
    snaprust_core::paint::render(image.pixels(), crop, marks, draw_text)
}

pub fn apply(image: &mut RgbaImage, mark: &Mark, origin: [u32; 2]) {
    snaprust_core::paint::apply(image, mark, origin, draw_text);
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use image::Rgba;

    const PAPER: Rgba<u8> = Rgba([247, 248, 250, 255]);

    #[test]
    fn system_text_uses_top_left_anchor_and_handles_utf8() {
        let mut image = RgbaImage::from_pixel(150, 160, PAPER);
        let label = Mark {
            tool: Tool::Text,
            points: vec![[24., 23.]],
            color: [211, 21, 42],
            width: 2.0,
            text: "Snap\n截图".into(),
        };
        apply(&mut image, &label, [10, 15]);
        let mut lines = [false; 2];
        for (x, y, pixel) in image.enumerate_pixels() {
            if *pixel == PAPER {
                continue;
            }
            assert!(x >= 12 && (6..75).contains(&y), "ink at {x}, {y}");
            assert_eq!(pixel[3], 255);
            if pixel[0] > pixel[2] {
                lines[usize::from(y >= 32)] = true;
            }
        }
        assert_eq!(lines, [true; 2]);
    }
}
