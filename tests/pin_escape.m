// Run tests/pin_escape.sh. Never register a hotkey, install the status item,
// read the clipboard, capture a screen, order a real window or post key events.
#import "../native/macos/SnapRust.h"
#import "../native/macos/AnnotationFocus.h"
#import "../native/macos/desktop/PinController.h"
#import "../native/macos/desktop/PinView.h"
#import <Carbon/Carbon.h>
#include <assert.h>
#include <stdlib.h>
#include <string.h>

void sr_command(int command) { (void)command; abort(); }

// Keep AppKit responder behavior but model focus and visibility locally.
// All panels remain offscreen, including when focus is requested.
@interface TestPanel : SRReferencePanel
@property BOOL shown;
@property NSUInteger closed;
@property (weak) NSWindow *testSheet;
@end

static __weak TestPanel *testKey;
// The test never observes or changes the user's active application.
@interface TestController : SRPinController
@property pid_t simulatedFront;
@end
@implementation TestController
- (pid_t)frontmostPID { return self.simulatedFront; }
@end

static TestController *pins;

@implementation TestPanel
- (NSWindow *)attachedSheet { return self.testSheet; }
- (BOOL)isVisible { return self.shown; }
- (BOOL)isKeyWindow { return testKey == self; }
- (void)makeKeyAndOrderFront:(id)sender {
    assert(self.shown && self.canBecomeKeyWindow);
    testKey = self;
}
- (void)orderFrontRegardless { self.shown = YES; }
- (void)orderOut:(id)sender {
    if (testKey == self) testKey = nil;
    self.shown = NO;
}
- (void)close {
    self.closed++;
    [self orderOut:nil];
}
@end

static TestPanel *panel(void) {
    TestPanel *window = [[TestPanel alloc] initWithFrame:NSMakeRect(-40000, -40000, 16, 16)];
    assert((window.styleMask & NSWindowStyleMaskNonactivatingPanel) && !window.hidesOnDeactivate);
    assert(window.level == NSFloatingWindowLevel);
    window.shown = YES;
    return window;
}

// Mirror Rust's owned pixels. A provider can outlive both the original call
// and the panel that displayed it, including when an export is in progress.
static void releasePixels(void *info, const void *data, size_t size) {
    (void)size;
    if (info) ++*(unsigned *)info;
    free((void *)data);
}

static CGDataProviderRef makeProvider(const uint8_t *bytes, size_t size,
                                      unsigned *releases) CF_RETURNS_RETAINED {
    uint8_t *pixels = calloc(1, size);
    assert(pixels);
    if (bytes) memcpy(pixels, bytes, size);
    CGDataProviderRef provider = CGDataProviderCreateWithData(releases, pixels, size, releasePixels);
    assert(provider);
    return provider;
}

static TestPanel *newPin(TestPanel *source) {
    CGDataProviderRef provider = makeProvider(NULL, 16 * 16 * 4, NULL);
    CGImageRef image = SRCreatePinImage(provider, 16, 16, false);
    CGDataProviderRelease(provider);
    assert(image);
    TestPanel *pin = panel();
    pin.contentView = [[SRPinView alloc] initWithImage:image frame:pin.frame controller:pins];
    CGImageRelease(image);
    [pins trackPin:pin closing:source];
    return pin;
}

static void drain(void) {
    __block BOOL done = NO;
    dispatch_async(dispatch_get_main_queue(), ^{ done = YES; });
    for (int i = 0; i < 20 && !done; ++i) CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, true);
    assert(done);
}

static void escape(TestPanel *pin, NSEventModifierFlags flags, BOOL repeat) {
    NSEvent *key = [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint
        modifierFlags:flags timestamp:1 windowNumber:pin.windowNumber context:nil
        characters:@"\x1b" charactersIgnoringModifiers:@"\x1b" isARepeat:repeat keyCode:kVK_Escape];
    // Dispatch ordinary Esc only within this test window, never via NSApp.
    // Deliver rejected input directly to also check the view's defensive guards.
    if (pin.keyWindow && !flags && !repeat) [pin sendEvent:key];
    else [pin.contentView keyDown:key];
}

static void click(TestPanel *pin) {
    NSEvent *event = [NSEvent mouseEventWithType:NSEventTypeLeftMouseDown location:NSMakePoint(7, 9)
        modifierFlags:0 timestamp:1 windowNumber:pin.windowNumber context:nil
        eventNumber:0 clickCount:1 pressure:1];
    [pin.contentView mouseDown:event];
}

