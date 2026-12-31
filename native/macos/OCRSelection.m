#import "OCRSelection.h"
#import "SnapRust.h"
#import <Carbon/Carbon.h>
#import <QuartzCore/QuartzCore.h>

@interface SRSelectionPanel : NSPanel
@property(nonatomic) uint64_t ocrToken;
@property(nonatomic, readonly) BOOL waitCancelled;
- (instancetype)initWithFrame:(NSRect)frame;
- (void)beginWithWindows:(NSArray<NSValue *> *)windows completion:(void (^)(CGRect))completion;
- (BOOL)finish:(CGRect)region;
@end

@interface SRRegionView : NSView
- (instancetype)initWithFrame:(NSRect)frame windows:(NSArray<NSValue *> *)windows;
- (void)hoverAt:(NSPoint)point;
@end

// The mask consists of four solid layers around a live view of the desktop.
// There is no desktop image, image-sized drawing buffer or event monitor.
static NSView *overlayPart(NSView *parent, CGFloat alpha) {
    NSView *part = [[NSView alloc] initWithFrame:NSZeroRect];
    part.wantsLayer = YES;
    part.layer.backgroundColor = [NSColor colorWithWhite:0 alpha:alpha].CGColor;
    [parent addSubview:part];
    return part;
}

// All live-selection hints share a single, non-interactive text layer.
// Layout is fixed at creation; the layer moves as a unit during a drag.
@interface SRPickerShortcuts : NSView
- (instancetype)initWithScreenBounds:(NSRect)bounds;
@end

@implementation SRPickerShortcuts {
    NSArray<NSArray<NSString *> *> *_items;
    NSDictionary *_style;
}

static const CGFloat hintInset = 16, hintPadding = 10, hintRow = 18, labelOffset = 48;

- (instancetype)initWithScreenBounds:(NSRect)bounds {
    self = [super initWithFrame:NSZeroRect];
    if (!self) return nil;
    self.identifier = @"picker-shortcuts";
    self.wantsLayer = YES;
    self.layer.backgroundColor = [NSColor colorWithWhite:0.1 alpha:0.84].CGColor;
    self.layer.cornerRadius = 5;
    _style = @{NSFontAttributeName: [NSFont systemFontOfSize:12],
               NSForegroundColorAttributeName: NSColor.whiteColor};
    NSArray *items = @[@[@"拖动", @"框选"], @[@"单击", @"选窗口"],
                       @[@"⌘A", @"全屏"], @[@"Esc", @"取消"]];
    // Leave room for the alternate position above the pointer on short displays.
    NSUInteger count = NSHeight(bounds) >= 228 ? 4 : 2;
    _items = [items subarrayWithRange:NSMakeRange(items.count - count, count)];
    CGFloat height = count * hintRow + 12;
    CGFloat width = labelOffset + (count == 4 ? 38 : 26) + hintPadding;
    self.frame = NSMakeRect(hintInset, NSHeight(bounds) - height - hintInset, width, height);
    self.hidden = !NSContainsRect(bounds, self.frame);

    NSMutableArray *lines = [NSMutableArray arrayWithCapacity:count];
    for (NSArray *item in _items) [lines addObject:[item componentsJoinedByString:@" "]];
    self.accessibilityElement = YES;
    self.accessibilityRole = NSAccessibilityStaticTextRole;
    self.accessibilityLabel = [lines componentsJoinedByString:@"\n"];
    return self;
}

- (void)drawRect:(NSRect)dirtyRect {
    CGFloat y = NSHeight(self.bounds) - 6 - hintRow;
    for (NSArray<NSString *> *item in _items) {
        [item.firstObject drawAtPoint:NSMakePoint(hintPadding, y + 1) withAttributes:_style];
        [item.lastObject drawAtPoint:NSMakePoint(labelOffset, y + 1) withAttributes:_style];
        y -= hintRow;
    }
}
@end

