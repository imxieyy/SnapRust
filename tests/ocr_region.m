// Real AppKit responders with a hidden panel, synthetic rectangles and local events.
// Neither the window server's contents nor the system input queue are inspected.
#import "../native/macos/OCRSelection.h"
#import "../native/macos/SnapRust.h"
#import <Carbon/Carbon.h>
#import <QuartzCore/QuartzCore.h>
#include <assert.h>

@interface SRSelectionPanel : NSPanel
@property(nonatomic) uint64_t ocrToken;
- (instancetype)initWithFrame:(NSRect)frame;
- (void)beginWithWindows:(NSArray<NSValue *> *)windows completion:(void (^)(CGRect))completion;
@end

@interface HiddenPanel : SRSelectionPanel
@property BOOL shown;
@property NSUInteger closes;
@end

@implementation HiddenPanel
- (void)makeKeyAndOrderFront:(id)sender { self.shown = YES; }
- (BOOL)isVisible { return self.shown; }
- (BOOL)isKeyWindow { return self.shown; }
- (void)orderOut:(id)sender { self.shown = NO; }
- (void)close {
    assert(!self.shown);
    self.closes++;
    [super close];
}
- (NSPoint)mouseLocationOutsideOfEventStream { return NSMakePoint(70, 65); }
@end

static CGRect front(void) { return CGRectMake(60, 40, 100, 60); }
static CGRect back(void) { return CGRectMake(-20, 10, 120, 150); }
static CGRect result;
static NSUInteger callbacks;
static NSUInteger waitCancels;

void sr_dialog_done(uint64_t token, int kind, const char *text) {
    assert(token == 71 && kind == SRDialogOCR && !text);
    ++waitCancels;
}

static HiddenPanel *start(void) {
    HiddenPanel *panel = [[HiddenPanel alloc] initWithFrame:NSMakeRect(-4096, -3072, 200, 120)];
    __weak HiddenPanel *weakPanel = panel;
    callbacks = 0;
    result = CGRectNull;
    [panel beginWithWindows:@[[NSValue valueWithRect:front()], [NSValue valueWithRect:back()]]
                 completion:^(CGRect region) {
        assert(!weakPanel.visible && weakPanel.closes == 1);
        callbacks++;
        result = region;
    }];
    assert(panel.shown && panel.firstResponder == panel.contentView);
    assert(panel.contentView.flipped && !panel.opaque && panel.canBecomeKeyWindow);
    assert(panel.styleMask & NSWindowStyleMaskNonactivatingPanel);
    assert(panel.level == NSPopUpMenuWindowLevel && !panel.hasShadow);
    return panel;
}

static void mouse(HiddenPanel *panel, NSEventType type, CGFloat x, CGFloat y) {
    NSView *view = panel.contentView;
    NSPoint location = [view convertPoint:NSMakePoint(x, y) toView:nil];
    NSEvent *event = [NSEvent mouseEventWithType:type location:location
        modifierFlags:0 timestamp:1 windowNumber:panel.windowNumber context:nil
        eventNumber:0 clickCount:1 pressure:1];
    switch (type) {
        case NSEventTypeMouseMoved: [view mouseMoved:event]; break;
        case NSEventTypeLeftMouseDown: [view mouseDown:event]; break;
        case NSEventTypeLeftMouseDragged: [view mouseDragged:event]; break;
        case NSEventTypeLeftMouseUp: [view mouseUp:event]; break;
        case NSEventTypeRightMouseDown: [view rightMouseDown:event]; break;
        default: abort();
    }
}

static void key(HiddenPanel *panel, unsigned short code, NSString *text, NSEventModifierFlags flags) {
    NSEvent *event = [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint
        modifierFlags:flags timestamp:1 windowNumber:panel.windowNumber context:nil
        characters:text charactersIgnoringModifiers:text isARepeat:NO keyCode:code];
    if (flags) assert([panel performKeyEquivalent:event]);
    else [panel sendEvent:event];
}

