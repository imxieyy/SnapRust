#import "SnapRust.h"
#import "ImageBuffers.h"
#import "OCRSelection.h"
#import "ScrollFrames.h"
#import "Vision.h"
#import "desktop/PinView.h"
#import <AppKit/AppKit.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#include <unistd.h>
#import <IOSurface/IOSurface.h>
#include <string.h>

static NSString *const permissionHelp =
    @"请在“系统设置 → 隐私与安全性 → 屏幕与系统音频录制”中允许 SnapRust 录制屏幕。"
     "授权后如仍无法截图，请重新启动 SnapRust。";

// Set once on the UI process's main thread before any capture is queued.
// Rust has already verified that the parent runs this same executable.
static pid_t captureParent;

void sr_capture_parent(int32_t pid) {
    if (pid > 1 && pid == getppid()) captureParent = pid;
}

static bool ownsWindow(pid_t owner) {
    // Stop excluding the old PID if the menu process exits and it gets reused.
    return owner == getpid() || (owner > 1 && owner == captureParent && owner == getppid());
}

static bool visiblePin(pid_t owner, CGWindowID windowID, NSSet<NSNumber *> *pinIDs) {
    return owner == getpid() && windowID && [pinIDs containsObject:@(windowID)];
}

static void captureFailed(NSString *reason) {
    dispatch_async(dispatch_get_main_queue(), ^{
        // A disconnected display can fail before a diagnostic panel exists.
        // Never leave the unattended picker timing run waiting on a modal.
        if (SRIsMeasuringPickerOnly()) {
            fprintf(stderr, "picker_error=display_unavailable\n");
            sr_capture_failed();
            sr_command(SRMenuQuit);
            return;
        }
        NSAlert *alert = [NSAlert new];
        alert.messageText = @"无法截图";
        alert.informativeText = reason;
        [alert addButtonWithTitle:@"知道了"];
        [alert runModal];
        sr_capture_failed();
    });
}

// Only the main thread may request access, once per process after a user action.
// The UI child must not repeat a prompt handled by the menu process.
typedef enum { AllowPrompt, PreflightOnly } CaptureAccess;

static BOOL screenCaptureAllowed(CaptureAccess access) {
    static BOOL requested = NO;
    if (CGPreflightScreenCaptureAccess()) return YES;
    if (access == PreflightOnly || requested) return NO;
    requested = YES;
    return CGRequestScreenCaptureAccess();
}

// Hit-test in AppKit coordinates. Quartz screen and window bounds are top-down.
static CGDirectDisplayID pointerDisplay(void) {
    NSPoint pointer = NSEvent.mouseLocation;
    for (NSScreen *screen in NSScreen.screens) {
        if (NSMouseInRect(pointer, screen.frame, NO)) {
            return [screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue];
        }
    }
    return kCGNullDirectDisplay;
}

static CGRect selectableWindowFrame(NSDictionary *window, CGRect screen, NSSet<NSNumber *> *pinIDs) {
    const CGFloat minimumSide = 2;
    NSInteger layer = [window[(__bridge NSString *)kCGWindowLayer] integerValue];
    pid_t owner = [window[(__bridge NSString *)kCGWindowOwnerPID] intValue];
    double alpha = [window[(__bridge NSString *)kCGWindowAlpha] doubleValue];
    if (layer < 0 || layer > NSFloatingWindowLevel || alpha <= 0) return CGRectNull;
    if (ownsWindow(owner)) {
        CGWindowID windowID = [window[(__bridge NSString *)kCGWindowNumber] unsignedIntValue];
        if (!visiblePin(owner, windowID, pinIDs)) return CGRectNull;
    }
    CFDictionaryRef bounds = (__bridge CFDictionaryRef)window[(__bridge NSString *)kCGWindowBounds];
    CGRect frame;
    if (!bounds || !CGRectMakeWithDictionaryRepresentation(bounds, &frame)) return CGRectNull;

    CGRect clipped = CGRectIntersection(frame, screen);
    if (clipped.size.width < minimumSide || clipped.size.height < minimumSide) return CGRectNull;
    return CGRectOffset(clipped, -screen.origin.x, -screen.origin.y);
}

