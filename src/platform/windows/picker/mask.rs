//! Only the picker artwork lives in this top-down BGRA bitmap. A nonzero
//! alpha inside the outline keeps mouse hits on our window, not the desktop.
use super::{Frame, Monitor, Rect, crosshair::Crosshair};
use std::ptr::null_mut;
use windows_sys::{
    Win32::{
        Foundation::{HWND, POINT, RECT, SIZE},
        Graphics::Gdi::*,
        UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow},
    },
    core::w,
};

const DIM: u32 = 0x6804060b;
const CLEAR: u32 = 0x01000000;
const BLUE: u32 = 0xff3196ff;

pub(super) struct Mask {
    dc: HDC,
    bitmap: HBITMAP,
    font: HFONT,
    bits: *mut u32,
    monitor: Monitor,
    last_frame: Option<Frame>,
    crosshair: Crosshair,
}

impl Drop for Mask {
    fn drop(&mut self) {
        // SAFETY: All resources are owned by this main-thread surface. Release
        // the memory DC first to deselect both objects, including on init errors.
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

impl Mask {
    pub(super) fn new(monitor: Monitor) -> Option<Self> {
        let [w, h] = monitor.size;
        if w == 0 || h == 0 || w > 16384 || h > 16384 || w * h > 64 * 1024 * 1024 {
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
        // SAFETY: A private memory DC, never a screen DC. The 32-bit DIB rows
        // need no padding. Only this thread uses the returned bitmap and font.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let mut mask = Self {
                dc,
                bitmap,
                bits: bits.cast(),
                font: null_mut(),
                monitor,
                last_frame: None,
                crosshair: Crosshair::default(),
            };
            if bits.is_null() || bitmap.is_null() || SelectObject(dc, bitmap).is_null() {
                return None;
            }
            // Initialize the DIB before creating Rust slices over its memory.
            mask.bits.write_bytes(0, (w * h) as usize);
            mask.font = CreateFontW(
                -mask.px(13),
                0,
                0,
                0,
                FW_SEMIBOLD as i32,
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
            if !mask.font.is_null() {
                SelectObject(dc, mask.font);
            }
            SetTextColor(dc, 0x00ffffff);
            SetBkMode(dc, TRANSPARENT as i32);
            Some(mask)
        }
    }

    fn px(&self, points: u32) -> i32 {
        ((points * self.monitor.dpi.clamp(96, 960) + 48) / 96) as i32
    }

    fn pixels(&mut self) -> &mut [u32] {
        let [w, h] = self.monitor.size;
        // SAFETY: The checked 32-bit DIB owns exactly w*h aligned pixels.
        // No GDI operation is pending while the exclusive slice is borrowed.
        unsafe { std::slice::from_raw_parts_mut(self.bits, (w * h) as usize) }
    }

    fn render(&mut self, frame: Frame) {
        let stride = self.monitor.size[0] as usize;
        let mut crosshair = std::mem::take(&mut self.crosshair);
        if self.last_frame.is_some_and(|last| last.crop == frame.crop) {
            // Moving over one window only changes two thin strips of the DIB.
            crosshair.erase(self.pixels());
        } else {
            let stroke = self.px(2) as usize;
            draw(self.pixels(), stride, frame.crop, stroke);
            self.caption(frame.crop);
        }
        let (line, radius) = (self.px(1), self.px(7));
        crosshair.draw(self.pixels(), stride, frame.cursor, line, radius);
        self.crosshair = crosshair;
        self.last_frame = Some(frame);
    }

    pub(super) fn present(&mut self, hwnd: HWND, frame: Frame) -> bool {
        let [x, y] = self.monitor.origin;
        let [w, h] = self.monitor.size;
        self.render(frame);
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: hwnd belongs to the picker. The blend/size/points and
        // selected bitmap stay alive for this synchronous update.
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                null_mut(),
                &POINT { x, y },
                &SIZE {
                    cx: w as i32,
                    cy: h as i32,
                },
                self.dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            ) != 0
        }
    }

