//! Immediate clipboard writes on the UI thread. Image encoding has already
//! finished on the export worker. Only the explicit clipboard pin command
//! reads image bytes. It releases the clipboard before decoding on a worker.
mod bitmap;
#[cfg(test)]
mod isolated;
#[cfg(test)]
mod live;
use crate::capture::Picture;
use snaprust_core::output::{self, Destination};
use std::{mem, ptr};
use windows_sys::{
    Win32::{
        Foundation::{GetLastError, GlobalFree, HGLOBAL, HWND, NO_ERROR},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
                OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
            },
            Memory::{GHND, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{CF_DIB, CF_DIBV5, CF_UNICODETEXT},
        },
        UI::Input::KeyboardAndMouse::GetActiveWindow,
    },
    core::w,
};

pub(crate) fn clipboard_version() -> i64 {
    // SAFETY: This only reads a counter, without opening the clipboard.
    i64::from(unsafe { GetClipboardSequenceNumber() })
}

fn unicode_text(text: &str) -> Vec<u8> {
    // CF_UNICODETEXT requires CRLF and a single terminating UTF-16 NUL.
    text.replace("\r\n", "\n")
        .replace(['\r', '\n'], "\r\n")
        .replace('\0', "�")
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

pub(crate) fn copy_text(text: &str) -> bool {
    copy_text_at(text, clipboard_version())
}

pub(crate) fn copy_text_at(text: &str, version: i64) -> bool {
    let Some(payload) = Payload::from_bytes(&unicode_text(text)) else {
        return false;
    };
    // SAFETY: Text copying is an immediate operation on the active UI thread.
    publish(
        unsafe { GetActiveWindow() },
        [(CF_UNICODETEXT.into(), payload)],
        version,
    )
}

pub(crate) enum Export {
    Saved,
    Clipboard(Prepared),
}

pub(crate) struct Prepared {
    png: Payload,
    dib: Payload,
    version: i64,
}

/// Run on the export worker. Both movable blocks are complete and unlocked
/// before the UI opens the clipboard, including on very large selections.
pub(crate) fn encode(image: &Picture, destination: Destination) -> Result<Export, String> {
    match output::encode(image, destination)? {
        output::Export::Saved => Ok(Export::Saved),
        output::Export::Clipboard { png, version } => {
            let error = "内存不足，请缩小图片或另存为文件。";
            let block = Payload::from_bytes(&png).ok_or(error)?;
            drop(png);
            let bytes = bitmap::size(image).ok_or(error)?;
            let dib = Payload::new(bytes, |out| bitmap::write(image, out)).ok_or(error)?;
            Ok(Export::Clipboard(Prepared {
                png: block,
                dib,
                version,
            }))
        }
    }
}

impl Prepared {
    pub(super) fn send(self, owner: HWND) -> bool {
        // SAFETY: w! provides a static, NUL-terminated UTF-16 format name.
        let format = unsafe { RegisterClipboardFormatW(w!("PNG")) };
        publish(
            owner,
            [(format, self.png), (CF_DIB.into(), self.dib)],
            self.version,
        )
    }
}

pub(crate) fn finish_export(result: Export, window: &gpui::Window) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Export::Clipboard(data) = result else {
        return true;
    };
    // Reacquire the still-live editor instead of depending on focus after
    // encoding. No native handle crosses the worker boundary.
    match HasWindowHandle::window_handle(window)
        .ok()
        .map(|h| h.as_raw())
    {
        Some(RawWindowHandle::Win32(h)) => data.send(h.hwnd.get() as HWND),
        _ => false,
    }
}

/// Own the movable block until SetClipboardData accepts it.
struct Payload(HGLOBAL);

// SAFETY: An unlocked HGLOBAL belongs to the process, not a thread. No
// outstanding lock or borrowed pointer escapes the private constructor.
// Sole ownership transfers once, to the UI or to Windows on publication.
unsafe impl Send for Payload {}

impl Payload {
    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        Self::new(bytes.len(), |out| out.copy_from_slice(bytes))
    }

    fn new(len: usize, fill: impl FnOnce(&mut [u8])) -> Option<Self> {
        // SAFETY: GHND allocates movable, zeroed storage. Lock only for
        // the copy and release the pointer before transferring ownership.
        unsafe {
            let handle = GlobalAlloc(GHND, len);
            if handle.is_null() {
                return None;
            }
            let block = Self(handle);
            let data = GlobalLock(handle);
            if data.is_null() {
                return None;
            }
            fill(std::slice::from_raw_parts_mut(data.cast(), len));
            // Releasing the last lock returns zero with NO_ERROR.
            if GlobalUnlock(handle) != 0 || GetLastError() != NO_ERROR {
                return None;
            }
            Some(block)
        }
    }
}

impl Drop for Payload {
    fn drop(&mut self) {
        // SAFETY: Only unsent blocks reach Drop.
        unsafe { GlobalFree(self.0) };
    }
}

