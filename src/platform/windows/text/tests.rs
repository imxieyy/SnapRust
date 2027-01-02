//! Interactive checks use only a disposable owner and its own EDIT. No global
//! input injection, clipboard access, user text logging or desktop capture.
use super::*;
use std::time::{Duration, Instant};

thread_local! {
    static ANSWERS: RefCell<Vec<(SessionId,EditorReply)>> = const { RefCell::new(Vec::new()) };
}

fn receive(session: SessionId, reply: EditorReply) {
    ANSWERS.with_borrow_mut(|v| v.push((session, reply)));
}

#[test]
fn reopens_unicode_text_with_native_line_breaks() {
    assert!(edit_text("").is_empty());
    let text = edit_text("首行\n\n第二行 😊\n");
    assert_eq!(
        String::from_utf16(&text).unwrap(),
        "首行\r\n\r\n第二行 😊\r\n\0"
    );
}

fn save_index() -> usize {
    bindings::ids().position(|id| id == "save").unwrap()
}

#[test]
fn inline_save_respects_remapping_exact_modifiers_and_unbinding() {
    let save = save_index();
    let ctrl = [true, false, false, false];
    let ctrl_shift = [true, false, true, false];
    assert!(inline_save(VK_S, ctrl));
    assert!(!inline_save(VK_S, ctrl_shift));
    bindings::set(save, "f8").unwrap();
    assert!(!inline_save(VK_S, ctrl));
    assert!(inline_save(VK_F8, [false; 4]));
    assert!(!inline_save(VK_F8, ctrl));
    bindings::set(save, "ctrl-shift-f8").unwrap();
    assert!(inline_save(VK_F8, ctrl_shift));
    assert!(!inline_save(VK_F8, [false; 4]));
    bindings::set(save, "alt-9").unwrap();
    assert!(inline_save(VK_9, [false, true, false, false]));
    bindings::set(save, "").unwrap();
    assert!(!inline_save(VK_9, [false, true, false, false]));
    assert!(!inline_save(VK_S, ctrl));
    bindings::reset();
}

#[test]
fn inline_save_leaves_typing_and_text_editing_keys_to_the_field() {
    for (chord, key, modifiers) in [
        ("s", VK_S, [false; 4]),
        ("shift-1", VK_1, [false, false, true, false]),
        ("ctrl-x", VK_X, [true, false, false, false]),
        ("ctrl-v", VK_V, [true, false, false, false]),
    ] {
        bindings::set(save_index(), chord).unwrap();
        assert!(!inline_save(key, modifiers));
    }
    bindings::reset();
}

fn pump(ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    // SAFETY: Only this dedicated test thread's queue is processed.
    unsafe {
        let mut msg = MSG::default();
        while Instant::now() < end {
            if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            } else {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }
}

struct Host(HWND);
impl Host {
    fn new() -> Self {
        // SAFETY: This thread creates and destroys its own temporary window.
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("SnapRust · 文字标注验证"),
                WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
                120,
                120,
                560,
                260,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!hwnd.is_null());
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
            Self(hwnd)
        }
    }
    fn field(&self, session: SessionId) -> Rc<Field> {
        self.field_with_text(session, "")
    }
    fn field_with_text(&self, session: SessionId, initial: &str) -> Rc<Field> {
        assert!(install(
            self.0,
            session,
            [18., 20., 300., 100.],
            24.,
            0xe53935,
            initial,
            receive
        ));
        pump(120);
        let field = active().expect("native EDIT did not gain focus");
        // SAFETY: Focus must remain with this test's own control.
        assert_eq!(unsafe { GetFocus() }, field.edit.get());
        field
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        // SAFETY: Destroy only this test's window and its owned popup.
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

#[test]
#[ignore = "Opens a disposable Windows text control on the interactive desktop"]
fn native_edit() {
    let host = Host::new();
    let input = host.field(31);
    // SAFETY: Synchronous messages go directly to our disposable EDIT.
    unsafe {
        let edit = input.edit.get();
        assert!(!field_history(&input, false, true));
        assert!(!field_history(&input, true, true));
        input.composing.set(true);
        SendMessageW(edit, WM_KEYDOWN, VK_RETURN.into(), 1);
        assert!(!input.key(VK_S, [true, false, false, false]));
        assert!(input.outcome.get().is_none());
        input.composing.set(false);
        SetWindowTextW(edit, w!("第一行"));
        SendMessageW(edit, EM_SETSEL, 3, 3);
        assert!(input.key(VK_RETURN, [false, false, true, false]));
        SendMessageW(edit, EM_REPLACESEL, 1, w!("第二行") as LPARAM);
        SendMessageW(edit, EM_SETSEL, 0, 3);
        style_field(&input, 30., 0x3869bd);
        assert_eq!(GetFocus(), edit);
        assert_eq!(input.color.get(), 0xbd6938);
        assert_eq!(
            SendMessageW(edit, windows_sys::Win32::UI::Controls::EM_GETSEL, 0, 0),
            3 << 16
        );
        assert!(!field_history(&input, true, true));
        assert!(field_history(&input, false, true));
        assert!(!field_history(&input, false, true));
        assert!(field_history(&input, true, true));
        assert_eq!(input.content(), "第一行\r\n第二行");
        assert!(!input.key(VK_C, [true, false, false, false]));
        SendMessageW(edit, WM_KEYDOWN, VK_RETURN.into(), 1);
        pump(60);
        let field = host.field_with_text(32, "已存在的文字");
        SendMessageW(field.edit.get(), WM_KEYDOWN, VK_ESCAPE.into(), 1);
        pump(60);
        let field = host.field_with_text(33, "第一行 😊\n完成后");
        assert_eq!(field.content(), "第一行 😊\r\n完成后");
        SendMessageW(field.edit.get(), EM_REPLACESEL, 1, w!("保存") as LPARAM);
        bindings::set(save_index(), "f8").unwrap();
        assert!(!field.key(VK_S, [true, false, false, false]));
        SendMessageW(field.edit.get(), WM_KEYDOWN, VK_F8.into(), 1);
        bindings::reset();
        field.request(Outcome::Commit);
        pump(60);
        let field = host.field(34);
        SetWindowTextW(field.edit.get(), w!("焦点"));
        SetFocus(host.0);
        pump(60);
    }
    let answers = ANSWERS.take();
    assert_eq!(answers.len(), 4);
    assert!(
        matches!(&answers[0],(31,EditorReply::Dialog(DialogResult::Annotation(t))) if t=="第一行\r\n第二行")
    );
    assert!(matches!(
        &answers[1],
        (32, EditorReply::Dialog(DialogResult::Cancelled))
    ));
    assert!(
        matches!(&answers[2],(33,EditorReply::SaveAnnotation(t)) if t=="第一行 😊\r\n完成后保存")
    );
    assert!(
        matches!(&answers[3],(34,EditorReply::Dialog(DialogResult::Annotation(t))) if t=="焦点")
    );
    assert!(active().is_none());
}

mod tsf;

#[test]
#[ignore = "Uses the installed Doubao IME on a dedicated interactive test thread"]
fn doubao_ime() {
    tsf::check(&["豆包", "doubao"]);
}

#[test]
#[ignore = "Uses the installed Microsoft Pinyin IME on a dedicated interactive test thread"]
fn microsoft_pinyin() {
    tsf::check(&["微软拼音", "microsoft pinyin"]);
}
