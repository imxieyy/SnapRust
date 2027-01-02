//! Explicit native smoke test. Messages target only our test HWNDs. No global
//! keys, cursor movement, screen capture or clipboard operations are needed.
use super::*;
use image::{Rgba, RgbaImage};
use std::{sync::Arc, time::Instant};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;

fn pack(x: i32, y: i32) -> LPARAM {
    ((x as u16 as u32) | ((y as u16 as u32) << 16)) as LPARAM
}

#[test]
fn negative_wheel_positions_are_signed() {
    assert_eq!(coords(pack(-1820, -33)), [-1820, -33]);
}

pub(super) fn confirm_paint(pin: &Pin) -> bool {
    // SAFETY: Inspect only this UI thread's pin, then wait for composition.
    // GPUI may still be dispatching the editor-to-pin focus hand-off.
    unsafe { pin.painted.get() && IsWindowVisible(pin.hwnd) != 0 && DwmFlush() >= 0 }
}

fn open(sample: &Picture, m: Monitor, offset: i32) -> Rc<Pin> {
    let mut bounds = view::center(sample, m);
    bounds[0] += offset;
    let start = Instant::now();
    let hwnd = create(sample.clone(), bounds).unwrap();
    let pin = lookup(hwnd).unwrap();
    pin.focus();
    // SAFETY: Inspect the pin owned by this test thread.
    unsafe {
        assert_ne!(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
        assert!(confirm_paint(&pin));
        println!(
            "pin {}x{} visible + painted + DwmFlush: {:?}",
            sample.width(),
            sample.height(),
            start.elapsed()
        );
        assert_eq!(
            GetForegroundWindow(),
            hwnd,
            "Windows did not grant foreground focus"
        );
        assert_eq!(GetFocus(), hwnd);
        assert!(focused());
    }
    pin
}

fn check_stale_requests(sample: &Picture, monitor: Monitor, first: &Pin, second: &Pin) {
    // A third pin is ready to show, but focus has moved away from the
    // originating window before its request can run. Use only our own HWNDs.
    let hwnd = create(sample.clone(), view::center(sample, monitor)).unwrap();
    first.focus();
    // SAFETY: All three pins live on this thread. A late focus handoff
    // must not override the user's selection of the first pin.
    unsafe {
        assert_eq!(GetForegroundWindow(), first.hwnd);
        PENDING.set(Some(Handoff {
            editor: second.hwnd,
            pin: hwnd,
        }));
        focus_pending();
        assert_eq!(GetForegroundWindow(), first.hwnd);
        assert_eq!(GetFocus(), first.hwnd);
        lookup(hwnd).unwrap().close();
        second.focus();
        assert_eq!(GetForegroundWindow(), second.hwnd);
        assert_eq!(GetFocus(), second.hwnd);
    }
}

fn check_stack(sample: &Picture, monitor: Monitor, first: &Pin, second: &Pin) {
    let [x, y, width, height] = view::center(sample, monitor);
    let point = POINT {
        x: x + width / 2,
        y: y + height / 2,
    };
    // SAFETY: Query only the shared center of this thread's overlapping pins.
    unsafe {
        first.focus();
        assert_eq!(WindowFromPoint(point), first.hwnd);
        toggle_all();
        assert_eq!(IsWindowVisible(first.hwnd), 0);
        assert_eq!(IsWindowVisible(second.hwnd), 0);
        SendMessageW(first.hwnd, WM_KEYDOWN, VK_ESCAPE.into(), 1);
        assert_ne!(IsWindow(first.hwnd), 0, "hidden pins must ignore Escape");
        toggle_all();
        assert_eq!(WindowFromPoint(point), first.hwnd);
        toggle_all();
        let third = open(sample, monitor, 0);
        toggle_all();
        for pin in [first, second, &third] {
            assert_eq!(IsWindowVisible(pin.hwnd), 0);
        }
        toggle_all();
        assert_eq!(WindowFromPoint(point), third.hwnd);
        third.close();
        assert_eq!(WindowFromPoint(point), first.hwnd);
        second.focus();
    }
}

fn ctrl(hwnd: HWND, key: u16) {
    // SAFETY: Only this test thread's private keyboard state changes. Restore
    // it before asserting and never inject input into a different window.
    unsafe {
        let mut original = [0; 256];
        assert_ne!(GetKeyboardState(original.as_mut_ptr()), 0);
        let mut ctrl = original;
        ctrl[VK_CONTROL as usize] = 0x80;
        assert_ne!(SetKeyboardState(ctrl.as_ptr()), 0);
        SendMessageW(hwnd, WM_KEYDOWN, key.into(), 1);
        assert_ne!(SetKeyboardState(original.as_ptr()), 0);
    }
}

#[test]
#[ignore = "Opens the pinned image Save As dialog and cancels without writing a file"]
fn cancel_pin_save() {
    super::super::screen::enable_per_monitor_dpi();
    let sample = Arc::new(RgbaImage::from_pixel(320, 160, Rgba([24, 32, 64, 255])));
    let pin = open(&sample, Monitor::under_cursor().unwrap(), 0);
    let owner = pin.hwnd as usize;
    let cancel = std::thread::spawn(move || {
        let owner = owner as HWND;
        let start = Instant::now();
        let mut sent = false;
        while start.elapsed().as_secs() < 8 {
            std::thread::sleep(std::time::Duration::from_millis(25));
            // SAFETY: The UI thread holds the pin until join. Only address
            // its own visible modal file dialog. Never send global input.
            unsafe {
                let dialog = GetLastActivePopup(owner);
                if dialog == owner || dialog.is_null() {
                    if sent {
                        return true;
                    }
                    continue;
                }
                if GetWindow(dialog, GW_OWNER) != owner
                    || GetWindowThreadProcessId(dialog, null_mut())
                        != GetWindowThreadProcessId(owner, null_mut())
                    || IsWindowVisible(dialog) == 0
                {
                    continue;
                }
                if !sent {
                    sent = PostMessageW(dialog, WM_KEYDOWN, VK_ESCAPE.into(), 1) != 0;
                } else if start.elapsed().as_secs() >= 5 {
                    PostMessageW(dialog, WM_CLOSE, 0, 0);
                    return false;
                }
            }
        }
        false
    });
    ctrl(pin.hwnd, VK_S);
    assert!(cancel.join().unwrap(), "expected Esc to close Save As");
    assert!(!busy());
    assert!(confirm_paint(&pin));
    assert!(Arc::ptr_eq(&pin.image, &sample));
    pin.close();
}

#[test]
#[ignore = "Shows temporary synthetic pins and checks native focus, drag, scaling and Escape"]
fn native_pin_lifecycle() {
    let replies = events::channel();
    let dir = tempfile::tempdir().unwrap();
    super::super::screen::enable_per_monitor_dpi();
    let monitor = Monitor::under_cursor().unwrap();
    let sample = Arc::new(RgbaImage::from_fn(288, 144, |x, y| {
        Rgba([x as u8, y as u8, 128, 255])
    }));
    let original = sample.as_ref().clone();
    for round in 0..3 {
        let first = open(&sample, monitor, -60);
        let second = open(&sample, monitor, 60);
        if round == 0 {
            check_stale_requests(&sample, monitor, &first, &second);
            check_stack(&sample, monitor, &first, &second);
        }
        let hwnd = first.hwnd;
        let other = second.hwnd;
        // SAFETY: The test thread owns both pins. Send directly to these
        // windows without injecting mouse or keyboard input into the system.
        unsafe {
            SendMessageW(hwnd, WM_KEYDOWN, VK_ESCAPE.into(), 1);
            assert_ne!(IsWindow(hwnd), 0, "a background pin cannot close on Escape");
            let before = first.bounds().unwrap();
            SendMessageW(hwnd, WM_LBUTTONDOWN, 1, pack(10, 12));
            SendMessageW(hwnd, WM_MOUSEMOVE, 1, pack(23, 8));
            SendMessageW(hwnd, WM_LBUTTONUP, 0, pack(10, 12));
            let moved = first.bounds().unwrap();
            assert_eq!(moved, [before[0] + 13, before[1] - 4, before[2], before[3]]);
            assert_eq!(GetForegroundWindow(), hwnd);
            assert_eq!(GetFocus(), hwnd);
            let anchor = pack(moved[0] + 30, moved[1] + 15);
            SendMessageW(hwnd, WM_MOUSEWHEEL, (WHEEL_DELTA as usize) << 16, anchor);
            assert!(first.bounds().unwrap()[2] > before[2]);
            let down = (0u16.wrapping_sub(WHEEL_DELTA as u16) as usize) << 16;
            SendMessageW(hwnd, WM_MOUSEWHEEL, down | MK_CONTROL, anchor);
            let mut alpha = 0;
            assert_ne!(
                GetLayeredWindowAttributes(hwnd, null_mut(), &mut alpha, null_mut()),
                0
            );
            assert!(alpha < 255);
            if round == 0 {
                // Stop at the event boundary: inspect both payloads but never
                // publish anything to the user's clipboard from this test.
                ctrl(hwnd, VK_C);
                assert!(first.output.busy() && !second.output.busy());
                let deadline = Instant::now() + std::time::Duration::from_secs(8);
                loop {
                    if let Ok(Event::PinExported(token, result)) = replies.try_recv() {
                        let crate::output::Export::Clipboard(payload) = result.unwrap() else {
                            panic!("Ctrl+C did not prepare an image");
                        };
                        super::super::clipboard::tests::check_payload(payload, &sample);
                        complete(token, Ok(crate::output::Export::Saved));
                        break;
                    }
                    assert!(Instant::now() < deadline);
                    std::thread::sleep(std::time::Duration::from_millis(3));
                }
                assert!(!busy());
            }
            let path = dir.path().join("贴图原图.png");
            first.start(crate::output::Destination::File(path.clone()));
            first.close();
            assert!(busy() && IsWindow(hwnd) != 0);
            let deadline = Instant::now() + std::time::Duration::from_secs(8);
            loop {
                if let Ok(Event::PinExported(token, result)) = replies.try_recv() {
                    assert!(result.is_ok());
                    complete(token, result);
                    break;
                }
                assert!(Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(3));
            }
            assert!(!busy());
            assert!(image::open(&path).unwrap().into_rgba8() == original);
            std::fs::remove_file(path).unwrap();
            let [ox, oy] = monitor.origin;
            let [w, h] = monitor.size.map(|d| d as i32);
            SetWindowPos(
                hwnd,
                null_mut(),
                ox + w - before[2] * 3 / 4,
                oy + h - before[3] * 3 / 4,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            if round == 1 {
                ctrl(hwnd, VK_0);
            } else {
                SendMessageW(hwnd, WM_LBUTTONDBLCLK, 0, 0);
            }
            assert_eq!(
                first.bounds().unwrap(),
                [ox + w - before[2], oy + h - before[3], before[2], before[3]]
            );
            assert_eq!(first.opacity.get(), 255);
            assert!(first.image.as_ref() == &original);
            SendMessageW(hwnd, WM_KEYDOWN, VK_ESCAPE.into(), 1);
            assert_eq!(IsWindow(hwnd), 0);
            assert_ne!(IsWindow(other), 0);
            second.focus();
            SendMessageW(other, WM_KEYDOWN, VK_ESCAPE.into(), (1 << 30) | 1);
            assert_ne!(IsWindow(other), 0, "held Escape cascaded");
            toggle_all();
            assert_eq!(IsWindowVisible(other), 0);
            toggle_all();
            assert_ne!(IsWindowVisible(other), 0);
            close_all();
            assert_eq!(IsWindow(other), 0);
            assert!(!any() && !busy());
        }
        drop((first, second));
        assert_eq!(Arc::strong_count(&sample), 1);
    }
}
