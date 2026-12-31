// The real AppKit controls and response paths with window ordering confined
// to an in-memory set. No capture, input posting, clipboard or event monitor.
#import "../native/macos/ScrollCapture.h"
#include <assert.h>
#import "../native/macos/ScrollCapture.m"

static NSMutableSet<NSWindow *> *shown;
static __weak NSWindow *testKeyWindow;
static NSInteger hoveredWindow;
static const NSInteger documentWindow = 101;
static unsigned callbacks;
static uint64_t lastToken;
static bool lastFinish, interrupted;

void sr_scroll_interrupted(uint64_t session) {
    sr_scroll_action(session, false);
    interrupted = true;
}

void sr_scroll_action(uint64_t session, bool finish) {
    assert(NSThread.isMainThread);
    ++callbacks;
    lastToken = session;
    lastFinish = finish;
    interrupted = false;
}

@implementation SRScrollPanel (Hidden)
+ (NSInteger)windowNumberAtPoint:(NSPoint)point belowWindowWithWindowNumber:(NSInteger)windowNumber {
    (void)point;
    if (!windowNumber) return hoveredWindow;
    // The editor must still be on screen when identifying its document.
    assert(testKeyWindow && testKeyWindow.visible && windowNumber == testKeyWindow.windowNumber);
    return documentWindow;
}
- (BOOL)isOnActiveSpace { return YES; }
- (BOOL)isVisible { return [shown containsObject:self]; }
- (BOOL)isKeyWindow { return testKeyWindow == self; }
- (void)orderFrontRegardless { [shown addObject:self]; }
- (void)makeKeyAndOrderFront:(id)sender {
    assert(self.canBecomeKeyWindow);
    [shown addObject:self];
    testKeyWindow = self;
}
- (void)orderOut:(id)sender {
    [shown removeObject:self];
    if (testKeyWindow == self) testKeyWindow = nil;
}
- (void)close { [self orderOut:nil]; }
@end

@interface TestView : NSView
@end
@implementation TestView
- (BOOL)acceptsFirstResponder { return YES; }
@end

static void drain(void) {
    __block BOOL done = NO;
    dispatch_async(dispatch_get_main_queue(), ^{ done = YES; });
    for (int i = 0; i < 30 && !done; ++i) CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, true);
    assert(done);
}

static void geometry(void) {
    NSRect screen = NSMakeRect(-1440, -180, 1440, 900);
    NSRect r = scrollFrame(screen, (double[]){25.5, 102, 151.5, 80.5});
    assert(NSEqualRects(r, NSMakeRect(-1415, 537, 152, 81)));
    assert(NSEqualRects(scrollFrame(screen, (double[]){0, 0, 1440, 900}), screen));
    assert(NSIsEmptyRect(scrollFrame(screen, NULL)));
    assert(NSIsEmptyRect(scrollFrame(screen, (double[]){0, 0, NAN, 200})));
    assert(NSIsEmptyRect(scrollFrame(screen, (double[]){-1, 0, 20, 20})));
    assert(NSIsEmptyRect(scrollFrame(screen, (double[]){1200, 0, 250, 100})));
    assert(NSIsEmptyRect(scrollFrame(screen, (double[]){0, 0, 0, 20})));
    NSRect work = NSInsetRect(screen, 26, 30);
    NSRect samples[] = {
        NSMakeRect(-1410, 180, 700, 440), NSMakeRect(-780, -170, 760, 410),
        NSMakeRect(-1440, -180, 300, 900), NSMakeRect(-300, -180, 300, 900)
    };
    for (NSUInteger i = 0; i < sizeof(samples) / sizeof(samples[0]); ++i) {
        NSRect bar = barFrame(samples[i], work);
        assert(NSContainsRect(work, bar) && !NSIntersectsRect(bar, samples[i]));
    }
    assert(NSContainsRect(work, barFrame(screen, work)));
    assert(NSContainsRect(work, barFrame(NSMakeRect(-620, 712, 300, 8), work)));
    assert(NSContainsRect(work, barFrame(NSMakeRect(-620, -180, 300, 10), work)));
    assert(NSIsEmptyRect(barFrame(screen, NSMakeRect(0, 0, 100, 40))));
}

static SRScrollPanel *source;
static uint32_t display;
static CGRect screenBounds;
static const double region[4] = {20, 40, 220, 180};

