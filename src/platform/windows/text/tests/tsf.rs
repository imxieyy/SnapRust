//! Only the test thread's input profile is switched, never installed, enabled
//! or made a default. Restore the previous profile on both success and unwind.
use super::*;
use ::windows::{
    Win32::{
        Foundation::{LPARAM as L, WPARAM as W},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
        UI::TextServices::*,
    },
    core::Interface,
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Matches the successful STA initialization below.
        unsafe {
            CoUninitialize();
        }
    }
}

struct Thread(ITfThreadMgr);
impl Drop for Thread {
    fn drop(&mut self) {
        // SAFETY: Matches this thread's successful Activate.
        unsafe {
            let _ = self.0.Deactivate();
        }
    }
}

struct Original {
    manager: ITfInputProcessorProfileMgr,
    profile: TF_INPUTPROCESSORPROFILE,
    layout: HKL,
}

impl Original {
    fn select(&self, profile: &TF_INPUTPROCESSORPROFILE) -> bool {
        // SAFETY: No flags affecting the process, session or registry. Pointers
        // refer to a live TSF profile returned on this same STA.
        unsafe {
            self.manager
                .ActivateProfile(
                    profile.dwProfileType,
                    profile.langid,
                    &profile.clsid,
                    &profile.guidProfile,
                    profile.hkl,
                    0,
                )
                .is_ok()
        }
    }
    fn current(&self) -> TF_INPUTPROCESSORPROFILE {
        let mut profile = TF_INPUTPROCESSORPROFILE::default();
        // SAFETY: Write a single thread-local profile into this stack value.
        unsafe {
            self.manager
                .GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut profile)
                .unwrap();
        }
        profile
    }
}

impl Drop for Original {
    fn drop(&mut self) {
        // SAFETY: This was a loaded layout of our own test thread. No changes
        // are made to installed IMEs or to other applications' input queues.
        unsafe {
            if GetKeyboardLayout(0) != self.layout {
                ActivateKeyboardLayout(self.layout, 0);
            }
        }
        let mut selected = TF_INPUTPROCESSORPROFILE::default();
        // SAFETY: A second activation is unnecessary when this thread already
        // had Doubao selected. Do not disturb the IME's open/conversion mode.
        let unchanged = unsafe {
            self.manager
                .GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut selected)
                .is_ok()
        } && matches_profile(&self.profile, &selected);
        if !unchanged {
            self.select(&self.profile);
        }
    }
}

fn matches_profile(a: &TF_INPUTPROCESSORPROFILE, b: &TF_INPUTPROCESSORPROFILE) -> bool {
    a.dwProfileType == b.dwProfileType
        && a.langid == b.langid
        && a.clsid == b.clsid
        && a.guidProfile == b.guidProfile
}

fn focused_edit(field: &Field) -> HWND {
    let edit = field.edit.get();
    assert!(!edit.is_null() && active().is_some_and(|f| f.id == field.id));
    // SAFETY: Both handles belong to this test thread's active Field.
    unsafe {
        assert_eq!(GetForegroundWindow(), field.panel.get());
        assert_eq!(GetFocus(), edit);
    }
    edit
}

fn native_mode(edit: HWND) -> Option<bool> {
    // SAFETY: Briefly borrow only the test EDIT's IME context. Query its
    // conversion flags without changing the profile or reading compositions.
    unsafe {
        let imc = ImmGetContext(edit);
        if imc.is_null() {
            return None;
        }
        let (mut mode, mut sentence) = (0, 0);
        let known = ImmGetConversionStatus(imc, &mut mode, &mut sentence) != 0;
        let open = ImmGetOpenStatus(imc) != 0;
        ImmReleaseContext(edit, imc);
        known.then_some(open && mode & IME_CMODE_NATIVE != 0)
    }
}

