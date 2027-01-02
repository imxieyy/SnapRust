//! Opt-in W02 desktop check. Cover the display with a known image before
//! showing three pins. Only verified synthetic pixels may reach a PNG file.
use super::{Monitor, Rect, pin};
use crate::{
    events::{self, Event},
    platform::windows::{picker, pixels, screen},
    selection::contains,
};
use image::{Rgba, RgbaImage};
use snaprust_core::{
    actions::CaptureRequest,
    output::{Destination, encode},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::{Dwm::DwmFlush, Gdi::UpdateWindow},
    UI::WindowsAndMessaging::*,
};

fn background(_: u32, y: u32) -> Rgba<u8> {
    Rgba([0, if y.is_multiple_of(32) { 128 } else { 0 }, 0, 255])
}

struct Scene {
    monitor: Monitor,
    pins: [Rect; 3],
}

impl Scene {
    fn open(monitor: Monitor) -> Self {
        let [width, height] = monitor.size;
        assert!(width >= 432 && height >= 240);
        let (x, y) = ((width - 432) / 2, (height - 240) / 2);
        let [ox, oy] = monitor.origin;
        let pins = [
            [x + 40, y + 40, 192, 128],
            [x + 160, y + 80, 160, 120],
            [x + 340, y + 80, 64, 64],
        ];
        let base = RgbaImage::from_fn(width, height, background);
        pin::create(base.into(), [ox, oy, width as i32, height as i32]).unwrap();
        let solid = |[x, y, w, h]: Rect, color| {
            let image = RgbaImage::from_pixel(w, h, Rgba(color));
            pin::create(
                image.into(),
                [ox + x as i32, oy + y as i32, w as i32, h as i32],
            )
            .unwrap()
        };
        let blue = solid([x, y, 96, 64], [0, 0, 255, 255]);
        // SAFETY: Only move and repaint the synthetic windows on this thread.
        unsafe {
            assert_ne!(
                SetWindowPos(
                    blue,
                    HWND_TOPMOST,
                    ox + pins[0][0] as i32,
                    oy + pins[0][1] as i32,
                    192,
                    128,
                    SWP_NOACTIVATE
                ),
                0
            );
            UpdateWindow(blue);
            let red = solid(pins[1], [255, 0, 0, 255]);
            assert_ne!(SetLayeredWindowAttributes(red, 0, 128, LWA_ALPHA), 0);
            solid(pins[2], [0, 255, 0, 255]);
            let hidden = solid([x + 48, y + 48, 64, 64], [255; 4]);
            ShowWindow(hidden, SW_HIDE);
            // The next click must hit blue, not the hidden pin over it.
            SendMessageW(blue, WM_MOUSEMOVE, 0, 10 | (10 << 16));
        }
        Self { monitor, pins }
    }

    fn covered(&self) {
        assert!(self.monitor.current());
        let [x, y] = self.monitor.origin;
        let [w, h] = self.monitor.size.map(|v| v as i32);
        for u in [x, x + w / 2, x + w - 1] {
            for v in [y, y + h / 2, y + h - 1] {
                // SAFETY: Borrow the hit-test result only to check ownership.
                let hwnd = unsafe { WindowFromPoint(POINT { x: u, y: v }) };
                assert!(pin::owns(hwnd), "test display is obstructed");
            }
        }
    }

    fn expected(&self, x: u32, y: u32) -> [u8; 4] {
        let [blue, red, green] = self.pins;
        if contains(green, [x, y]) {
            return [0, 255, 0, 255];
        }
        let under = if contains(blue, [x, y]) {
            [0, 0, 255, 255]
        } else {
            background(x, y).0
        };
        if contains(red, [x, y]) {
            return [128, under[1] / 2, under[2] / 2, 255];
        }
        under
    }

    fn check_png(&self, [x, y, w, h]: Rect, stage: &str) {
        // SAFETY: Wait for the picker to leave DWM before reading its crop.
        assert!(unsafe { DwmFlush() } >= 0);
        self.covered();
        let [ox, oy] = self.monitor.origin;
        let shot = pixels::read([ox + x as i32, oy + y as i32], [w, h]).unwrap();
        self.covered();
        let image = shot.region(shot.bounds());
        drop(shot);
        assert!(
            image.enumerate_pixels().all(|(dx, dy, actual)| {
                actual
                    .0
                    .iter()
                    .zip(self.expected(x + dx, y + dy))
                    .all(|(a, b)| a.abs_diff(b) <= 2)
            }),
            "{stage}: unexpected layer, edge, opacity or control"
        );
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("贴图复截.png");
        encode(&image, Destination::File(file.clone())).unwrap();
        assert!(
            image::open(file).unwrap().into_rgba8() == image,
            "{stage}: PNG mismatch"
        );
        println!("{stage} {w}x{h} pixels and PNG verified");
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        picker::cancel();
        pin::close_all();
    }
}

fn pick(start: [u32; 2], end: [u32; 2]) {
    screen::request(CaptureRequest::ChooseRegion);
    let hwnd: HWND = picker::active().expect("picker missing").hwnd;
    let packed = |[x, y]: [u32; 2]| (x | (y << 16)) as isize;
    // SAFETY: Send to this thread's active picker only. No global input.
    unsafe {
        SendMessageW(hwnd, WM_LBUTTONDOWN, 1, packed(start));
        SendMessageW(hwnd, WM_MOUSEMOVE, 1, packed(end));
        UpdateWindow(hwnd);
        SendMessageW(hwnd, WM_LBUTTONUP, 0, packed(end));
    }
    assert!(picker::active().is_none());
}

#[test]
#[ignore = "Requires permission to capture the display covered by synthetic pins"]
fn native_pin_recapture() {
    assert!(std::env::args().any(|arg| arg == "--exact"));
    assert_eq!(
        std::env::var("SNAPRUST_TEST_PIN_RECAPTURE").as_deref(),
        Ok("fullscreen")
    );
    screen::enable_per_monitor_dpi();
    let events = events::channel();
    let monitor = Monitor::under_cursor().unwrap();
    let scene = Scene::open(monitor);
    let check = |expected: Rect, stage: &str| {
        let Ok(Event::Frame(request)) = events.try_recv() else {
            panic!("missing frame request")
        };
        assert_eq!(request.monitor, monitor);
        assert_eq!(request.crop(), expected);
        scene.check_png(request.crop(), stage);
    };
    let [w, h] = monitor.size;
    let (x, y) = ((w - 432) / 2, (h - 240) / 2);
    pick([x + 416, y + 224], [x, y]);
    check([x, y, 416, 224], "drag");
    let hit = [x + 60, y + 60];
    pick(hit, hit);
    check(scene.pins[0], "click");
    let overlap = [x + 180, y + 100];
    pick(overlap, overlap);
    check(scene.pins[1], "topmost");
    screen::request(CaptureRequest::FullDisplay);
    check([0, 0, w, h], "full");
}
