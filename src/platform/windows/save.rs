//! Shared native Save As dialog for a frozen selection or a pinned picture.
use super::message;
use crate::events::{self, DialogResult, EditorReply, SessionId};
use gpui::{App, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows_sys::{
    Win32::{Foundation::HWND, UI::Controls::Dialogs::*},
    core::w,
};

pub(super) fn editor(window: &Window, session: SessionId, cx: &mut App) {
    // Enter the modal loop on the UI thread after releasing GPUI's window
    // borrow. Focus and activation callbacks can run while the dialog is open.
    window
        .spawn(cx, async move |cx| {
            let owner = cx.update(|window, _| {
                match HasWindowHandle::window_handle(window).ok()?.as_raw() {
                    RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
                    _ => None,
                }
            });
            let path = match owner {
                Ok(Some(hwnd)) => destination(hwnd, "另存截图"),
                Ok(None) => {
                    message("无法打开保存窗口，请稍后重试。");
                    None
                }
                Err(_) => return, // The original window has already closed.
            };
            let result = path.map_or(DialogResult::Cancelled, DialogResult::SaveTo);
            events::reply(session, EditorReply::Dialog(result));
        })
        .detach();
}

pub(super) fn destination(owner: HWND, title: &str) -> Option<PathBuf> {
    let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
    let mut path = vec![0u16; 32768];
    for (dst, ch) in path.iter_mut().zip("SnapRust.png".encode_utf16()) {
        *dst = ch;
    }
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        lpstrTitle: title.as_ptr(),
        lpstrFilter: w!("PNG 图片\0*.png\0"),
        lpstrDefExt: w!("png"),
        nFilterIndex: 1,
        Flags: OFN_EXPLORER
            | OFN_ENABLESIZING
            | OFN_NOCHANGEDIR
            | OFN_OVERWRITEPROMPT
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_DONTADDTORECENT,
        ..Default::default()
    };
    // SAFETY: Called on the owner's UI thread. The editor dialog state or
    // pin export guard keeps the owner alive throughout this modal call.
    // Windows borrows the title, filter and path buffer only until return.
    unsafe {
        if GetSaveFileNameW(&mut dialog) == 0 {
            if CommDlgExtendedError() != 0 {
                message("无法打开保存窗口，请稍后重试。");
            }
            return None;
        }
    }
    let selected = confirmed_png(&path);
    if selected.is_none() {
        message("请使用以 .png 结尾的文件名。");
    }
    selected
}

// lpstrDefExt resolves a missing suffix before the system overwrite prompt.
// Never change the path after Windows has asked the user to confirm it.
fn confirmed_png(buffer: &[u16]) -> Option<PathBuf> {
    let len = buffer.iter().position(|&ch| ch == 0)?;
    let path = PathBuf::from(OsString::from_wide(&buffer[..len]));
    path.extension()?
        .eq_ignore_ascii_case("png")
        .then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_exact_png_path_confirmed_by_windows_is_accepted() {
        let name = r"C:\截图\已有文件.PNG";
        let input: Vec<_> = format!("{name}\0leftover").encode_utf16().collect();
        assert_eq!(confirmed_png(&input), Some(PathBuf::from(name)));
        for invalid in ["", "\0", "截图\0", "截图.png.jpg\0", "未终止.png"] {
            assert_eq!(
                confirmed_png(&invalid.encode_utf16().collect::<Vec<_>>()),
                None
            );
        }
    }
}
