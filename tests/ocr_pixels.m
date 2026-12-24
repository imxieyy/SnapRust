// Exercise the exact pipe format, including partial chunks and padded rows.
// This test owns both pipe ends. It never opens a window or a pasteboard.
#import "../native/macos/VisionWorker.m"
#include <assert.h>

// No Vision request is needed for this transport test.
NSString *SRReadOCRText(VNImageRequestHandler *handler) { (void)handler; abort(); }

// Frozen screens have padded BGRA rows. A composited selection is packed
// RGBA. Both must produce the same upright, full-resolution Vision input.
static void checkLayoutPixels(bool bgra) {
    enum { Width = 157, Height = 89, X = 17, Y = 8, W = 131, H = 73 };
    size_t stride = bgra ? 704 : Width * 4;
    NSMutableData *source = [NSMutableData dataWithLength:stride * Height];
    for (int y = 0; y < Height; y++) {
        uint8_t *row = (uint8_t *)source.mutableBytes + y * stride;
        for (int x = 0; x < Width; x++) {
            row[x*4 + (bgra ? 2 : 0)] = x;
            row[x*4 + 1] = 174;
            row[x*4 + (bgra ? 0 : 2)] = y;
            row[x*4 + 3] = 255;
        }
    }
    CGDataProviderRef provider = CGDataProviderCreateWithCFData((__bridge CFDataRef)source);
    CGImageRef image = SRImageWithStride(provider, Width, Height, stride, bgra);
    CGDataProviderRelease(provider);
    CGImageRef crop = CGImageCreateWithImageInRect(image, CGRectMake(X, Y, W, H));
    CGImageRelease(image);
    CVPixelBufferRef buffer = SRCreateLayoutBuffer(crop);
    CGImageRelease(crop);
    assert(buffer && CVPixelBufferGetPixelFormatType(buffer) == kCVPixelFormatType_32BGRA);
    assert(CVPixelBufferGetWidth(buffer) == W && CVPixelBufferGetHeight(buffer) == H);
    assert(CVPixelBufferLockBaseAddress(buffer, kCVPixelBufferLock_ReadOnly) == kCVReturnSuccess);
    const uint8_t *base = CVPixelBufferGetBaseAddress(buffer);
    for (int y = 0; y < H; y++) {
        const uint8_t *row = base + y * CVPixelBufferGetBytesPerRow(buffer);
        for (int x = 0; x < W; x++) {
            const uint8_t *pixel = row + x * 4;
            assert(pixel[0] == y + Y && pixel[1] == 174 && pixel[2] == x + X && pixel[3] == 255);
        }
    }
    CVPixelBufferUnlockBaseAddress(buffer, kCVPixelBufferLock_ReadOnly);
    CVPixelBufferRelease(buffer);
}

