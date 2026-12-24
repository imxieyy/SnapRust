#pragma once

#import "ImageBuffers.h"
#import <CoreVideo/CoreVideo.h>

// Both the layout request and the OCR worker use an sRGB BGRA surface.
// The writer borrows its storage only during this synchronous call on the
// Vision queue or in the worker. The caller owns the unlocked result.
typedef bool (^SRPixelWriter)(uint8_t *pixels, size_t stride, CGColorSpaceRef space);

static inline CVPixelBufferRef SRCreateVisionBuffer(size_t width, size_t height,
                                                    SRPixelWriter writePixels) CF_RETURNS_RETAINED {
    if (!SRValidImageSize(width, height)) return NULL;
    NSDictionary *options = @{(__bridge id)kCVPixelBufferIOSurfacePropertiesKey: @{}};
    CVPixelBufferRef buffer = NULL;
    if (CVPixelBufferCreate(NULL, width, height, kCVPixelFormatType_32BGRA,
                            (__bridge CFDictionaryRef)options, &buffer) != kCVReturnSuccess) return NULL;

    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    bool ok = false;
    if (space && CVPixelBufferLockBaseAddress(buffer, 0) == kCVReturnSuccess) {
        uint8_t *pixels = CVPixelBufferGetBaseAddress(buffer);
        size_t stride = CVPixelBufferGetBytesPerRow(buffer);
        ok = pixels && stride >= width * SRPixelBytes && writePixels(pixels, stride, space);
        if (CVPixelBufferUnlockBaseAddress(buffer, 0) != kCVReturnSuccess) ok = false;
    }
    if (ok) {
        CVBufferSetAttachment(buffer, kCVImageBufferCGColorSpaceKey, space, kCVAttachmentMode_ShouldPropagate);
    } else {
        CVPixelBufferRelease(buffer);
        buffer = NULL;
    }
    if (space) CGColorSpaceRelease(space);
    return buffer;
}

// Give Vision the exact crop at its original resolution. Drawing into the
// final buffer avoids extra full-screen conversion buffers during detection.
static inline CVPixelBufferRef SRCreateLayoutBuffer(CGImageRef image) CF_RETURNS_RETAINED {
    size_t width = CGImageGetWidth(image), height = CGImageGetHeight(image);
    return SRCreateVisionBuffer(width, height, ^bool(uint8_t *pixels, size_t stride, CGColorSpaceRef space) {
        CGContextRef context = CGBitmapContextCreate(pixels, width, height, SRChannelBits, stride,
            space, kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst);
        if (!context) return false;
        CGContextSetBlendMode(context, kCGBlendModeCopy);
        CGContextDrawImage(context, CGRectMake(0, 0, width, height), image);
        CGContextRelease(context);
        return true;
    });
}