    fn caption(&mut self, crop: Option<Rect>) {
        let [width, height] = self.monitor.size.map(|v| v as i32);
        let text = match crop {
            Some([_, _, w, h]) => format!("{w} × {h} px   ·   Ctrl+A 全屏   ·   Esc 取消"),
            None => "拖动框选  ·  单击窗口  ·  Ctrl+A 全屏  ·  Esc 取消".into(),
        };
        let text: Vec<u16> = text.encode_utf16().collect();
        let count = text.len() as i32;
        let mut extent = SIZE::default();
        // SAFETY: The UTF-16 slice and output size stay live during measurement.
        unsafe { GetTextExtentPoint32W(self.dc, text.as_ptr(), count, &mut extent) };
        let width_label = (extent.cx + self.px(22)).min(width);
        let height_label = self.px(30).min(height);
        let top = self.px(8);
        let (x, y) = match crop {
            Some([x, y, _, _]) => {
                let y = y as i32;
                let above = y - height_label - top;
                (x as i32, if above >= 0 { above } else { y + top })
            }
            None => ((width - width_label) / 2, top * 2),
        };
        let left = x.min(width - width_label);
        let top = y.min(height - height_label);
        let mut bounds = RECT {
            left,
            top,
            right: left + width_label,
            bottom: top + height_label,
        };
        let rows = (top * width) as usize..(bounds.bottom * width) as usize;
        let cols = left as usize..bounds.right as usize;
        for row in self.pixels()[rows.clone()].chunks_exact_mut(width as usize) {
            row[cols.clone()].fill(0xff172339);
        }
        // SAFETY: Clipped text is rendered only over the opaque label. GDI can
        // clear alpha on glyphs, so flush before restoring the label's alpha.
        unsafe {
            DrawTextW(
                self.dc,
                text.as_ptr(),
                count,
                &mut bounds,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            GdiFlush();
        }
        for row in self.pixels()[rows].chunks_exact_mut(width as usize) {
            for pixel in &mut row[cols.clone()] {
                *pixel |= 0xff000000;
            }
        }
    }
}

fn draw(pixels: &mut [u32], stride: usize, crop: Option<Rect>, stroke: usize) {
    let Some([x, y, w, h]) = crop.map(|r| r.map(|v| v as usize)) else {
        pixels.fill(DIM);
        return;
    };
    pixels[..y * stride].fill(DIM);
    pixels[(y + h) * stride..].fill(DIM);
    for (index, row) in pixels[y * stride..(y + h) * stride]
        .chunks_exact_mut(stride)
        .enumerate()
    {
        row[..x].fill(DIM);
        row[x + w..].fill(DIM);
        let line = &mut row[x..x + w];
        if index < stroke || index + stroke >= h || w <= stroke * 2 {
            line.fill(BLUE);
        } else {
            line[..stroke].fill(BLUE);
            line[stroke..w - stroke].fill(CLEAR);
            line[w - stroke..].fill(BLUE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_motion_and_drag_leave_no_trails_on_the_layered_mask() {
        let monitor = Monitor {
            id: 1,
            origin: [-640, -160],
            size: [640, 320],
            dpi: 144,
        };
        let mut mask = Mask::new(monitor).unwrap();
        let window = Some([20, 60, 400, 200]);
        for (crop, cursor) in [
            (window, Some([160, 90])),
            (window, Some([185, 190])),
            (Some([185, 190, 455, 130]), None),
            (Some([185, 190, 454, 129]), Some([639, 319])),
            (None, None),
        ] {
            let frame = Frame { crop, cursor };
            mask.render(frame);
            let mut fresh = Mask::new(monitor).unwrap();
            fresh.render(frame);
            assert!(mask.pixels() == fresh.pixels());
            assert!(mask.pixels().iter().all(|pixel| pixel >> 24 != 0));
        }
    }

    #[test]
    fn native_label_preserves_alpha_on_a_synthetic_offscreen_bitmap() {
        let monitor = Monitor {
            id: 1,
            origin: [-500, 0],
            size: [500, 160],
            dpi: 144,
        };
        let mut mask = Mask::new(monitor).unwrap();
        for crop in [None, Some([480, 1, 20, 20]), Some([0, 120, 400, 40])] {
            draw(mask.pixels(), 500, crop, 3);
            mask.caption(crop);
            let pixels = mask.pixels();
            assert!(pixels.iter().all(|p| p >> 24 > 0));
            assert!(pixels.contains(&0xff172339));
        }
    }

    #[test]
    fn mask_is_hit_testable_even_in_clear_interior_and_at_edges() {
        let mut pixels = [0; 80];
        draw(&mut pixels, 10, Some([2, 1, 8, 7]), 2);
        assert_eq!(pixels[0], DIM);
        assert_eq!(pixels[79], BLUE);
        assert_eq!(pixels[45], CLEAR);
        assert!(pixels.iter().all(|p| p >> 24 > 0));
        draw(&mut pixels, 10, Some([0, 0, 1, 1]), 3);
        assert_eq!(pixels[0], BLUE);
        assert_eq!(pixels[45], DIM);
    }
}