fn publish<const N: usize>(owner: HWND, items: [(u32, Payload); N], version: i64) -> bool {
    // A NULL owner would make SetClipboardData fail after EmptyClipboard.
    if owner.is_null() || items.iter().any(|(format, _)| *format == 0) {
        return false;
    }
    // SAFETY: The UI thread opens and closes the clipboard synchronously.
    // Check under the lock so a copy made during encoding always wins.
    unsafe {
        if OpenClipboard(owner) == 0 {
            return false;
        }
        let mut sent = false;
        if clipboard_version() == version && EmptyClipboard() != 0 {
            #[cfg(test)]
            if !live::mark_test_data() {
                CloseClipboard();
                return false;
            }
            for (format, payload) in items {
                if !SetClipboardData(format, payload.0).is_null() {
                    mem::forget(payload); // Windows now owns this HGLOBAL.
                    sent = true;
                }
            }
        }
        CloseClipboard();
        sent
    }
}

fn snapshot(format: u32) -> Option<Vec<u8>> {
    // SAFETY: The caller holds the clipboard open for the entire copy. Only
    // formats backed by a global memory object are accepted. The borrowed
    // handle stays owned by Windows and is never used after CloseClipboard.
    unsafe {
        let handle = GetClipboardData(format);
        if handle.is_null() {
            return None;
        }
        let len = GlobalSize(handle);
        if !(1..=256 * 1024 * 1024).contains(&len) {
            return None;
        }
        let mut data = Vec::new();
        data.try_reserve_exact(len).ok()?;
        let source = GlobalLock(handle);
        if source.is_null() {
            return None;
        }
        data.extend_from_slice(std::slice::from_raw_parts(source.cast(), len));
        GlobalUnlock(handle);
        Some(data)
    }
}

pub(crate) fn read_image() -> Result<Picture, &'static str> {
    read_image_at(clipboard_version())
}

fn read_image_at(mut version: i64) -> Result<Picture, &'static str> {
    // SAFETY: Both clipboard format names have static, terminated storage.
    let formats = unsafe {
        [
            (RegisterClipboardFormatW(w!("PNG")), true),
            (RegisterClipboardFormatW(w!("image/png")), true),
            (u32::from(CF_DIBV5), false),
            (u32::from(CF_DIB), false),
        ]
    };
    for (format, png) in formats {
        if format == 0 {
            continue;
        }
        // SAFETY: A NULL owner is sufficient for a read-only transaction.
        // Release before decoding or trying the next format. Delayed rendering
        // may advance the counter while we still hold the clipboard open.
        let data = unsafe {
            if OpenClipboard(ptr::null_mut()) == 0 {
                return Err("剪贴板正被占用，请稍后重试。");
            }
            if version != clipboard_version() {
                CloseClipboard();
                return Err("剪贴板已变化，请重新贴图。");
            }
            let bytes = snapshot(format);
            version = clipboard_version();
            CloseClipboard();
            bytes
        };
        if let Some(bytes) = data
            && let Some(image) = bitmap::decode_owned(png, bytes)
        {
            return Ok(Picture::new(image));
        }
    }
    Err("找不到支持的图片，请先复制一张大小适中的 PNG 或位图。")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movable_blocks_preserve_both_image_formats_without_using_the_clipboard() {
        check_image_formats(641, 257);
    }

    #[test]
    fn long_capture_keeps_all_rows_in_png_and_dib() {
        check_image_formats(64, 16_000);
    }

    fn check_image_formats(width: u32, height: u32) {
        let image = Picture::new(image::RgbaImage::from_fn(width, height, |x, y| {
            image::Rgba([x as u8, (y >> 8) as u8, y as u8, 255])
        }));
        let source = image.clone();
        let Export::Clipboard(prepared) =
            std::thread::spawn(move || encode(&source, Destination::Clipboard { version: 7 }))
                .join()
                .unwrap()
                .unwrap()
        else {
            panic!("expected encoded image")
        };
        assert_eq!(prepared.version, 7);
        for (handle, is_png) in [(prepared.png, true), (prepared.dib, false)] {
            // SAFETY: These movable blocks are owned exclusively by this
            // test. Re-lock after writing and release before the RAII free.
            let actual = unsafe {
                let len = GlobalSize(handle.0);
                assert!(len > 0);
                let data = GlobalLock(handle.0);
                assert!(!data.is_null());
                let result = bitmap::decode(is_png, std::slice::from_raw_parts(data.cast(), len));
                GlobalUnlock(handle.0);
                result
            };
            assert!(actual.as_ref() == Some(image.as_ref()));
        }
    }

    #[test]
    fn unicode_payload_preserves_lines_and_surrogate_pairs() {
        let expected: Vec<u8> = "截图\r\nA\r\n📌\r\n�B\0"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(unicode_text("截图\r\nA\n📌\r\0B"), expected);
        assert_eq!(unicode_text(""), [0, 0]);
    }
}
