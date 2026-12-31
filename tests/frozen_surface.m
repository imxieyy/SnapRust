// Offline geometry, conversion and ownership. Constructing a stream
// configuration does not start a capture, launch an app or ask permission.
#import "../native/macos/Capture.m"
#import <CoreVideo/CoreVideo.h>
#import <Foundation/Foundation.h>
#import <IOSurface/IOSurface.h>
#include <assert.h>
#include <string.h>

typedef struct { uint8_t r, g, b, a; } RGBA;

static void sessionRegionGeometry(void) {
    double screen[] = {-1440, -180, 1440, 900};
    double region[] = {25.5, 102, 151.5, 80.5};
    CaptureRequest request;
    assert(sessionRequest(42, screen, region, &request));
    // The parent and child can discard their wire buffers immediately.
    screen[0] = 0;
    region[0] = 0;
    assert(request.kind == SelectedRegion && request.displayID == 42 && request.token == 0);
    assert(CGRectEqualToRect(request.screen, CGRectMake(-1440, -180, 1440, 900)));
    SCStreamConfiguration *config = [SCStreamConfiguration new];
    PixelRegion pixels;
    assert(configureCapture(config, request, 2, &pixels));
    assert(CGRectEqualToRect(config.sourceRect, CGRectMake(25.5, 102, 151.5, 80.5)));
    assert(CGRectEqualToRect(pixels.crop, CGRectMake(51, 204, 303, 161)));

    assert(!sessionRequest(0, screen, region, &request));
    assert(!sessionRequest(42, NULL, region, &request));
    assert(!sessionRequest(42, screen, NULL, &request));
    region[0] = -1;
    assert(!sessionRequest(42, screen, region, &request));
    region[0] = 1440 - region[2];
    assert(sessionRequest(42, screen, region, &request));
    region[0] += 0.5;
    assert(!sessionRequest(42, screen, region, &request));
    region[0] = 0;
    region[2] = 0;
    assert(!sessionRequest(42, screen, region, &request));
    region[2] = INFINITY;
    assert(!sessionRequest(42, screen, region, &request));
    region[2] = 1;
    screen[0] = NAN;
    assert(!sessionRequest(42, screen, region, &request));
    screen[0] = 0;
    screen[2] = INFINITY;
    assert(!sessionRequest(42, screen, region, &request));
}

static void sessionWindowOwners(void) {
    // Feed the picker only synthetic window metadata, without querying Quartz.
    CGRect screen = CGRectMake(-1440, -180, 1440, 900);
    CGRect frame = CGRectMake(-1410, -130, 80, 60);
    NSMutableDictionary *window = [@{
        (__bridge NSString *)kCGWindowLayer: @0,
        (__bridge NSString *)kCGWindowAlpha: @1,
        (__bridge NSString *)kCGWindowBounds: CFBridgingRelease(CGRectCreateDictionaryRepresentation(frame)),
    } mutableCopy];
    NSString *key = (__bridge NSString *)kCGWindowOwnerPID;
    window[key] = @(getpid());
    NSSet<NSNumber *> *pins = [NSSet setWithObject:@42];
    window[(__bridge NSString *)kCGWindowNumber] = @42;
    assert(CGRectIsNull(selectableWindowFrame(window, screen, nil)));
    assert(CGRectEqualToRect(selectableWindowFrame(window, screen, pins), CGRectMake(30, 50, 80, 60)));
    // Listed apps are excluded by default. An unlisted helper needs the
    // inverse rule: explicitly drop its controls, never its visible pins.
    assert(needsWindowException(getpid(), 42, true, pins));
    assert(!needsWindowException(getpid(), 42, false, pins));
    assert(!needsWindowException(getpid(), 43, true, pins));
    assert(needsWindowException(getpid(), 43, false, pins));
    assert(!needsWindowException(getpid(), 42, true, nil));
    window[key] = @(getppid());
    assert(CGRectEqualToRect(selectableWindowFrame(window, screen, pins), CGRectMake(30, 50, 80, 60)));
    sr_capture_parent(getppid());
    assert(CGRectIsNull(selectableWindowFrame(window, screen, pins)));
    assert(!needsWindowException(getppid(), 42, true, pins));
    assert(needsWindowException(getppid(), 42, false, pins));
    window[key] = @(INT32_MAX);
    assert(!needsWindowException(INT32_MAX, 42, false, pins));
    assert(CGRectEqualToRect(selectableWindowFrame(window, screen, pins), CGRectMake(30, 50, 80, 60)));
}

