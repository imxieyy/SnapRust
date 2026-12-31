#import "PinController.h"
#import "PinView.h"
#import "../AnnotationFocus.h"
#import "../ImageBuffers.h"
#import <ImageIO/ImageIO.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <sys/stat.h>
#include <unistd.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

static NSRect SRCenteredRect(NSSize size, NSScreen *screen) {
    NSRect bounds = screen.visibleFrame;
    return NSMakeRect(round(NSMidX(bounds) - size.width / 2),
                      round(NSMidY(bounds) - size.height / 2), size.width, size.height);
}

// Fit a long capture on the editor's display, keeping its original pixels
// available for copying and saving.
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

CGImageRef SRCreatePinImage(CGDataProviderRef provider, uint32_t w, uint32_t h, size_t stride, bool bgra) {
    return SRImageWithStride(provider, w, h, stride, bgra);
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

// Snapshot the panel's choice on the main thread, before queuing encoding.
// Never follow a link or treat a failed lookup as permission to replace a file.
typedef struct {
    BOOL exists;
    struct stat info;
} SRSaveTarget;

static BOOL SRReadTarget(NSURL *url, SRSaveTarget *target) {
    const char *path = url.fileSystemRepresentation;
    if (!url.isFileURL || !path) return NO;
    target->exists = lstat(path, &target->info) == 0;
    return target->exists ? S_ISREG(target->info.st_mode) && access(path, W_OK) == 0 : errno == ENOENT;
}

// Write fully before publishing. A newly created destination always wins.
// A confirmed replacement must still be the same, unchanged regular file.
static BOOL SRSavePin(NSData *png, NSURL *url, SRSaveTarget original) {
    NSString *name = [@".snaprust-" stringByAppendingString:NSUUID.UUID.UUIDString];
    NSURL *stage = [url.URLByDeletingLastPathComponent URLByAppendingPathComponent:name];
    const char *from = stage.fileSystemRepresentation, *to = url.fileSystemRepresentation;
    if (!from || !to) return NO;
    // Restrict temporary and final screenshot bytes to the current user.
    int fd = open(from, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0600);
    if (fd < 0) return NO;
    NSFileHandle *file = [[NSFileHandle alloc] initWithFileDescriptor:fd closeOnDealloc:YES];
    BOOL ready = [file writeData:png error:nil] && [file synchronizeAndReturnError:nil];
    if (![file closeAndReturnError:nil] || !ready) {
        unlink(from);
        return NO;
    }
    BOOL saved = NO;
    if (!original.exists) {
        saved = renamex_np(from, to, RENAME_EXCL) == 0;
    } else {
        SRSaveTarget current = {0};
        const struct stat *a = &original.info, *b = &current.info;
        if (SRReadTarget(url, &current) && current.exists &&
            a->st_dev == b->st_dev && a->st_ino == b->st_ino &&
            a->st_ctimespec.tv_sec == b->st_ctimespec.tv_sec &&
            a->st_ctimespec.tv_nsec == b->st_ctimespec.tv_nsec) {
            saved = rename(from, to) == 0;
        }
    }
    if (!saved) unlink(from);
    return saved;
}

@implementation SRPinController {
    NSMutableArray<NSWindow *> *_pins;
    __weak NSWindow *_closingSource;
    __weak NSWindow *_pendingFocus;
    pid_t _pendingFront;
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
    // Ignore export completions already queued during shutdown.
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
    SRSaveTarget original = {0};
    if (destination && !SRReadTarget(destination, &original)) {
        [self notify:@"无法写入，请换个文件名或文件夹重试"];
        return;
    }
    NSUInteger request = destination ? 0 : ++_copySerial;
    NSInteger change = destination ? 0 : NSPasteboard.generalPasteboard.changeCount;
    CGImageRetain(image);
    [self beginOperation];
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        NSData *png = SRPNGData(image);
        CGImageRelease(image);
        BOOL ok = png && (!destination || SRSavePin(png, destination, original));
        dispatch_async(dispatch_get_main_queue(), ^{
            if (self->_pins && destination) {
                [self notify:ok ? @"已保存贴图" : @"文件已变化或无法写入，请换个文件名或文件夹重试"];
            } else if (self->_pins) {
                [self finishCopy:png request:request change:change];
            }
            [self finishOperation];
        });
    });
}

// Nonactivating panels can be key even when a different app is frontmost.
// Compare identities across the handoff instead of requiring SnapRust to be active.
- (pid_t)frontmostPID {
    return NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
}

- (void)stopObservingSource {
    if (_closingSource) {
        [NSNotificationCenter.defaultCenter removeObserver:self
            name:NSWindowWillCloseNotification object:_closingSource];
    }
    _closingSource = nil;
}

- (void)cancelPendingFocus {
    [self stopObservingSource];
    _pendingFocus = nil;
}

- (void)focusPin:(NSWindow *)panel {
    [self cancelPendingFocus];
    if (!panel.visible || ![_pins containsObject:panel] || !panel.canBecomeKeyWindow) return;
    [panel makeFirstResponder:panel.contentView];
    [panel makeKeyAndOrderFront:nil];
    // Preserve the visible stacking order across hide/show cycles.
    [_pins removeObjectIdenticalTo:panel];
    [_pins addObject:panel];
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
    [_pins addObject:panel];
    [self pinsChanged];
    [self cancelPendingFocus];
    _pendingFocus = panel;
    _pendingFront = self.frontmostPID;
    // GPUI removes its window only after sr_pin returns and schedules native
    // close on the foreground executor. A single dispatch before close races
    // AppKit's key-window restoration. Wait for this particular editor.
    if (source.visible) {
        [SRAnnotationFocus transferFromEditor:source toPin:panel];
        _closingSource = source;
        [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(sourceWillClose:)
            name:NSWindowWillCloseNotification object:source];
    } else {
        // A hidden or already closed editor has no focus to hand off.
        [self deferPinFocus];
    }
}

- (BOOL)showImage:(CGImageRef)image frame:(NSRect)frame closing:(NSWindow *)source {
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
    [self trackPin:panel closing:source];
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

// A new pin can be visible while earlier references are hidden. Never
// reveal those references when the user is trying to hide the visible one.
- (BOOL)allPinsHidden {
    for (NSWindow *panel in _pins) if (panel.visible) return NO;
    return _pins.count != 0;
}

- (void)pinsChanged {
    if (_onChange) _onChange(_pins.count, self.allPinsHidden, _pins.count || self.hasPendingOperations);
}

- (void)toggleVisibility {
    if (!_pins.count) {
        [self notify:@"暂无贴图，截图后按 P 即可贴到桌面"];
        return;
    }
    [self cancelPendingFocus];
    BOOL show = self.allPinsHidden;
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