static SRScrollBar *start(uint64_t token) {
    callbacks = 0;
    assert(source.visible && !activeBar);
    void *view = (__bridge void *)source.contentView;
    assert(sr_scroll_begin(view, token, display, region));
    assert(!SRScrollCanCapture(token, display, screenBounds));
    assert(source.visible && !sr_scroll_begin(view, token + 1, display, region));
    sr_scroll_update(token, 1350, SRScrollInitial);
    drain();
    assert(!source.visible && shown.count == 5 && activeBar.visible && activeBar.keyWindow);
    assert(SRScrollCanCapture(token, display, screenBounds));
    assert(!SRScrollCanCapture(token + 1, display, screenBounds));
    assert(!SRScrollCanCapture(token, display + 1, screenBounds));
    assert(!SRScrollCanCapture(token, display, CGRectOffset(screenBounds, -10, 40)));
    assert(!SRScrollCanCapture(token, display, CGRectInset(screenBounds, 1, 1)));
    assert(!SRScrollCanCapture(token, display, CGRectNull));
    assert(!activeBar.hidesOnDeactivate && !activeBar.ignoresMouseEvents);
    assert(activeBar.styleMask & NSWindowStyleMaskNonactivatingPanel);
    for (NSWindow *window in shown) {
        if (window == activeBar) continue;
        assert(window.ignoresMouseEvents && !window.canBecomeKeyWindow);
        assert(MIN(NSWidth(window.frame), NSHeight(window.frame)) <= 2);
    }
    return activeBar;
}

static void press(SRScrollBar *bar, unsigned short code, BOOL repeat) {
    NSString *key = code == kVK_Escape ? @"\x1b" : @"\r";
    NSEvent *event = [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint
        modifierFlags:0 timestamp:1 windowNumber:bar.windowNumber context:nil
        characters:key charactersIgnoringModifiers:key isARepeat:repeat keyCode:code];
    [bar sendEvent:event];
}

static void end(uint64_t token) {
    sr_scroll_end(token);
    assert(!SRScrollCanCapture(token, display, screenBounds));
    sr_scroll_end(token);
    drain();
    assert(!activeBar && shown.count == 1 && source.keyWindow && source.visible);
    assert(source.firstResponder == source.contentView);
    assert(!SRScrollCanCapture(token, display, screenBounds));
}

