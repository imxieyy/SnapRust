//! Immutable BGRA rows, indexed by display pixels. The storage may be an
//! owned buffer, a borrowed slice, a texture or a read-locked native surface.
use crate::{paint::Rect, selection};
use image::{Rgba, RgbaImage};

#[derive(Clone)]
pub struct BgraFrame<S> {
    storage: S,
    origin: [u32; 2],
    width: u32,
    height: u32,
    stride: usize,
}

impl<S: AsRef<[u8]>> BgraFrame<S> {
    /// Stride counts bytes per row, including any padding. Validate it
    /// once, before any sampling or clipping uses the backing storage.
    pub fn new(storage: S, width: u32, height: u32, stride: usize) -> Option<Self> {
        let row_bytes = (width as usize).checked_mul(4)?;
        if stride < row_bytes
            || !stride.is_multiple_of(4)
            || stride.checked_mul(height as usize)? > storage.as_ref().len()
        {
            return None;
        }
        Some(Self {
            storage,
            origin: [0, 0],
            width,
            height,
            stride,
        })
    }

    pub fn storage(&self) -> &S {
        &self.storage
    }

    pub fn with_origin(mut self, origin: [u32; 2]) -> Self {
        self.origin = origin;
        self
    }

    pub fn bounds(&self) -> Rect {
        [self.origin[0], self.origin[1], self.width, self.height]
    }

    /// Translate display pixels into buffer coordinates. A selection that
    /// extends past any edge needs a new capture before it can be exported.
    pub fn local_rect(&self, [x, y, w, h]: Rect) -> Option<Rect> {
        let x = x.checked_sub(self.origin[0])?;
        let y = y.checked_sub(self.origin[1])?;
        let local = [x, y, w, h];
        selection::fits_inside(local, [self.width, self.height]).then_some(local)
    }

    /// Strip native row padding for a texture fallback. The channel order
    /// stays BGRA so the result can be uploaded without a second conversion.
    pub fn packed_bgra(&self) -> Vec<u8> {
        self.copy_rows([0, 0, self.width, self.height])
    }

    /// Preserve BGRA for a cropped texture. The rectangle is in source pixels.
    pub fn packed_bgra_region(&self, rect: Rect) -> Option<Vec<u8>> {
        Some(self.copy_rows(self.local_rect(rect)?))
    }

    fn copy_rows(&self, [x, y, width, height]: Rect) -> Vec<u8> {
        let row = width as usize * 4;
        // Large zeroed buffers can use the desktop allocator's mappings.
        let mut packed = vec![0; row * height as usize];
        if row != 0 && height != 0 {
            let offset = y as usize * self.stride + x as usize * 4;
            for (out, src) in packed
                .chunks_exact_mut(row)
                .zip(self.storage.as_ref()[offset..].chunks(self.stride))
            {
                out.copy_from_slice(&src[..row]);
            }
        }
        packed
    }

