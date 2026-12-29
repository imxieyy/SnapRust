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
    shortcuts: Option<ShortcutBar>,
}

// Cache the small label once. While visible, its buffer holds the mask pixels
// underneath it, including any crosshair segment or size label.
struct ShortcutBar {
    bounds: RECT,
    pixels: Vec<u32>,
}

impl ShortcutBar {
    fn swap(&mut self, pixels: &mut [u32], stride: usize) {
        let left = self.bounds.left as usize;
        let width = self.bounds.right as usize - left;
        let start = self.bounds.top as usize * stride;
        for (row, label) in pixels[start..]
            .chunks_exact_mut(stride)
            .zip(self.pixels.chunks_exact_mut(width))
        {
            row[left..left + width].swap_with_slice(label);
        }
    }

    fn slots(&self, height: i32) -> (i32, i32) {
        let margin = self.bounds.left;
        let h = self.bounds.bottom - self.bounds.top;
        let home = height - margin - h;
        (home, (home - h - 2 * margin).max(margin))
    }

    fn place(&mut self, height: i32, frame: Frame) {
        let margin = self.bounds.left;
        let h = self.bounds.bottom - self.bounds.top;
        let (home, raised) = self.slots(height);
        // Test the stationary slot, not the current one, to prevent flicker.
        let near = frame.cursor.is_some_and(|[x, y]| {
            (x as i32) < self.bounds.right + margin && y as i32 >= home - margin
        });
        self.bounds.top = if near { raised } else { home };
        self.bounds.bottom = self.bounds.top + h;
    }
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
                shortcuts: None,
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
            mask.shortcuts = mask.shortcut_bar();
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
        let mut shortcuts = self.shortcuts.take();
        if self.last_frame.is_some()
            && let Some(bar) = &mut shortcuts
        {
            bar.swap(self.pixels(), stride);
        }
        if self.last_frame.is_some_and(|last| last.crop == frame.crop) {
            // Reuse the dimmer, outline and size label on pointer-only updates.
            crosshair.erase(self.pixels());
        } else {
            let stroke = self.px(2) as usize;
            draw(self.pixels(), stride, frame.crop, stroke);
            if let Some(crop) = frame.crop {
                self.dimensions(crop, shortcuts.as_ref());
            }
        }
        let (line, radius) = (self.px(1), self.px(7));
        crosshair.draw(self.pixels(), stride, frame.cursor, line, radius);
        if let Some(bar) = &mut shortcuts {
            bar.place(self.monitor.size[1] as i32, frame);
            bar.swap(self.pixels(), stride);
        }
        self.shortcuts = shortcuts;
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

    fn text_width(&self, text: &[u16]) -> i32 {
        let mut extent = SIZE::default();
        // SAFETY: The UTF-16 slice and output size stay live during measurement.
        unsafe { GetTextExtentPoint32W(self.dc, text.as_ptr(), text.len() as i32, &mut extent) };
        extent.cx
    }

    fn shortcut_bar(&mut self) -> Option<ShortcutBar> {
        let [width, height] = self.monitor.size.map(|v| v as i32);
        let margin = self.px(16);
        let (pad_x, pad_y, gap, row) = (self.px(10), self.px(6), self.px(12), self.px(18));
        let lines = [
            ("拖动", "框选"),
            ("单击", "选窗口"),
            ("Ctrl+A", "全屏"),
            ("Esc", "取消"),
        ]
        .map(|(key, label)| {
            (
                key.encode_utf16().collect::<Vec<_>>(),
                label.encode_utf16().collect::<Vec<_>>(),
            )
        });
        // Fit complete rows, reserving space to raise the full list above the pointer.
        let (visible, key_width, w, h) = [4, 2, 1].into_iter().find_map(|count| {
            let visible = &lines[lines.len() - count..];
            let key_width = visible.iter().map(|(key, _)| self.text_width(key)).max()?;
            let label_width = visible
                .iter()
                .map(|(_, label)| self.text_width(label))
                .max()?;
            let w = 2 * pad_x + key_width + gap + label_width;
            let h = 2 * pad_y + count as i32 * row;
            let fits = w + 2 * margin <= width && h + 2 * margin <= height;
            (fits && (count < 4 || height >= self.px(228))).then_some((visible, key_width, w, h))
        })?;
        let bounds = RECT {
            left: margin,
            top: height - margin - h,
            right: margin + w,
            bottom: height - margin,
        };
        self.paint_panel(bounds, |mask| {
            let left = bounds.left + pad_x;
            for (i, (key, label)) in visible.iter().enumerate() {
                let top = bounds.top + pad_y + i as i32 * row;
                let column = RECT {
                    left,
                    top,
                    right: left + key_width,
                    bottom: top + row,
                };
                mask.draw_text(column, key, DT_LEFT);
                mask.draw_text(
                    RECT {
                        left: column.right + gap,
                        right: bounds.right - pad_x,
                        ..column
                    },
                    label,
                    DT_LEFT,
                );
            }
        });
        let mut bar = ShortcutBar {
            bounds,
            pixels: vec![0; (w * h) as usize],
        };
        bar.swap(self.pixels(), width as usize);
        Some(bar)
    }

