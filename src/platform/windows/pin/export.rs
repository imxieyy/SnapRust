//! A pin stays alive during its save dialog or export. Workers enqueue
//! results by request token. No HWND or borrowed image crosses threads.
use super::super::{clipboard, message, save};
use super::{PINS, Pin};
use crate::{
    events::{self, Event},
    output::{Destination, Export, encode},
};
use std::cell::Cell;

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
        if let Some(path) = save::destination(self.hwnd, "另存贴图") {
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
