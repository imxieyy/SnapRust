//! Raw declarations for native/macos/SnapRust.h. Only platform code may call these.
//! `view` and `source_view` are borrowed NSView pointers, never NSWindows.
use std::ffi::{c_char, c_void};

unsafe extern "C" {
    pub(super) fn SRRunOCRWorker() -> i32;
    pub(super) fn sr_session_parent() -> i32;
    pub(super) fn sr_install_resident();
    pub(super) fn sr_install_session();
    pub(super) fn sr_session_pin_menu(count: u32, hidden: bool);
    pub(super) fn sr_close_all_pins();
    pub(super) fn sr_pin_io_pending() -> bool;
    pub(super) fn sr_recover_session_menu();
    pub(super) fn sr_session_global_keys() -> *const c_char;
    pub(super) fn sr_session_apply_global_keys(snapshot: *const c_char);
    pub(super) fn sr_pick_session_region();
    pub(super) fn sr_capture_session_region(display: u32, screen: *const f64, region: *const f64);
    pub(super) fn sr_capture_parent(pid: i32);
    pub(super) fn sr_measure_start() -> bool;
    pub(super) fn sr_measure_picker_start(manual: bool) -> bool;
    pub(super) fn sr_measure_visible(view: *mut c_void, sheet: bool) -> bool;
    pub(super) fn sr_measure_cancel_sheet(view: *mut c_void);
    pub(super) fn sr_measure_pin_visible() -> bool;
    pub(super) fn sr_close_measurement_pin();
    pub(super) fn sr_report_memory();
    pub(super) fn sr_show_launcher(view: *mut c_void);
    pub(super) fn sr_launcher_tips(
        view: *mut c_void,
        spans: *const [f32; 2],
        labels: *const *const c_char,
        count: usize,
    );
    pub(super) fn sr_more_tools(view: *mut c_void);
    pub(super) fn sr_show_settings();
    pub(super) fn sr_toggle_pins();
    pub(super) fn sr_active_shortcut(index: i32) -> *const c_char;
    pub(super) fn sr_editor_preference(id: *const c_char) -> *const c_char;
    pub(super) fn sr_save_editor_preference(id: *const c_char, value: *const c_char);
    pub(super) fn sr_shortcut_status(index: i32) -> i32;
    pub(super) fn sr_retry_capture() -> i32;
    pub(super) fn sr_uninstall();
    pub(super) fn sr_capture();
    pub(super) fn sr_select_capture();
    pub(super) fn sr_scroll_begin(
        view: *mut c_void,
        token: u64,
        display: u32,
        placement: *const f64,
    ) -> bool;
    pub(super) fn sr_scroll_update(token: u64, height: u32, status: i32);
    pub(super) fn sr_scroll_end(token: u64);
    pub(super) fn sr_scroll_stop_frames(token: u64);
    pub(super) fn sr_scroll_capture(
        token: u64,
        display: u32,
        width: u32,
        height: u32,
        crop: *const u32,
        follow: bool,
    );
    pub(super) fn sr_recapture(
        token: u64,
        display: u32,
        screen_w: u32,
        screen_h: u32,
        crop: *const u32,
    );
    pub(super) fn sr_select_ocr(token: u64) -> u32;
    pub(super) fn sr_finish_ocr_wait(token: u64) -> bool;
    pub(super) fn sr_show_ocr(token: u64, display: u32, text: *const c_char);
    pub(super) fn sr_measure_select_ocr(full: bool) -> bool;
    pub(super) fn sr_draw_capture_bgra(
        image: *const c_void,
        pixels: *mut u8,
        length: usize,
    ) -> bool;
    pub(super) fn sr_surface_create(
        image: *const c_void,
        w: u32,
        h: u32,
        data: *mut *const u8,
        stride: *mut usize,
    ) -> *mut c_void;
    pub(super) fn sr_surface_release(surface: *mut c_void);
    pub(super) fn sr_backdrop(view: *mut c_void, surface: *mut c_void, frame: *const f64) -> bool;
    pub(super) fn sr_overlay(view: *mut c_void, display: u32, token: u64, notify: bool);
    pub(super) fn sr_sample(rgba: *mut u8, width: u32, height: u32);
    pub(super) fn CGDataProviderCreateWithData(
        info: *mut c_void,
        data: *const c_void,
        size: usize,
        release: unsafe extern "C" fn(*mut c_void, *const c_void, usize),
    ) -> *mut c_void;
    pub(super) fn CGDataProviderRelease(provider: *mut c_void);
    pub(super) fn sr_recognize(
        provider: *mut c_void,
        w: u32,
        h: u32,
        stride: usize,
        crop: *const u32,
        mode: i32,
        token: u64,
    );
    pub(super) fn sr_pin(
        provider: *mut c_void,
        w: u32,
        h: u32,
        stride: usize,
        bgra: bool,
        display: u32,
        x: f64,
        y: f64,
        pw: f64,
        ph: f64,
        source_view: *mut c_void,
    ) -> bool;
    pub(super) fn sr_copy_text(s: *const c_char) -> bool;
    pub(super) fn sr_clipboard_version() -> i64;
    pub(super) fn sr_copy_png(bytes: *const u8, n: usize, version: i64) -> bool;
    pub(super) fn sr_message(s: *const c_char);
    pub(super) fn sr_dialog(view: *mut c_void, token: u64, kind: i32, text: *const c_char);
    pub(super) fn sr_prepare_inline_text(view: *mut c_void);
    pub(super) fn sr_begin_inline_text(
        view: *mut c_void,
        token: u64,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        font_size: f64,
        rgb: u32,
        initial: *const c_char,
    );
    pub(super) fn sr_commit_inline_text(view: *mut c_void, token: u64);
    pub(super) fn sr_style_inline_text(view: *mut c_void, token: u64, size: f64, rgb: u32);
    pub(super) fn sr_inline_history(view: *mut c_void, token: u64, redo: bool, apply: bool)
    -> bool;
    #[cfg(feature = "visual-test")]
    pub(super) fn sr_type_sample(view: *mut c_void);
    #[cfg(feature = "visual-test")]
    pub(super) fn sr_render_shortcuts(directory: *const c_char);
    pub(super) fn sr_text_bounds(
        x: f32,
        y: f32,
        font_size: f32,
        text: *const u8,
        length: usize,
        crop: *const u32,
        result: *mut u32,
    ) -> bool;
    pub(super) fn sr_draw_text(
        pixels: *mut u8,
        width: u32,
        height: u32,
        x: f32,
        y: f32,
        font_size: f32,
        rgb: *const u8,
        text: *const u8,
        length: usize,
    );
}
