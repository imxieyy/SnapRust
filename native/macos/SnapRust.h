#pragma once

#include <CoreGraphics/CGDataProvider.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "ScrollCapture.h"

// One active scroll capture. The caller lends the crop for this call.
// A frame callback borrows its CGImage only until Rust has copied it.
void sr_scroll_action(uint64_t token, bool finish);
// Stop reading immediately but retain rows already joined on display changes.
void sr_scroll_interrupted(uint64_t token);
void sr_scroll_capture(uint64_t token, uint32_t display, uint32_t width, uint32_t height,
                       const uint32_t crop[4], bool follow);
// Main thread. Only the current long capture can own a live region sampler.
void sr_scroll_stop_frames(uint64_t token);
void sr_scroll_idle(uint64_t token);
void sr_scroll_frame(uint64_t token, const void *image, uint32_t width, uint32_t height);

// SnapRust's internal C interface. Rust declarations live in src/platform/macos/ffi.rs.
// Calls use the main thread unless the implementation explicitly says otherwise.
// Strings are UTF-8 and rectangles are xywh. Buffers are borrowed only for
// the call. Asynchronous consumers copy values or retain a CGDataProvider.
// Frozen frames are BGRA8. Composited pictures are RGBA8.

typedef enum : int32_t {
    SRMenuCapture = 1,
    SRMenuQuit = 5,
    SRMenuHome = 6,
    SRMenuPractice = 7,
    SRMenuFull = 8,
    SRMenuColor = 9,
    SRMenuQR = 10,
    SRMenuScroll = 11,
    SRMenuRetry = 12,
    SRMenuOCR = 13,
    SRMenuAnnotate = 14,
    SRMenuPin = 15,
    SRMenuSave = 16,
    SRMenuCopy = 17,
    SRMenuBindingsChanged = 18,
    SRMenuTogglePins = 20,
    SRMenuClosePins = 21,
    SRMenuSettings = 22,
} SRMenuCommand;

typedef enum : int32_t {
    SRRecognitionText = 1,
    SRRecognitionQR = 2,
    SRRecognitionLayout = 4,
} SRRecognitionKind;

typedef enum : int32_t {
    SRInlineText = 1,
    SRDialogOCR = 2,
    SRDialogSave = 3,
    SRDialogQR = 4,
} SRDialogKind;

// Status item, keyboard shortcuts and GPUI's borrowed AppKit views.
// Normal desktop: only the resident owns system shortcuts and the status item.
// Pin state changes are delivered on the main thread. Key snapshots are
// borrowed only for each synchronous call, never retained by the receiver.
void sr_install_resident(void);
void sr_install_session(void);
void sr_session_pin_menu(uint32_t count, bool hidden);
void sr_session_pins_changed(uint32_t count, bool hidden, bool busy);
void sr_close_all_pins(void);
bool sr_pin_io_pending(void);
void sr_recover_session_menu(void);
const char *sr_session_global_keys(void);
void sr_session_apply_global_keys(const char *snapshot);
// Cold selection transfers logical bounds, never screen pixels. Both xywh
// arrays are borrowed on the main thread and copied before returning.
void sr_pick_session_region(void);
void sr_session_region(uint32_t display, const double screen[4], const double region[4]);
void sr_capture_session_region(uint32_t display, const double screen[4], const double region[4]);
void sr_capture_parent(int32_t pid);
// Return zero unless stdin/stdout are pipes from our own executable.
int32_t sr_session_parent(void);
// Live diagnostics only. Main-thread calls borrow a GPUI view for one call.
bool sr_measure_start(void);
// Standalone process. Only the manual mode registers Control + 1.
bool sr_measure_picker_start(bool manual);
bool sr_measure_visible(void *view, bool sheet);
void sr_measure_cancel_sheet(void *view);
bool sr_measure_pin_visible(void);
void sr_close_measurement_pin(void);
void sr_report_memory(void);
void sr_uninstall(void);
int sr_shortcut_status(int index);
int sr_retry_capture(void);
void sr_more_tools(void *view);
void sr_show_settings(void);
void sr_toggle_pins(void);
const char *sr_active_shortcut(int index);
const char *sr_editor_preference(const char *identifier);
void sr_save_editor_preference(const char *identifier, const char *value);

// Rust owns the returned UTF-8 buffers. Copy each before the next call.
// NULL from set means success. An empty chord deliberately clears the key.
int sr_editor_key_count(void);
// Presentation rows are mapped back to stable command indices before use.
int sr_editor_key_index(int row);
const char *sr_editor_key_section(int row);
const char *sr_shortcut_icon(bool editor, int index);
const char *sr_editor_key_title(int index);
const char *sr_editor_key_binding(int index);
const char *sr_editor_key_default(int index);
const char *sr_editor_key_set(int index, const char *chord);
void sr_editor_key_reset(void);
// Main thread only. Read one complete order snapshot per list rebuild.
// AppKit copies each borrowed title or error before the next Rust call.
// A negative shortcut means the tool has no editable binding.
typedef struct {
    const char *title;
    int32_t shortcut;
} SRToolbarItem;
typedef enum : int32_t {
    SRToolbarFirst = 0, SRToolbarUp, SRToolbarDown, SRToolbarLast, SRToolbarReset
} SRToolbarMove;
typedef struct {
    const char *error;
    int32_t row;
} SRToolbarResult;
int32_t sr_toolbar_load(bool launcher);
SRToolbarItem sr_toolbar_item(int32_t row);
SRToolbarResult sr_toolbar_move(bool launcher, int32_t row, SRToolbarMove move);
void sr_show_launcher(void *view);
void sr_launcher_tips(void *view, const float (*spans)[2], const char *const *labels, size_t count);
// On the capture worker, create returns an owned, read-locked surface.
// Release on the last reader's thread. Mount the backdrop on the main thread.
void *sr_surface_create(const void *image, uint32_t width, uint32_t height,
                        const uint8_t **data, size_t *stride);
