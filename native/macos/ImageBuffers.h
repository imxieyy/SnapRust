#pragma once

#import <CoreGraphics/CoreGraphics.h>
#import <Foundation/Foundation.h>

// The bridge exchanges sRGB pixels and arrays of xywh doubles. Frozen
// surfaces can have row padding. Exported pictures are tightly packed.
enum {
    SRChannelsPerPixel = 4,
    SRChannelBits = 8,
    SRPixelBits = SRChannelsPerPixel * SRChannelBits,
    SRPixelBytes = SRChannelsPerPixel * sizeof(uint8_t),
};

static inline bool SRValidImageSize(size_t width, size_t height) {
    return width && height && width <= UINT32_MAX && height <= UINT32_MAX &&
           width <= SIZE_MAX / SRPixelBytes / height;
}

// The returned image retains its provider. Its immutable pixels remain owned
// by Rust until Core Graphics releases the last reference on any thread.
static inline CGImageRef SRImageWithStride(CGDataProviderRef provider, size_t width,
                                          size_t height, size_t stride, bool bgra) CF_RETURNS_RETAINED {
    if (!provider || !SRValidImageSize(width, height) ||
        stride < width * SRPixelBytes || stride > SIZE_MAX / height) return NULL;
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    if (!space) return NULL;
    CGBitmapInfo format = bgra ? kCGBitmapByteOrder32Little | kCGImageAlphaFirst
                               : kCGBitmapByteOrder32Big | kCGImageAlphaLast;
    CGImageRef image = CGImageCreate(width, height, SRChannelBits, SRPixelBits,
        stride, space, format, provider, NULL, false, kCGRenderingIntentDefault);
    CGColorSpaceRelease(space);
    return image;
}

static inline CGImageRef SRImageWithProvider(CGDataProviderRef provider, size_t width,
                                            size_t height, bool bgra) CF_RETURNS_RETAINED {
    return SRImageWithStride(provider, width, height, width * SRPixelBytes, bgra);
}

// The caller owns the context and the storage behind it.
static inline CGContextRef SRCreateBitmapContext(void *pixels, size_t width, size_t height) {
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef context = CGBitmapContextCreate(pixels, width, height, SRChannelBits,
        width * SRPixelBytes, space, kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big);
    CGColorSpaceRelease(space);
    return context;
}

static inline void SRAppendRect(NSMutableData *rects, CGRect rect) {
    if (CGRectIsEmpty(rect)) return;
    double xywh[] = {rect.origin.x, rect.origin.y, rect.size.width, rect.size.height};
    [rects appendBytes:xywh length:sizeof(xywh)];
}

static inline size_t SRRectCount(NSData *rects) {
    return rects.length / sizeof(double[4]);
}