static void check(CGRect expected) {
    assert(callbacks == 1);
    assert(CGRectIsNull(expected) ? CGRectIsNull(result) : CGRectEqualToRect(expected, result));
}

static void checkLabel(HiddenPanel *panel, CGRect region) {
    for (NSView *part in panel.contentView.subviews) {
        if (![part isKindOfClass:NSTextField.class]) continue;
        assert(part.hidden == CGRectIsEmpty(region));
        if (part.hidden) return;
        CGRect pixels = NSIntegralRect([panel.contentView convertRectToBacking:region]);
        NSString *size = [NSString stringWithFormat:@"%.0f × %.0f", NSWidth(pixels), NSHeight(pixels)];
        assert([[(NSTextField *)part stringValue] isEqual:size]);
        assert(NSContainsRect(panel.contentView.bounds, part.frame));
        return;
    }
    abort();
}

static NSView *shortcutStrip(HiddenPanel *panel) {
    for (NSView *part in panel.contentView.subviews) {
        if ([part.identifier isEqualToString:@"picker-shortcuts"]) return part;
    }
    abort();
}

static void shortcutHelpDuringSelection(void) {
    HiddenPanel *panel = start();
    NSView *strip = shortcutStrip(panel);
    assert(!strip.hidden && NSContainsRect(panel.contentView.bounds, strip.frame));
    mouse(panel, NSEventTypeMouseMoved, 170, 30);
    NSRect home = strip.frame;
    assert(!strip.hidden && NSMinX(home) == 16 && NSMaxY(home) == 104);
    assert([strip.accessibilityLabel isEqualToString:@"⌘A 全屏\nEsc 取消"]);
    assert(NSContainsRect(panel.contentView.bounds, home));
    assert([panel.contentView hitTest:NSMakePoint(42, 90)] == panel.contentView);
    mouse(panel, NSEventTypeLeftMouseDown, 140, 60);
    mouse(panel, NSEventTypeLeftMouseDragged, 42, 90);
    NSRect raised = strip.frame;
    assert(!strip.hidden && NSMaxY(raised) < NSMinY(home));
    mouse(panel, NSEventTypeLeftMouseDragged, 48, 87);
    assert(NSEqualRects(strip.frame, raised));
    mouse(panel, NSEventTypeLeftMouseDragged, 34, 29);
    assert(!strip.hidden && NSEqualRects(strip.frame, home));
    mouse(panel, NSEventTypeLeftMouseUp, 34, 29);
    check(CGRectMake(34, 29, 106, 31));

    panel = [[HiddenPanel alloc] initWithFrame:NSMakeRect(-4096, -3072, 720, 340)];
    [panel beginWithWindows:@[] completion:^(CGRect region) { assert(CGRectIsNull(region)); }];
    strip = shortcutStrip(panel);
    assert(!strip.hidden && !strip.subviews.count && [strip.accessibilityRole isEqual:NSAccessibilityStaticTextRole]);
    assert([strip.accessibilityLabel isEqualToString:@"拖动 框选\n单击 选窗口\n⌘A 全屏\nEsc 取消"]);
    mouse(panel, NSEventTypeLeftMouseDown, 20, 308);
    mouse(panel, NSEventTypeLeftMouseDragged, 71, 320);
    assert(!strip.hidden);
    for (NSView *part in panel.contentView.subviews) {
        if ([part isKindOfClass:NSTextField.class]) assert(!NSIntersectsRect(part.frame, strip.frame));
    }
    key(panel, kVK_Escape, @"\x1b", 0);
    assert(!panel.shown);
}

static BOOL isGuide(const uint8_t *pixel) {
    return pixel[0] == 119 && pixel[1] == 119 && pixel[2] == 119 && pixel[3] == 255;
}

