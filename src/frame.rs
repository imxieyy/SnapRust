//! Desktop ownership of screenshot pixels. The core reads either backing
//! in place. The compositor and native providers may independently retain it.
#[cfg(target_os = "macos")]
use crate::platform::Surface;
use crate::{paint::Rect, ui};
use gpui::RenderImage;
use image::{Rgba, RgbaImage};
use snaprust_core::frame::BgraFrame;
use std::sync::Arc;

#[derive(Clone)]
enum Backing {
    #[cfg(target_os = "macos")]
    Surface(Arc<Surface>),
    Texture(Arc<RenderImage>),
}

impl AsRef<[u8]> for Backing {
    fn as_ref(&self) -> &[u8] {
        match self {
            #[cfg(target_os = "macos")]
            Self::Surface(surface) => surface.bytes(),
            Self::Texture(texture) => texture.as_bytes(0).expect("missing capture frame"),
        }
    }
}

/// Clones share the immutable surface or texture, including the original stride.
#[derive(Clone)]
pub struct FrozenFrame(BgraFrame<Backing>);

impl From<RgbaImage> for FrozenFrame {
    fn from(image: RgbaImage) -> Self {
        let (width, height) = image.dimensions();
        Self::from_texture(width, height, ui::texture(image))
    }
}

impl FrozenFrame {
    fn from_texture(width: u32, height: u32, texture: Arc<RenderImage>) -> Self {
        let backing = Backing::Texture(texture);
        Self(
            BgraFrame::new(backing, width, height, width as usize * 4)
                .expect("GPUI texture has packed BGRA rows"),
        )
    }

    pub fn from_bgra(width: u32, height: u32, pixels: Vec<u8>) -> Option<Self> {
        let image = RgbaImage::from_raw(width, height, pixels)?;
        Some(Self::from_texture(width, height, ui::bgra_texture(image)))
    }

    #[cfg(target_os = "macos")]
    pub fn from_surface(surface: Surface) -> Self {
        let (width, height) = surface.dimensions();
        let stride = surface.stride();
        Self(
            BgraFrame::new(Backing::Surface(Arc::new(surface)), width, height, stride)
                .expect("surface layout was validated at capture"),
        )
    }

    pub fn with_origin(self, origin: [u32; 2]) -> Self {
        Self(self.0.with_origin(origin))
    }

    pub fn bounds(&self) -> Rect {
        self.0.bounds()
    }

    /// A recapture can have exactly the same dimensions and different pixels.
    pub(crate) fn same_source(&self, other: &Self) -> bool {
        self.bounds() == other.bounds()
            && match (self.0.storage(), other.0.storage()) {
                (Backing::Texture(a), Backing::Texture(b)) => Arc::ptr_eq(a, b),
                #[cfg(target_os = "macos")]
                (Backing::Surface(a), Backing::Surface(b)) => Arc::ptr_eq(a, b),
                #[cfg(target_os = "macos")]
                _ => false,
            }
    }

    pub fn local_rect(&self, crop: Rect) -> Option<Rect> {
        self.0.local_rect(crop)
    }

    #[cfg(target_os = "macos")]
    pub fn surface(&self) -> Option<&Arc<Surface>> {
        match self.0.storage() {
            Backing::Surface(surface) => Some(surface),
            Backing::Texture(_) => None,
        }
    }

    pub fn texture(&self) -> Option<Arc<RenderImage>> {
        match self.0.storage() {
            #[cfg(target_os = "macos")]
            Backing::Surface(_) => None,
            Backing::Texture(texture) => Some(texture.clone()),
        }
    }

    #[cfg(target_os = "macos")]
    /// If native presentation fails, repack once and release the old surface.
    pub fn use_texture(&mut self) {
        if self.surface().is_none() {
            return;
        }
        let [x, y, w, h] = self.bounds();
        *self = Self::from_bgra(w, h, self.0.packed_bgra())
            .expect("packed frame has one BGRA value per pixel")
            .with_origin([x, y]);
    }

    #[cfg(any(test, target_os = "macos"))]
    pub fn stride(&self) -> usize {
        self.0.stride()
    }

    #[cfg(target_os = "macos")]
    pub fn width(&self) -> u32 {
        self.0.width()
    }

    #[cfg(any(test, target_os = "macos"))]
    pub fn height(&self) -> u32 {
        self.0.height()
    }

    pub(crate) fn pixels(&self) -> &BgraFrame<impl AsRef<[u8]>> {
        &self.0
    }

    pub fn get_pixel(&self, x: u32, y: u32) -> Rgba<u8> {
        self.0.get_pixel(x, y)
    }

    #[cfg(any(test, all(target_os = "macos", feature = "visual-test")))]
    pub fn region(&self, crop: Rect) -> RgbaImage {
        self.0.region(crop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_bgra_reuses_the_buffer_and_exports_rgba() {
        let pixels = vec![7, 43, 192, 255, 181, 100, 0, 255];
        let original = pixels.as_ptr();
        let frame = FrozenFrame::from_bgra(1, 2, pixels).unwrap();
        assert_eq!(
            original,
            frame.texture().unwrap().as_bytes(0).unwrap().as_ptr()
        );
        assert_eq!(frame.get_pixel(0, 0), Rgba([192, 43, 7, 255]));
        assert_eq!(frame.region([0, 1, 1, 1])[(0, 0)], Rgba([0, 100, 181, 255]));
        assert!(FrozenFrame::from_bgra(1, 2, vec![0; 7]).is_none());
    }

    #[test]
    fn single_allocation_preserves_every_channel_and_the_last_row() {
        let raw = RgbaImage::from_fn(37, 13, |x, y| Rgba([x as u8, 177, y as u8, (x + y) as u8]));
        let expected = raw.clone();
        let original = raw.as_ptr();
        let frame = FrozenFrame::from(raw);
        assert_eq!(
            original,
            frame.texture().unwrap().as_bytes(0).unwrap().as_ptr()
        );
        assert_eq!(frame.region([0, 0, 37, 13]), expected);
        for (x, y, px) in expected.enumerate_pixels() {
            assert_eq!(*px, frame.get_pixel(x, y));
        }
        assert_eq!(frame.region([36, 12, 8, 9]).dimensions(), (1, 1));
        assert!(frame.region([u32::MAX, 0, 42, 1]).is_empty());
    }
}