fn dotest(field: &Field, keys: &ITfKeystrokeMgr) {
    let native = native_mode(focused_edit(field));
    let mut consumed = 0;
    for key in [VK_N, VK_I, VK_H, VK_A, VK_O, VK_SPACE] {
        // SAFETY: Hand only these synthetic virtual keys to the private thread's
        // TSF manager. Stop on focus loss. No global keyboard APIs are used.
        unsafe {
            let edit = focused_edit(field);
            let wp = W(key.into());
            let scan = MapVirtualKeyW(key.into(), MAPVK_VK_TO_VSC);
            let down = L(((scan << 16) | 1) as isize);
            let up = L(down.0 | 0xc0000000);
            if keys.TestKeyDown(wp, down).unwrap().as_bool()
                && keys.KeyDown(wp, down).unwrap().as_bool()
            {
                consumed += 1;
            } else {
                assert_ne!(PostMessageW(edit, WM_KEYDOWN, wp.0, down.0), 0);
            }
            if !(keys.TestKeyUp(wp, up).unwrap().as_bool() && keys.KeyUp(wp, up).unwrap().as_bool())
            {
                assert_ne!(PostMessageW(edit, WM_KEYUP, wp.0, up.0), 0);
            }
        }
        pump(120);
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        pump(25);
        focused_edit(field);
        if !field.composing.get() && field.content() == "你好" {
            break;
        }
    }
    assert!(
        !field.composing.get() && field.content() == "你好",
        "Doubao did not commit the expected text in EDIT. TSF consumed {consumed}/6 synthetic \
         keydowns, IMM native mode {native:?}. Retry with SNAPRUST_MANUAL_IME=1 and physical keys."
    );
    // SAFETY: Exercise the real Enter handler on the disposable control.
    unsafe {
        SendMessageW(focused_edit(field), WM_KEYDOWN, VK_RETURN.into(), 1);
    }
    pump(80);
}

pub(super) fn check() {
    // SAFETY: Everything below runs on one STA. Guards are declared before
    // the COM objects they protect. TSF is restricted to this thread only.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        let _sta = Apartment;
        let thread: ITfThreadMgr =
            CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER).unwrap();
        thread.Activate().unwrap();
        let thread = Thread(thread);
        let keys: ITfKeystrokeMgr = thread.0.cast().unwrap();
        let manager: ITfInputProcessorProfileMgr =
            CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER).unwrap();
        let profiles: ITfInputProcessorProfiles = manager.cast().unwrap();
        let mut profile = TF_INPUTPROCESSORPROFILE::default();
        manager
            .GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut profile)
            .unwrap();
        assert_ne!(
            profile.dwProfileType, 0,
            "No input profile available for restore"
        );
        let host = Host::new();
        let prior = Original {
            manager,
            profile,
            layout: GetKeyboardLayout(0),
        };
        let all = prior.manager.EnumProfiles(0x0804).unwrap();
        let mut row = [TF_INPUTPROCESSORPROFILE::default()];
        let target = loop {
            let mut count = 0;
            all.Next(&mut row, &mut count).unwrap();
            assert_ne!(count, 0, "No enabled Doubao input method found");
            let p = row[0];
            if p.dwProfileType != TF_PROFILETYPE_INPUTPROCESSOR
                || p.dwFlags & TF_IPP_FLAG_ENABLED == 0
            {
                continue;
            }
            let Ok(name) =
                profiles.GetLanguageProfileDescription(&p.clsid, p.langid, &p.guidProfile)
            else {
                continue;
            };
            let name = name.to_string().to_lowercase();
            if name.contains("豆包") || name.contains("doubao") {
                break p;
            }
        };
        if prior.profile.langid != target.langid {
            let mut layouts = [null_mut(); 64];
            let n = GetKeyboardLayoutList(layouts.len() as i32, layouts.as_mut_ptr());
            let hkl = layouts[..n as usize]
                .iter()
                .copied()
                .find(|h| *h as usize as u16 == target.langid)
                .expect("No loaded Simplified Chinese keyboard layout");
            assert!(!ActivateKeyboardLayout(hkl, 0).is_null());
            pump(200);
        }
        if !matches_profile(&prior.profile, &target) {
            assert!(prior.select(&target), "TSF could not activate Doubao");
        }
        let input = host.field(71);
        pump(450);
        let current = prior.current();
        assert!(
            matches_profile(&current, &target)
                && keys.GetForeground().is_ok_and(|id| id == target.clsid),
            "Doubao is not the active profile for this test thread"
        );
        let view = thread
            .0
            .GetFocus()
            .unwrap()
            .GetTop()
            .unwrap()
            .GetActiveView()
            .unwrap();
        assert_eq!(view.GetWnd().unwrap().0, focused_edit(&input));
        if std::env::var_os("SNAPRUST_MANUAL_IME").is_some_and(|v| v == "1") {
            eprintln!("请在 SnapRust 验证窗口输入 nihao，按空格选“你好”，再按回车。");
            let deadline = Instant::now() + Duration::from_secs(40);
            while active().is_some() && Instant::now() < deadline {
                pump(20);
            }
        } else {
            dotest(&input, &keys);
        }
        assert!(
            matches!(ANSWERS.take().as_slice(),[(71,EditorReply::Dialog(DialogResult::Annotation(t)))] if t=="你好"),
            "Expected exactly one committed Chinese annotation from the test EDIT"
        );
    }
}