// Render only the hidden panel's layers. Check both single lines and the
// intersection, including the pixels that would be covered by an outline.
static void checkGuideScale(HiddenPanel *panel, size_t x, size_t y, BOOL visible, size_t scale) {
    size_t width = 200 * scale, height = 120 * scale;
    NSView *view = panel.contentView;
    [view layoutSubtreeIfNeeded];
    [view displayIfNeeded];
    [CATransaction flush];
    CGColorSpaceRef rgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef context = CGBitmapContextCreate(NULL, width, height, 8, width * 4, rgb,
        kCGBitmapByteOrder32Big | kCGImageAlphaPremultipliedLast);
    CGColorSpaceRelease(rgb);
    assert(context);
    CGContextTranslateCTM(context, 0, height);
    CGContextScaleCTM(context, scale, -(CGFloat)scale);
    [view.layer renderInContext:context];
    const uint8_t (*pixels)[width][4] = CGBitmapContextGetData(context);
    x *= scale;
    y *= scale;
    assert(isGuide(pixels[y][0]) == visible && isGuide(pixels[y][width - 1]) == visible);
    assert(isGuide(pixels[0][x]) == visible && isGuide(pixels[height - 1][x]) == visible);
    assert(isGuide(pixels[y][x]) == visible);
    if (visible) {
        for (size_t i = 0; i < scale; i++) {
            assert(isGuide(pixels[y + i][0]) && isGuide(pixels[0][x + i]));
        }
        // On the dimmed desktop, only the guides themselves are opaque.
        assert(pixels[y - 1][width - 1][3] < 255 && pixels[y + scale][width - 1][3] < 255);
        assert(pixels[height - 3 * scale][x - 1][3] < 255 && pixels[height - 3 * scale][x + scale][3] < 255);
        assert(pixels[y + 6 * scale][x + 6 * scale][3] < 255);
    }
    CGContextRelease(context);
}

static void checkGuides(HiddenPanel *panel, size_t x, size_t y, BOOL visible) {
    checkGuideScale(panel, x, y, visible, 1);
    checkGuideScale(panel, x, y, visible, 2);
}

static void followPointer(void) {
    HiddenPanel *panel = start();
    checkGuides(panel, 70, 55, YES);
    mouse(panel, NSEventTypeMouseMoved, 114, 70); // Same highlighted window.
    checkGuides(panel, 114, 70, YES);
    checkGuides(panel, 70, 55, NO);
    checkLabel(panel, front());
    NSEvent *exit = [NSEvent enterExitEventWithType:NSEventTypeMouseExited location:NSZeroPoint
        modifierFlags:0 timestamp:1 windowNumber:panel.windowNumber context:nil
        eventNumber:0 trackingNumber:0 userData:NULL];
    [panel.contentView mouseExited:exit];
    checkGuides(panel, 114, 70, NO);
    // The back window touches the top edge, so its size label lies inside it.
    mouse(panel, NSEventTypeMouseMoved, 42, 22);
    checkGuides(panel, 42, 22, YES);
    mouse(panel, NSEventTypeLeftMouseDown, 180, 10);
    mouse(panel, NSEventTypeLeftMouseDragged, 29, 90);
    checkGuides(panel, 29, 90, YES);
    mouse(panel, NSEventTypeLeftMouseUp, 29, 90);
    check(CGRectMake(29, 10, 151, 80));
}

static void dragAndClip(void) {
    HiddenPanel *panel = start();
    mouse(panel, NSEventTypeLeftMouseDown, 198.5, 111);
    mouse(panel, NSEventTypeLeftMouseDragged, 14, 10);
    assert(!callbacks);
    checkLabel(panel, CGRectMake(14, 10, 184.5, 101));
    mouse(panel, NSEventTypeLeftMouseUp, -5, -20);
    check(CGRectMake(0, 0, 198.5, 111));
    mouse(panel, NSEventTypeLeftMouseUp, 3, 8);
    SRCancelSelection();
    check(CGRectMake(0, 0, 198.5, 111));

    panel = start();
    mouse(panel, NSEventTypeLeftMouseDown, 8, 46);
    mouse(panel, NSEventTypeLeftMouseUp, 500, 430);
    check(CGRectMake(8, 46, 192, 74));
}

