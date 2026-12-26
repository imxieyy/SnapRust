//! Window geometry is in signed physical desktop pixels. A 100% pin maps
//! one source pixel to one screen pixel, even across a DPI transition.
use super::{Monitor, Pin};
use image::RgbaImage;
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::*,
};

pub(super) type Bounds = [i32; 4];

pub(super) fn nearest(hwnd: HWND) -> Option<Monitor> {
    // SAFETY: Only use the borrowed HWND to query its current display.
    Monitor::from_id(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) } as u64)
}

pub(super) fn place(image: &RgbaImage, m: Monitor, [x, y, _, _]: [f64; 4]) -> Bounds {
    let [ox, oy] = m.origin;
    let scale = f64::from(m.dpi) / 96.;
    [
        ox.saturating_add((x * scale).round() as i32),
        oy.saturating_add((y * scale).round() as i32),
        image.width() as i32,
        image.height() as i32,
    ]
}

fn fit(image: &RgbaImage, m: Monitor) -> f64 {
    (f64::from(m.size[0]) / f64::from(image.width()))
        .min(f64::from(m.size[1]) / f64::from(image.height()))
}

fn scaled(image: &RgbaImage, scale: f64) -> [i32; 2] {
    [image.width(), image.height()].map(|v| (f64::from(v) * scale).round().max(1.) as i32)
}

fn zoomed(image: &RgbaImage, m: Monitor, [_, _, w, h]: Bounds, factor: f64) -> [i32; 2] {
    // Measure the longer side to minimize rounding errors on narrow pins.
    let current = if image.width() >= image.height() {
        f64::from(w) / f64::from(image.width())
    } else {
        f64::from(h) / f64::from(image.height())
    };
    let limit = fit(image, m);
    // A long capture can already be smaller than 5% at its initial fit.
    // Leave room to shrink it and never enlarge it on zoom-out after a move.
    let minimum = 0.05_f64.min(limit * 0.5).min(current);
    scaled(image, (current * factor).clamp(minimum, limit.min(8.)))
}

pub(super) fn center(image: &RgbaImage, m: Monitor) -> Bounds {
    let [w, h] = scaled(image, (fit(image, m) * 0.8).min(1.));
    let [x, y] = m.origin;
    [
        x + (m.size[0] as i32 - w) / 2,
        y + (m.size[1] as i32 - h) / 2,
        w,
        h,
    ]
}

fn anchored(m: Monitor, old: Bounds, [w, h]: [i32; 2], anchor: Option<[i32; 2]>) -> Bounds {
    let [x, y, ow, oh] = old;
    let [ax, ay] = anchor.unwrap_or([x + ow / 2, y + oh / 2]);
    let axis = |origin: i32, size: i32, cursor: i32, next: i32, min: i32, span: u32| {
        let ratio = (f64::from(cursor.saturating_sub(origin)) / f64::from(size)).clamp(0., 1.);
        let start = cursor.saturating_sub((ratio * f64::from(next)).round() as i32);
        start.clamp(min, min.saturating_add((span as i32 - next).max(0)))
    };
    [
        axis(x, ow, ax, w, m.origin[0], m.size[0]),
        axis(y, oh, ay, h, m.origin[1], m.size[1]),
        w,
        h,
    ]
}

impl Pin {
    pub(super) fn bounds(&self) -> Option<Bounds> {
        let mut r = RECT::default();
        // SAFETY: Synchronous query on the owning UI thread.
        if unsafe { GetWindowRect(self.hwnd, &mut r) } == 0
            || r.right <= r.left
            || r.bottom <= r.top
        {
            return None;
        }
        Some([r.left, r.top, r.right - r.left, r.bottom - r.top])
    }

