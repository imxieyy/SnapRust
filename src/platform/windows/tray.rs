//! A hidden top-level window shares GPUI's message loop. Unlike a message-only
//! window it also receives TaskbarCreated when Explorer restarts.
use super::{Global, hotkeys, session::Signal, settings};
use crate::{
    capture::Picture,
    events::{self, Event, WindowsCommand},
    platform::keys,
};
use snaprust_core::history::{History, MAX_ENTRIES};
use std::{
    cell::{Cell, RefCell},
    ptr,
    sync::OnceLock,
};
use windows_sys::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
                NIM_SETVERSION, NIN_SELECT, NINF_KEY, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
                Shell_NotifyIconW,
            },
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const CLASS: *const u16 = w!("SnapRust.Tray");
const ICON_ID: u32 = 1;
thread_local! {
    // Even the detached editor process can own native popup menus. Only
    // the attached resident installs hotkeys and a notification icon.
    static MENU_WINDOW: Cell<HWND> = const { Cell::new(ptr::null_mut()) };
    static OWNER: Cell<HWND> = const { Cell::new(ptr::null_mut()) };
    static HISTORY: RefCell<History> = RefCell::new(History::default());
}

pub(crate) fn remember(image: Picture) {
    HISTORY.with_borrow_mut(|history| history.remember(image));
}
const NOTIFY: u32 = WM_APP + 1;
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();

pub(super) fn owner() -> HWND {
    OWNER.get()
}

// HWND keeps the owner on its creating thread.
pub(crate) struct Tray {
    hwnd: HWND,
    instance: HINSTANCE,
}

impl Tray {
    pub(crate) fn install() -> Result<Self, &'static str> {
        let tray = Self::window()?;
        tray.attach()?;
        Ok(tray)
    }

    pub(crate) fn attach(&self) -> Result<(), &'static str> {
        OWNER.set(self.hwnd);
        register_hotkeys();
        if !add_icon(self.hwnd) {
            return Err("无法添加托盘图标，请重启 Windows 资源管理器后重试。");
        }
        Ok(())
    }

    pub(crate) fn registered(&self) -> bool {
        registered(self.hwnd)
    }

    pub(crate) fn retry(&self) {
        register_hotkeys();
        refresh_tip();
    }

    pub(crate) fn menu(&self, active: bool) {
        menu(self.hwnd, active)
    }

    pub(crate) fn history_enabled() -> bool {
        HISTORY.with_borrow(History::enabled)
    }

    // An editor session also needs a window for display changes and native
    // menus. Only attach() makes it an icon owner and registers a shortcut.
    pub(crate) fn window() -> Result<Self, &'static str> {
        const ERROR: &str = "无法初始化托盘，请重新启动 SnapRust。";
        // SAFETY: The class name and callback have static lifetime. GPUI
        // dispatches window messages on this thread until Tray is dropped.
        unsafe {
            let instance = GetModuleHandleW(ptr::null());
            let created =
                TASKBAR_CREATED.get_or_init(|| RegisterWindowMessageW(w!("TaskbarCreated")));
            if instance.is_null() || *created == 0 {
                return Err(ERROR);
            }
            let class = WNDCLASSW {
                hInstance: instance,
                lpszClassName: CLASS,
                lpfnWndProc: Some(window_proc),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(ERROR);
            }
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS,
                w!("SnapRust"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                instance,
                ptr::null(),
            );
            if hwnd.is_null() {
                UnregisterClassW(CLASS, instance);
                return Err(ERROR);
            }
            MENU_WINDOW.set(hwnd);
            Ok(Self { hwnd, instance })
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: The shell and hotkey refer to our own window, which is
        // destroyed last, synchronously, on the same UI thread.
        unsafe {
            if OWNER.get() == self.hwnd {
                OWNER.set(ptr::null_mut());
                hotkeys::detach(self.hwnd);
                Shell_NotifyIconW(NIM_DELETE, &notification(self.hwnd));
            }
            MENU_WINDOW.set(ptr::null_mut());
            DestroyWindow(self.hwnd);
            UnregisterClassW(CLASS, self.instance);
        }
    }
}

fn registered(hwnd: HWND) -> bool {
    OWNER.get() == hwnd && (0..settings::GLOBAL_COUNT).all(settings::available)
}

fn register_hotkeys() {
    // At startup and on retry an occupied chord must not block other actions.
    let _ = hotkeys::update(&settings::chords(), &[]);
}

pub(super) fn refresh_tip() {
    let hwnd = OWNER.get();
    if !hwnd.is_null() {
        // SAFETY: The UI thread owns this tray for the entire settings dialog.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &notification(hwnd)) };
    }
}