static void selectWindow(void) {
    HiddenPanel *panel = start();
    key(panel, kVK_Return, @"\r", 0);
    check(front()); // Initial pointer is inside both windows.

    panel = start();
    mouse(panel, NSEventTypeMouseMoved, 5, 115);
    key(panel, kVK_ANSI_KeypadEnter, @"\r", 0);
    check(CGRectMake(0, 10, 100, 110));

    panel = start();
    mouse(panel, NSEventTypeLeftMouseDown, 70, 80);
    mouse(panel, NSEventTypeLeftMouseUp, 70, 80);
    check(front());

    panel = start();
    mouse(panel, NSEventTypeLeftMouseDown, 180, 10);
    mouse(panel, NSEventTypeLeftMouseUp, 180, 10);
    checkLabel(panel, CGRectNull);
    key(panel, kVK_Return, @"\r", 0);
    assert(!callbacks && panel.shown);
    mouse(panel, NSEventTypeLeftMouseDown, 40, 45);
    mouse(panel, NSEventTypeLeftMouseUp, 80, 45);
    assert(!callbacks && panel.shown);
    key(panel, kVK_ANSI_A, @"a", NSEventModifierFlagCommand);
    check(CGRectMake(0, 0, 200, 120));
}

static void dragBackToStart(void) {
    // The release itself can be the first event back at the anchor.
    for (int coalesced = 0; coalesced < 2; ++coalesced) {
        HiddenPanel *panel = start();
        mouse(panel, NSEventTypeLeftMouseDown, 70, 55);
        mouse(panel, NSEventTypeLeftMouseDragged, 183, 111);
        if (!coalesced) mouse(panel, NSEventTypeLeftMouseDragged, 70, 55);
        mouse(panel, NSEventTypeLeftMouseUp, 70, 55);
        assert(!callbacks && panel.shown);
        checkLabel(panel, CGRectNull);
        checkGuides(panel, 70, 55, YES);
        assert(!shortcutStrip(panel).hidden);
        key(panel, kVK_Return, @"\r", 0);
        assert(!callbacks && panel.shown);

        mouse(panel, NSEventTypeLeftMouseDown, 70, 55);
        if (coalesced) {
            mouse(panel, NSEventTypeLeftMouseUp, 70, 55);
            check(front());
        } else {
            mouse(panel, NSEventTypeLeftMouseUp, -5, 12);
            check(CGRectMake(0, 12, 70, 43));
        }
    }
}

static void cancelAndRestart(void) {
    HiddenPanel *stale = start();
    mouse(stale, NSEventTypeLeftMouseDown, 10, 40);
    key(stale, kVK_Escape, @"\x1b", 0);
    check(CGRectNull);

    HiddenPanel *second = start();
    mouse(stale, NSEventTypeLeftMouseUp, 100, 110);
    mouse(stale, NSEventTypeRightMouseDown, 1, 1);
    assert(!callbacks && second.shown);
    __block NSUInteger rejected = 0;
    HiddenPanel *duplicate = [[HiddenPanel alloc] initWithFrame:NSMakeRect(-4096, -3072, 200, 120)];
    [duplicate beginWithWindows:@[] completion:^(CGRect region) {
        assert(CGRectIsNull(region));
        ++rejected;
    }];
    assert(rejected == 1 && !duplicate.shown && !callbacks);
    mouse(second, NSEventTypeRightMouseDown, 0, 0);
    check(CGRectNull);

    HiddenPanel *third = start();
    [NSNotificationCenter.defaultCenter postNotificationName:NSApplicationDidChangeScreenParametersNotification
                                                       object:NSApp];
    check(CGRectNull);
    assert(!third.shown);
    HiddenPanel *fourth = start();
    SRCancelSelection();
    SRCancelSelection();
    check(CGRectNull);
    assert(!fourth.shown);

    HiddenPanel *fifth = start();
    [NSNotificationCenter.defaultCenter postNotificationName:NSWindowDidResignKeyNotification
                                                       object:fifth];
    check(CGRectNull);
}

