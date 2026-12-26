#import "PinController.h"
#import "PinView.h"
#import "../AnnotationFocus.h"
#import "../ImageBuffers.h"
#import <ImageIO/ImageIO.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

static NSRect SRCenteredRect(NSSize size, NSScreen *screen) {
    NSRect bounds = screen.visibleFrame;
    return NSMakeRect(round(NSMidX(bounds) - size.width / 2),
                      round(NSMidY(bounds) - size.height / 2), size.width, size.height);
}

// Clipboard and history images do not have a source display. Center at native
// pixel size and shrink only for a result larger than 80% of the visible frame.
static NSRect SRFittedFrame(CGImageRef image, NSRect available, CGFloat backing) {
    if (NSIsEmptyRect(available) || backing <= 0) return NSZeroRect;
    CGFloat w = CGImageGetWidth(image), h = CGImageGetHeight(image);
    CGFloat fit = MIN(NSWidth(available) / w, NSHeight(available) / h);
    CGFloat scale = MIN(1 / backing, 0.8 * fit);
    w = MAX(1, round(w * scale * backing)) / backing;
    h = MAX(1, round(h * scale * backing)) / backing;
    return NSMakeRect(round((NSMidX(available) - w / 2) * backing) / backing,
                      round((NSMidY(available) - h / 2) * backing) / backing, w, h);
}

CGImageRef SRCreatePinImage(CGDataProviderRef provider, uint32_t w, uint32_t h, bool bgra) {
    return SRImageWithProvider(provider, w, h, bgra);
}

static NSData *SRPNGData(CGImageRef image) {
    NSMutableData *png = [NSMutableData data];
    CGImageDestinationRef writer = CGImageDestinationCreateWithData(
        (__bridge CFMutableDataRef)png, (__bridge CFStringRef)UTTypePNG.identifier, 1, NULL);
    if (!writer) return nil;
    CGImageDestinationAddImage(writer, image, NULL);
    BOOL ok = CGImageDestinationFinalize(writer);
    CFRelease(writer);
    return ok ? png : nil;
}

@implementation SRPinController {
    NSMutableArray<NSWindow *> *_pins;
    __weak NSWindow *_closingSource;
    __weak NSWindow *_pendingFocus;
    pid_t _pendingFront;
    NSUInteger _focusGeneration;
    NSPanel *_toast;
    NSUInteger _copySerial;
    NSUInteger _pendingOperations;
}

- (instancetype)init {
    self = [super init];
    if (self) _pins = [NSMutableArray array];
    return self;
}

- (void)observeScreens {
    [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(screensChanged:)
        name:NSApplicationDidChangeScreenParametersNotification object:nil];
}

- (void)invalidate {
    [NSNotificationCenter.defaultCenter removeObserver:self];
    _onChange = nil;
    [_toast close];
    [self closeAll];
    // Ignore clipboard and export completions already queued during shutdown.
    _pins = nil;
}

- (BOOL)hasPendingOperations { return _pendingOperations != 0; }

- (void)beginOperation {
    ++_pendingOperations;
    [self pinsChanged];
}

- (void)finishOperation {
    NSAssert(_pendingOperations, @"Unbalanced pin operation");
    --_pendingOperations;
    [self pinsChanged];
}

- (void)chooseSaveDestination:(void (^)(NSURL *))finish {
    NSSavePanel *panel = [NSSavePanel savePanel];
    panel.allowedContentTypes = @[UTTypePNG];
    NSDateFormatter *date = [NSDateFormatter new];
    date.dateFormat = @"yyyy-MM-dd HH.mm.ss";
    panel.nameFieldStringValue = [NSString stringWithFormat:@"贴图 %@.png", [date stringFromDate:NSDate.date]];
    panel.level = NSFloatingWindowLevel + 1;
    [NSApp activate];
    [panel beginWithCompletionHandler:^(NSModalResponse result) {
        finish(result == NSModalResponseOK ? panel.URL : nil);
    }];
}

- (void)saveImage:(CGImageRef)image {
    if (!_pins || !image) return;
    // This standalone panel can outlive every pin. Keep only the original
    // pixels, and start the export before ending the panel's main-thread task.
    CGImageRetain(image);
    [self beginOperation];
    [self chooseSaveDestination:^(NSURL *destination) {
        if (destination && self->_pins) [self exportImage:image toURL:destination];
        CGImageRelease(image);
        [self finishOperation];
    }];
}