static void finishSource(TestPanel *source) {
    [NSNotificationCenter.defaultCenter postNotificationName:NSWindowWillCloseNotification object:source];
    [source close];
}

// Observe which window would return focus without activating another app.
@interface SRAnnotationFocus (Tests)
- (void)observeWindow:(NSWindow *)window;
@end
@interface FocusProbe : SRAnnotationFocus
@property (weak) NSWindow *closedWindow;
@end
@implementation FocusProbe
- (void)windowClosing:(NSNotification *)note { self.closedWindow = note.object; }
@end

static void testAnnotatedPin(void) {
    TestPanel *editor = panel();
    editor.level = NSPopUpMenuWindowLevel;
    FocusProbe *focus = [FocusProbe new];
    [focus observeWindow:editor];
    TestPanel *pin = newPin(editor);
    finishSource(editor);
    drain();
    assert(!focus.closedWindow && pin.keyWindow);
    [NSNotificationCenter.defaultCenter postNotificationName:NSWindowWillCloseNotification object:pin];
    assert(focus.closedWindow == pin);
    [pins closePanel:pin];
}

static void testSourceHandoff(NSWindowLevel level) {
    TestPanel *source = panel();
    source.level = level;
    TestPanel *pin = newPin(source);
    drain();
    assert(!pin.keyWindow);
    finishSource(panel()); // A different window closing cannot grant this pin focus.
    drain();
    assert(!pin.keyWindow);
    finishSource(source);
    assert(!pin.keyWindow);
    drain();
    assert(pin.keyWindow && pin.firstResponder == pin.contentView);
    assert(pin.contentView.needsPanelToBecomeKey && !pin.canBecomeMainWindow);
    escape(pin, 0, NO);
    assert(pin.closed == 1);
}

static void testStaleFocus(void) {
    // A nonactivating panel can be key while another app owns the menu bar.
    // Switching to a different app during either handoff must preserve its Esc.
    pins.simulatedFront = 100;
    TestPanel *editor = panel();
    TestPanel *pin = newPin(editor);
    pins.simulatedFront = 101;
    finishSource(editor);
    drain();
    assert(pin.visible && !pin.keyWindow);
    click(pin);
    assert(pin.keyWindow);
    TestPanel *pending = newPin(nil);
    pins.simulatedFront = 102;
    drain();
    assert(pending.visible && !pending.keyWindow);
    click(pending);
    escape(pending, 0, NO);
    assert(pending.closed == 1 && !pin.closed);
    [pins closeAll];
}

static void testMultiplePins(void) {
    TestPanel *first = newPin(nil);
    TestPanel *second = newPin(nil);
    drain();
    assert(!first.keyWindow && second.keyWindow);
    escape(first, 0, NO);
    escape(second, NSEventModifierFlagCommand, NO);
    escape(second, NSEventModifierFlagControl, NO);
    escape(second, NSEventModifierFlagOption, NO);
    escape(second, NSEventModifierFlagShift, NO);
    escape(second, 0, YES);
    assert(!first.closed && !second.closed);
    click(first);
    assert(first.keyWindow && !second.keyWindow);
    escape(first, 0, NO);
    assert(first.closed == 1 && !second.closed);
    click(second);
    escape(second, 0, YES); // Holding Escape must not cascade to another pin.
    assert(!second.closed);
    escape(second, 0, NO);
    assert(second.closed == 1);
}

static NSEvent *hover(NSEventType type) {
    return [NSEvent enterExitEventWithType:type location:NSZeroPoint modifierFlags:0 timestamp:0
                              windowNumber:0 context:nil eventNumber:0 trackingNumber:1 userData:NULL];
}

static void testHoverTools(void) {
    TestPanel *pin = newPin(nil);
    SRPinView *view = (SRPinView *)pin.contentView;
    assert(!view.subviews.count);
    [view mouseEntered:hover(NSEventTypeMouseEntered)];
    [view layoutSubtreeIfNeeded];
    assert(!view.subviews.count); // Not enough room for buttons on a tiny strip.
    [view setFrameSize:NSMakeSize(200, 110)];
    [view layoutSubtreeIfNeeded];
    NSView *tools = view.subviews.firstObject;
    assert(tools && !tools.hidden && tools.subviews.count == 3);
    [view mouseExited:hover(NSEventTypeMouseExited)];
    assert(tools.hidden);
    [view mouseEntered:hover(NSEventTypeMouseEntered)];
    [view layoutSubtreeIfNeeded];
    assert(!tools.hidden && view.subviews.count == 1 && view.subviews.firstObject == tools);
    [pins closeAll];
    drain();
}

