#pragma once

#import <ScreenCaptureKit/ScreenCaptureKit.h>
#include <stdbool.h>

// Borrows the pixel buffer. The caller owns the returned image.
CGImageRef SRCreateCaptureImage(CVPixelBufferRef buffer) CF_RETURNS_RETAINED;

// Main thread only. The filter and configuration describe the already
// confirmed crop. Each request produces one frame, idle or failure callback.
void SRStartScrollFrames(uint64_t token, uint32_t display, CGRect bounds,
                         SCContentFilter *filter, SCStreamConfiguration *config);
bool SRRequestScrollFrame(uint64_t token);
