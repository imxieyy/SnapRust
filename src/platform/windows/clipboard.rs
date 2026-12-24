//! Immediate clipboard writes on the UI thread. Image encoding has already
//! finished on the export worker. We never read back the user's clipboard.
use std::{mem, ptr};
use windows_sys::{
    Win32::{
        Foundation::{GetLastError, GlobalFree, HGLOBAL, NO_ERROR},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, OpenClipboard,
                RegisterClipboardFormatW, SetClipboardData,
            },
            Memory::{GHND, GlobalAlloc, GlobalLock, GlobalUnlock},
            Ole::CF_UNICODETEXT,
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
    let version = clipboard_version();
    publish(CF_UNICODETEXT.into(), &unicode_text(text), version)
}

pub(crate) fn copy_png(png: &[u8], version: i64) -> bool {
    if !png.starts_with(b"\x89PNG\r\n\x1a\n") || clipboard_version() != version {
        return false;
    }
    // SAFETY: w! provides a static, NUL-terminated UTF-16 format name.
    let format = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    publish(format, png, version)
}

/// Own the movable block until SetClipboardData accepts it.
struct Payload(HGLOBAL);

impl Payload {
    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        // SAFETY: GHND allocates movable, zeroed storage. Lock only for
        // the copy and release the pointer before transferring ownership.
        unsafe {
            let handle = GlobalAlloc(GHND, bytes.len());
            if handle.is_null() {
                return None;
            }
            let block = Self(handle);
            let data = GlobalLock(handle);
            if data.is_null() {
                return None;
            }
            ptr::copy_nonoverlapping(bytes.as_ptr(), data.cast(), bytes.len());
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

fn publish(format: u32, bytes: &[u8], version: i64) -> bool {
    // SAFETY: Borrow the UI thread's active window for this call only.
    // A NULL owner would make SetClipboardData fail after EmptyClipboard.
    let owner = unsafe { GetActiveWindow() };
    if format == 0 || owner.is_null() {
        return false;
    }
    let Some(payload) = Payload::from_bytes(bytes) else {
        return false;
    };
    // SAFETY: The UI thread opens and closes the clipboard synchronously.
    // Check under the lock so a copy made during encoding always wins.
    unsafe {
        if OpenClipboard(owner) == 0 {
            return false;
        }
        let sent = clipboard_version() == version
            && EmptyClipboard() != 0
            && !SetClipboardData(format, payload.0).is_null();
        if sent {
            mem::forget(payload); // Windows now owns this HGLOBAL.
        }
        CloseClipboard();
        sent
    }
}

#[cfg(test)]
mod tests {
    use super::unicode_text;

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