- (void)finishCopy:(NSData *)png request:(NSUInteger)request change:(NSInteger)change {
    // Do not overwrite a newer copy, including copies made in other apps.
    if (request != _copySerial) return;
    NSPasteboard *board = NSPasteboard.generalPasteboard;
    if (board.changeCount != change) {
        [self notify:@"剪贴板已有新内容，请重新复制贴图"];
        return;
    }
    if (png) [board clearContents];
    BOOL copied = png && [board setData:png forType:NSPasteboardTypePNG];
    [self notify:copied ? @"贴图已复制" : @"复制失败，请重试或另存图片"];
}

// Export the original pixels. The panel, hover buttons, scale and alpha never
// participate in rendering the output. Retain the image until encoding finishes.
- (void)exportImage:(CGImageRef)image toURL:(NSURL *)destination {
    NSUInteger request = destination ? 0 : ++_copySerial;
    NSInteger change = destination ? 0 : NSPasteboard.generalPasteboard.changeCount;
    CGImageRetain(image);
    [self beginOperation];
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        NSData *png = SRPNGData(image);
        CGImageRelease(image);
        BOOL ok = png && (!destination || [png writeToURL:destination options:NSDataWritingAtomic error:nil]);
        dispatch_async(dispatch_get_main_queue(), ^{
            if (self->_pins && destination) {
                [self notify:ok ? @"已保存贴图" : @"保存失败，请换个文件夹重试"];
            } else if (self->_pins) {
                [self finishCopy:png request:request change:change];
            }
            [self finishOperation];
        });
    });
}

// Read only image representations in response to the explicit paste-and-pin action.
- (void)pinClipboard {
    NSPasteboard *board = NSPasteboard.generalPasteboard;
    NSString *type = [board availableTypeFromArray:@[NSPasteboardTypePNG, NSPasteboardTypeTIFF,
                                                      UTTypeJPEG.identifier, UTTypeHEIC.identifier]];
    NSData *data = type ? [board dataForType:type] : nil;
    if (!data.length) {
        [self notify:@"剪贴板没有图片，请先复制一张图片"];
        return;
    }
    [self decodeClipboardImage:data];
}

// Nonactivating panels can be key even when a different app is frontmost.
// Compare identities across the handoff instead of requiring SnapRust to be active.
- (pid_t)frontmostPID {
    return NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
}

- (void)decodeClipboardImage:(NSData *)data {
    [self cancelPendingFocus];
    NSUInteger generation = _focusGeneration;
    pid_t front = self.frontmostPID;
    [self beginOperation];
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        CGImageSourceRef source = CGImageSourceCreateWithData((__bridge CFDataRef)data, NULL);
        NSDictionary *options = @{(__bridge NSString *)kCGImageSourceShouldCacheImmediately: @YES};
        CGImageRef image = source ? CGImageSourceCreateImageAtIndex(source, 0,
                                          (__bridge CFDictionaryRef)options) : NULL;
        if (source) CFRelease(source);
        dispatch_async(dispatch_get_main_queue(), ^{
            // Still display a delayed image, but leave a newer focus choice alone.
            BOOL focus = generation == self->_focusGeneration && front == self.frontmostPID;
            if (self->_pins && (!image || ![self showImage:image frame:NSZeroRect closing:nil focus:focus])) {
                [self notify:@"图片无法贴到桌面，请检查显示器或更换图片重试"];
            }
            if (image) CGImageRelease(image);
            [self finishOperation];
        });
    });
}

- (void)stopObservingSource {
    if (_closingSource) {
        [NSNotificationCenter.defaultCenter removeObserver:self
            name:NSWindowWillCloseNotification object:_closingSource];
    }
    _closingSource = nil;
}

- (void)cancelPendingFocus {
    ++_focusGeneration;
    [self stopObservingSource];
    _pendingFocus = nil;
}

- (void)focusPin:(NSWindow *)panel {
    [self cancelPendingFocus];
    if (!panel.visible || ![_pins containsObject:panel] || !panel.canBecomeKeyWindow) return;
    [panel makeFirstResponder:panel.contentView];
    [panel makeKeyAndOrderFront:nil];
}

- (void)deferPinFocus {
    __weak NSWindow *candidate = _pendingFocus;
    dispatch_async(dispatch_get_main_queue(), ^{
        NSWindow *pin = candidate;
        if (!pin || pin != self->_pendingFocus) return;
        if (self->_pendingFront != self.frontmostPID) {
            [self cancelPendingFocus];
            return;
        }
        [self focusPin:pin];
    });
}

- (void)sourceWillClose:(NSNotification *)note {
    if (note.object != _closingSource) return;
    [self stopObservingSource];
    [self deferPinFocus];
}

- (void)trackPin:(NSWindow *)panel closing:(NSWindow *)source {
    [self trackPin:panel closing:source focus:YES];
}

