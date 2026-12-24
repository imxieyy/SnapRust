// Exercise the production Vision queue and callback with an in-memory image.
#import "../native/macos/ImageBuffers.h"
#import "../native/macos/SnapRust.h"
#import "../native/macos/Vision.h"
#include <assert.h>

enum { Width = 840, Height = 420, CropX = 140, CropY = 100, Stride = Width * 4 + 128 };
static const uint32_t crop[] = {CropX, CropY, 620, 270};
static unsigned completed;

static void draw(uint8_t *pixels, int x, int y, const char *text) {
    const uint8_t ink[] = {0, 0, 0};
    sr_draw_text(pixels, Stride / SRPixelBytes, Height, x, y, 44, ink, (const uint8_t *)text, strlen(text));
}

static void submitRequests(void) {
    NSMutableData *pixels = [NSMutableData dataWithLength:Stride * Height];
    memset(pixels.mutableBytes, 255, pixels.length);
    // Monochrome on opaque white works in both BGRA and RGBA buffers.
    draw(pixels.mutableBytes, 20, 10, "Outside");
    draw(pixels.mutableBytes, CropX + 30, CropY + 20, "中文文字选择");
    draw(pixels.mutableBytes, CropX + 280, CropY + 165, "Hello World");
    CGDataProviderRef provider = CGDataProviderCreateWithCFData((__bridge CFDataRef)pixels);
    sr_recognize(provider, Width, Height, Stride, crop, SRRecognitionLayout, 1);
    const uint32_t blank[] = {10, 180, 110, 110};
    sr_recognize(provider, Width, Height, Stride, blank, SRRecognitionLayout, 2);

    assert(!SRImageWithStride(provider, Width, Height, Width * 4 - 1, true));
    assert(!SRImageWithStride(provider, Width, Height, SIZE_MAX, true));
    CGImageRef full = SRImageWithStride(provider, Width, Height, Stride, true);
    CGRect region = CGRectMake(CropX + 250, CropY + 130, 350, 120);
    CGImageRef selected = CGImageCreateWithImageInRect(full, region);
    CGImageRelease(full);
    SRRecognizeOCRImage(selected, 3);
    // Start a new layout while the previous recognition worker is warm.
    sr_recognize(provider, Width, Height, Stride, crop, SRRecognitionLayout, 4);
    SRRecognizeOCRImage(selected, 5);
    // A preparation request is private to the worker. It must never supply
    // its blank answer in place of real text or consume a callback token.
    sr_recognize(provider, Width, Height, Stride, crop, SRRecognitionText, 6);
    CGDataProviderRelease(provider);
    CGImageRelease(selected);
}

void sr_recognized(uint64_t token, int mode, const char *text, const double *boxes, size_t count) {
    assert([NSThread isMainThread]);
    completed++;
    assert(token == completed);
    if (token == 3 || token == 5 || token == 6) {
        assert(mode == SRRecognitionText && !count && text);
        NSString *result = [NSString stringWithUTF8String:text];
        assert([result localizedCaseInsensitiveContainsString:@"hello"]);
        assert([result containsString:@"中文"] == (token == 6));
        assert(![result containsString:@"Outside"]);
        return;
    }
    assert(mode == SRRecognitionLayout && !text);
    if (token == 2) {
        assert(count == 0);
        return;
    }
    // Different left margins ensure a vertical flip cannot pass by accident.
    bool chinese = false, english = false;
    for (size_t i = 0; i < count; ++i, boxes += 4) {
        CGRect rect = CGRectMake(boxes[0], boxes[1], boxes[2], boxes[3]);
        assert(!CGRectIsEmpty(rect));
        assert(CGRectContainsRect(CGRectMake(0, 0, crop[2], crop[3]), rect));
        CGPoint center = CGPointMake(CGRectGetMidX(rect), CGRectGetMidY(rect));
        chinese |= CGRectContainsPoint(CGRectMake(20, 10, 290, 85), center);
        english |= CGRectContainsPoint(CGRectMake(270, 150, 320, 85), center);
    }
    assert(chinese && english);
}

int main(int argc, char **argv) {
    if (argc >= 2 && !strcmp(argv[1], "--ocr-worker")) return SRRunOCRWorker();
    @autoreleasepool {
        @autoreleasepool { submitRequests(); }
        NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:30];
        while (completed < 6) {
            assert(deadline.timeIntervalSinceNow > 0);
            [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.02]];
        }
        puts("PASS: Vision crop-relative Chinese and English layout, blank region, selected-image OCR");
    }
    return 0;
}