static NSArray<NSValue *> *windowRects(CGRect screen, NSSet<NSNumber *> *pinIDs) {
    // Preserve the front-to-back order returned by the window server.
    CGWindowListOption options = kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements;
    NSArray *windows = CFBridgingRelease(CGWindowListCopyWindowInfo(options, kCGNullWindowID));
    NSMutableArray<NSValue *> *rects = [NSMutableArray array];
    for (NSDictionary *window in windows) {
        CGRect rect = selectableWindowFrame(window, screen, pinIDs);
        if (!CGRectIsEmpty(rect)) [rects addObject:[NSValue valueWithRect:rect]];
    }
    return rects;
}

static NSData *selectableWindows(CGRect screen, NSSet<NSNumber *> *pinIDs) {
    NSMutableData *rects = [NSMutableData data];
    for (NSValue *value in windowRects(screen, pinIDs)) SRAppendRect(rects, value.rectValue);
    return rects;
}

static SCDisplay *findDisplay(SCShareableContent *content, CGDirectDisplayID target) {
    for (SCDisplay *display in content.displays) {
        if (display.displayID == target) return display;
    }
    return nil;
}

// An exception includes a window of an excluded app, but excludes a window
// of an unlisted app. The latter can happen for an unbundled helper process.
static bool needsWindowException(pid_t owner, CGWindowID windowID, bool appExcluded,
                                 NSSet<NSNumber *> *pinIDs) {
    if (!ownsWindow(owner)) return false;
    bool pin = visiblePin(owner, windowID, pinIDs);
    return appExcluded ? pin : !pin;
}

static SCContentFilter *desktopFilter(SCShareableContent *content, SCDisplay *display,
                                      NSSet<NSNumber *> *pinIDs) {
    NSMutableArray<SCRunningApplication *> *apps = [NSMutableArray array];
    bool sessionListed = false, parentListed = false;
    for (SCRunningApplication *app in content.applications) {
        if (!ownsWindow(app.processID)) continue;
        if (app.processID == getpid()) sessionListed = true;
        else parentListed = true;
        [apps addObject:app];
    }
    NSMutableArray<SCWindow *> *exceptions = [NSMutableArray array];
    if (pinIDs.count || !sessionListed || (captureParent && !parentListed)) {
        for (SCWindow *window in content.windows) {
            pid_t owner = window.owningApplication.processID;
            bool excluded = owner == getpid() ? sessionListed : parentListed;
            if (needsWindowException(owner, window.windowID, excluded, pinIDs)) [exceptions addObject:window];
        }
    }
    if (!apps.count) return [[SCContentFilter alloc] initWithDisplay:display excludingWindows:exceptions];
    return [[SCContentFilter alloc] initWithDisplay:display excludingApplications:apps
                                  exceptingWindows:exceptions];
}

#pragma mark - Frozen BGRA pixels

// Synchronous worker call. The image and destination buffer are borrowed only
// until the context is released. Little-endian ARGB gives GPUI BGRA bytes.
static bool drawFrame(const void *source, uint8_t *pixels, size_t stride) {
    if (!source || !pixels) return false;
    CGImageRef image = (CGImageRef)source;
    size_t width = CGImageGetWidth(image);
    size_t height = CGImageGetHeight(image);
    if (!SRValidImageSize(width, height) || stride < width * SRPixelBytes) return false;

    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    if (!space) return false;
    CGContextRef context = CGBitmapContextCreate(pixels, width, height, SRChannelBits,
        stride, space, kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst);
    CGColorSpaceRelease(space);
    if (!context) return false;

    // Preserve the opaque black backing, including any transparent source pixels.
    CGRect bounds = CGRectMake(0, 0, width, height);
    CGContextSetRGBFillColor(context, 0, 0, 0, 1);
    CGContextFillRect(context, bounds);
    CGContextDrawImage(context, bounds, image);
    CGContextRelease(context);
    return true;
}