    pub fn stride(&self) -> usize {
        self.stride
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    fn pixels(&self) -> &[[u8; 4]] {
        self.storage.as_ref().as_chunks::<4>().0
    }

    pub fn get_pixel(&self, x: u32, y: u32) -> Rgba<u8> {
        let Some([x, y, ..]) = self.local_rect([x, y, 1, 1]) else {
            return Rgba([0; 4]);
        };
        let [b, g, r, a] = self.pixels()[y as usize * (self.stride() / 4) + x as usize];
        Rgba([r, g, b, a])
    }

    /// Copy only the intersection with the stored pixels. Never allocate a
    /// screen-sized canvas just to position a smaller image.
    pub fn region(&self, [x, y, w, h]: Rect) -> RgbaImage {
        let [left, top] = self.origin;
        let right = x.saturating_add(w).saturating_sub(left).min(self.width);
        let bottom = y.saturating_add(h).saturating_sub(top).min(self.height);
        let x = x.saturating_sub(left);
        let y = y.saturating_sub(top);
        let w = right.saturating_sub(x);
        let h = bottom.saturating_sub(y);
        let mut image = RgbaImage::new(w, h);
        if w == 0 || h == 0 {
            return image;
        }
        let stride = self.stride() / 4;
        let offset = y as usize * stride + x as usize;
        let rows = self.pixels()[offset..].chunks(stride);
        for (out, row) in image
            .as_mut()
            .as_chunks_mut::<4>()
            .0
            .chunks_exact_mut(w as usize)
            .zip(rows)
        {
            for (dst, &[b, g, r, a]) in out.iter_mut().zip(&row[..w as usize]) {
                *dst = [r, g, b, a];
            }
        }
        image
    }
}

// Test fixtures use the same byte order as a screen capture.
#[cfg(test)]
impl From<RgbaImage> for BgraFrame<Vec<u8>> {
    fn from(mut image: RgbaImage) -> Self {
        let (w, h) = image.dimensions();
        for pixel in image.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        Self::new(image.into_raw(), w, h, w as usize * 4).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cropped_bgra_strips_padding_and_keeps_channel_order_at_nonzero_origins() {
        let frame = BgraFrame::new((0..32u8).collect::<Vec<_>>(), 3, 2, 16)
            .unwrap()
            .with_origin([13, 25]);
        assert_eq!(
            frame.packed_bgra_region([15, 25, 1, 2]).unwrap(),
            [8, 9, 10, 11, 24, 25, 26, 27]
        );
        assert_eq!(frame.packed_bgra_region([12, 25, 1, 1]), None);
        assert_eq!(frame.packed_bgra_region([15, 25, 2, 2]), None);
    }

    #[test]
    fn validate_stride_before_sampling_and_preserve_borrowed_rows() {
        let pixels = [1, 2, 3, 255, 99, 99, 99, 99, 4, 5, 6, 240, 88, 88, 88, 88];
        let frame = BgraFrame::new(&pixels[..], 1, 2, 8)
            .unwrap()
            .with_origin([17, 53]);
        assert_eq!(frame.storage().as_ptr(), pixels.as_ptr());
        assert_eq!(frame.get_pixel(17, 54), Rgba([6, 5, 4, 240]));
        assert_eq!(
            frame.region(frame.bounds()).into_raw(),
            [3, 2, 1, 255, 6, 5, 4, 240]
        );
        assert_eq!(frame.packed_bgra(), [1, 2, 3, 255, 4, 5, 6, 240]);
        assert!(BgraFrame::new(&pixels[..15], 1, 2, 8).is_none());
        assert!(BgraFrame::new(&pixels[..], 2, 2, 4).is_none());
        assert!(BgraFrame::new(&pixels[..], 1, 2, 7).is_none());
        assert!(BgraFrame::new(&pixels[..], 1, 2, usize::MAX - 3).is_none());
    }

    #[test]
    fn offset_frame_translates_only_complete_nonempty_selections() {
        let frame = BgraFrame::from(RgbaImage::new(7, 3)).with_origin([124, 71]);
        assert_eq!(frame.bounds(), [124, 71, 7, 3]);
        assert_eq!(frame.local_rect(frame.bounds()), Some([0, 0, 7, 3]));
        assert_eq!(frame.local_rect([127, 72, 4, 2]), Some([3, 1, 4, 2]));
        for invalid in [
            [123, 71, 2, 1],
            [124, 70, 1, 2],
            [130, 73, 2, 1],
            [130, 73, 1, 2],
            [124, 71, 0, 1],
            [124, 71, 1, 0],
            [125, 72, u32::MAX, u32::MAX],
            [u32::MAX, u32::MAX, 1, 1],
        ] {
            assert_eq!(frame.local_rect(invalid), None, "{invalid:?}");
        }
    }

    #[test]
    fn offset_sampling_and_clipping_do_not_read_neighbouring_rows() {
        let image = RgbaImage::from_fn(7, 3, |x, y| Rgba([x as u8, y as u8, 87, 255]));
        let frame = BgraFrame::from(image.clone()).with_origin([124, 71]);
        assert_eq!(frame.region(frame.bounds()), image);
        assert_eq!(frame.region([0, 0, u32::MAX, u32::MAX]), image);
        assert_eq!(frame.get_pixel(130, 73), image[(6, 2)]);
        for (x, y) in [(123, 72), (125, 70), (131, 71), (130, 74), (u32::MAX, 0)] {
            assert_eq!(frame.get_pixel(x, y), Rgba([0; 4]));
            assert!(frame.region([x, y, 1, 1]).is_empty());
        }
        let top_left = frame.region([122, 70, 4, 3]);
        assert_eq!(top_left.dimensions(), (2, 2));
        assert_eq!(top_left[(0, 0)], image[(0, 0)]);
        assert_eq!(top_left[(1, 1)], image[(1, 1)]);
        let bottom_right = frame.region([129, 72, 8, 6]);
        assert_eq!(bottom_right.dimensions(), (2, 2));
        assert_eq!(bottom_right[(1, 1)], image[(6, 2)]);
    }
}