// Move two solid lines together at the cursor hotspot. No full-screen bitmap
// or per-event drawing is needed, even when the cursor reaches a screen edge.
static NSView *crosshairView(NSView *parent) {
    NSView *view = overlayPart(parent, 0);
    [view setFrameSize:NSMakeSize(1, 1)];
    view.clipsToBounds = NO;
    view.layer.masksToBounds = NO;

    const CGFloat gray = 119. / 255.;
    NSColor *color = [NSColor colorWithSRGBRed:gray green:gray blue:gray alpha:1];
    CALayer *horizontal = [CALayer layer];
    CALayer *vertical = [CALayer layer];
    horizontal.frame = CGRectInset(view.bounds, -NSWidth(parent.bounds), 0);
    vertical.frame = CGRectInset(view.bounds, 0, -NSHeight(parent.bounds));
    horizontal.backgroundColor = vertical.backgroundColor = color.CGColor;
    [view.layer addSublayer:horizontal];
    [view.layer addSublayer:vertical];
    return view;
}

@implementation SRRegionView {
    NSArray<NSValue *> *_windows;
    NSView *_top, *_bottom, *_left, *_right, *_outline;
    NSView *_crosshair;
    NSTextField *_dimensions;
    NSView *_shortcuts;
    NSRect _shortcutHome, _shortcutRaised;
    NSPoint _anchor;
    BOOL _pressed;
    BOOL _didDrag;
    CGRect _region;
}

- (instancetype)initWithFrame:(NSRect)frame windows:(NSArray<NSValue *> *)windows {
    self = [super initWithFrame:frame];
    if (!self) return nil;
    _windows = [windows copy];
    self.wantsLayer = YES;
    _top = overlayPart(self, 0.36);
    _bottom = overlayPart(self, 0.36);
    _left = overlayPart(self, 0.36);
    _right = overlayPart(self, 0.36);
    // One alpha step keeps the clear area receptive to mouse clicks.
    _outline = overlayPart(self, 1. / 255.);
    _outline.layer.borderWidth = 1;
    _outline.layer.borderColor = [NSColor colorWithSRGBRed:0.19 green:0.57 blue:1 alpha:1].CGColor;
    _dimensions = [NSTextField labelWithString:@""];
    _dimensions.font = [NSFont monospacedDigitSystemFontOfSize:12 weight:NSFontWeightMedium];
    _dimensions.textColor = NSColor.whiteColor;
    _dimensions.alignment = NSTextAlignmentCenter;
    _dimensions.backgroundColor = [NSColor colorWithWhite:0.08 alpha:0.88];
    _dimensions.drawsBackground = YES;
    [self addSubview:_dimensions];
    // Near the top edge the dimensions can be inside the hovered window.
    _crosshair = crosshairView(self);
    _shortcuts = [[SRPickerShortcuts alloc] initWithScreenBounds:self.bounds];
    _shortcutHome = _shortcuts.frame;
    _shortcutRaised = _shortcutHome;
    _shortcutRaised.origin.y = MAX(4, NSMinY(_shortcutHome) - NSHeight(_shortcutHome) - 28);
    [self addSubview:_shortcuts];
    [self addTrackingArea:[[NSTrackingArea alloc] initWithRect:NSZeroRect
        options:NSTrackingMouseEnteredAndExited | NSTrackingMouseMoved |
                NSTrackingActiveAlways | NSTrackingInVisibleRect
        owner:self userInfo:nil]];
    [self showRegion:CGRectNull];
    return self;
}

// NSView does the window-to-local flip, including on displays with negative origins.
- (BOOL)isFlipped { return YES; }
- (BOOL)acceptsFirstResponder { return YES; }
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (BOOL)needsPanelToBecomeKey { return YES; }
- (NSView *)hitTest:(NSPoint)point { return self; }

- (void)resetCursorRects {
    // The guides are the cursor. Limit the transparent cursor to this view so
    // AppKit restores the normal pointer on exit, cancellation or close.
    NSImage *blank = [NSImage imageWithSize:NSMakeSize(1, 1) flipped:NO drawingHandler:^BOOL(NSRect rect) {
        [NSColor.clearColor setFill];
        NSRectFill(rect);
        return YES;
    }];
    [self addCursorRect:self.bounds cursor:[[NSCursor alloc] initWithImage:blank hotSpot:NSZeroPoint]];
}