static void checkCrop(uint32_t width, uint32_t height) {
    // The selected image is offset in a larger, asymmetric, non-opaque source.
    size_t sw = width + 11, sh = height + 9;
    NSMutableData *data = [NSMutableData dataWithLength:sw * sh * 4];
    uint8_t *values = data.mutableBytes;
    for (size_t i = 0; i < sw * sh; i++) {
        values[i*4] = (uint8_t)(i * 17);
        values[i*4+1] = (uint8_t)(i * 11 + 9);
        values[i*4+2] = (uint8_t)(i * 31 + 7);
        values[i*4+3] = (uint8_t)(i * 29);
    }
    CGDataProviderRef provider = CGDataProviderCreateWithCFData((__bridge CFDataRef)data);
    CGImageRef full = SRImageWithProvider(provider, sw, sh, false);
    CGDataProviderRelease(provider);
    CGImageRef image = CGImageCreateWithImageInRect(full, CGRectMake(11, 9, width, height));
    CGImageRelease(full);
    assert(image);

    // Reference: the original opaque sRGB compositing before the IPC change.
    size_t count = (size_t)width * height;
    NSMutableData *expected = [NSMutableData dataWithLength:count * 4];
    CGRect region = CGRectMake(0, 0, width, height);
    CGContextRef context = SRCreateBitmapContext(expected.mutableBytes, width, height);
    assert(context);
    CGContextSetRGBFillColor(context, 1, 1, 1, 1);
    CGContextFillRect(context, region);
    CGContextDrawImage(context, region, image);
    CGContextRelease(context);

    int pair[2];
    assert(pipe(pair) == 0);
    int writer = pair[1];
    dispatch_group_t group = dispatch_group_create();
    dispatch_group_async(group, dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        assert(sendCrop(image, (Dimensions){width, height}, writer));
        close(writer);
    });
    Dimensions dimensions;
    assert(transfer(pair[0], &dimensions, sizeof dimensions, false));
    assert(dimensions.width == width && dimensions.height == height);
    CVPixelBufferRef buffer = receiveCrop(pair[0], dimensions);
    assert(buffer && CVPixelBufferGetPixelFormatType(buffer) == kCVPixelFormatType_32BGRA);
    assert(dispatch_group_wait(group, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC)) == 0);
    CGImageRelease(image);
    uint8_t unexpected;
    assert(read(pair[0], &unexpected, 1) == 0);
    close(pair[0]);
    assert(CVPixelBufferLockBaseAddress(buffer, kCVPixelBufferLock_ReadOnly) == kCVReturnSuccess);
    const uint8_t *rgba = expected.bytes;
    const uint8_t *base = CVPixelBufferGetBaseAddress(buffer);
    size_t stride = CVPixelBufferGetBytesPerRow(buffer);
    for (size_t y = 0; y < height; y++) {
        for (size_t x = 0; x < width; x++) {
            const uint8_t *b = base + y * stride + x * 4;
            const uint8_t *r = rgba + (y * width + x) * 4;
            assert(b[0] == r[2] && b[1] == r[1] && b[2] == r[0] && b[3] == 255 && r[3] == 255);
        }
    }
    CVPixelBufferUnlockBaseAddress(buffer, kCVPixelBufferLock_ReadOnly);
    CVPixelBufferRelease(buffer);
}

static void checkShortInput(void) {
    int pair[2];
    assert(pipe(pair) == 0);
    uint8_t pixel[] = {0, 12, 255};
    assert(write(pair[1], pixel, 3) == 3);
    close(pair[1]);
    assert(!receiveCrop(pair[0], (Dimensions){2, 1}));
    close(pair[0]);
}

static void checkWorkerBudget(void) {
    assert(canReuseWorker(480 * 32, 48 * 1024 * 1024));
    assert(canReuseWorker(RetireAfterPixels - 1, MaxRetainedBytes));
    assert(!canReuseWorker(RetireAfterPixels, 0));
    assert(!canReuseWorker(1764 * 1147, MaxRetainedBytes + 1));

    // No OCR session yet, then an expired session. Ordinary captures
    // must leave the worker, its timer and the screen untouched.
    dispatch_queue_t queue = dispatch_queue_create("ocr.worker.test", DISPATCH_QUEUE_SERIAL);
    dispatch_sync(queue, ^{
        NSTimeInterval now = NSProcessInfo.processInfo.systemUptime;
        SRPrepareWorker(queue, SRNextCapture, now);
        assert(!worker && !generation);
        retiredAt = now - WorkerIdleSeconds;
        SRPrepareWorker(queue, SRNextCapture, now);
        assert(!worker && !generation);
        retiredAt = 10;
        assert(!withinReuseWindow(9, 11)); // Enqueued before the old OCR finished.
        assert(withinReuseWindow(10, 11));
        assert(!withinReuseWindow(11, 10 + WorkerIdleSeconds));
        retiredAt = 0;
    });
}

int main(void) {
    @autoreleasepool {
        checkLayoutPixels(true);
        checkLayoutPixels(false);
        checkCrop(1, 1);
        checkCrop(513, 513);
        checkCrop(1301, 705);
        checkShortInput();
        checkWorkerBudget();
        puts("PASS: OCR pixels, transport, subimage, color, alpha, row padding, short read and worker budget");
    }
}
