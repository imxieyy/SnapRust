//! Explicit, destructive integration check. Requires consent and an exact
//! clipboard sequence supplied by the operator. Never read prior content.
use super::*;
use std::{
    cell::Cell,
    process::Command,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Graphics::Gdi::*,
    System::{
        DataExchange::{CountClipboardFormats, GetClipboardOwner},
        Ole::CF_BITMAP,
    },
    UI::{Input::KeyboardAndMouse::SetActiveWindow, WindowsAndMessaging::*},
};

const TEST: &str = "platform::windows::clipboard::live::system_round_trip";
const TEXT: &str = "SnapRust 中文\n第二行 📌";
const VERSION: &str = "SNAPRUST_TEST_REPLACE_CLIPBOARD_VERSION";
const CHILD: &str = "SNAPRUST_TEST_CLIPBOARD_READER";

thread_local! {
    static MARK:Cell<u32>=const{Cell::new(0)};
}

// Only set for this explicit diagnostic. Exclude synthetic test payloads
// from the Windows clipboard history and cross-device synchronization.
pub(super) fn mark_test_data() -> bool {
    let format = MARK.get();
    if format == 0 {
        return true; // No live diagnostic on this thread.
    }
    let Some(data) = Payload::from_bytes(&[1, 0, 0, 0]) else {
        return false;
    };
    // SAFETY: Called only by publish, under the clipboard lock.
    if unsafe { SetClipboardData(format, data.0) }.is_null() {
        return false;
    }
    mem::forget(data);
    true
}

struct Owner {
    hwnd: HWND,
    cleanup_pending: bool,
}
impl Owner {
    fn published_version(&self) -> i64 {
        let version = clipboard_version();
        // SAFETY: Check ownership after sampling the sequence. All subsequent
        // reads and writes recheck the same sequence under the clipboard lock.
        assert_eq!(unsafe { GetClipboardOwner() }, self.hwnd);
        version
    }

