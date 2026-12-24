//! Use one GDI face and explicit line breaks for the EDIT control, preview
//! and export. A small white-on-black mask gives grayscale coverage; never
//! copy the native input field, its background or its selection into a PNG.
use crate::paint::Rect;
use image::RgbaImage;
use std::ptr::null_mut;
use windows_sys::{
    Win32::{Foundation::RECT, Graphics::Gdi::*},
    core::w,
};

const FLAGS: u32 = DT_SINGLELINE | DT_NOPREFIX | DT_EXPANDTABS;

// Rounding halves toward +infinity keeps the baseline invariant when moving
// from source coordinates to a patch where the anchor can become negative.
fn snapped(value: f32) -> i32 {
    (value + 0.5).floor() as i32
}

pub(super) struct Face {
    pub font: HFONT,
    dc: HDC,
    line: i32,
    bitmap: HBITMAP,
}

impl Drop for Face {
    fn drop(&mut self) {
        // SAFETY: Face only owns private, same-thread GDI objects. The caller
        // destroys the input control before dropping its font. DeleteDC first
        // releases selections, including on early exits.
        unsafe {
            DeleteDC(self.dc);
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
        }
    }
}

impl Face {
    pub fn new(size: f32) -> Option<Self> {
        if !size.is_finite() || size <= 0. {
            return None;
        }
        // SAFETY: No screen DC is acquired. The memory DC is never shared
        // with a window or another thread. The font name is static UTF-16.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let font = CreateFontW(
                -(size.round().clamp(1., 4096.) as i32),
                0,
                0,
                0,
                FW_NORMAL as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET.into(),
                0,
                0,
                ANTIALIASED_QUALITY.into(),
                0,
                w!("Microsoft YaHei UI"),
            );
            let mut face = Self {
                dc,
                font,
                line: 0,
                bitmap: null_mut(),
            };
            let mut tm = TEXTMETRICW::default();
            if font.is_null()
                || SelectObject(dc, font).is_null()
                || GetTextMetricsW(dc, &mut tm) == 0
                || tm.tmHeight <= 0
            {
                return None;
            }
            face.line = tm.tmHeight;
            Some(face)
        }
    }

    pub fn measure(&self, text: &str) -> Option<[i32; 2]> {
        let (mut width, mut height) = (0, 0i32);
        for line in text.split('\n') {
            let units: Vec<_> = line.trim_end_matches('\r').encode_utf16().collect();
            height = height.checked_add(self.line)?;
            if units.is_empty() {
                continue;
            }
            let mut r = RECT::default();
            // SAFETY: Neither DT_MODIFYSTRING nor wrapping is used; both
            // the length-delimited input and the measured rect are local.
            if unsafe {
                DrawTextW(
                    self.dc,
                    units.as_ptr(),
                    units.len() as i32,
                    &mut r,
                    FLAGS | DT_CALCRECT,
                )
            } == 0
            {
                return None;
            }
            width = width.max(r.right);
        }
        Some([width, height])
    }

    fn area(&self, crop: Rect, anchor: [f32; 2], text: &str) -> Option<Rect> {
        let [w, h] = self.measure(text)?;
        if w == 0 {
            return Some([0; 4]);
        }
        // Include overhang, antialiasing and fallback glyphs at either end.
        let pad = (self.line / 3).max(3);
        let [x, y] = anchor.map(snapped);
        let [left, top, cw, ch] = crop.map(i64::from);
        let axis = |p: i32, extent: i32, start: i64, length: i64| {
            let a = (i64::from(p) - i64::from(pad)).clamp(start, start + length);
            let b =
                (i64::from(p) + i64::from(extent) + i64::from(pad)).clamp(start, start + length);
            (a as u32, (b - a) as u32)
        };
        let (left, width) = axis(x, w, left, cw);
        let (top, height) = axis(y, h, top, ch);
        Some([left, top, width, height])
    }

    fn rasterize(&mut self, [x, y, w, h]: Rect, anchor: [f32; 2], text: &str) -> Option<&[u32]> {
        if w == 0 || h == 0 || w > 16_384 || h > 16_384 || w * h > 64 * 1024 * 1024 {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let [ax, ay] = anchor.map(snapped);
        let len = (w * h) as usize;
        // SAFETY: The selected DIB is allocated once for this face and owns
        // len packed pixels. Initialize all bytes before drawing and flush GDI
        // before borrowing the pixels, whose lifetime is tied to this face.
        unsafe {
            let mut bits = null_mut();
            self.bitmap =
                CreateDIBSection(self.dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bits.is_null()
                || self.bitmap.is_null()
                || SelectObject(self.dc, self.bitmap).is_null()
            {
                return None;
            }
            let bits = bits.cast::<u32>();
            bits.write_bytes(0, len);
            SetTextColor(self.dc, 0xffffff);
            SetBkMode(self.dc, TRANSPARENT as i32);
            let mut top = ay - y as i32;
            for line in text.split('\n') {
                if top >= h as i32 {
                    break;
                }
                if top + self.line > 0 && !line.is_empty() {
                    let mut r = RECT {
                        left: ax - x as i32,
                        top,
                        right: w as i32,
                        bottom: top + self.line,
                    };
                    let units: Vec<_> = line.encode_utf16().collect();
                    DrawTextW(
                        self.dc,
                        units.as_ptr(),
                        units.len() as i32,
                        &mut r,
                        FLAGS | DT_NOCLIP,
                    );
                }
                top += self.line;
            }
            if GdiFlush() == 0 {
                return None;
            }
            Some(std::slice::from_raw_parts(bits, len))
        }
    }
}

pub(super) fn bounds(crop: Rect, anchor: [f32; 2], size: f32, text: &str) -> Rect {
    let Some(mut face) = Face::new(size) else {
        return crop;
    };
    let Some(area @ [x, y, w, h]) = face.area(crop, anchor, text) else {
        return crop;
    };
    if w == 0 || h == 0 {
        return [0; 4];
    }
    // A measured advance includes blank margins and zero-width controls.
    // Scan only the local mask so the preview rectangle tracks actual ink.
    let Some(mask) = face.rasterize(area, anchor, text) else {
        return crop;
    };
    let (mut left, mut right, mut top, mut bottom) = (w, 0, h, 0);
    for (row, pixels) in mask.chunks_exact(w as usize).enumerate() {
        let visible = |p: &u32| *p & 0xff != 0;
        if let Some(start) = pixels.iter().position(visible) {
            let end = pixels.iter().rposition(visible).unwrap_or(start);
            left = left.min(start as u32);
            right = right.max(end as u32 + 1);
            top = top.min(row as u32);
            bottom = row as u32 + 1;
        }
    }
    if right == 0 {
        [0; 4]
    } else {
        [x + left, y + top, right - left, bottom - top]
    }
}

pub(super) fn draw(image: &mut RgbaImage, anchor: [f32; 2], size: f32, color: [u8; 3], text: &str) {
    let Some(mut face) = Face::new(size) else {
        return;
    };
    let crop = [0, 0, image.width(), image.height()];
    let [x, y, w, h] = face.area(crop, anchor, text).unwrap_or(crop);
    let Some(mask) = face.rasterize([x, y, w, h], anchor, text) else {
        return;
    };
    for (i, pixel) in mask.iter().enumerate() {
        let alpha = pixel & 0xff;
        if alpha == 0 {
            continue;
        }
        let dest = &mut image[(x + i as u32 % w, y + i as u32 / w)].0;
        for (channel, ink) in dest.iter_mut().zip(color) {
            *channel =
                ((u32::from(*channel) * (255 - alpha) + u32::from(ink) * alpha + 127) / 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn blanks_and_invisible_marks_have_no_preview_ink() {
        let crop = [10, 15, 33, 32];
        assert_eq!(bounds(crop, [14., 22.], 24., " \n\u{200d}"), [0; 4]);
        assert_eq!(bounds(crop, [125., 11.], 24., "outside"), [0; 4]);
    }

    #[test]
    fn chinese_and_latin_patch_matches_full_export_even_when_clipped() {
        let text = "中文 & Snap\n\n缩放 1.5×";
        for anchor in [[115., 28.], [-10., -8.], [382., 102.], [22.5, 27.25]] {
            let paper = Rgba([245, 243, 247, 255]);
            let mut full = RgbaImage::from_pixel(412, 155, paper);
            let [x, y, w, h] = bounds([0, 0, 412, 155], anchor, 24., text);
            assert!(w > 0 && h > 0 && w < 300 && x + w <= 412 && y + h <= 155);
            let mut patch = RgbaImage::from_pixel(w, h, paper);
            draw(&mut full, anchor, 24., [198, 21, 16], text);
            draw(
                &mut patch,
                [anchor[0] - x as f32, anchor[1] - y as f32],
                24.,
                [198, 21, 16],
                text,
            );
            let mut assembled = RgbaImage::from_pixel(412, 155, paper);
            image::imageops::replace(&mut assembled, &patch, x.into(), y.into());
            assert!(full == assembled);
            assert!(full.pixels().any(|p| p[0] > p[2]));
            assert!(full.pixels().all(|p| p[3] == 255));
        }
    }
}