void sr_surface_release(void *surface);
// Display-local points, top-left origin. A NULL surface clears the old backdrop.
bool sr_backdrop(void *view, void *surface, const double frame[4]);
void sr_overlay(void *view, uint32_t displayID, uint64_t token, bool notify);
void sr_message(const char *message);
void sr_dialog(void *view, uint64_t token, int kind, const char *value);
void sr_show_ocr(uint64_t token, uint32_t display, const char *text);
void sr_prepare_inline_text(void *view);
// Origin and space to the bottom right of the crop in top-left view points.
// Initial text is copied on the main thread before deferred field creation.
// Completion returns exactly once via sr_dialog_done (NULL on cancellation)
// or sr_save_annotation when the field receives the explicit Save command.
void sr_begin_inline_text(void *view, uint64_t token, double x, double y,
                          double width, double height, double fontSize, uint32_t rgb,
                          const char *initial);
void sr_commit_inline_text(void *view, uint64_t token);
// Main thread only. The view is borrowed for the call. History queries
// and commands are confined to the active draft for this session.
void sr_style_inline_text(void *view, uint64_t token, double fontSize, uint32_t rgb);
bool sr_inline_history(void *view, uint64_t token, bool redo, bool apply);
// InlineText.m calls these on the main thread, lending UTF-8 strings only
// for the call. Rust resolves the live binding and queues an owned save reply.
bool sr_inline_save_chord(const char *chord);
void sr_save_annotation(uint64_t token, const char *text);

// Clipboard version protects a newer copy from an older, slow PNG encoder.
int64_t sr_clipboard_version(void);
bool sr_copy_png(const uint8_t *bytes, size_t count, int64_t version);
bool sr_copy_text(const char *text);

// A display ID of zero requests a centered pin. Otherwise position and size
// are in points relative to the top left of the captured display.
// On the main thread, borrow stride * h bytes. The pin retains the provider
// through its CGImage, independently of the lifetime of the editor window.
bool sr_pin(CGDataProviderRef provider, uint32_t w, uint32_t h, size_t stride, bool bgra, uint32_t display_id,
            double x, double y, double point_width, double point_height, void *sourceView);
void sr_capture(void);
// A free selection obtains no pixels until the user confirms the region.
// Recapture borrows display-relative pixels only for the duration of the call.
void sr_select_capture(void);
void sr_recapture(uint64_t token, uint32_t display, uint32_t screen_w, uint32_t screen_h,
                  const uint32_t crop[4]);
// Opens a live selection panel. No capture happens until a valid region is confirmed.
uint32_t sr_select_ocr(uint64_t token);
bool sr_measure_select_ocr(bool full);
// A non-NULL crop selects xywh pixels in a frozen BGRA frame. NULL means
// the provider contains a precomposited RGBA selection.
void sr_recognize(CGDataProviderRef provider, uint32_t width, uint32_t height,
                  size_t stride, const uint32_t *crop, int mode, uint64_t token);
void sr_sample(uint8_t *rgba, uint32_t width, uint32_t height);
// Borrowed on the calling thread. Empty bounds mean no visible ink.
// On failure, use the whole crop for the annotation preview.
bool sr_text_bounds(float x, float y, float fontSize, const uint8_t *text, size_t length,
                    const uint32_t crop[4], uint32_t result[4]);
void sr_draw_text(uint8_t *pixels, uint32_t width, uint32_t height, float x, float y,
                  float fontSize, const uint8_t *rgb, const uint8_t *text, size_t length);

// Native -> Rust. A token identifies one editor session, not one request.
// NULL dialog text means cancel. Negative recognition modes indicate failure.
void sr_command(int command);
void sr_lost_screen(uint64_t token);
void sr_overlay_presented(uint64_t token);
// Capture.m lends a CGImage and window bounds synchronously on a worker.
// The fallback writes into a packed BGRA buffer owned by Rust.
// region, when present, is [pixel x, pixel y, display pixel width, display
// pixel height]. A nonzero token identifies the editor requesting a new crop.
// On false no event was queued. Capture.m reports failure to the caller.
bool sr_draw_capture_bgra(const void *image, uint8_t *pixels, size_t length);
bool sr_captured(const void *image, uint32_t width, uint32_t height,
                 uint32_t display_id, double point_w, double point_h,
                 const double *windows, size_t window_count, const uint32_t *region,
                 uint64_t token);
void sr_capture_failed(void);
void sr_recapture_failed(uint64_t token);
void sr_recognized(uint64_t token, int mode, const char *text, const double *boxes, size_t count);
void sr_dialog_done(uint64_t token, int kind, const char *text);