static void measuredRegions(void) {
    assert(!SRConfirmMeasuredRegion(false));
    HiddenPanel *panel = start();
    panel.shown = NO;
    assert(!SRConfirmMeasuredRegion(false) && !callbacks);
    panel.shown = YES;
    assert(SRConfirmMeasuredRegion(false));
    check(CGRectMake(40, 24, 120, 72));
    assert(!SRConfirmMeasuredRegion(true));
    panel = start();
    assert(SRConfirmMeasuredRegion(true));
    check(CGRectMake(0, 0, 200, 120));
    assert(!panel.shown);
}

static void releaseAfterCancellation(void) {
    __weak HiddenPanel *weakPanel;
    @autoreleasepool {
        HiddenPanel *closing = start();
        weakPanel = closing;
        SRCancelSelection();
        check(CGRectNull);
    }
    assert(!weakPanel);
}

// The display-only diagnostic must never forward a region to screen capture,
// even if a real user tries to confirm while the panel is still open.
static void probeCancelsEverySelection(void) {
    assert(!SRIsMeasuringPickerOnly());
    __block unsigned interrupted = 0;
    SRMeasurePickerOnly(^(NSTimeInterval time) {
        assert(!time);
        ++interrupted;
    });
    assert(SRIsMeasuringPickerOnly());
    HiddenPanel *panel = start();
    key(panel, kVK_ANSI_A, @"a", NSEventModifierFlagCommand);
    check(CGRectNull);
    panel = start();
    mouse(panel, NSEventTypeLeftMouseDown, 8, 9);
    mouse(panel, NSEventTypeLeftMouseUp, 120, 90);
    check(CGRectNull);
    panel = start();
    key(panel, kVK_Escape, @"\x1b", 0);
    check(CGRectNull);
    assert(interrupted == 3);
}

static void escapeWhileRecognizing(void) {
    for (uint64_t token = 71; token <= 72; ++token) {
        HiddenPanel *panel = [[HiddenPanel alloc] initWithFrame:NSMakeRect(-4096, -3072, 400, 200)];
        panel.ocrToken = token;
        __block NSUInteger confirmed = 0;
        [panel beginWithWindows:@[] completion:^(CGRect region) {
            assert(!CGRectIsEmpty(region));
            ++confirmed;
        }];
        assert(SRConfirmMeasuredRegion(false));
        assert(confirmed == 1 && panel.visible && panel.ignoresMouseEvents);
        assert(!SRConfirmMeasuredRegion(true));
        assert(sr_finish_ocr_wait(token - 1) && panel.visible);
        if (token == 71) {
            key(panel, kVK_Escape, @"\x1b", 0);
            key(panel, kVK_Escape, @"\x1b", 0);
            assert(!panel.visible && !sr_finish_ocr_wait(token));
        } else {
            assert(sr_finish_ocr_wait(token));
        }
        assert(waitCancels == 1 && !panel.visible && panel.closes == 1);
    }
}

int main(void) {
    @autoreleasepool {
        [[NSApplication sharedApplication] setActivationPolicy:NSApplicationActivationPolicyProhibited];
        shortcutHelpDuringSelection();
        followPointer();
        dragAndClip();
        selectWindow();
        dragBackToStart();
        cancelAndRestart();
        measuredRegions();
        escapeWhileRecognizing();
        releaseAfterCancellation();
        probeCancelsEverySelection();
        puts("PASS: live screenshot and OCR picker, persistent shortcut strip, full crosshair, reverse drag, drag back to start, clipping, windows, blank, full screen and cancellation");
    }
    return 0;
}