- (void)trackPin:(NSWindow *)panel closing:(NSWindow *)source focus:(BOOL)focus {
    [_pins addObject:panel];
    [self pinsChanged];
    if (!focus) return;
    [self cancelPendingFocus];
    _pendingFocus = panel;
    _pendingFront = self.frontmostPID;
    // GPUI removes its window only after sr_pin returns and schedules native
    // close on the foreground executor. A single dispatch before close races
    // AppKit's key-window restoration. Wait for this particular editor/history.
    if (source.visible) {
        [SRAnnotationFocus transferFromEditor:source toPin:panel];
        _closingSource = source;
        [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(sourceWillClose:)
            name:NSWindowWillCloseNotification object:source];
    } else {
        // Clipboard pins have no closing GPUI source.
        [self deferPinFocus];
    }
}

- (BOOL)showImage:(CGImageRef)image frame:(NSRect)frame closing:(NSWindow *)source {
    return [self showImage:image frame:frame closing:source focus:YES];
}

- (BOOL)showImage:(CGImageRef)image frame:(NSRect)frame closing:(NSWindow *)source focus:(BOOL)focus {
    if (!image || !_pins) return NO;
    if (NSIsEmptyRect(frame)) {
        // A fitted long image belongs on its editor's display even if the
        // pointer moved away before the user pressed the Pin shortcut.
        NSScreen *screen = source.screen ?: SRCurrentScreen();
        frame = SRFittedFrame(image, screen.visibleFrame, screen.backingScaleFactor);
        if (NSIsEmptyRect(frame)) return NO;
    }
    NSPanel *panel = [[SRReferencePanel alloc] initWithFrame:NSIntegralRect(frame)];
    SRPinView *view = [[SRPinView alloc] initWithImage:image frame:frame controller:self];
    if (!panel || !view) return NO;
    panel.hasShadow = YES;
    panel.acceptsMouseMovedEvents = YES;
    panel.becomesKeyOnlyIfNeeded = YES;
    panel.contentView = view;
    [panel orderFrontRegardless];
    if (!panel.visible) {
        [panel close];
        return NO;
    }
    [self trackPin:panel closing:source focus:focus];
    return YES;
}

- (void)screensChanged:(NSNotification *)note {
    // Rescue references left off-screen after a monitor disconnects.
    for (NSWindow *panel in _pins) {
        if (!panel.screen) [panel setFrameOrigin:SRCenteredRect(panel.frame.size, SRCurrentScreen()).origin];
    }
}

- (void)closePanel:(NSWindow *)panel {
    if (!panel || ![_pins containsObject:panel]) return;
    if (panel == _pendingFocus) [self cancelPendingFocus];
    [panel close];
    [_pins removeObject:panel];
    [self pinsChanged];
}

- (void)closeAll {
    [self cancelPendingFocus];
    for (NSWindow *panel in _pins) [panel close];
    [_pins removeAllObjects];
    [self pinsChanged];
}

- (BOOL)hasHiddenPins {
    for (NSWindow *panel in _pins) if (!panel.visible) return YES;
    return NO;
}

- (void)pinsChanged {
    if (_onChange) _onChange(_pins.count, self.hasHiddenPins, _pins.count || self.hasPendingOperations);
}

- (void)toggleVisibility {
    if (!_pins.count) {
        [self notify:@"暂无贴图，截图后按 P 即可贴到桌面"];
        return;
    }
    [self cancelPendingFocus];
    BOOL show = self.hasHiddenPins;
    for (NSWindow *panel in _pins) {
        if (show) [panel orderFrontRegardless];
        else [panel orderOut:nil];
    }
    [self pinsChanged];
}

- (void)dismissToast {
    [_toast orderOut:nil];
}

- (void)notify:(NSString *)message {
    [_toast close];
    NSTextField *label = [NSTextField labelWithString:message];
    label.font = [NSFont systemFontOfSize:13 weight:NSFontWeightMedium];
    label.textColor = NSColor.whiteColor;
    [label sizeToFit];
    [label setFrameOrigin:NSMakePoint(16, 10)];
    NSSize size = NSMakeSize(NSWidth(label.frame) + 32, NSHeight(label.frame) + 20);
    NSScreen *screen = SRCurrentScreen();
    NSRect frame = SRCenteredRect(size, screen);
    frame.origin.y = NSMinY(screen.visibleFrame) + 60;
    NSPanel *toast = [[SRReferencePanel alloc] initWithFrame:frame];
    toast.ignoresMouseEvents = YES;
    toast.contentView = SRPinHUD((NSRect){NSZeroPoint, size});
    [toast.contentView addSubview:label];
    _toast = toast;
    [toast orderFrontRegardless];
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
        if (toast == self->_toast) {
            [toast close];
            self->_toast = nil;
        }
    });
}
@end
