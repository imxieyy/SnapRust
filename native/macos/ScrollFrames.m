#import "ScrollFrames.h"
#import "SnapRust.h"
#import <VideoToolbox/VideoToolbox.h>

CGImageRef SRCreateCaptureImage(CVPixelBufferRef buffer) {
    if (!buffer) return NULL;
    CGImageRef image = NULL;
    if (VTCreateCGImageFromCVPixelBuffer(buffer, NULL, &image) != noErr) return NULL;
    return image;
}

// The main queue owns the stream and the outstanding request. Keep at most
// one newer sample while Rust processes the preceding image. Never enqueue
// unsolicited frames: Finish and Cancel share the same bounded mailbox.
@interface SRScrollFrames : NSObject <SCStreamOutput, SCStreamDelegate>
@property (nonatomic, readonly) uint64_t token;
- (instancetype)initWithToken:(uint64_t)token display:(uint32_t)display bounds:(CGRect)bounds;
- (void)start:(SCContentFilter *)filter config:(SCStreamConfiguration *)config;
- (void)request;
- (void)stop;
@end

static SRScrollFrames *activeFrames;

@implementation SRScrollFrames {
    SCStream *_stream;
    uint32_t _display;
    CGRect _bounds;
    size_t _width, _height;
    id _latest;
    BOOL _waiting, _received;
    NSUInteger _requestID;
}

- (instancetype)initWithToken:(uint64_t)token display:(uint32_t)display bounds:(CGRect)bounds {
    self = [super init];
    if (self) {
        _token = token;
        _display = display;
        _bounds = bounds;
    }
    return self;
}

- (void)stop {
    _waiting = NO;
    _latest = nil;
    SCStream *stream = _stream;
    _stream = nil;
    [stream stopCaptureWithCompletionHandler:nil];
}

- (void)failed {
    BOOL pending = _waiting;
    [self stop];
    if (pending) sr_scroll_frame(_token, NULL, 0, 0);
}

- (void)start:(SCContentFilter *)filter config:(SCStreamConfiguration *)config {
    _width = config.width;
    _height = config.height;
    config.queueDepth = 3;
    config.minimumFrameInterval = CMTimeMake(1, 30);
    config.pixelFormat = kCVPixelFormatType_32BGRA;
    config.capturesAudio = NO;
    _stream = [[SCStream alloc] initWithFilter:filter configuration:config delegate:self];
    if (![_stream addStreamOutput:self type:SCStreamOutputTypeScreen
               sampleHandlerQueue:dispatch_get_main_queue() error:nil]) {
        _stream = nil;
        sr_scroll_frame(_token, NULL, 0, 0);
        return;
    }
    [self request];
    SCStream *stream = _stream;
    [stream startCaptureWithCompletionHandler:^(NSError *error) {
        dispatch_async(dispatch_get_main_queue(), ^{
            if (self->_stream != stream) {
                if (!error) [stream stopCaptureWithCompletionHandler:nil];
            } else if (error) {
                [self failed];
            }
        });
    }];
}

- (void)request {
    if (!_stream) {
        sr_scroll_frame(_token, NULL, 0, 0);
        return;
    }
    _waiting = YES;
    NSUInteger request = ++_requestID;
    if (_latest) {
        [self deliver];
        return;
    }
    // A static document produces no new pixels. Wake only to check the
    // session timeout and allow Finish to take its final still.
    int64_t timeout = (_received ? 200 : 1500) * NSEC_PER_MSEC;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, timeout), dispatch_get_main_queue(), ^{
        if (!self->_waiting || self->_requestID != request) return;
        if (!self->_received) {
            [self failed];
            return;
        }
        self->_waiting = NO;
        sr_scroll_idle(self->_token);
    });
}

- (void)deliver {
    // Retain the pixel buffer only through this worker's synchronous Rust
    // callback. It uses the same color conversion as a single screenshot.
    uint64_t token = _token;
    id buffer = _latest;
    _latest = nil;
    _waiting = NO;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        CGImageRef image = SRCreateCaptureImage((__bridge CVPixelBufferRef)buffer);
        if (image) {
            sr_scroll_frame(token, image, (uint32_t)CGImageGetWidth(image), (uint32_t)CGImageGetHeight(image));
            CGImageRelease(image);
        } else {
            sr_scroll_frame(token, NULL, 0, 0);
        }
    });
}

- (void)stream:(SCStream *)stream didOutputSampleBuffer:(CMSampleBufferRef)sample
        ofType:(SCStreamOutputType)type {
    if (_stream != stream || type != SCStreamOutputTypeScreen) return;
    if (!SRScrollCanCapture(_token, _display, _bounds)) {
        [self failed];
        return;
    }
    NSArray *info = (__bridge NSArray *)CMSampleBufferGetSampleAttachmentsArray(sample, false);
    NSNumber *status = info.firstObject[SCStreamFrameInfoStatus];
    if (!status || status.integerValue == SCFrameStatusIdle) return;
    if (status.integerValue == SCFrameStatusStopped) {
        [self failed];
        return;
    }
    if (status.integerValue != SCFrameStatusComplete && status.integerValue != SCFrameStatusStarted) return;
    if (!CMSampleBufferIsValid(sample) || !CMSampleBufferDataIsReady(sample)) return;
    CVPixelBufferRef buffer = CMSampleBufferGetImageBuffer(sample);
    if (!buffer && status.integerValue == SCFrameStatusStarted) return;
    if (!buffer || CVPixelBufferGetWidth(buffer) != _width || CVPixelBufferGetHeight(buffer) != _height) {
        [self failed];
        return;
    }
    _received = YES;
    _latest = (__bridge id)buffer;
    if (_waiting) [self deliver];
}

- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
    dispatch_async(dispatch_get_main_queue(), ^{
        if (self->_stream == stream) [self failed];
    });
}
@end

void SRStartScrollFrames(uint64_t token, uint32_t display, CGRect bounds,
                         SCContentFilter *filter, SCStreamConfiguration *config) {
    NSCAssert(NSThread.isMainThread, @"Scroll frames require the main thread");
    if (activeFrames || !SRScrollCanCapture(token, display, bounds)) {
        sr_scroll_frame(token, NULL, 0, 0);
        return;
    }
    activeFrames = [[SRScrollFrames alloc] initWithToken:token display:display bounds:bounds];
    [activeFrames start:filter config:config];
}

bool SRRequestScrollFrame(uint64_t token) {
    NSCAssert(NSThread.isMainThread, @"Scroll frames require the main thread");
    if (!activeFrames || token != activeFrames.token) return false;
    [activeFrames request];
    return true;
}

void sr_scroll_stop_frames(uint64_t token) {
    NSCAssert(NSThread.isMainThread, @"Scroll frames require the main thread");
    if (token != activeFrames.token) return;
    [activeFrames stop];
    activeFrames = nil;
}