bool sr_draw_capture_bgra(const void *source, uint8_t *pixels, size_t length) {
    if (!source) return false;
    size_t w = CGImageGetWidth((CGImageRef)source), h = CGImageGetHeight((CGImageRef)source);
    return SRValidImageSize(w, h) && length == w * h * SRPixelBytes &&
           drawFrame(source, pixels, w * SRPixelBytes);
}

static bool setSurfaceColorSpace(IOSurfaceRef surface) {
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CFPropertyListRef profile = space ? CGColorSpaceCopyPropertyList(space) : NULL;
    if (space) CGColorSpaceRelease(space);
    if (!profile) return false;
    IOSurfaceSetValue(surface, kIOSurfaceColorSpace, profile);
    CFRelease(profile);
    return true;
}

void *sr_surface_create(const void *source, uint32_t width, uint32_t height,
                        const uint8_t **data, size_t *stride) {
    CGImageRef image = (CGImageRef)source;
    if (!image || !data || !stride || !SRValidImageSize(width, height) ||
        width != CGImageGetWidth(image) || height != CGImageGetHeight(image)) return NULL;
    NSDictionary *properties = @{
        (__bridge NSString *)kIOSurfaceWidth: @(width),
        (__bridge NSString *)kIOSurfaceHeight: @(height),
        (__bridge NSString *)kIOSurfaceBytesPerElement: @(SRPixelBytes),
        (__bridge NSString *)kIOSurfacePixelFormat: @(kCVPixelFormatType_32BGRA)
    };
    IOSurfaceRef surface = IOSurfaceCreate((__bridge CFDictionaryRef)properties);
    if (!surface) return NULL;
    if (!setSurfaceColorSpace(surface)) {
        CFRelease(surface);
        return NULL;
    }

    size_t surfaceStride = IOSurfaceGetBytesPerRow(surface);
    size_t rowBytes = (size_t)width * SRPixelBytes;
    if (surfaceStride < rowBytes || IOSurfaceGetAllocSize(surface) / height < surfaceStride ||
        IOSurfaceLock(surface, 0, NULL) != KERN_SUCCESS) {
        CFRelease(surface);
        return NULL;
    }
    uint8_t *base = IOSurfaceGetBaseAddress(surface);
    bool drawn = drawFrame(image, base, surfaceStride);
    // Rust borrows stride * height bytes, including any row padding.
    if (drawn && surfaceStride > rowBytes) {
        for (size_t y = 0; y < height; y++) {
            memset(base + y * surfaceStride + rowBytes, 0, surfaceStride - rowBytes);
        }
    }

    // Always unlock after drawing. Rust holds only the read lock until release.
    kern_return_t unlocked = IOSurfaceUnlock(surface, 0, NULL);
    if (unlocked != KERN_SUCCESS || !drawn ||
        IOSurfaceLock(surface, kIOSurfaceLockReadOnly, NULL) != KERN_SUCCESS) {
        CFRelease(surface);
        return NULL;
    }
    *data = IOSurfaceGetBaseAddress(surface);
    *stride = surfaceStride;
    return surface;
}

void sr_surface_release(void *opaque) {
    IOSurfaceRef surface = opaque;
    IOSurfaceUnlock(surface, kIOSurfaceLockReadOnly, NULL);
    CFRelease(surface);
}

#pragma mark - Single-frame capture

typedef enum { FullDisplay, SelectedRegion, UpdatedRegion, TextRecognition, ScrollRegion } CaptureKind;

typedef struct {
    CGSize display;
    CGRect crop;
} PixelRegion;

// Screen bounds use global points. The picker supplies display-local points,
// while the editor already has an exact pixel rectangle for a resize or move.
typedef struct {
    CaptureKind kind;
    uint64_t token;
    CGDirectDisplayID displayID;
    CGRect screen;
    CGRect selectedPoints;
    PixelRegion updatedPixels;
    bool follow;
} CaptureRequest;