- (void)showRegion:(CGRect)region {
    if (CGRectEqualToRect(region, _region)) return;
    _region = region;
    BOOL empty = CGRectIsEmpty(region);
    CGFloat w = NSWidth(self.bounds), h = NSHeight(self.bounds);
    _top.frame = empty ? self.bounds : NSMakeRect(0, 0, w, NSMinY(region));
    _bottom.hidden = _left.hidden = _right.hidden = _outline.hidden = _dimensions.hidden = empty;
    if (empty) return;
    _bottom.frame = NSMakeRect(0, NSMaxY(region), w, h - NSMaxY(region));
    _left.frame = NSMakeRect(0, NSMinY(region), NSMinX(region), NSHeight(region));
    _right.frame = NSMakeRect(NSMaxX(region), NSMinY(region), w - NSMaxX(region), NSHeight(region));
    _outline.frame = region;

    NSRect pixels = NSIntegralRect([self convertRectToBacking:region]);
    _dimensions.stringValue = [NSString stringWithFormat:@"%.0f × %.0f", NSWidth(pixels), NSHeight(pixels)];
    NSSize label = _dimensions.intrinsicContentSize;
    label.width = MIN(w, label.width + 14);
    CGFloat x = MIN(NSMinX(region), w - label.width);
    CGFloat y = NSMinY(region) - label.height - 5;
    if (y < 0) y = MIN(NSMinY(region) + 5, h - label.height);
    // A small selection in the lower-left corner still needs a readable size.
    if (!_shortcuts.hidden && x < NSMaxX(_shortcutHome) + 5) {
        y = MIN(y, MAX(0, NSMinY(_shortcutRaised) - label.height - 5));
    }
    _dimensions.frame = (NSRect){NSMakePoint(x, y), label};
}

- (void)moveCrosshair:(NSPoint)point {
    // Test the original location, not the moved strip, to avoid oscillation.
    BOOL near = NSPointInRect(point, NSInsetRect(_shortcutHome, -12, -12));
    NSRect hints = near ? _shortcutRaised : _shortcutHome;
    if (!NSEqualRects(_shortcuts.frame, hints)) [_shortcuts setFrameOrigin:hints.origin];
    _crosshair.hidden = !NSPointInRect(point, self.bounds);
    if (_crosshair.hidden) return;
    [_crosshair setFrameOrigin:point];
}

- (void)hoverAt:(NSPoint)point {
    [self moveCrosshair:point];
    for (NSValue *window in _windows) {
        CGRect clipped = CGRectIntersection(self.bounds, window.rectValue);
        if (CGRectContainsPoint(clipped, point)) {
            [self showRegion:clipped];
            return;
        }
    }
    [self showRegion:CGRectNull];
}

- (void)mouseMoved:(NSEvent *)event {
    if (!_pressed) [self hoverAt:[self convertPoint:event.locationInWindow fromView:nil]];
}

- (void)mouseEntered:(NSEvent *)event { [self mouseMoved:event]; }

- (void)mouseExited:(NSEvent *)event {
    _crosshair.hidden = YES;
    [_shortcuts setFrameOrigin:_shortcutHome.origin];
    if (!_pressed) [self showRegion:CGRectNull];
}

- (void)mouseDown:(NSEvent *)event {
    _pressed = YES;
    _didDrag = NO;
    _anchor = [self convertPoint:event.locationInWindow fromView:nil];
    [self hoverAt:_anchor];
}

- (void)mouseDragged:(NSEvent *)event {
    if (!_pressed) return;
    NSPoint end = [self convertPoint:event.locationInWindow fromView:nil];
    // Only a stationary click may use the window highlighted on mouse-down.
    // Returning to the anchor after moving must leave an empty selection.
    if (!_didDrag) {
        if (NSEqualPoints(_anchor, end)) return;
        _didDrag = YES;
    }
    [self moveCrosshair:end];
    CGRect drag = CGRectMake(_anchor.x, _anchor.y, end.x - _anchor.x, end.y - _anchor.y);
    [self showRegion:CGRectIntersection(self.bounds, CGRectStandardize(drag))];
}

- (void)mouseUp:(NSEvent *)event {
    if (!_pressed) return;
    // The final location can differ from the last coalesced drag event.
    [self mouseDragged:event];
    _pressed = NO;
    // An empty click or a zero-area drag must never fall back to the display.
    if (!CGRectIsEmpty(_region)) [(SRSelectionPanel *)self.window finish:_region];
}