    fn dimensions(&mut self, [x, y, w, h]: Rect, shortcuts: Option<&ShortcutBar>) {
        let [width, height] = self.monitor.size.map(|v| v as i32);
        let text: Vec<_> = format!("{w} × {h} px").encode_utf16().collect();
        let width_label = (self.text_width(&text) + self.px(22)).min(width);
        let height_label = self.px(30).min(height);
        let gap = self.px(8);
        let above = y as i32 - height_label - gap;
        let left = (x as i32).min(width - width_label);
        // Keep the dimensions above both shortcut positions when selecting near
        // the bottom left. Pointer-only moves won't need to rasterize them again.
        let bottom = shortcuts
            .filter(|bar| left < bar.bounds.right + gap)
            .map_or(height, |bar| bar.slots(height).1 - gap);
        let preferred = if above >= 0 { above } else { y as i32 + gap };
        let top = preferred.min(bottom - height_label).max(0);
        let bounds = RECT {
            left,
            top,
            right: left + width_label,
            bottom: top + height_label,
        };
        self.paint_panel(bounds, |mask| mask.draw_text(bounds, &text, DT_CENTER));
    }

    fn draw_text(&self, mut bounds: RECT, text: &[u16], align: DRAW_TEXT_FORMAT) {
        // SAFETY: The UTF-16 slice and clipping rectangle outlive the GDI call.
        unsafe {
            DrawTextW(
                self.dc,
                text.as_ptr(),
                text.len() as i32,
                &mut bounds,
                align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
        }
    }

    fn paint_panel(&mut self, bounds: RECT, paint: impl FnOnce(&Self)) {
        let width = self.monitor.size[0] as usize;
        let rows = bounds.top as usize * width..bounds.bottom as usize * width;
        let cols = bounds.left as usize..bounds.right as usize;
        for row in self.pixels()[rows.clone()].chunks_exact_mut(width) {
            row[cols.clone()].fill(0xff172339);
        }
        paint(self);
        // SAFETY: Flush the pending glyph draws before restoring the DIB's alpha.
        unsafe { GdiFlush() };
        for row in self.pixels()[rows].chunks_exact_mut(width) {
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
            (window, Some([64, 270])), // Move the strip up, then back down.
            (window, Some([185, 190])),
            (Some([185, 190, 455, 130]), None),
            (Some([40, 255, 470, 40]), Some([40, 255])),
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
    fn shortcuts_follow_dpi_and_avoid_the_pointer_without_disappearing() {
        for (width, dpi, rows) in [(1280, 96, 4), (640, 144, 4), (480, 192, 2)] {
            let monitor = Monitor {
                id: 1,
                origin: [-1280, 0],
                size: [width, 420],
                dpi,
            };
            let mut mask = Mask::new(monitor).unwrap();
            let margin = mask.px(16);
            let mut positions = Vec::new();
            for (crop, cursor) in [
                (None, None),
                (Some([0, 0, width, 420]), Some([40, 380])),
                (Some([0, 0, width, 420]), Some([40, 385])),
                (Some([0, 0, width, 420]), Some([40, 50])),
            ] {
                mask.render(Frame { crop, cursor });
                let bar = mask.shortcuts.as_ref().unwrap().bounds;
                assert_eq!(bar.left, margin);
                assert!(bar.right <= width as i32 - margin);
                assert_eq!(bar.bottom - bar.top, 2 * mask.px(6) + rows * mask.px(18));
                assert_eq!(
                    mask.pixels()[bar.top as usize * width as usize + bar.left as usize],
                    0xff172339
                );
                positions.push(bar.bottom);
            }
            assert_eq!(positions[0], 420 - margin);
            assert!(positions[1] < positions[0]);
            assert_eq!(positions[1], positions[2]);
            assert_eq!(positions[0], positions[3]);
        }
    }

    #[test]
    fn shortcut_rows_have_two_left_aligned_columns_on_one_background() {
        for (height, rows) in [(320, 4), (160, 2), (70, 1)] {
            let mask = Mask::new(Monitor {
                id: 1,
                origin: [0, 0],
                size: [480, height],
                dpi: 96,
            })
            .unwrap();
            let bar = mask.shortcuts.as_ref().unwrap();
            let width = (bar.bounds.right - bar.bounds.left) as usize;
            assert_eq!(bar.pixels.len(), width * (12 + 18 * rows));
            let widest = if rows == 4 { "选窗口" } else { "取消" };
            let label_x =
                width - 10 - mask.text_width(&widest.encode_utf16().collect::<Vec<_>>()) as usize;
            let ink = |line: usize, start: usize, end: usize| {
                bar.pixels
                    .chunks_exact(width)
                    .skip(6 + line * 18)
                    .take(18)
                    .any(|row| row[start..end].iter().any(|&px| px != 0xff172339))
            };
            for line in 0..rows {
                assert!(!ink(line, 0, 10));
                assert!(ink(line, 10, 20));
                assert!(!ink(line, label_x - 12, label_x));
                assert!(ink(line, label_x, label_x + 10));
            }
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
            mask.render(Frame { crop, cursor: None });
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