fn notification(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        uFlags: NIF_TIP | NIF_SHOWTIP,
        ..Default::default()
    };
    let shortcut = keys::display(&settings::current(0));
    let tip = if !shortcut.is_empty() && !hotkeys::active(0) {
        format!("SnapRust · 单击截图\n{shortcut} 不可用，请释放快捷键后右键重试")
    } else if !registered(hwnd) {
        "SnapRust · 单击截图\n部分快捷键不可用，右键可重试".to_owned()
    } else if shortcut.is_empty() {
        "SnapRust · 单击截图\n右键查看更多操作".to_owned()
    } else {
        format!("SnapRust · 区域截图 ({shortcut})\n右键查看更多操作")
    };
    for (unit, ch) in data.szTip.iter_mut().zip(tip.encode_utf16()) {
        *unit = ch;
    }
    data
}

fn add_icon(hwnd: HWND) -> bool {
    let mut data = notification(hwnd);
    data.uFlags |= NIF_ICON | NIF_MESSAGE;
    data.uCallbackMessage = NOTIFY;
    data.hIcon = icon();
    if data.hIcon.is_null() {
        return false;
    }
    // SAFETY: Explorer copies the icon synchronously. Set the notification
    // protocol after every add, including after an Explorer restart.
    unsafe {
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let added =
            Shell_NotifyIconW(NIM_ADD, &data) != 0 && Shell_NotifyIconW(NIM_SETVERSION, &data) != 0;
        DestroyIcon(data.hIcon);
        added
    }
}

// Pixel-hinted version of the viewfinder and orange R in scripts/icon.swift.
fn icon() -> HICON {
    const MARK: [&[u8; 16]; 16] = [
        b"   ..........   ",
        b" .####....####. ",
        b".#####....#####.",
        b".##..........##.",
        b".##..RRRRR...##.",
        b".##..RRRRRR..##.",
        b".....RR..RR.....",
        b".....RR..RR.....",
        b".....RRRRR......",
        b".....RR.RR......",
        b".##..RR..RR..##.",
        b".##..RR...RR.##.",
        b".##..........##.",
        b".#####....#####.",
        b" .####....####. ",
        b"   ..........   ",
    ];
    let mut mask = [0u8; 32];
    let mut pixels = [0u32; 256];
    for (i, ch) in MARK.iter().flat_map(|row| row.iter()).enumerate() {
        pixels[i] = match ch {
            b'#' => 0xfff5_f5f8,
            b'R' => 0xffff_783b,
            b'.' => 0xff22_242e,
            _ => {
                mask[i / 8] |= 0x80 >> (i % 8);
                0
            }
        };
    }
    // SAFETY: CreateIcon copies 16 word-aligned rows of 1-bit mask and 32-bit
    // BGRA pixels. The caller owns the returned icon, not the source arrays.
    unsafe {
        CreateIcon(
            ptr::null_mut(),
            16,
            16,
            1,
            32,
            mask.as_ptr(),
            pixels.as_ptr().cast(),
        )
    }
}

const REGION: usize = 1;
const FULL: usize = 2;
const OPEN: usize = 3;
const RETRY: usize = 4;
const QUIT: usize = 5;
const OCR: usize = 6;
const CLIP: usize = 7;
const TOGGLE: usize = 8;
const CLOSE: usize = 9;
const SETTINGS: usize = 10;
const HISTORY_TOGGLE: usize = 11;
const HISTORY_CLEAR: usize = 12;
const RECENT: usize = 20;