static void actions(void) {
    SRScrollBar *bar = start(1);
    NSTextField *height = [bar valueForKey:@"heightLabel"];
    NSTextField *hint = [bar valueForKey:@"hint"];
    NSButton *confirm = [bar valueForKey:@"finish"];
    NSButton *cancel = [bar valueForKey:@"cancel"];
    assert([height.stringValue isEqual:@"高度 1350 px"] && confirm.toolTip.length && cancel.toolTip.length);
    assert([confirm acceptsFirstMouse:nil] && [cancel acceptsFirstMouse:nil]);
    sr_scroll_update(2, 40, SRScrollFinishing);
    sr_scroll_end(2);
    drain();
    assert(activeBar == bar && confirm.enabled && [height.stringValue isEqual:@"高度 1350 px"]);
    sr_scroll_update(1, 1500, SRScrollAppended);
    assert([height.stringValue isEqual:@"高度 1500 px"]);
    // A status change alone must not take focus from a different window.
    testKeyWindow = nil;
    sr_scroll_update(1, 1500, SRScrollMisaligned);
    assert([hint.stringValue isEqual:@"未对齐，请回滚"] && [hint.toolTip containsString:@"向上"]);
    assert([height.stringValue isEqual:@"高度 1500 px"] && confirm.enabled && !bar.keyWindow);
    assert(hint.intrinsicContentSize.width <= NSWidth(hint.bounds));
    sr_scroll_update(1, 1500, SRScrollLimit);
    assert([hint.stringValue containsString:@"上限"] && confirm.enabled && !bar.keyWindow);
    [bar makeKeyAndOrderFront:nil];
    sr_scroll_update(1, 16000, SRScrollLimit);
    assert([height.stringValue isEqual:@"高度 16000 px"] && !height.hidden);
    assert([height.textColor isEqual:NSColor.whiteColor]);
    assert(height.intrinsicContentSize.width <= NSWidth(height.bounds));
    assert(NSMaxX(hint.frame) <= NSMinX(height.frame) && NSMaxX(height.frame) <= NSMinX(cancel.frame));
    testKeyWindow = nil;
    press(bar, kVK_Escape, NO);
    assert(!callbacks);
    [bar makeKeyAndOrderFront:nil];
    press(bar, kVK_Return, YES);
    assert(!callbacks);
    press(bar, kVK_Return, NO);
    press(bar, kVK_Return, NO);
    press(bar, kVK_Escape, YES);
    assert(callbacks == 1 && lastToken == 1 && lastFinish && cancel.enabled && !confirm.enabled);
    sr_scroll_update(1, 16000, SRScrollFinishing);
    assert(SRScrollCanCapture(1, display, screenBounds));
    sr_scroll_update(1, 7500, SRScrollAppended);
    assert(cancel.enabled && [height.stringValue isEqual:@"高度 16000 px"]);
    press(bar, kVK_Escape, NO);
    press(bar, kVK_Escape, NO);
    assert(callbacks == 2 && !lastFinish && !cancel.enabled && !confirm.enabled);
    assert(!SRScrollCanCapture(1, display, screenBounds));
    end(1);

    bar = start(2);
    press(bar, kVK_Escape, NO);
    assert(callbacks == 1 && lastToken == 2 && !interrupted && !lastFinish);
    assert(!SRScrollCanCapture(2, display, screenBounds));
    end(2);

    // No new rows yet. Finish must still request the last sample and keep
    // the original height visible until the editor is restored.
    bar = start(3);
    height = [bar valueForKey:@"heightLabel"];
    sr_scroll_update(3, 1350, SRScrollMisaligned);
    [[bar valueForKey:@"finish"] performClick:nil];
    assert(callbacks == 1 && lastToken == 3 && lastFinish);
    sr_scroll_update(3, 1350, SRScrollFinishing);
    assert(SRScrollCanCapture(3, display, screenBounds));
    assert([height.stringValue isEqual:@"高度 1350 px"] && !height.hidden);
    end(3);

    bar = start(4);
    [[bar valueForKey:@"cancel"] performClick:nil];
    assert(callbacks == 1 && lastToken == 4 && !lastFinish);
    end(4);

    bar = start(5);
    sr_scroll_update(5, 1800, SRScrollFinishing);
    press(bar, kVK_ANSI_KeypadEnter, NO);
    assert(!callbacks);
    press(bar, kVK_Escape, NO);
    assert(callbacks == 1 && !lastFinish);
    end(5);
}

static void focusHandoff(void) {
    SRScrollBar *bar = start(16);
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    testKeyWindow = nil;
    [center postNotificationName:NSWindowDidResignKeyNotification object:bar];
    drain();
    assert(bar.keyWindow);
    testKeyWindow = nil;
    [center postNotificationName:NSWindowDidResignKeyNotification object:bar];
    drain();
    assert(!bar.keyWindow); // A later application switch stays in effect.
    hoveredWindow = documentWindow;
    [center postNotificationName:NSWindowDidResignKeyNotification object:bar];
    drain();
    assert(bar.keyWindow); // End of the page: no further height updates.
    hoveredWindow = 0;
    sr_scroll_update(16, 16000, SRScrollLimit);
    press(bar, kVK_Escape, NO);
    assert(callbacks == 1 && lastToken == 16 && !lastFinish);
    end(16);

    bar = start(17);
    testKeyWindow = nil;
    [center postNotificationName:NSWindowDidResignKeyNotification object:bar];
    end(17); // Deferred focus must not revive a completed session.
    assert(!bar.visible && !bar.keyWindow);

    bar = start(18);
    testKeyWindow = nil;
    hoveredWindow = documentWindow;
    sr_scroll_update(18, 1500, SRScrollAppended);
    assert(bar.keyWindow);
    hoveredWindow = 0;
    press(bar, kVK_Escape, NO);
    assert(callbacks == 1 && lastToken == 18 && !lastFinish);
    end(18);
}