static void selectedRegionGeometry(void) {
    // The display has a negative global origin. The picker, sourceRect and
    // callback pixel origin all use display-local top-left coordinates.
    CaptureRequest request = {.kind = SelectedRegion, .screen = CGRectMake(-1440, -180, 1440, 900),
                              .selectedPoints = CGRectMake(25.5, 102, 151.5, 80.5)};
    SCStreamConfiguration *config = [SCStreamConfiguration new];
    PixelRegion pixels;
    assert(configureCapture(config, request, 2, &pixels));
    assert(CGSizeEqualToSize(pixels.display, CGSizeMake(2880, 1800)));
    assert(CGRectEqualToRect(pixels.crop, CGRectMake(51, 204, 303, 161)));
    assert(CGRectEqualToRect(config.sourceRect, request.selectedPoints));
    assert(config.width == 303 && config.height == 161 && !config.showsCursor);
    assert(needsPixelBuffer(SelectedRegion, config.sourceRect));
    assert(needsPixelBuffer(UpdatedRegion, config.sourceRect));
    assert(needsPixelBuffer(ScrollRegion, config.sourceRect));
    assert(needsPixelBuffer(ScrollRegion, CGRectMake(4.5, 5.5, 1193, 182)));
    assert(needsPixelBuffer(ScrollRegion, CGRectMake(4, 5, 1192.5, 181.5)));
    assert(!needsPixelBuffer(ScrollRegion, CGRectMake(4, 5, 1193, 182)));
    assert(!needsPixelBuffer(FullDisplay, CGRectZero));

    request.kind = TextRecognition;
    request.selectedPoints = CGRectMake(3, 5, 22, 10);
    assert(configureCapture(config, request, 1.5, &pixels));
    assert(CGRectEqualToRect(pixels.crop, CGRectMake(4, 7, 34, 16)));
    assert(CGRectEqualToRect(config.sourceRect, CGRectMake(4 / 1.5, 7 / 1.5, 34 / 1.5, 16 / 1.5)));

    request.kind = UpdatedRegion;
    request.token = 44;
    request.updatedPixels = (PixelRegion){CGSizeMake(2160, 1350), CGRectMake(2159, 1349, 1, 1)};
    assert(configureCapture(config, request, 1.5, &pixels));
    assert(CGRectEqualToRect(pixels.crop, request.updatedPixels.crop));
    assert(config.width == 1 && config.height == 1);
    // A resize cannot silently target a new resolution or leave the screen.
    assert(!configureCapture(config, request, 2, &pixels));
    request.updatedPixels.crop.size.width++;
    assert(!configureCapture(config, request, 1.5, &pixels));
}

static void noImplicitFullDisplay(void) {
    CaptureRequest request = {.kind = SelectedRegion, .screen = CGRectMake(0, 0, 1280, 720)};
    SCStreamConfiguration *config = [SCStreamConfiguration new];
    PixelRegion pixels;
    assert(!configureCapture(config, request, 2, &pixels));
    request.selectedPoints = CGRectNull;
    assert(!configureCapture(config, request, 1, &pixels));
    request.selectedPoints = CGRectMake(10, 20, 0, 20);
    assert(!configureCapture(config, request, 2, &pixels));
    request.selectedPoints = CGRectMake(1260, 710, 21, 10);
    assert(!configureCapture(config, request, 2, &pixels));
    request.selectedPoints = CGRectMake(10, NAN, 20, 20);
    assert(!configureCapture(config, request, 2, &pixels));

    request.selectedPoints = request.screen; // Explicit Cmd+A.
    assert(!configureCapture(config, request, 0, &pixels));
    assert(!configureCapture(config, request, NAN, &pixels));
    assert(configureCapture(config, request, 2, &pixels));
    assert(CGRectEqualToRect(config.sourceRect, request.screen));
    assert(config.width == 2560 && config.height == 1440);
}

static CGImageRef makeImage(size_t w, size_t h, CFStringRef profile) CF_RETURNS_RETAINED {
    NSMutableData *storage = [NSMutableData dataWithLength:w * h * sizeof(RGBA)];
    RGBA *pixels = storage.mutableBytes;
    for (size_t i = 0; i < w * h; ++i) {
        unsigned a = i % 256;
        pixels[i] = (RGBA){(i * 17 % 256) * a / 255, (i * 31 % 256) * a / 255, a / 2, a};
    }
    pixels[0] = (RGBA){255, 0, 0, 255};
    pixels[1] = (RGBA){61, 102, 17, 128};
    pixels[w - 1] = (RGBA){0, 255, 0, 255};
    pixels[(h - 1) * w] = (RGBA){0, 0, 255, 255};
    pixels[h * w - 1] = (RGBA){255, 255, 255, 255};
    pixels[h / 2 * w + w / 2] = (RGBA){0};

    CGDataProviderRef provider = CGDataProviderCreateWithCFData((__bridge CFDataRef)storage);
    CGColorSpaceRef space = CGColorSpaceCreateWithName(profile);
    CGImageRef image = CGImageCreate(w, h, 8, 32, w * 4, space,
        kCGBitmapByteOrder32Big | kCGImageAlphaPremultipliedLast, provider,
        NULL, false, kCGRenderingIntentDefault);
    CGColorSpaceRelease(space);
    CGDataProviderRelease(provider);
    assert(image);
    return image;
}

