//! The system EDIT control owns composition, caret and candidate UI. Its owner
//! is an independent popup so that GPUI's DirectComposition surface cannot
//! draw over the field. Message handlers never call back into GPUI directly.
mod render;
#[cfg(test)]
mod tests;

use super::super::TextInput;
use super::settings;
use crate::events::{self, DialogResult, EditorReply, SessionId};
use crate::ui::editor::bindings;
use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use render::Face;
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
    rc::Rc,
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        Graphics::Gdi::{
            ClientToScreen, DC_BRUSH, GetStockObject, HDC, SetBkColor, SetDCBrushColor,
            SetTextColor,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::{
                EM_CANUNDO, EM_REPLACESEL, EM_SCROLLCARET, EM_SETLIMITTEXT, EM_SETMARGINS,
                EM_SETSEL, EM_UNDO,
            },
            HiDpi::GetDpiForWindow,
            Input::{Ime::*, KeyboardAndMouse::*},
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

pub(crate) const SERVICE: TextInput = TextInput {
    // Windows automatically attaches the active IME when EDIT gains focus.
    prepare: |_| {},
    begin,
    commit,
    style,
    history,
    bounds: render::bounds,
    draw: render::draw,
};

fn owner(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
        _ => None,
    }
}

fn begin(window: &Window, session: SessionId, frame: [f64; 4], size: f64, rgb: u32, initial: &str) {
    if !owner(window)
        .is_some_and(|hwnd| install(hwnd, session, frame, size, rgb, initial, events::reply))
    {
        events::reply(session, EditorReply::Dialog(DialogResult::Cancelled));
    }
}

fn commit(window: &Window, session: SessionId) {
    if let Some(field) = active().filter(|f| f.session == session && owner(window) == Some(f.owner))
    {
        field.request(Outcome::Commit);
    }
}

fn draft(window: &Window, session: SessionId) -> Option<Rc<Field>> {
    active().filter(|f| {
        f.session == session
            && owner(window) == Some(f.owner)
            && f.outcome.get().is_none()
            && !f.edit.get().is_null()
    })
}

fn style(window: &Window, session: SessionId, size: f64, rgb: u32) {
    if let Some(field) = draft(window, session) {
        style_field(&field, size, rgb);
    }
}

fn style_field(field: &Field, size: f64, rgb: u32) {
    // SAFETY: This thread owns the control. Keep the previous font alive
    // until EDIT accepts the replacement, without borrowing across messages.
    unsafe {
        let scale = f64::from(GetDpiForWindow(field.owner)) / 96.;
        let Some(face) = Face::new((size * scale) as f32) else {
            return;
        };
        let [_, r, g, b] = rgb.to_be_bytes();
        field.color.set(u32::from_le_bytes([r, g, b, 0]));
        let font = face.font;
        let _previous = field.face.replace(face);
        SendMessageW(field.edit.get(), WM_SETFONT, font as usize, 1);
        field.fit();
    }
}

fn history(window: &Window, session: SessionId, redo: bool, apply: bool) -> bool {
    draft(window, session).is_some_and(|field| field_history(&field, redo, apply))
}

fn field_history(field: &Field, redo: bool, apply: bool) -> bool {
    let edit = field.edit.get();
    // SAFETY: The standard EDIT has a single reversible operation. Each
    // successful EM_UNDO changes direction until the next text change.
    unsafe {
        if field.composing.get()
            || redo != field.can_redo.get()
            || SendMessageW(edit, EM_CANUNDO, 0, 0) == 0
        {
            return false;
        }
        if apply && SendMessageW(edit, EM_UNDO, 0, 0) == 0 {
            return false;
        }
    }
    true
}

const BEGIN: u32 = WM_APP + 0x421;
const FINISH: u32 = WM_APP + 0x422;
const RESIZE: u32 = WM_APP + 0x423;