static void failRequest(CaptureRequest request, NSString *message) {
    switch (request.kind) {
        case TextRecognition:
            // Rust copies the borrowed UTF-8 string before this call returns.
            sr_recognized(request.token, -SRRecognitionText, message.UTF8String, NULL, 0);
            break;
        case ScrollRegion:
            sr_scroll_frame(request.token, NULL, 0, 0);
            break;
        case UpdatedRegion:
            sr_recapture_failed(request.token);
            break;
        case SelectedRegion:
        case FullDisplay:
            captureFailed(message);
            break;
    }
}

static void reportCaptureError(CaptureRequest request, NSError *error) {
    BOOL denied = [error.domain isEqualToString:SCStreamErrorDomain] &&
                  error.code == SCStreamErrorUserDeclined;
    failRequest(request, denied ? permissionHelp : @"请检查显示器连接和屏幕录制权限，然后重试。");
}

static bool validBounds(CGRect region) {
    return isfinite(region.origin.x) && isfinite(region.origin.y) &&
           isfinite(region.size.width) && region.size.width > 0 &&
           isfinite(region.size.height) && region.size.height > 0;
}

static bool validRegion(CGRect region, CGSize size) {
    return validBounds(region) && CGRectContainsRect((CGRect){CGPointZero, size}, region);
}

static bool matchesDisplay(CaptureRequest request) {
    return request.displayID != kCGNullDirectDisplay && validBounds(request.screen) &&
           CGRectEqualToRect(request.screen, CGDisplayBounds(request.displayID));
}

// ScreenCaptureKit expects sourceRect in display-local points and output
// dimensions in pixels. Round both edges outwards, as the size label does.
// Never submit a request with an empty sourceRect: that means the full screen.
static bool configureCapture(SCStreamConfiguration *config, CaptureRequest request,
                             CGFloat scale, PixelRegion *pixels) {
    CGSize points = request.screen.size;
    CGFloat width = round(points.width * scale), height = round(points.height * scale);
    if (!isfinite(scale) || scale <= 0 || !(width > 0 && width <= UINT32_MAX) ||
        !(height > 0 && height <= UINT32_MAX)) return false;

    CGSize display = CGSizeMake(width, height);
    CGRect crop = (CGRect){CGPointZero, display};
    CGFloat sx = width / points.width, sy = height / points.height;
    if (request.kind == UpdatedRegion || request.kind == ScrollRegion) {
        if (!CGSizeEqualToSize(request.updatedPixels.display, display)) return false;
        crop = request.updatedPixels.crop;
    } else if (request.kind != FullDisplay) {
        CGRect region = request.selectedPoints;
        if (!validRegion(region, points)) return false;
        crop = CGRectIntegral(CGRectApplyAffineTransform(region, CGAffineTransformMakeScale(sx, sy)));
        crop = CGRectIntersection(crop, (CGRect){CGPointZero, display});
    }
    if (!validRegion(crop, display)) return false;
    if (request.kind != FullDisplay) {
        config.sourceRect = CGRectMake(crop.origin.x / sx, crop.origin.y / sy,
                                       crop.size.width / sx, crop.size.height / sy);
    }
    config.width = (size_t)crop.size.width;
    config.height = (size_t)crop.size.height;
    config.showsCursor = NO;
    *pixels = (PixelRegion){display, crop};
    return true;
}