static void testPinMenuState(void) {
    __block NSUInteger count = 0;
    __block BOOL hidden = NO;
    __block BOOL busy = NO;
    pins.onChange = ^(NSUInteger total, BOOL anyHidden, BOOL inUse) {
        count = total;
        hidden = anyHidden;
        busy = inUse;
    };
    TestPanel *first = newPin(nil);
    TestPanel *second = newPin(nil);
    assert(count == 2 && !hidden && busy && !pins.hasPendingOperations);
    [pins toggleVisibility];
    assert(count == 2 && hidden && busy && !pins.hasPendingOperations);
    [pins toggleVisibility];
    assert(count == 2 && !hidden);
    [pins closePanel:first];
    assert(count == 1 && second.visible && busy);
    [pins closeAll];
    assert(count == 0 && !hidden && !busy);
    pins.onChange = nil;
    drain();
}

// Exercise the real background encode and decode queues with synthetic bytes.
// No system pasteboard, toast or visible panel is involved.
@interface SRPinController (Tests)
- (void)decodeClipboardImage:(NSData *)data;
@end

@interface SRPinView (Tests)
- (void)copyPin:(id)sender;
- (void)savePin:(id)sender;
@end

@interface SessionProbe : TestController
@property NSUInteger completions;
@property BOOL requestedFocus;
@property(nonatomic, copy) void (^saveResponse)(NSURL *);
@end

@implementation SessionProbe
// Keep the real controller and view lifecycle, but never show NSSavePanel.
- (void)chooseSaveDestination:(void (^)(NSURL *))finish {
    assert(NSThread.isMainThread && self.hasPendingOperations && !self.saveResponse);
    self.saveResponse = finish;
}
- (void)respondToSave:(NSURL *)file {
    void (^finish)(NSURL *) = self.saveResponse;
    self.saveResponse = nil;
    finish(file);
}
- (void)notify:(NSString *)message {
    assert(NSThread.isMainThread && message.length);
    ++_completions;
}
- (BOOL)showImage:(CGImageRef)image frame:(NSRect)frame closing:(NSWindow *)source focus:(BOOL)focus {
    self.requestedFocus = focus;
    assert(NSThread.isMainThread && image && CGImageGetWidth(image) == 2 && CGImageGetHeight(image) == 2);
    ++_completions;
    return YES;
}
@end

static void beginPinSave(SessionProbe *probe) {
    @autoreleasepool {
        CGDataProviderRef provider = makeProvider(NULL, 2 * 2 * 4, NULL);
        CGImageRef image = SRCreatePinImage(provider, 2, 2, false);
        CGDataProviderRelease(provider);
        TestPanel *pin = panel();
        SRPinView *view = [[SRPinView alloc] initWithImage:image frame:pin.frame controller:probe];
        CGImageRelease(image);
        pin.contentView = view;
        [probe trackPin:pin closing:nil];
        [view savePin:nil];
        [probe closeAll];
        pin.contentView = nil;
    }
    assert(probe.saveResponse && probe.hasPendingOperations);
}

static void testPendingSavePanel(void) {
    SessionProbe *probe = [SessionProbe new];
    __weak SessionProbe *owner = probe;
    __block NSUInteger idle = 0;
    probe.onChange = ^(NSUInteger count, BOOL hidden, BOOL busy) {
        assert(NSThread.isMainThread && !hidden);
        assert(busy == (count != 0 || owner.hasPendingOperations));
        if (!busy) ++idle;
    };
    beginPinSave(probe);
    assert(!idle);
    [probe respondToSave:nil];
    assert(idle == 1 && !probe.hasPendingOperations && !probe.completions);

    beginPinSave(probe);
    NSURL *file = [[NSURL fileURLWithPath:NSTemporaryDirectory() isDirectory:YES]
        URLByAppendingPathComponent:NSUUID.UUID.UUIDString];
    [probe respondToSave:file];
    // No idle notification between the panel and the background file write.
    assert(idle == 1 && probe.hasPendingOperations);
    for (int i = 0; i < 100 && probe.hasPendingOperations; ++i)
        CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, false);
    NSData *encoded = [NSData dataWithContentsOfURL:file];
    assert([NSFileManager.defaultManager removeItemAtURL:file error:nil]);
    assert(encoded.length && idle == 2 && !probe.hasPendingOperations && probe.completions == 1);
    [probe invalidate];
}

