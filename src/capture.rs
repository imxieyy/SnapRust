//! Image and display metadata shared by the capture, editor and pin paths.
#[cfg(target_os = "macos")]
use crate::platform;
use crate::{frame::FrozenFrame, paint::Rect};
#[cfg(any(test, target_os = "macos"))]
use image::RgbaImage;
pub use snaprust_core::Picture;

/// Frozen pixels and their position on one display.
/// Window bounds are in pixels, frontmost first, in top-left coordinates.
pub struct Capture {
    pub image: FrozenFrame,
    /// Native display identity. Zero is reserved for local images, recovered captures and samples.
    pub display: crate::platform::ScreenId,
    /// Full display size in source pixels, even when only a region is frozen.
    pub screen_pixels: [u32; 2],
    /// Logical display dimensions in points. The two axes can scale independently.
    pub points: [f64; 2],
    pub windows: Vec<Rect>,
    pub practice: bool,
}

impl Capture {
    #[cfg(target_os = "macos")]
    pub fn display_matches(&self, cx: &gpui::App) -> bool {
        cx.find_display(gpui::DisplayId::new(self.display.into()))
            .is_some_and(|screen| {
                let dims = screen.bounds().size;
                [dims.width.to_f64(), dims.height.to_f64()] == self.points
            })
    }

    #[cfg(target_os = "macos")]
    pub fn practice_on_primary(cx: &gpui::App) -> Option<Self> {
        let screen = cx.primary_display()?;
        let size = screen.bounds().size;
        Some(Self::practice(
            u64::from(screen.id()) as u32,
            [size.width.to_f64(), size.height.to_f64()],
        ))
    }

    #[cfg(target_os = "macos")]
    pub fn practice(display: u32, points: [f64; 2]) -> Self {
        let mut image = RgbaImage::new(1920, 1200);
        platform::draw_sample(&mut image);
        Self {
            screen_pixels: [image.width(), image.height()],
            image: image.into(),
            display,
            points,
            windows: vec![[384, 180, 1152, 720]],
            practice: true,
        }
    }

    pub fn is_file(&self) -> bool {
        self.display == 0 && !self.practice
    }

    pub fn full(&self) -> Rect {
        let [width, height] = self.screen_pixels;
        [0, 0, width, height]
    }

    /// Crop coordinates already include the offset within the display.
    /// Only convert from display pixels to display-local logical points.
    pub fn place(&self, [x, y, w, h]: Rect) -> [f64; 4] {
        let sx = self.points[0] / f64::from(self.screen_pixels[0]);
        let sy = self.points[1] / f64::from(self.screen_pixels[1]);
        [x as f64 * sx, y as f64 * sy, w as f64 * sx, h as f64 * sy]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_uses_display_points() {
        let shot = Capture {
            image: RgbaImage::new(200, 120).into(),
            screen_pixels: [200, 120],
            points: [100., 60.],
            display: 1,
            practice: false,
            windows: vec![],
        };
        assert_eq!(shot.place([50, 20, 60, 80]), [25., 10., 30., 40.]);
    }

    #[test]
    fn retina_region_pin_uses_display_scale_and_preserves_half_points() {
        let shot = Capture {
            image: FrozenFrame::from(RgbaImage::new(201, 121)).with_origin([1241, 719]),
            screen_pixels: [2940, 1912],
            points: [1470., 956.],
            display: 2,
            practice: false,
            windows: vec![],
        };
        assert_eq!(shot.full(), [0, 0, 2940, 1912]);
        assert_eq!(shot.place(shot.image.bounds()), [620.5, 359.5, 100.5, 60.5]);
        assert_eq!(shot.place([1250, 720, 55, 44]), [625., 360., 27.5, 22.]);
    }

    #[test]
    fn region_export_matches_full_frame_for_the_same_annotation() {
        use crate::paint::{self, Mark, Tool};
        use image::Rgba;

        let full = FrozenFrame::from(RgbaImage::from_fn(80, 60, |x, y| {
            Rgba([x as u8, y as u8, 91, 255])
        }));
        let region = FrozenFrame::from(full.region([17, 11, 37, 25])).with_origin([17, 11]);
        let crop = [20, 15, 31, 18];
        let marks = [Mark {
            tool: Tool::Cover,
            points: vec![[25., 19.], [41., 27.]],
            color: [20, 25, 38],
            width: 1.,
            text: String::new(),
        }];
        let output = paint::render(&region, crop, &marks);
        assert_eq!(output, paint::render(&full, crop, &marks));
        assert_eq!(output[(0, 0)], Rgba([20, 15, 91, 255]));
        assert_eq!(output[(5, 4)], Rgba([20, 25, 38, 255]));
    }
}