static void deliverCapture(CGImageRef image, CaptureRequest request, PixelRegion pixels,
                           NSData *windows) {
    if (request.kind == ScrollRegion) {
        // Preserve the same sRGB conversion as the editor. Only one capture
        // can be in flight and Rust takes ownership of its converted bytes.
        CGImageRetain(image);
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
            sr_scroll_frame(request.token, image, (uint32_t)CGImageGetWidth(image),
                            (uint32_t)CGImageGetHeight(image));
            CGImageRelease(image);
        });
        return;
    }
    if (request.kind == TextRecognition) {
        // Standalone OCR never creates an editor or a second image backing.
        if ([NSProcessInfo.processInfo.arguments containsObject:@"--measure-ocr"]) {
            fprintf(stderr, "region_width=%zu region_height=%zu\n", CGImageGetWidth(image),
                    CGImageGetHeight(image));
        }
        SRRecognizeOCRImage(image, request.token);
        return;
    }

    // The block owns the image and window list until the synchronous Rust
    // callback returns. The pixel descriptor lives only on the worker stack.
    CGImageRetain(image);
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        const uint32_t region[] = {pixels.crop.origin.x, pixels.crop.origin.y,
                                   pixels.display.width, pixels.display.height};
        bool sent = sr_captured(image, (uint32_t)CGImageGetWidth(image), (uint32_t)CGImageGetHeight(image),
                                request.displayID, request.screen.size.width, request.screen.size.height,
                                windows.bytes, SRRectCount(windows),
                                request.kind == FullDisplay ? NULL : region, request.token);
        CGImageRelease(image);
        if (!sent) {
            failRequest(request, @"无法转换截图，请检查可用内存并重试。");
        } else if (request.kind != UpdatedRegion) {
            // Only after handing a new capture to the editor. Do not delay
            // the picker, permission check or an in-editor resize.
            SRPrepareTextRecognition(SRNextCapture);
        }
    });
}

// On Retina, half-point edges can cause captureImageWithFilter to rescale
// a crop. Use the same pixel buffers as SCStream for these selections,
// without expanding the source rectangle or resampling the final image.
static bool needsPixelBuffer(CaptureKind kind, CGRect source) {
    return kind != FullDisplay && kind != TextRecognition &&
           !CGRectEqualToRect(source, CGRectIntegral(source));
}

static void captureDisplay(SCShareableContent *content, CaptureRequest request,
                           NSSet<NSNumber *> *pinIDs) {
    SCDisplay *display = findDisplay(content, request.displayID);
    if (!display || !matchesDisplay(request)) {
        failRequest(request, @"目标显示器已断开或布局已改变，请重新选择。");
        return;
    }
    SCContentFilter *filter = desktopFilter(content, display, pinIDs);
    SCStreamConfiguration *config = [SCStreamConfiguration new];
    PixelRegion pixels;
    if (!filter || !configureCapture(config, request, filter.pointPixelScale, &pixels)) {
        failRequest(request, @"无法确定选区或显示器比例，请重新选择。");
        return;
    }
    if (request.kind == ScrollRegion && request.follow) {
        SRStartScrollFrames(request.token, request.displayID, request.screen, filter, config);
        return;
    }
    NSData *windows = (request.kind == TextRecognition || request.kind == ScrollRegion)
        ? nil : selectableWindows(request.screen, pinIDs);
    void (^complete)(CGImageRef, NSError *) = ^(CGImageRef image, NSError *error) {
        if (!image || error) {
            reportCaptureError(request, error);
            return;
        }
        if (CGImageGetWidth(image) != config.width || CGImageGetHeight(image) != config.height ||
            !matchesDisplay(request)) {
            failRequest(request, @"选区尺寸或显示器布局已改变，请重新选择。");
            return;
        }
        deliverCapture(image, request, pixels, windows);
    };
    if (!needsPixelBuffer(request.kind, config.sourceRect)) {
        [SCScreenshotManager captureImageWithFilter:filter configuration:config completionHandler:complete];
        return;
    }
    config.pixelFormat = kCVPixelFormatType_32BGRA;
    [SCScreenshotManager captureSampleBufferWithFilter:filter configuration:config
                                    completionHandler:^(CMSampleBufferRef sample, NSError *error) {
        CGImageRef image = sample && !error ? SRCreateCaptureImage(CMSampleBufferGetImageBuffer(sample)) : NULL;
        complete(image, error);
        if (image) CGImageRelease(image);
    }];
}

