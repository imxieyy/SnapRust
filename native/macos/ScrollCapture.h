#pragma once

#include <CoreGraphics/CGGeometry.h>
#include <stdbool.h>
#include <stdint.h>

// Main thread only. Borrow the GPUI NSView and four display-local xywh
// points for begin. The panels keep weak references to the editor. Each
// run has a unique session so a late update cannot act on a later overlay.
bool sr_scroll_begin(void *view, uint64_t session, uint32_t display, const double rect[4]);
// Before each frame pass the display's current global Quartz bounds, as
// returned by CGDisplayBounds. Finish may still require one last sample.
bool SRScrollCanCapture(uint64_t token, uint32_t display, CGRect screen);
void sr_scroll_update(uint64_t session, uint32_t height, int status);
void sr_scroll_end(uint64_t session);