thread_local! {
    static ACTIVE: RefCell<Option<Rc<Field>>> = const { RefCell::new(None) };
    static NEXT: Cell<usize> = const { Cell::new(0) };
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Outcome {
    Commit,
    Cancel,
    Save,
}

struct Field {
    owner: HWND,
    panel: Cell<HWND>,
    edit: Cell<HWND>,
    session: SessionId,
    id: usize,
    available: [i32; 4],
    face: RefCell<Face>,
    color: Cell<u32>,
    can_redo: Cell<bool>,
    initial: Cell<Vec<u16>>,
    composing: Cell<bool>,
    outcome: Cell<Option<Outcome>>,
    reply: fn(SessionId, EditorReply),
}

fn active() -> Option<Rc<Field>> {
    ACTIVE.with_borrow(Clone::clone)
}

#[cfg(test)]
pub(crate) fn commit_test_line() {
    let input = active().expect("missing annotation control");
    let edit = input.edit.get();
    // SAFETY: Messages are synchronous and restricted to the test editor.
    unsafe {
        assert!(!edit.is_null());
        assert_eq!(GetFocus(), edit);
        assert_ne!(SetWindowTextW(edit, w!("你好 SnapRust")), 0);
        SendMessageW(edit, WM_KEYDOWN, VK_RETURN.into(), 1);
    }
}

// Marks use LF. A multiline EDIT needs CRLF and counts caret offsets in
// UTF-16 code units. An empty vector means a new, already empty field.
fn edit_text(initial: &str) -> Vec<u16> {
    if initial.is_empty() {
        return Vec::new();
    }
    initial
        .replace('\n', "\r\n")
        .encode_utf16()
        .chain([0])
        .collect()
}

fn install(
    owner: HWND,
    session: SessionId,
    frame: [f64; 4],
    size: f64,
    rgb: u32,
    initial: &str,
    reply: fn(SessionId, EditorReply),
) -> bool {
    if active().is_some() || !frame.into_iter().all(f64::is_finite) {
        return false;
    }
    // SAFETY: Only the owning UI thread attaches a temporary subclass. Posting
    // defers activation until the borrowed GPUI event handler has returned.
    unsafe {
        let scale = f64::from(GetDpiForWindow(owner)) / 96.;
        let available = frame.map(|v| (v * scale).round() as i32);
        if available[2] <= 0 || available[3] <= 0 {
            return false;
        }
        let Some(face) = Face::new((size * scale) as f32) else {
            return false;
        };
        let id = NEXT.with(|counter| {
            let next = counter.get().wrapping_add(1);
            counter.set(next);
            next
        });
        if SetWindowSubclass(owner, Some(handler), id, 0) == 0 {
            return false;
        }
        let [_, r, g, b] = rgb.to_be_bytes();
        ACTIVE.set(Some(Rc::new(Field {
            owner,
            session,
            id,
            available,
            face: RefCell::new(face),
            reply,
            can_redo: Cell::new(false),
            color: Cell::new(u32::from_le_bytes([r, g, b, 0])),
            initial: Cell::new(edit_text(initial)),
            composing: Cell::new(false),
            outcome: Cell::new(None),
            panel: Cell::new(null_mut()),
            edit: Cell::new(null_mut()),
        })));
        if PostMessageW(owner, BEGIN, id, 0) == 0 {
            RemoveWindowSubclass(owner, Some(handler), id);
            ACTIVE.set(None);
            return false;
        }
        true
    }
}

fn inline_save(key: u16, modifiers: [bool; 4]) -> bool {
    let [control, alt, shift, win] = modifiers;
    // Don't look up plain typing (including Shift+digits) or steal native
    // text-editing combinations even if a screenshot command uses them.
    if !matches!(key, VK_F1..=VK_F19) && !control && !alt && !win {
        return false;
    }
    if control
        && !alt
        && !win
        && (matches!(key, VK_V | VK_Z) || !shift && matches!(key, VK_A | VK_C | VK_X | VK_Y))
    {
        return false;
    }
    settings::chord(key, modifiers).is_some_and(|chord| bindings::is_save_chord(&chord))
}

impl Field {
    fn key(&self, key: u16, modifiers: [bool; 4]) -> bool {
        // Return and Escape belong to an active input method first. Other
        // editing keys, including Ctrl+C/V/X/Z, always stay with the EDIT.
        if self.composing.get() {
            return false;
        }
        let [control, alt, shift, win] = modifiers;
        let edit = self.edit.get();
        match key {
            VK_RETURN | VK_ESCAPE if alt || win => return false,
            VK_ESCAPE => self.request(Outcome::Cancel),
            VK_RETURN if shift => {
                // SAFETY: The synchronous edit operation copies the static CRLF.
                unsafe {
                    SendMessageW(edit, EM_REPLACESEL, 1, w!("\r\n") as LPARAM);
                }
            }
            VK_RETURN => self.request(Outcome::Commit),
            VK_A if control && !alt && !shift && !win => {
                // SAFETY: Select all locally; no clipboard operation is needed.
                unsafe {
                    SendMessageW(edit, EM_SETSEL, 0, -1);
                }
            }
            _ if inline_save(key, modifiers) => self.request(Outcome::Save),
            _ => return false,
        }
        true
    }

    fn open(&self) -> bool {
        let [x, y, ..] = self.available;
        let mut point = POINT { x, y };
        // SAFETY: Parent and both children live on the same thread. Win32
        // owns the HWNDs until the panel or its GPUI owner is destroyed.
        unsafe {
            if ClientToScreen(self.owner, &mut point) == 0 {
                return false;
            }
            let instance = GetModuleHandleW(null());
            let panel = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                null(),
                WS_POPUP | WS_CLIPCHILDREN | WS_BORDER,
                point.x - 1,
                point.y - 1,
                1,
                1,
                self.owner,
                null_mut(),
                instance,
                null(),
            );
            self.panel.set(panel);
            if panel.is_null() || SetWindowSubclass(panel, Some(handler), self.id, 0) == 0 {
                return false;
            }
            let edit = CreateWindowExW(
                0,
                w!("EDIT"),
                null(),
                WS_CHILD
                    | WS_VISIBLE
                    | (ES_MULTILINE | ES_AUTOHSCROLL | ES_AUTOVSCROLL | ES_WANTRETURN) as u32,
                0,
                0,
                1,
                1,
                panel,
                null_mut(),
                instance,
                null(),
            );
            self.edit.set(edit);
            if edit.is_null() || SetWindowSubclass(edit, Some(handler), self.id, 0) == 0 {
                return false;
            }
            let font = self.face.borrow().font;
            SendMessageW(edit, WM_SETFONT, font as usize, 0);
            SendMessageW(edit, EM_SETLIMITTEXT, 16384, 0);
            SendMessageW(
                edit,
                EM_SETMARGINS,
                (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                0,
            );
            // This generation owns the copied text until the deferred BEGIN.
            // SetWindowTextW copies it synchronously on the owner thread.
            let initial = self.initial.take();
            if !initial.is_empty() {
                if SetWindowTextW(edit, initial.as_ptr()) == 0 {
                    return false;
                }
                let end = initial.len() - 1;
                SendMessageW(edit, EM_SETSEL, end, end as LPARAM);
            }
            self.fit();
            ShowWindow(panel, SW_SHOW);
            SetFocus(edit);
            GetFocus() == edit
        }
    }

    fn content(&self) -> String {
        // SAFETY: Only read our own Unicode EDIT field. No global clipboard
        // access or other application's window text is involved.
        unsafe {
            let hwnd = self.edit.get();
            let count = GetWindowTextLengthW(hwnd).clamp(0, 32768) + 1;
            let mut units = vec![0u16; count as usize];
            let copied = GetWindowTextW(hwnd, units.as_mut_ptr(), count);
            String::from_utf16_lossy(&units[..copied as usize])
        }
    }

    fn fit(&self) {
        let [_, _, max_w, max_h] = self.available;
        let content = self.content();
        let Some([w, h]) = self.face.borrow().measure(&content) else {
            return;
        };
        let w = (w + 12).max(72).min(max_w);
        let h = (h + 2).min(max_h);
        // SAFETY: Resizing never transfers focus or changes the anchor.
        unsafe {
            let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER;
            SetWindowPos(self.panel.get(), null_mut(), 0, 0, w + 2, h + 2, flags);
            SetWindowPos(self.edit.get(), null_mut(), 0, 0, w, h, flags);
            SendMessageW(self.edit.get(), EM_SCROLLCARET, 0, 0);
        }
    }

    fn request(&self, outcome: Outcome) {
        if self.outcome.get().is_some() {
            return;
        }
        self.outcome.set(Some(outcome));
        // SAFETY: Finish outside focus changes and GPUI event borrows. The
        // generation ID rejects stale messages even in the same editor session.
        unsafe {
            PostMessageW(self.owner, FINISH, self.id, 0);
        }
    }

    fn finish(&self, outcome: Outcome) {
        if !active().is_some_and(|f| f.id == self.id) {
            return;
        }
        ACTIVE.set(None);
        let (edit, panel) = (self.edit.get(), self.panel.get());
        // SAFETY: Only the UI owner thread handles this generation. Detach
        // first, before synchronous IME, focus and destruction notifications.
        unsafe {
            RemoveWindowSubclass(self.owner, Some(handler), self.id);
            let response = if outcome == Outcome::Cancel || edit.is_null() {
                EditorReply::Dialog(DialogResult::Cancelled)
            } else {
                if self.composing.get() {
                    let imc = ImmGetContext(edit);
                    if !imc.is_null() {
                        ImmNotifyIME(imc, NI_COMPOSITIONSTR, CPS_COMPLETE, 0);
                        ImmReleaseContext(edit, imc);
                    }
                }
                let text = self.content();
                if outcome == Outcome::Save {
                    EditorReply::SaveAnnotation(text)
                } else {
                    EditorReply::Dialog(DialogResult::Annotation(text))
                }
            };
            if !panel.is_null() {
                let restore = GetForegroundWindow() == panel;
                DestroyWindow(panel);
                if restore && IsWindowVisible(self.owner) != 0 {
                    SetFocus(self.owner);
                }
            }
            (self.reply)(self.session, response);
        }
    }
}

unsafe extern "system" fn handler(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _data: usize,
) -> LRESULT {
    // SAFETY: SetWindowSubclass only dispatches on the installing thread. Hold
    // an Rc, never a mutable borrow, across any potentially reentrant message.
    unsafe {
        let Some(field) = active().filter(|f| f.id == id) else {
            return DefSubclassProc(hwnd, msg, wp, lp);
        };
        if hwnd == field.owner {
            match msg {
                BEGIN if wp == id && field.panel.get().is_null() => {
                    if !field.open() {
                        field.finish(Outcome::Cancel);
                    }
                    return 0;
                }
                FINISH if wp == id => {
                    if let Some(outcome) = field.outcome.get() {
                        field.finish(outcome);
                    }
                    return 0;
                }
                // Allow GPUI toolbar clicks without committing the EDIT on focus loss.
                WM_MOUSEACTIVATE
                    if GetFocus() == field.edit.get()
                        && GetForegroundWindow() == field.panel.get() =>
                {
                    return MA_NOACTIVATE as LRESULT;
                }
                WM_NCDESTROY => field.finish(Outcome::Cancel),
                WM_MOVE | WM_DPICHANGED => field.request(Outcome::Commit),
                _ => {}
            }
        } else if hwnd == field.panel.get() {
            match msg {
                WM_CTLCOLOREDIT if lp as HWND == field.edit.get() => {
                    let dc = wp as HDC;
                    let [r, g, b, _] = field.color.get().to_le_bytes().map(u32::from);
                    let bg = if r * 3 + g * 6 + b > 1120 {
                        0x221916
                    } else {
                        0xfafafa
                    };
                    SetTextColor(dc, field.color.get());
                    SetBkColor(dc, bg);
                    SetDCBrushColor(dc, bg);
                    return GetStockObject(DC_BRUSH) as LRESULT;
                }
                WM_COMMAND if lp as HWND == field.edit.get() && wp >> 16 == EN_CHANGE as usize => {
                    field.can_redo.set(false);
                    PostMessageW(hwnd, RESIZE, id, 0);
                }
                RESIZE if wp == id => {
                    field.fit();
                    return 0;
                }
                WM_CLOSE => {
                    field.request(Outcome::Cancel);
                    return 0;
                }
                WM_NCDESTROY => {
                    field.panel.set(null_mut());
                    field.edit.set(null_mut());
                    field.finish(Outcome::Cancel);
                }
                _ => {}
            }
        } else if hwnd == field.edit.get() {
            match msg {
                EM_UNDO | WM_UNDO => {
                    let redo = field.can_redo.get();
                    let done = DefSubclassProc(hwnd, msg, wp, lp);
                    if done != 0 {
                        field.can_redo.set(!redo);
                    }
                    return done;
                }
                WM_IME_STARTCOMPOSITION => field.composing.set(true),
                WM_IME_ENDCOMPOSITION => field.composing.set(false),
                WM_KILLFOCUS => field.request(Outcome::Commit),
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    let key = wp as u16;
                    let modifiers = settings::modifiers();
                    // AltGr produces Ctrl+Right Alt on multilingual layouts.
                    let altgr = modifiers[0]
                        && modifiers[1]
                        && GetKeyState(VK_RMENU.into()) < 0
                        && matches!(key, VK_A..=VK_Z | VK_0..=VK_9);
                    if !altgr && field.key(key, modifiers) {
                        return 0;
                    }
                }
                // TranslateMessage already queued WM_CHAR for handled keys.
                WM_CHAR | WM_SYSCHAR if field.outcome.get() == Some(Outcome::Save) => return 0,
                WM_CHAR if !field.composing.get() && matches!(wp, 1 | 13 | 19 | 27) => return 0,
                _ => {}
            }
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}