- (void)rightMouseDown:(NSEvent *)event { [self cancelOperation:nil]; }
- (void)cancelOperation:(id)sender { [(SRSelectionPanel *)self.window finish:CGRectNull]; }

- (BOOL)performKeyEquivalent:(NSEvent *)event {
    NSEventModifierFlags modifiers = NSEventModifierFlagCommand | NSEventModifierFlagOption |
        NSEventModifierFlagControl | NSEventModifierFlagShift;
    if ((event.modifierFlags & modifiers) == NSEventModifierFlagCommand &&
        [event.charactersIgnoringModifiers.lowercaseString isEqualToString:@"a"]) {
        if (!event.isARepeat) [(SRSelectionPanel *)self.window finish:self.bounds];
        return YES;
    }
    return [super performKeyEquivalent:event];
}

- (void)keyDown:(NSEvent *)event {
    if (event.isARepeat) return;
    switch (event.keyCode) {
        case kVK_Escape: [self cancelOperation:nil]; break;
        case kVK_Return:
        case kVK_ANSI_KeypadEnter:
            if (!_pressed && !CGRectIsEmpty(_region)) [(SRSelectionPanel *)self.window finish:_region];
            break;
        default: [super keyDown:event]; break;
    }
}
@end

static SRSelectionPanel *activePanel;
static SRSelectionPanel *waitingOCR;
static void (^pickerObserver)(NSTimeInterval);

void SRMeasurePickerOnly(void (^observer)(NSTimeInterval)) {
    NSCAssert(NSThread.isMainThread, @"Picker diagnostics require the main thread");
    pickerObserver = [observer copy];
}

bool SRIsMeasuringPickerOnly(void) { return pickerObserver != nil; }

@implementation SRSelectionPanel {
    void (^_completion)(CGRect);
    NSTimeInterval _presentedAt;
}

- (instancetype)initWithFrame:(NSRect)frame {
    self = [super initWithContentRect:frame
        styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
        backing:NSBackingStoreBuffered defer:NO];
    if (!self) return nil;
    self.releasedWhenClosed = NO;
    self.hidesOnDeactivate = NO;
    self.opaque = NO;
    self.hasShadow = NO;
    self.backgroundColor = NSColor.clearColor;
    self.acceptsMouseMovedEvents = YES;
    self.level = NSPopUpMenuWindowLevel;
    self.animationBehavior = NSWindowAnimationBehaviorNone;
    self.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
        NSWindowCollectionBehaviorFullScreenAuxiliary |
        NSWindowCollectionBehaviorCanJoinAllApplications |
        NSWindowCollectionBehaviorIgnoresCycle;
    return self;
}

- (BOOL)canBecomeKeyWindow { return YES; }
- (BOOL)canBecomeMainWindow { return NO; }

- (void)beginWithWindows:(NSArray<NSValue *> *)windows completion:(void (^)(CGRect))completion {
    if (activePanel) {
        completion(CGRectNull);
        return;
    }
    activePanel = self;
    _completion = [completion copy];
    SRRegionView *view = [[SRRegionView alloc] initWithFrame:self.contentView.bounds windows:windows];
    self.contentView = view;
    [view hoverAt:[view convertPoint:self.mouseLocationOutsideOfEventStream fromView:nil]];
    [self makeFirstResponder:view];
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    [center addObserver:self selector:@selector(cancel:) name:NSApplicationDidChangeScreenParametersNotification
                object:nil];
    [center addObserver:self selector:@selector(cancel:) name:NSWindowDidResignKeyNotification object:self];
    [self makeKeyAndOrderFront:nil];
    if (!self.visible) [self finish:CGRectNull];
    else if (pickerObserver) dispatch_async(dispatch_get_main_queue(), ^{ [self checkPresentation]; });
}

// The overlay is layer-backed. Observe its first visible presentation tree
// without forcing a redraw. Only the time-limited diagnostic process polls.
- (void)checkPresentation {
    if (self != activePanel) return;
    if (!self.visible || !(self.occlusionState & NSWindowOcclusionStateVisible) ||
        !self.contentView.layer.presentationLayer) {
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_MSEC),
                       dispatch_get_main_queue(), ^{ [self checkPresentation]; });
        return;
    }
    NSTimeInterval presentedAt = GetCurrentEventTime();
    // Leave the panel on screen briefly, outside the measured interval.
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 100 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
        self->_presentedAt = presentedAt;
        [self finish:CGRectNull];
    });
}

