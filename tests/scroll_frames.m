// Exercise the real request, conversion and timeout paths without starting
// ScreenCaptureKit or opening a window. Only the stream source is replaced.
#import "../native/macos/ScrollFrames.m"
#include <assert.h>

@interface OfflineStream : NSObject
@property NSUInteger stops;
@end

@implementation OfflineStream
- (void)stopCaptureWithCompletionHandler:(void (^)(NSError *))handler {
    self.stops++;
    if (handler) handler(nil);
}
@end

enum { width = 128, height = 96 };
static unsigned frames, failures, idle;

bool SRScrollCanCapture(uint64_t token, uint32_t display, CGRect bounds) {
    assert(NSThread.isMainThread && token == activeFrames.token && display == 3);
    return CGRectEqualToRect(bounds, CGRectMake(-2560, -1440, 2560, 1440));
}

void sr_scroll_idle(uint64_t token) {
    assert(NSThread.isMainThread && token == 1);
    idle++;
}

void sr_scroll_frame(uint64_t token, const void *image, uint32_t w, uint32_t h) {
    if (image) {
        assert(token == 1 && w == width && h == height);
        // The image is borrowed on the conversion worker. Only the counter
        // update returns to the main queue.
        dispatch_async(dispatch_get_main_queue(), ^{ frames++; });
    } else {
        assert(NSThread.isMainThread && token == 2 && !w && !h);
        failures++;
    }
}

static OfflineStream *begin(uint64_t token) {
    OfflineStream *source = [OfflineStream new];
    activeFrames = [[SRScrollFrames alloc] initWithToken:token display:3
                                               bounds:CGRectMake(-2560, -1440, 2560, 1440)];
    [activeFrames setValue:source forKey:@"stream"];
    [activeFrames setValue:@(width) forKey:@"width"];
    [activeFrames setValue:@(height) forKey:@"height"];
    return source;
}

static void sendSample(OfflineStream *source, SCFrameStatus status) {
    CVPixelBufferRef pixels = NULL;
    assert(CVPixelBufferCreate(NULL, width, height, kCVPixelFormatType_32BGRA, NULL, &pixels) == 0);
    assert(CVPixelBufferLockBaseAddress(pixels, 0) == 0);
    memset(CVPixelBufferGetBaseAddress(pixels), 255, CVPixelBufferGetBytesPerRow(pixels) * height);
    assert(CVPixelBufferUnlockBaseAddress(pixels, 0) == 0);
    CMVideoFormatDescriptionRef format = NULL;
    assert(CMVideoFormatDescriptionCreateForImageBuffer(NULL, pixels, &format) == 0);
    CMSampleTimingInfo timing = { CMTimeMake(1, 30), kCMTimeZero, kCMTimeInvalid };
    CMSampleBufferRef sample = NULL;
    assert(CMSampleBufferCreateReadyWithImageBuffer(NULL, pixels, format, &timing, &sample) == 0);
    NSArray *info = (__bridge NSArray *)CMSampleBufferGetSampleAttachmentsArray(sample, true);
    NSMutableDictionary *metadata = info.firstObject;
    metadata[SCStreamFrameInfoStatus] = @(status);
    [activeFrames stream:(id)source didOutputSampleBuffer:sample ofType:SCStreamOutputTypeScreen];
    CFRelease(sample);
    CFRelease(format);
    CVPixelBufferRelease(pixels);
}

static void waitUntil(BOOL (^done)(void)) {
    NSDate *limit = [NSDate dateWithTimeIntervalSinceNow:3];
    while (!done() && limit.timeIntervalSinceNow > 0)
        CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.02, true);
    assert(done());
}

int main(void) {
    @autoreleasepool {
        OfflineStream *first = begin(1);
        assert(!SRRequestScrollFrame(2));
        sr_scroll_stop_frames(2);
        assert(!first.stops && SRRequestScrollFrame(1));
        sendSample(first, SCFrameStatusStarted);
        waitUntil(^BOOL { return frames == 1; });
        assert(SRRequestScrollFrame(1));
        sendSample(first, SCFrameStatusIdle);
        waitUntil(^BOOL { return idle == 1; });

        // Cancel an outstanding request. Neither its timer nor a late sample
        // from this stream may complete a request in the next session.
        assert(SRRequestScrollFrame(1));
        sr_scroll_stop_frames(1);
        assert(first.stops == 1 && !SRRequestScrollFrame(1));
        OfflineStream *second = begin(2);
        assert(SRRequestScrollFrame(2));
        sendSample(first, SCFrameStatusComplete);
        sendSample(second, SCFrameStatusStopped);
        assert(failures == 1 && second.stops == 1);
        sr_scroll_stop_frames(2);
        __block BOOL elapsed = NO;
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 300 * NSEC_PER_MSEC),
                       dispatch_get_main_queue(), ^{ elapsed = YES; });
        waitUntil(^BOOL { return elapsed; });
        assert(frames == 1 && idle == 1 && failures == 1 && !activeFrames);
        puts("PASS: scroll frame conversion, idle, cancellation, stale tokens and stream failure");
    }
    return 0;
}
