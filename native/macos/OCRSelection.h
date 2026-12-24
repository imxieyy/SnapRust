#pragma once

#import <AppKit/AppKit.h>
#include <stdbool.h>

// Shared by screenshots and standalone OCR on the main thread. Window
// rectangles are front to back, in points from this screen's top-left
// corner. The result uses the same coordinates.
// The panel owns the completion until it closes. Cancellation and overlapping
// requests complete once with CGRectNull.
void SRChooseRegion(NSScreen *screen, NSArray<NSValue *> *windows,
                    void (^completion)(CGRect region));
void SRCancelSelection(void);

// On-device diagnostics only. Confirm an already visible panel without input
// injection. Never starts a selection or requests screen access.
bool SRConfirmMeasuredRegion(bool full);

// Main-thread, picker-only diagnostic process. Retain the observer for the
// process lifetime and make all selections cancel, including manual confirms.
// Report the first visible presentation time, or zero on interruption.
void SRMeasurePickerOnly(void (^observer)(NSTimeInterval presentedAt));
bool SRIsMeasuringPickerOnly(void);