// Only an explicit full-screen command or a confirmed region reaches here.
static bool canCapture(CaptureRequest request, CaptureAccess access) {
    if (!matchesDisplay(request)) {
        failRequest(request, @"目标显示器已断开或布局已改变，请重新选择。");
        return false;
    }
    if (!screenCaptureAllowed(access)) {
        failRequest(request, permissionHelp);
        return false;
    }
    return true;
}

static void requestImage(CaptureRequest request) {
    NSSet<NSNumber *> *pinIDs = SRVisiblePinWindowIDs();
    [SCShareableContent getShareableContentExcludingDesktopWindows:YES onScreenWindowsOnly:YES
        completionHandler:^(SCShareableContent *content, NSError *error) {
        if (error || !content) {
            reportCaptureError(request, error);
            return;
        }
        if (request.kind == ScrollRegion) {
            // The user may have cancelled while ScreenCaptureKit enumerated
            // displays. Recheck the original screen and token on the main queue.
            dispatch_async(dispatch_get_main_queue(), ^{
                if (SRScrollCanCapture(request.token, request.displayID, request.screen))
                    captureDisplay(content, request, pinIDs);
                else
                    sr_scroll_frame(request.token, NULL, 0, 0);
            });
        } else {
            captureDisplay(content, request, pinIDs);
        }
    }];
}

static void captureFrame(CaptureRequest request) {
    if (canCapture(request, AllowPrompt)) requestImage(request);
}

void sr_capture(void) {
    // Defer the permission prompt until GPUI has released the launcher.
    dispatch_async(dispatch_get_main_queue(), ^{
        CGDirectDisplayID target = pointerDisplay();
        if (target == kCGNullDirectDisplay) {
            captureFailed(@"找不到鼠标所在的显示器，请移动鼠标后重试。");
            return;
        }
        captureFrame((CaptureRequest){.kind = FullDisplay, .displayID = target,
                                      .screen = CGDisplayBounds(target)});
    });
}

#pragma mark - Live selection

// The picker runs in the menu process on a cold start. Rust copies both
// arrays synchronously on the main thread. No image crosses the pipe.
static void forwardRegion(CaptureRequest request) {
    if (!canCapture(request, AllowPrompt)) return;
    CGRect screen = request.screen, region = request.selectedPoints;
    const double global[] = {screen.origin.x, screen.origin.y, screen.size.width, screen.size.height};
    const double local[] = {region.origin.x, region.origin.y, region.size.width, region.size.height};
    sr_session_region(request.displayID, global, local);
}

static bool sessionRequest(uint32_t display, const double screen[4], const double region[4],
                           CaptureRequest *request) {
    if (!display || !screen || !region) return false;
    CGRect bounds = CGRectMake(screen[0], screen[1], screen[2], screen[3]);
    CGRect crop = CGRectMake(region[0], region[1], region[2], region[3]);
    if (!validBounds(bounds) || !validRegion(crop, bounds.size)) return false;
    *request = (CaptureRequest){.kind = SelectedRegion, .displayID = display,
                                .screen = bounds, .selectedPoints = crop};
    return true;
}

void sr_capture_session_region(uint32_t display, const double screen[4], const double region[4]) {
    // Copy borrowed coordinates before the first asynchronous operation.
    // Do not substitute the current pointer display or expand a bad crop.
    CaptureRequest request;
    if (!sessionRequest(display, screen, region, &request)) {
        sr_capture_failed();
        return;
    }
    if (canCapture(request, PreflightOnly)) requestImage(request);
}

typedef void (*SelectionHandler)(CaptureRequest);