    fn position(&self, [x, y, w, h]: Bounds) {
        // SAFETY: Changing only the pin's presentation, never its image or
        // focus. Synchronous move and DPI messages may reenter the procedure.
        unsafe {
            SetWindowPos(
                self.hwnd,
                null_mut(),
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }

    pub(super) fn drag_to(&self, [x, y]: [i32; 2]) {
        if let Some([sx, sy]) = self.drag.get()
            && let Some([ox, oy, w, h]) = self.bounds()
        {
            self.position([ox.saturating_add(x - sx), oy.saturating_add(y - sy), w, h]);
        }
    }

    pub(super) fn rescue(&self) {
        // DPI changes alone preserve source-pixel scale. Move orphaned pins
        // back into view when a monitor disappears.
        if self.drag.get().is_none()
            && let Some(m) = nearest(self.hwnd)
            && let Some([x, y, w, h]) = self.bounds()
            && (x.saturating_add(w) <= m.origin[0]
                || y.saturating_add(h) <= m.origin[1]
                || x >= m.origin[0].saturating_add(m.size[0] as i32)
                || y >= m.origin[1].saturating_add(m.size[1] as i32))
        {
            self.position(center(&self.image, m));
        }
    }

    pub(super) fn zoom(&self, factor: f64, anchor: Option<[i32; 2]>) {
        let (Some(m), Some(old)) = (nearest(self.hwnd), self.bounds()) else {
            return;
        };
        let size = zoomed(&self.image, m, old, factor);
        self.position(anchored(m, old, size, anchor));
    }

    pub(super) fn alpha(&self, delta: i32) {
        let next = (i32::from(self.opacity.get()) + delta).clamp(51, 255) as u8;
        // SAFETY: Constant layered alpha leaves all source channels intact.
        if unsafe { SetLayeredWindowAttributes(self.hwnd, 0, next, LWA_ALPHA) } != 0 {
            self.opacity.set(next);
        }
    }

    pub(super) fn restore(&self) {
        self.alpha(255);
        if let (Some(m), Some(old)) = (nearest(self.hwnd), self.bounds()) {
            let size = scaled(&self.image, fit(&self.image, m).min(1.));
            self.position(anchored(m, old, size, None));
        }
    }

    pub(super) fn paint(&self) {
        let mut ps = PAINTSTRUCT::default();
        let mut dest = RECT::default();
        // SAFETY: The matching Begin/EndPaint pair borrows this HWND's DC
        // only here. The Rc and its immutable RGBA allocation outlive GDI.
        unsafe {
            let dc = BeginPaint(self.hwnd, &mut ps);
            if !dc.is_null() && GetClientRect(self.hwnd, &mut dest) != 0 {
                let ok = render(dc, &self.image, dest.right, dest.bottom);
                self.painted.set(ok);
                if !ok {
                    FillRect(dc, &dest, GetStockObject(BLACK_BRUSH));
                }
            }
            EndPaint(self.hwnd, &ps);
        }
    }
}

// Use explicit masks to read RGBA directly. No duplicate BGRA copy or
// full-sized scratch buffer is retained per pin.
fn render(dc: HDC, image: &RgbaImage, w: i32, h: i32) -> bool {
    let info = BITMAPV4HEADER {
        bV4Size: size_of::<BITMAPV4HEADER>() as u32,
        bV4Width: image.width() as i32,
        bV4Height: -(image.height() as i32),
        bV4Planes: 1,
        bV4BitCount: 32,
        bV4V4Compression: BI_BITFIELDS,
        bV4RedMask: 0x000000ff,
        bV4GreenMask: 0x0000ff00,
        bV4BlueMask: 0x00ff0000,
        ..Default::default()
    };
    // SAFETY: The header's size selects the V4 layout. RgbaImage has
    // contiguous top-down, DWORD-aligned rows; neither pointer is retained.
    unsafe {
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, null_mut());
        StretchDIBits(
            dc,
            0,
            0,
            w,
            h,
            0,
            0,
            info.bV4Width,
            -info.bV4Height,
            image.as_raw().as_ptr().cast(),
            (&raw const info).cast(),
            DIB_RGB_COLORS,
            SRCCOPY,
        ) > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba_paints_top_down_with_correct_channels_in_memory() {
        let image = RgbaImage::from_raw(1, 2, vec![255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: 1,
                biHeight: -2,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: Both pixels belong to a private, thread-local memory DC.
        // No screen DC is obtained. Release our objects before assertions.
        let colors = unsafe {
            let dc = CreateCompatibleDC(null_mut());
            assert!(!dc.is_null());
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                DeleteDC(dc);
                panic!("failed to allocate a test DIB");
            }
            let previous = SelectObject(dc, bitmap);
            let result = (!previous.is_null() && render(dc, &image, 1, 2))
                .then(|| [GetPixel(dc, 0, 0), GetPixel(dc, 0, 1)]);
            if !previous.is_null() {
                SelectObject(dc, previous);
            }
            DeleteDC(dc);
            DeleteObject(bitmap);
            result
        };
        // COLORREF packs R in the least significant byte.
        assert_eq!(colors, Some([0x000000ff, 0x00ff0000]));
    }

    #[test]
    fn zoom_out_shrinks_a_long_pin_that_already_fits_below_five_percent() {
        let screen = Monitor {
            id: 1,
            origin: [-1366, 0],
            size: [1366, 768],
            dpi: 120,
        };
        let image = RgbaImage::new(64, 16_000);
        let initial = center(&image, screen);
        assert_eq!(initial[3], 614);
        let smaller = zoomed(&image, screen, initial, 1. / 1.2);
        assert_eq!(smaller, [2, 512]);
        assert_eq!(zoomed(&image, screen, initial, 0.01), [2, 384]);
        assert_eq!(zoomed(&image, screen, initial, 2.), [3, 768]);

        let moved = Monitor {
            size: [3840, 2160],
            ..screen
        };
        let bounds = anchored(screen, initial, smaller, None);
        assert_eq!(zoomed(&image, moved, bounds, 1. / 1.2), smaller);
        let normal = RgbaImage::new(400, 240);
        assert_eq!(
            zoomed(&normal, screen, center(&normal, screen), 0.01),
            [20, 12]
        );
    }

    #[test]
    fn mixed_dpi_keeps_raw_dimensions_on_a_negative_origin_monitor() {
        let m = Monitor {
            id: 1,
            origin: [-1920, -540],
            size: [1920, 1080],
            dpi: 144,
        };
        let image = RgbaImage::new(601, 239);
        let r = place(&image, m, [10., 20., 400.67, 159.33]);
        assert_eq!(r, [-1905, -510, 601, 239]);
        let resized = anchored(m, r, [300, 120], Some([-1905, -510]));
        assert_eq!(resized, [-1905, -510, 300, 120]);
        assert_eq!(center(&image, m), [-1261, -120, 601, 239]);
        let huge = RgbaImage::new(4000, 1000);
        assert_eq!(center(&huge, m), [-1728, -192, 1536, 384]);
    }
}