- (void)cancel:(NSNotification *)notification { [self finish:CGRectNull]; }

// Reuse the picker so Escape stays local while Vision is running. The
// capture filter excludes this panel along with the rest of our controls.
- (void)waitForRecognition {
    waitingOCR = self;
    self.ignoresMouseEvents = YES;
    self.acceptsMouseMovedEvents = NO;
    NSTextField *label = [NSTextField labelWithString:@"正在识别    Esc 取消"];
    label.textColor = NSColor.whiteColor;
    [label sizeToFit];
    NSRect frame = NSInsetRect(label.frame, -12, -7);
    frame.origin = NSMakePoint(NSMinX(self.frame) + 16, NSMinY(self.frame) + 16);
    NSView *view = [[NSView alloc] initWithFrame:(NSRect){NSZeroPoint, frame.size}];
    view.wantsLayer = YES;
    view.layer.backgroundColor = [NSColor colorWithWhite:0.1 alpha:0.86].CGColor;
    view.layer.cornerRadius = 5;
    [label setFrameOrigin:NSMakePoint(12, 7)];
    [view addSubview:label];
    [self makeFirstResponder:self];
    self.contentView = view;
    [self setFrame:frame display:YES];
}

- (void)sendEvent:(NSEvent *)event {
    if (self == waitingOCR && event.type == NSEventTypeKeyDown && event.keyCode == kVK_Escape) {
        if (!_waitCancelled && !event.isARepeat && self.keyWindow) {
            _waitCancelled = YES;
            [self orderOut:nil];
            sr_dialog_done(self.ocrToken, SRDialogOCR, NULL);
        }
        return;
    }
    [super sendEvent:event];
}

- (BOOL)finish:(CGRect)region {
    if (self != activePanel || !_completion) return NO;
    void (^completion)(CGRect) = _completion;
    _completion = nil;
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    [center removeObserver:self name:NSApplicationDidChangeScreenParametersNotification object:nil];
    [center removeObserver:self name:NSWindowDidResignKeyNotification object:self];
    if (self.ocrToken && !CGRectIsEmpty(region) && !pickerObserver) {
        [self waitForRecognition];
    } else {
        [self orderOut:nil];
        [self close];
    }
    activePanel = nil;
    completion(pickerObserver ? CGRectNull : region);
    if (pickerObserver) pickerObserver(_presentedAt);
    return YES;
}
@end

bool sr_finish_ocr_wait(uint64_t token) {
    NSCAssert(NSThread.isMainThread, @"OCR progress belongs to the main thread");
    SRSelectionPanel *panel = waitingOCR;
    if (!panel || panel.ocrToken != token) return true;
    waitingOCR = nil;
    [panel orderOut:nil];
    [panel close];
    return !panel.waitCancelled;
}

void SRChooseRegion(NSScreen *screen, NSArray<NSValue *> *windows, uint64_t ocrToken,
                    void (^completion)(CGRect)) {
    NSCAssert(NSThread.isMainThread, @"Region selection requires the main thread");
    if (!screen || NSIsEmptyRect(screen.frame) || activePanel || waitingOCR) {
        completion(CGRectNull);
        return;
    }
    SRSelectionPanel *panel = [[SRSelectionPanel alloc] initWithFrame:screen.frame];
    panel.ocrToken = ocrToken;
    if (panel) [panel beginWithWindows:windows completion:completion];
    else completion(CGRectNull);
}

void SRCancelSelection(void) {
    NSCAssert(NSThread.isMainThread, @"Region selection requires the main thread");
    [activePanel finish:CGRectNull];
}

bool SRConfirmMeasuredRegion(bool full) {
    NSCAssert(NSThread.isMainThread, @"Region selection requires the main thread");
    SRSelectionPanel *panel = activePanel;
    if (!panel.visible) return false;
    NSRect bounds = panel.contentView.bounds;
    if (NSIsEmptyRect(bounds)) return false;
    NSRect center = NSInsetRect(bounds, NSWidth(bounds) * 0.2, NSHeight(bounds) * 0.2);
    return [panel finish:full ? bounds : center];
}