static void testPendingPinOperations(void) {
    SessionProbe *probe = [SessionProbe new];
    __weak SessionProbe *owner = probe;
    __block BOOL busy = NO;
    probe.onChange = ^(NSUInteger count, BOOL hidden, BOOL inUse) {
        assert(NSThread.isMainThread && !hidden);
        if (!inUse) assert(count == 0 && owner.completions >= 2);
        busy = inUse;
    };
    [probe trackPin:panel() closing:nil];
    CGDataProviderRef provider = makeProvider(NULL, 2 * 2 * 4, NULL);
    CGImageRef image = SRCreatePinImage(provider, 2, 2, false);
    CGDataProviderRelease(provider);
    NSURL *file = [NSURL fileURLWithPath:NSTemporaryDirectory() isDirectory:YES];
    file = [file URLByAppendingPathComponent:NSUUID.UUID.UUIDString];
    [probe exportImage:image toURL:file];
    CGImageRelease(image);
    [probe decodeClipboardImage:[@"invalid" dataUsingEncoding:NSUTF8StringEncoding]];
    [probe closeAll];
    assert(busy && probe.hasPendingOperations && !probe.completions);
    for (int i = 0; i < 100 && busy; ++i) CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, false);
    NSData *encoded = [NSData dataWithContentsOfURL:file];
    assert([NSFileManager.defaultManager removeItemAtURL:file error:nil]);
    assert(encoded.length && !busy && probe.completions == 2);
    [probe decodeClipboardImage:encoded];
    assert(busy && probe.hasPendingOperations);
    for (int i = 0; i < 100 && busy; ++i) CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, false);
    assert(!busy && !probe.hasPendingOperations && probe.completions == 3 && probe.requestedFocus);

    // The main queue cannot receive the decode until the test pumps it.
    [probe decodeClipboardImage:encoded];
    ++probe.simulatedFront;
    for (int i = 0; i < 100 && busy; ++i) CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, false);
    assert(!busy && probe.completions == 4 && !probe.requestedFocus);
    [probe decodeClipboardImage:encoded];
    [probe closeAll];
    for (int i = 0; i < 100 && busy; ++i) CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, false);
    assert(!busy && probe.completions == 5 && !probe.requestedFocus);
    [probe invalidate];
}

// Intercept the export at the controller boundary. Never use the pasteboard.
@interface ExportProbe : SRPinController
@property (nonatomic, assign) CGImageRef original;
@end
@implementation ExportProbe
- (void)exportImage:(CGImageRef)image toURL:(NSURL *)destination {
    assert(!destination && !self.original);
    self.original = CGImageRetain(image);
}
@end

// A pristine long pin borrows the GPUI texture. Check the actual colors
// drawn by Core Graphics after the editor drops its provider reference.
static void testLongPinSource(void) {
    static const uint8_t bgra[] = {19, 83, 209, 255, 230, 118, 41, 255};
    const uint8_t expected[] = {209, 83, 19, 255, 41, 118, 230, 255};
    uint8_t rendered[sizeof(expected)] = {0};
    unsigned releases = 0;
    CGDataProviderRef provider = makeProvider(bgra, sizeof(bgra), &releases);
    CGImageRef image = SRCreatePinImage(provider, 2, 1, true);
    assert(image && CGImageGetDataProvider(image) == provider);
    CGDataProviderRelease(provider);
    assert(!releases);
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef target = CGBitmapContextCreate(rendered, 2, 1, 8, 8, space,
        kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big);
    CGColorSpaceRelease(space);
    CGContextDrawImage(target, CGRectMake(0, 0, 2, 1), image);
    CGContextRelease(target);
    assert(!memcmp(rendered, expected, sizeof(expected)));
    CGImageRelease(image);
    assert(releases == 1);
}