    fn clear(&mut self) -> bool {
        if !self.cleanup_pending {
            return true;
        }
        for _ in 0..100 {
            // SAFETY: Check ownership under the same lock as the clear.
            // Never erase a later copy by another application.
            unsafe {
                if OpenClipboard(self.hwnd) != 0 {
                    let ok = GetClipboardOwner() != self.hwnd
                        || (EmptyClipboard() != 0 && CountClipboardFormats() == 0);
                    self.cleanup_pending = !ok;
                    CloseClipboard();
                    return ok;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        if !self.clear() {
            eprintln!("could not acquire clipboard for test cleanup");
        }
        MARK.set(0);
        // SAFETY: Only destroy the private window created on this test thread.
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

fn sample() -> Picture {
    Picture::new(image::RgbaImage::from_fn(1920, 1080, |x, y| {
        image::Rgba([x as u8, y as u8, (x + y) as u8, 255])
    }))
}

fn other_process(owner: HWND, kind: &str, seq: i64) {
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            TEST,
            "--ignored",
            "--test-threads=1",
            "--nocapture",
        ])
        .env_remove(VERSION)
        .env(CHILD, format!("{},{kind},{seq}", owner as usize))
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "reader failed: {}",
        String::from_utf8_lossy(&child.stderr)
    );
    assert!(String::from_utf8_lossy(&child.stdout).contains("verified"));
}

// Start real consumers only as a second, explicit opt-in. The script uses
// a new hidden document, never global keystrokes or an existing user file.
fn paste_apps(owner: HWND, kind: &str, seq: i64) {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
    if std::env::var_os("SNAPRUST_TEST_PASTE_APPS").is_none_or(|s| s != "1") {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let mut helper = Command::new("pwsh.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["-NoProfile", "-NonInteractive", "-STA", "-File"])
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/scripts/windows/test-paste.ps1"
        ))
        .arg((owner as usize).to_string())
        .arg(seq.to_string())
        .arg(kind)
        .arg(temp.path())
        .env_remove(VERSION)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // A modal prompt in a third-party app must not prevent Owner::drop.
    // Stop only our helper on timeout, never a user's application.
    let deadline = Instant::now() + Duration::from_secs(40);
    while helper.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            let _ = helper.kill();
            let _ = helper.wait();
            panic!("application paste timed out ({kind})");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let result = helper.wait_with_output().unwrap();
    if !result.status.success() {
        let err = String::from_utf8_lossy(&result.stderr);
        let code = err
            .lines()
            .find(|line| line.starts_with("line="))
            .unwrap_or("failed");
        panic!("application paste failed ({kind}) {code}");
    }
    assert!(String::from_utf8_lossy(&result.stdout).contains("passed"));
    assert_eq!(clipboard_version(), seq);
    if kind == "image" {
        let media = std::fs::read(temp.path().join("media.bin")).unwrap();
        let image = image::load_from_memory(&media).unwrap().into_rgba8();
        assert!(image == *sample(), "WPS exported pixels differ");
        println!("WPS Writer embedded pixels verified");
    } else {
        println!("Notepad and WPS Writer Unicode verified");
    }
    temp.close().unwrap();
}

fn verify_data(spec: &str) {
    let mut parts = spec.split(',');
    let owner = parts.next().unwrap().parse::<usize>().unwrap() as HWND;
    let kind = parts.next().unwrap();
    let version = parts.next().unwrap().parse::<i64>().unwrap();
    assert!(!owner.is_null());
    let image = sample();
    // SAFETY: Inspect only data still owned by the expected disposable window.
    // The lock is held throughout. All borrowed handles remain system-owned.
    unsafe {
        assert_ne!(OpenClipboard(ptr::null_mut()), 0);
        assert_eq!(GetClipboardOwner(), owner);
        assert_eq!(clipboard_version(), version);
        let marker = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
        assert!(marker != 0 && !GetClipboardData(marker).is_null());
        if kind == "text" {
            let actual = snapshot(CF_UNICODETEXT.into()).unwrap();
            assert!(actual.starts_with(&unicode_text(TEXT)));
        } else {
            for (format, png) in [
                (RegisterClipboardFormatW(w!("PNG")), true),
                (u32::from(CF_DIB), false),
            ] {
                let bytes = snapshot(format).unwrap();
                assert!(bitmap::decode(png, &bytes).as_ref() == Some(image.as_ref()));
            }
            // Also exercise the system bitmap conversion used by legacy clients.
            let bitmap = GetClipboardData(CF_BITMAP.into());
            assert!(!bitmap.is_null());
            let dc = CreateCompatibleDC(ptr::null_mut());
            assert!(!dc.is_null());
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: 1920,
                    biHeight: -1080,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = vec![0u8; 1920 * 1080 * 4];
            let rows = GetDIBits(
                dc,
                bitmap,
                0,
                1080,
                pixels.as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS,
            );
            DeleteDC(dc);
            assert_eq!(rows, 1080);
            assert!(
                pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(image.pixels())
                    .all(|(b, p)| b[..3] == [p[2], p[1], p[0]])
            );
        }
        assert_ne!(CloseClipboard(), 0);
    }
    println!("verified");
}

#[test]
#[ignore = "REPLACES the current clipboard. Requires explicit permission and the approved sequence"]
fn system_round_trip() {
    assert!(
        std::env::args().any(|s| s == "--exact") && std::env::args().any(|s| s == TEST),
        "This diagnostic must be run separately"
    );
    if let Ok(spec) = std::env::var(CHILD) {
        verify_data(&spec);
        return;
    }
    let initial = std::env::var(VERSION)
        .expect("explicit clipboard replacement approval required")
        .parse::<i64>()
        .unwrap();
    assert!(
        initial > 0 && clipboard_version() == initial,
        "clipboard changed before test"
    );
    // SAFETY: Create a temporary owner on this thread. No clipboard data is
    // queried before the first version-checked write.
    let mut owner = unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!("SnapRust"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
        );
        assert!(!hwnd.is_null());
        ShowWindow(hwnd, SW_SHOW);
        SetActiveWindow(hwnd);
        assert_eq!(GetActiveWindow(), hwnd);
        MARK.set(RegisterClipboardFormatW(w!(
            "ExcludeClipboardContentFromMonitorProcessing"
        )));
        assert_ne!(MARK.get(), 0);
        Owner {
            hwnd,
            cleanup_pending: true,
        }
    };
    assert!(copy_text_at(TEXT, initial));
    let version = owner.published_version();
    assert_ne!(version, initial);
    assert!(!copy_text_at("stale", initial));
    let image = sample();
    let prepare = |version| {
        let Export::Clipboard(data) = encode(&image, Destination::Clipboard { version }).unwrap()
        else {
            panic!("missing payload")
        };
        data
    };
    assert!(!prepare(initial).send(owner.hwnd));
    assert_eq!(clipboard_version(), version);
    other_process(owner.hwnd, "text", version);
    paste_apps(owner.hwnd, "text", version);
    println!("Unicode across processes and both stale-write guards passed");
    let start = Instant::now();
    let data = prepare(version);
    let prepared = start.elapsed();
    assert!(data.send(owner.hwnd));
    let sent = start.elapsed();
    let current = owner.published_version();
    other_process(owner.hwnd, "image", current);
    paste_apps(owner.hwnd, "image", current);
    let begin = Instant::now();
    let read = read_image_at(current).unwrap();
    let decoded = begin.elapsed();
    assert!(read == image);
    assert!(crate::platform::windows::pin::open_image(read));
    assert!(crate::platform::windows::pin::confirm_live_paint());
    crate::platform::windows::pin::close_all();
    println!("1080p prepare {prepared:?}, total to publish {sent:?}, clipboard import {decoded:?}");
    // A foreign producer may supply a MIME name alone, or a broken PNG
    // alongside a valid packed DIB. Never overwrite a concurrent copy.
    let data = prepare(current);
    // SAFETY: Both names are static NUL-terminated strings.
    let mime = unsafe { RegisterClipboardFormatW(w!("image/png")) };
    let png = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    assert!(publish(owner.hwnd, [(mime, data.png)], current));
    let version = owner.published_version();
    assert!(read_image_at(version).unwrap() == image);
    assert!(publish(
        owner.hwnd,
        [
            (png, Payload::from_bytes(b"invalid PNG").unwrap()),
            (CF_DIB.into(), data.dib),
        ],
        version
    ));
    let version = owner.published_version();
    assert!(read_image_at(version).unwrap() == image);
    println!("MIME PNG and fallback from invalid PNG verified");
    assert!(owner.clear());
    println!("PNG, DIB, system bitmap, pin and guarded cleanup passed");
}