static void compareFrames(uint32_t w, uint32_t h, CFStringRef profile) {
    CGImageRef image = makeImage(w, h, profile);
    size_t row = (size_t)w * 4;
    NSMutableData *packed = [NSMutableData dataWithLength:row * h];
    assert(sr_draw_capture_bgra(image, packed.mutableBytes, packed.length));
    const uint8_t *base = NULL;
    size_t stride = 0;
    IOSurfaceRef surface = sr_surface_create(image, w, h, &base, &stride);
    CGImageRelease(image);
    assert(surface && base && base == IOSurfaceGetBaseAddress(surface));
    assert(IOSurfaceGetWidth(surface) == w && IOSurfaceGetHeight(surface) == h);
    assert(IOSurfaceGetPixelFormat(surface) == kCVPixelFormatType_32BGRA);
    assert(stride == IOSurfaceGetBytesPerRow(surface) && stride >= row);
    assert(IOSurfaceGetAllocSize(surface) >= h * stride);
    CFTypeRef profileData = IOSurfaceCopyValue(surface, kIOSurfaceColorSpace);
    CGColorSpaceRef srgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CFPropertyListRef expected = CGColorSpaceCopyPropertyList(srgb);
    assert(profileData && CFEqual(profileData, expected));
    CFRelease(expected);
    CGColorSpaceRelease(srgb);
    CFRelease(profileData);

    const uint8_t *reference = packed.bytes;
    for (size_t y = 0; y < h; ++y) {
        assert(memcmp(base + y * stride, reference + y * row, row) == 0);
        for (size_t x = row; x < stride; x++) assert(base[y * stride + x] == 0);
    }
    // Independent BGRA landmarks detect a shared flip or channel swap.
    const uint8_t *bottom = base + (h - 1) * stride;
    assert(!memcmp(base, (uint8_t[]){0, 0, 255, 255}, 4));
    if (CFEqual(profile, kCGColorSpaceSRGB)) {
        assert(!memcmp(base + 4, (uint8_t[]){17, 102, 61, 255}, 4));
    }
    assert(!memcmp(base + row - 4, (uint8_t[]){0, 255, 0, 255}, 4));
    assert(!memcmp(bottom, (uint8_t[]){255, 0, 0, 255}, 4));
    assert(!memcmp(bottom + row - 4, (uint8_t[]){255, 255, 255, 255}, 4));
    assert(!memcmp(base + h / 2 * stride + w / 2 * 4, (uint8_t[]){0, 0, 0, 255}, 4));

    // A provider may keep the last reference after the editor closes.
    dispatch_group_t group = dispatch_group_create();
    dispatch_group_async(group, dispatch_get_global_queue(QOS_CLASS_DEFAULT, 0), ^{
        assert(!NSThread.isMainThread);
        assert(!memcmp(bottom, (const uint8_t *)packed.bytes + (h - 1) * row, row));
        sr_surface_release(surface);
    });
    assert(dispatch_group_wait(group, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC)) == 0);
    printf("%u x %u: %zu pixel bytes, %zu bytes per surface row\n", w, h, row, stride);
}

static void invalidInput(void) {
    CGImageRef image = makeImage(7, 5, kCGColorSpaceSRGB);
    const uint8_t *base = NULL;
    size_t stride = 0;
    assert(!sr_surface_create(NULL, 7, 5, &base, &stride));
    assert(!sr_surface_create(image, 7, 5, NULL, &stride));
    assert(!sr_surface_create(image, 7, 5, &base, NULL));
    assert(!sr_surface_create(image, 0, 5, &base, &stride));
    assert(!sr_surface_create(image, 7, 4, &base, &stride));
    assert(!sr_surface_create(image, 8, 5, &base, &stride));
    assert(!sr_surface_create(image, UINT32_MAX, UINT32_MAX, &base, &stride));
    assert(!base && !stride);
    uint8_t packed[7 * 5 * 4];
    assert(!sr_draw_capture_bgra(NULL, packed, sizeof packed));
    assert(!sr_draw_capture_bgra(image, NULL, sizeof packed));
    assert(!sr_draw_capture_bgra(image, packed, sizeof packed - 1));
    CGImageRelease(image);
}

int main(void) {
    @autoreleasepool {
        sessionRegionGeometry();
        sessionWindowOwners();
        selectedRegionGeometry();
        noImplicitFullDisplay();
        invalidInput();
        compareFrames(7, 5, kCGColorSpaceSRGB);
        compareFrames(13, 9, kCGColorSpaceDisplayP3);
        compareFrames(2939, 1911, kCGColorSpaceSRGB);
        compareFrames(2941, 1913, kCGColorSpaceDisplayP3);
        puts("PASS: selection sourceRect, scale, recapture, BGRA, sRGB, P3, alpha, stride, orientation and worker release");
    }
    return 0;
}