static void chooseRegion(CaptureRequest request, SelectionHandler confirm) {
    NSScreen *screen = nil;
    for (NSScreen *candidate in NSScreen.screens) {
        if ([candidate.deviceDescription[@"NSScreenNumber"] unsignedIntValue] == request.displayID) {
            screen = candidate;
            break;
        }
    }
    if (!screen || !matchesDisplay(request)) {
        failRequest(request, @"目标屏幕已断开，请重新选择。");
        return;
    }
    // No content request or permission prompt until the panel has closed
    // with a valid selection. Cancelling completes the pending command once.
    uint64_t waitToken = request.kind == TextRecognition ? request.token : 0;
    SRChooseRegion(screen, windowRects(request.screen, SRVisiblePinWindowIDs()), waitToken, ^(CGRect region) {
        if (!validRegion(region, request.screen.size)) {
            if (request.kind == TextRecognition) sr_dialog_done(request.token, SRDialogOCR, NULL);
            else sr_capture_failed();
            return;
        }
        CaptureRequest confirmed = request;
        confirmed.selectedPoints = region;
        confirm(confirmed);
    });
}

static uint32_t selectRegion(CaptureKind kind, uint64_t token, SelectionHandler confirm) {
    CGDirectDisplayID target = pointerDisplay();
    if (target == kCGNullDirectDisplay) {
        if (kind == TextRecognition) sr_message("找不到鼠标所在的显示器，请移动鼠标后重试。");
        else captureFailed(@"找不到鼠标所在的显示器，请移动鼠标后重试。");
        return 0;
    }
    CaptureRequest request = {.kind = kind, .token = token, .displayID = target,
                              .screen = CGDisplayBounds(target)};
    dispatch_async(dispatch_get_main_queue(), ^{ chooseRegion(request, confirm); });
    return target;
}

void sr_pick_session_region(void) { selectRegion(SelectedRegion, 0, forwardRegion); }

void sr_select_capture(void) { selectRegion(SelectedRegion, 0, captureFrame); }

uint32_t sr_select_ocr(uint64_t token) {
    uint32_t display = selectRegion(TextRecognition, token, captureFrame);
    if (display) SRPrepareTextRecognition(SROCRRequested);
    return display;
}

void sr_recapture(uint64_t token, uint32_t display, uint32_t screen_w, uint32_t screen_h,
                  const uint32_t crop[4]) {
    // The editor lends crop only for this call. Capture the values by copy
    // before deferring to the main queue, and never target the mouse's screen.
    CGSize size = CGSizeMake(screen_w, screen_h);
    CGRect rect = crop ? CGRectMake(crop[0], crop[1], crop[2], crop[3]) : CGRectNull;
    if (!display || !token || !validRegion(rect, size)) {
        sr_recapture_failed(token);
        return;
    }
    CaptureRequest request = {.kind = UpdatedRegion, .token = token, .displayID = display,
                              .screen = CGDisplayBounds(display), .updatedPixels = {size, rect}};
    dispatch_async(dispatch_get_main_queue(), ^{ captureFrame(request); });
}

bool sr_measure_select_ocr(bool full) { return SRConfirmMeasuredRegion(full); }

// Long capture only re-reads the confirmed rectangle. Never expand a bad crop
// to a full display or initiate a new permission prompt while scrolling.
void sr_scroll_capture(uint64_t token, uint32_t display, uint32_t width, uint32_t height,
                       const uint32_t crop[4], bool follow) {
    if (!display || !token || !width || !height || !crop ||
        !SRScrollCanCapture(token, display, CGDisplayBounds(display))) {
        sr_scroll_frame(token, NULL, 0, 0);
        return;
    }
    CaptureRequest request = {
        .kind = ScrollRegion, .token = token, .displayID = display,
        .screen = CGDisplayBounds(display),
        .updatedPixels = {CGSizeMake(width, height), CGRectMake(crop[0], crop[1], crop[2], crop[3])},
        .follow = follow
    };
    if (!canCapture(request, PreflightOnly)) return;
    if (follow && SRRequestScrollFrame(token)) return;
    // The final still must be taken after the click, even if the page stopped
    // changing before it. Release the live sampler before requesting it.
    if (!follow) sr_scroll_stop_frames(token);
    requestImage(request);
}