static void captureGuards(void) {
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    SRScrollBar *bar = start(10);
    [source orderFrontRegardless];
    assert(!SRScrollCanCapture(10, display, screenBounds));
    [source orderOut:nil];
    [bar orderOut:nil];
    assert(!SRScrollCanCapture(10, display, screenBounds));
    [bar makeKeyAndOrderFront:nil];
    assert(SRScrollCanCapture(10, display, screenBounds));
    end(10);

    bar = start(11);
    press(bar, kVK_Return, NO);
    assert(callbacks == 1 && lastFinish && SRScrollCanCapture(11, display, screenBounds));
    [center postNotificationName:NSApplicationDidChangeScreenParametersNotification object:NSApp];
    assert(callbacks == 2 && !lastFinish && interrupted && lastToken == 11);
    // Revoke the read immediately; restoring focus inside the display-change
    // callback can reenter a GPUI update that still borrows this editor.
    assert(!SRScrollCanCapture(11, display, screenBounds) && !source.visible);
    end(11);

    bar = start(12);
    press(bar, kVK_ANSI_KeypadEnter, NO);
    sr_scroll_update(12, 2000, SRScrollFinishing);
    [center postNotificationName:NSWindowWillCloseNotification object:source];
    assert(callbacks == 2 && !lastFinish && lastToken == 12);
    assert(!SRScrollCanCapture(12, display, screenBounds) && !activeBar && !source.visible);
    [source makeKeyAndOrderFront:nil];

    bar = start(13);
    press(bar, kVK_Return, NO);
    sr_scroll_end(13);
    [center postNotificationName:NSApplicationDidChangeScreenParametersNotification object:NSApp];
    drain();
    assert(callbacks == 1 && lastFinish && lastToken == 13 && source.visible);

    start(14);
    NSRect original = source.frame;
    [source setFrame:NSInsetRect(original, 2, 2) display:NO];
    [center postNotificationName:NSWindowDidResizeNotification object:source];
    assert(callbacks == 1 && !lastFinish && !SRScrollCanCapture(14, display, screenBounds));
    [source setFrame:original display:NO];
    end(14);
}

static void interruptions(void) {
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    start(6);
    [center postNotificationName:NSApplicationDidChangeScreenParametersNotification object:NSApp];
    end(6);
    assert(callbacks == 1 && lastToken == 6 && interrupted && !lastFinish);

    start(7);
    [center postNotificationName:NSWindowWillCloseNotification object:source];
    sr_scroll_end(7);
    drain();
    assert(!activeBar && !shown.count && !source.visible);
    assert(callbacks == 1 && lastToken == 7 && !interrupted && !lastFinish);

    // A source closing while restoration is queued must stay closed.
    [source makeKeyAndOrderFront:nil];
    start(15);
    [center postNotificationName:NSApplicationDidChangeScreenParametersNotification object:NSApp];
    assert(!source.visible && callbacks == 1 && !lastFinish);
    [center postNotificationName:NSWindowWillCloseNotification object:source];
    drain();
    assert(!activeBar && !source.visible && !shown.count && callbacks == 1);

    // The editor may disappear or the request may end before deferred show.
    [source makeKeyAndOrderFront:nil];
    assert(sr_scroll_begin((__bridge void *)source.contentView, 8, display, region));
    end(8);
    assert(callbacks == 1);
    assert(sr_scroll_begin((__bridge void *)source.contentView, 9, display, region));
    [center postNotificationName:NSWindowWillCloseNotification object:source];
    [source close];
    drain();
    assert(!activeBar && !shown.count && callbacks == 2 && lastToken == 9 && !lastFinish);
}

int main(void) {
    @autoreleasepool {
        [[NSApplication sharedApplication] setActivationPolicy:NSApplicationActivationPolicyProhibited];
        geometry();
        shown = [NSMutableSet set];
        NSScreen *screen = NSScreen.screens.firstObject;
        assert(screen);
        source = [[SRScrollPanel alloc] initWithFrame:screen.frame];
        source.contentView = [TestView new];
        source.ignoresMouseEvents = NO;
        [source makeKeyAndOrderFront:nil];
        display = [screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue];
        screenBounds = CGDisplayBounds(display);
        void *view = (__bridge void *)source.contentView;
        assert(!sr_scroll_begin(NULL, 1, display, region));
        assert(!sr_scroll_begin(view, 0, display, region));
        assert(!sr_scroll_begin(view, 1, 0, region));
        assert(!sr_scroll_begin(view, 1, display, NULL));
        actions();
        focusHandoff();
        captureGuards();
        interruptions();
        puts("PASS: hidden scroll controls, passthrough edges, height, actions, stale tokens and cleanup");
    }
    return 0;
}