fn label(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn history_menu() -> HMENU {
    // SAFETY: The caller takes ownership of this menu on the UI thread.
    unsafe {
        let recent = CreatePopupMenu();
        if recent.is_null() {
            return recent;
        }
        // Snapshot just the dimensions. No borrow or image reference is held
        // across Win32 calls, including the nested menu loop.
        let (enabled, sizes) = HISTORY.with_borrow(|history| {
            let sizes: [_; MAX_ENTRIES] =
                std::array::from_fn(|i| history.get(i).map(|image| image.dimensions()));
            (history.enabled(), sizes)
        });
        AppendMenuW(
            recent,
            if enabled { MF_CHECKED } else { MF_STRING },
            HISTORY_TOGGLE,
            w!("本次运行记住已完成的截图"),
        );
        AppendMenuW(
            recent,
            if sizes[0].is_some() {
                MF_STRING
            } else {
                MF_GRAYED
            },
            HISTORY_CLEAR,
            w!("清空历史"),
        );
        for (idx, (width, height)) in sizes.into_iter().flatten().enumerate() {
            let title = label(&format!("贴图 {}　{width} × {height}", idx + 1));
            AppendMenuW(recent, MF_STRING, RECENT + idx, title.as_ptr());
        }
        recent
    }
}

pub(crate) fn show_history() {
    let hwnd = MENU_WINDOW.get();
    if !hwnd.is_null() {
        track_menu(hwnd, history_menu);
    }
}

fn shortcut_label(title: &str, action: Global) -> Vec<u16> {
    let slot = action as usize;
    let key = settings::current(slot);
    if key.is_empty() || !settings::available(slot) {
        label(title)
    } else {
        label(&format!("{title}\t{}", keys::display(&key)))
    }
}

// The caller owns the returned menu, if any.
fn popup_menu(active: bool) -> HMENU {
    // SAFETY: We have exclusive ownership while populating the menu with
    // static labels. No callbacks or pointers into application state.
    unsafe {
        let popup = CreatePopupMenu();
        if popup.is_null() {
            return popup;
        }
        let region = shortcut_label("区域截图", Global::Select);
        AppendMenuW(popup, MF_STRING, REGION, region.as_ptr());
        SetMenuDefaultItem(popup, REGION as u32, 0);
        AppendMenuW(
            popup,
            MF_STRING,
            FULL,
            shortcut_label("截取当前显示器", Global::Full).as_ptr(),
        );
        AppendMenuW(
            popup,
            MF_STRING,
            OCR,
            shortcut_label("框选识别文字", Global::Ocr).as_ptr(),
        );
        AppendMenuW(popup, MF_STRING, OPEN, w!("打开 PNG…"));
        AppendMenuW(popup, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(
            popup,
            MF_STRING,
            CLIP,
            shortcut_label("从剪贴板贴图", Global::PinClipboard).as_ptr(),
        );
        let available = if super::pin::any() {
            MF_STRING
        } else {
            MF_GRAYED
        };
        AppendMenuW(
            popup,
            available,
            TOGGLE,
            shortcut_label("隐藏或显示全部贴图", Global::TogglePins).as_ptr(),
        );
        AppendMenuW(popup, available, CLOSE, w!("关闭全部贴图"));
        let recent = history_menu();
        // On success the parent owns the submenu.
        if !recent.is_null()
            && AppendMenuW(
                popup,
                MF_POPUP,
                recent as usize,
                shortcut_label("截图历史", Global::History).as_ptr(),
            ) == 0
        {
            DestroyMenu(recent);
        }
        AppendMenuW(popup, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(popup, MF_STRING, SETTINGS, w!("快捷键设置…"));
        if !active {
            AppendMenuW(popup, MF_SEPARATOR, 0, ptr::null());
            AppendMenuW(popup, MF_STRING, RETRY, w!("重试注册不可用的快捷键"));
        }
        AppendMenuW(popup, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(popup, MF_STRING, QUIT, w!("退出 SnapRust"));
        popup
    }
}

fn menu(hwnd: HWND, active: bool) {
    track_menu(hwnd, || popup_menu(active));
}

fn track_menu(hwnd: HWND, build: impl FnOnce() -> HMENU) {
    let mut pos = POINT::default();
    // SAFETY: This UI-thread window owns the popup during the nested menu
    // loop. The menu is destroyed before dispatching any command.
    let chosen = unsafe {
        if GetCursorPos(&mut pos) == 0 {
            return;
        }
        let popup = build();
        if popup.is_null() {
            return;
        }
        SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(
            popup,
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY | TPM_NOANIMATION,
            pos.x,
            pos.y,
            0,
            hwnd,
            ptr::null(),
        );
        DestroyMenu(popup);
        PostMessageW(hwnd, WM_NULL, 0, 0);
        choice as usize
    };
    match chosen {
        REGION => send(WindowsCommand::Select),
        FULL => send(WindowsCommand::Shortcut(Global::Full)),
        OPEN => send(WindowsCommand::Open),
        OCR => send(WindowsCommand::Shortcut(Global::Ocr)),
        CLIP => send(WindowsCommand::Shortcut(Global::PinClipboard)),
        TOGGLE => send(WindowsCommand::Shortcut(Global::TogglePins)),
        CLOSE => send(WindowsCommand::ClosePins),
        SETTINGS => {
            // SAFETY: Route this command to our own UI thread after menu teardown.
            unsafe { PostMessageW(hwnd, WM_COMMAND, SETTINGS, 0) };
        }
        HISTORY_TOGGLE => HISTORY.with_borrow_mut(History::toggle),
        HISTORY_CLEAR => HISTORY.with_borrow_mut(History::clear),
        RECENT.. => {
            if let Some(image) = HISTORY.with_borrow(|h| h.get(chosen - RECENT).cloned()) {
                events::send(Event::Pin(image));
            }
        }
        QUIT => send(WindowsCommand::Quit),
        RETRY if OWNER.get() == hwnd => {
            register_hotkeys();
            refresh_tip();
        }
        RETRY => Signal::Retry.notify(),
        _ => {}
    }
}

fn send(command: WindowsCommand) {
    events::send(Event::Windows(command));
}

fn icon_message(param: LPARAM) -> Option<u32> {
    let packed = param as u32;
    (packed >> 16 == ICON_ID).then_some(packed & 0xffff)
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // Do not let callbacks unwind through user32. GPUI work is queued until
    // after we return; no callback stores a borrowed pointer.
    std::panic::catch_unwind(|| {
        match msg {
            WM_HOTKEY if OWNER.get() == hwnd => {
                if let Some(action) = hotkeys::action(w, l)
                    && !super::dialogs::record_hotkey(action as usize)
                {
                    send(WindowsCommand::Shortcut(action));
                }
            }
            WM_COMMAND if w == SETTINGS && l == 0 => send(WindowsCommand::Settings),
            NOTIFY if OWNER.get() == hwnd => match icon_message(l) {
                Some(NIN_SELECT | NIN_KEYSELECT) => send(WindowsCommand::Select),
                Some(WM_CONTEXTMENU) => events::send(Event::Session(0, Signal::Menu)),
                _ => {}
            },
            WM_DISPLAYCHANGE | WM_DPICHANGED => send(WindowsCommand::DisplaysChanged),
            WM_SETTINGCHANGE if w == SPI_SETLOGICALDPIOVERRIDE as usize => {
                send(WindowsCommand::DisplaysChanged)
            }
            WM_CLOSE => send(WindowsCommand::Quit),
            _ if OWNER.get() == hwnd && TASKBAR_CREATED.get() == Some(&msg) => {
                add_icon(hwnd);
            }
            // SAFETY: Forward the original callback arguments without retaining them.
            _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
        }
        0
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_history_only_lists_finished_images_when_enabled() {
        let image = Picture::new(image::RgbaImage::new(8, 4));
        remember(image.clone());
        assert!(HISTORY.with_borrow(|h| h.get(0).is_none()));
        HISTORY.with_borrow_mut(History::toggle);
        remember(image.clone());
        assert!(HISTORY.with_borrow(|h| std::sync::Arc::ptr_eq(h.get(0).unwrap(), &image)));
        let popup = popup_menu(true);
        // SAFETY: Inspect only our private, never-shown menu and its submenus.
        unsafe {
            assert_ne!(GetMenuState(popup, RECENT as u32, MF_BYCOMMAND), u32::MAX);
            assert_eq!(
                GetMenuState(popup, (RECENT + 1) as u32, MF_BYCOMMAND),
                u32::MAX
            );
            DestroyMenu(popup);
        }
        HISTORY.with_borrow_mut(History::toggle);
        assert!(HISTORY.with_borrow(|h| h.get(0).is_none() && !h.enabled()));
    }

    #[test]
    fn version_four_callbacks_require_the_matching_icon() {
        for msg in [NIN_SELECT, NIN_KEYSELECT, WM_CONTEXTMENU] {
            assert_eq!(icon_message(((ICON_ID << 16) | msg) as LPARAM), Some(msg));
            assert_eq!(icon_message(msg as LPARAM), None);
            assert_eq!(icon_message(((2 << 16) | msg) as LPARAM), None);
        }
    }

    #[test]
    fn retry_is_only_available_when_the_shortcut_is_unregistered() {
        for active in [true, false] {
            let popup = popup_menu(active);
            assert!(!popup.is_null());
            // SAFETY: Inspect a private, never-shown menu on its owner thread.
            let commands: Vec<_> = unsafe {
                let ids = (0..GetMenuItemCount(popup))
                    .map(|i| GetMenuItemID(popup, i) as usize)
                    .filter(|&id| id != 0 && id != u32::MAX as usize)
                    .collect();
                DestroyMenu(popup);
                ids
            };
            let mut expected = vec![REGION, FULL, OCR, OPEN, CLIP, TOGGLE, CLOSE, SETTINGS];
            if !active {
                expected.push(RETRY);
            }
            expected.push(QUIT);
            assert_eq!(commands, expected);
        }
    }

    #[test]
    fn hidden_owner_and_private_icon_release_without_installing_a_hotkey() {
        for _ in 0..2 {
            let tray = Tray::window().unwrap();
            assert!(!registered(tray.hwnd));
            let data = notification(tray.hwnd);
            let tip = String::from_utf16_lossy(&data.szTip);
            assert!(tip.contains("Ctrl+1 不可用"));
            assert!(tip.ends_with('\0'));
            let handle = icon();
            assert!(!handle.is_null());
            // SAFETY: This isolated window was never shown. The temporary
            // icon has not been handed to Explorer or another consumer.
            unsafe {
                assert_eq!(IsWindowVisible(tray.hwnd), 0);
                assert_ne!(DestroyIcon(handle), 0);
            }
        }
    }
}