static void testPinSource(void) {
    static const uint8_t bytes[] = {
        37, 71, 246, 255, 126, 33, 9, 255,
        9, 180, 76, 255,  14, 30, 42, 127
    };
    unsigned releases = 0;
    CGDataProviderRef provider = makeProvider(bytes, sizeof(bytes), &releases);
    assert(!SRCreatePinImage(NULL, 1, 1, false));
    assert(!SRCreatePinImage(provider, 0, 1, false));
    assert(!SRCreatePinImage(provider, 1, 0, false));
    assert(!SRCreatePinImage(provider, UINT32_MAX, UINT32_MAX, false));
    assert(releases == 0);
    CGDataProviderRelease(provider);
    assert(releases == 1);

    releases = 0;
    ExportProbe *probe = [ExportProbe new];
    @autoreleasepool {
        provider = makeProvider(bytes, sizeof(bytes), &releases);
        CGImageRef image = SRCreatePinImage(provider, 2, 2, false);
        assert(image && CGImageGetDataProvider(image) == provider);
        CGDataProviderRelease(provider);
        SRPinView *view = [[SRPinView alloc] initWithImage:image
            frame:NSMakeRect(0, 0, 1, 1) controller:probe];
        CGImageRelease(image);
        assert(releases == 0);
        [view copyPin:nil];
    }

    // The pin has gone away. Only the background export retains the original.
    CGImageRef original = probe.original;
    probe.original = NULL;
    assert(original && releases == 0);
    dispatch_group_t export = dispatch_group_create();
    dispatch_group_async(export, dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        assert(CGImageGetWidth(original) == 2 && CGImageGetHeight(original) == 2);
        assert(CGImageGetBytesPerRow(original) == 8);
        assert(CGImageGetAlphaInfo(original) == kCGImageAlphaLast);
        assert((CGImageGetBitmapInfo(original) & kCGBitmapByteOrderMask) == kCGBitmapByteOrder32Big);
        CFDataRef data = CGDataProviderCopyData(CGImageGetDataProvider(original));
        assert(data && CFDataGetLength(data) == sizeof(bytes));
        assert(memcmp(CFDataGetBytePtr(data), bytes, sizeof(bytes)) == 0);
        CFRelease(data);
        CGImageRelease(original);
    });
    assert(dispatch_group_wait(export, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC)) == 0);
    assert(releases == 1);
}

static void testFocusGuards(void) {
    TestPanel *toast = panel();
    assert(!toast.canBecomeKeyWindow && !toast.canBecomeMainWindow);
    TestPanel *editor = panel();
    editor.level = NSPopUpMenuWindowLevel;
    TestPanel *pin = newPin(nil); // Clipboard decode finishes while editing.
    drain();
    assert(!pin.keyWindow);
    finishSource(editor);
    click(pin);
    assert(pin.keyWindow);
    TestPanel *dialog = panel();
    pin.testSheet = dialog;
    escape(pin, 0, NO);
    assert(!pin.closed);
    pin.testSheet = nil;
    [dialog close];
    TestPanel *late = newPin(nil);
    click(pin); // An explicit click wins over queued focus.
    drain();
    assert(pin.keyWindow && !late.keyWindow);
    [pins closePanel:late];
    TestPanel *hidden = newPin(nil);
    [pins toggleVisibility];
    drain();
    assert(!hidden.keyWindow && !hidden.visible);
    escape(hidden, 0, NO);
    assert(!hidden.closed);
    [pins toggleVisibility];
    assert(hidden.visible && pin.visible);
    TestPanel *closed = newPin(nil);
    [pins closePanel:closed];
    drain();
    assert(closed.closed == 1 && !closed.keyWindow);
    [pins closeAll];
    assert(pin.closed == 1 && hidden.closed == 1);
}

int main(void) {
    @autoreleasepool {
        [[NSApplication sharedApplication] setActivationPolicy:NSApplicationActivationPolicyProhibited];
        pins = [TestController new];
        testPinSource();
        testLongPinSource();
        testPinMenuState();
        testPendingSavePanel();
        testPendingPinOperations();
        testHoverTools();
        testSourceHandoff(NSPopUpMenuWindowLevel);
        testSourceHandoff(NSNormalWindowLevel);
        testAnnotatedPin();
        testMultiplePins();
        testStaleFocus();
        testFocusGuards();
        [pins invalidate];
        pins = nil;
        puts("PASS: Pin lifetime, save panel, session activity, menu state, Escape, focus handoff, multiple pins and modifiers");
    }
    return 0;
}
