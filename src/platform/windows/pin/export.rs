//! A pin stays alive during its save dialog or export. Workers enqueue
//! results by request token. No HWND or borrowed image crosses threads.
use super::super::{clipboard, message};
use super::{PINS, Pin};
use crate::{
    events::{self, Event},
    output::{Destination, Export, encode},
};
use std::{cell::Cell, ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows_sys::{
    Win32::{Foundation::HWND, UI::Controls::Dialogs::*},
    core::w,
};

thread_local! {
    // Two different pins can start copying at the same clipboard version.
    static COPY_ID: Cell<u64> = const {Cell::new(0)};
    static NEXT: Cell<u64> = const {Cell::new(0)};
}

#[derive(Default)]
pub(super) struct Job {
    busy: Cell<bool>,
    token: Cell<Option<u64>>,
}

pub(crate) fn complete(token: u64, result: Result<Export, String>) {
    let owner = PINS.with_borrow(|pins| {
        pins.iter()
            .find(|p| p.output.token.get() == Some(token))
            .cloned()
    });
    if let Some(pin) = owner {
        pin.output.token.set(None);
        pin.complete(token, result);
    }
}

impl Job {
    pub(super) fn busy(&self) -> bool {
        self.busy.get()
    }
}

impl Pin {
    pub(super) fn copy(&self) {
        if self.output.busy.replace(true) {
            return;
        }
        let version = clipboard::clipboard_version();
        self.start(Destination::Clipboard { version });
    }

    pub(super) fn save(&self) {
        if self.output.busy.replace(true) {
            return;
        }
        if let Some(path) = destination(self.hwnd) {
            self.start(Destination::File(path));
        } else {
            self.output.busy.set(false);
        }
    }

    pub(super) fn start(&self, destination: Destination) {
        let image = self.image.clone();
        let token = NEXT.get().wrapping_add(1);
        NEXT.set(token);
        if matches!(destination, Destination::Clipboard { .. }) {
            COPY_ID.set(token);
        }
        self.output.busy.set(true);
        self.output.token.set(Some(token));
        let worker = std::thread::Builder::new()
            .name("pin-export".to_owned())
            .spawn(move || {
                let result = std::panic::catch_unwind(|| encode(&image, destination))
                    .unwrap_or_else(|_| Err("处理贴图失败，请重试。".into()));
                events::send(Event::PinExported(token, result));
            });
        if worker.is_err() {
            self.output.token.set(None);
            self.output.busy.set(false);
            message("无法启动贴图导出，请稍后重试。");
        }
    }

    fn complete(&self, token: u64, result: Result<Export, String>) {
        match result {
            Ok(Export::Saved) => {}
            Ok(Export::Clipboard(data)) => {
                if token == COPY_ID.get() && !data.send(self.hwnd) {
                    message("剪贴板已变化或无法写入，请重新复制贴图。");
                }
            }
            Err(reason) => message(&reason),
        }
        self.output.busy.set(false);
    }
}

fn destination(owner: HWND) -> Option<PathBuf> {
    let mut path = vec![0u16; 32768];
    for (dst, ch) in path.iter_mut().zip("SnapRust.png".encode_utf16()) {
        *dst = ch;
    }
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        lpstrTitle: w!("另存贴图"),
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
    // SAFETY: The busy guard keeps this owner alive throughout the UI-thread
    // modal loop. All pointers are either static or valid until it returns.
    unsafe {
        if GetSaveFileNameW(&mut dialog) == 0 {
            if CommDlgExtendedError() != 0 {
                message("无法打开保存窗口，请稍后重试。");
            }
            return None;
        }
    }
    let len = path.iter().position(|&ch| ch == 0)?;
    let path = PathBuf::from(OsString::from_wide(&path[..len]));
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"))
    {
        message("请使用以 .png 结尾的文件名。");
        return None;
    }
    Some(path)
}
