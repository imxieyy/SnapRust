// Only display the live scroll region and its controls. Capture, stitching
// and the final decision to return to the editor belong to the caller.
#import "ScrollCapture.h"
#import "CaptureFocus.h"
#import "SnapRust.h"
#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#import <QuartzCore/QuartzCore.h>

typedef NS_ENUM(int, SRScrollStatus) {
    SRScrollInitial, SRScrollAppended, SRScrollMisaligned, SRScrollLimit, SRScrollFinishing
};

// Screen-local, top-down points to AppKit's global, bottom-up coordinates.
// Preserve the target display, including negative origins and Retina edges.
static NSRect scrollFrame(NSRect screen, const double rect[4]) {
    if (!rect || NSIsEmptyRect(screen)) return NSZeroRect;
    for (unsigned i = 0; i < 4; ++i) if (!isfinite(rect[i]) || rect[i] < 0) return NSZeroRect;
    if (rect[2] < 1 || rect[3] < 1 || rect[0] + rect[2] > NSWidth(screen) + 1e-6 ||
        rect[1] + rect[3] > NSHeight(screen) + 1e-6) return NSZeroRect;
    NSRect region = NSMakeRect(NSMinX(screen) + rect[0], NSMaxY(screen) - rect[1] - rect[3],
                               rect[2], rect[3]);
    return NSIntersectionRect(screen, NSIntegralRect(region));
}

static NSRect barFrame(NSRect region, NSRect visible) {
    const CGFloat gap = 8, width = 264, height = 40;
    NSRect work = NSInsetRect(visible, gap, gap);
    if (NSWidth(work) < width || NSHeight(work) < height) return NSZeroRect;
    CGFloat right = NSMaxX(work) - width, top = NSMaxY(work) - height;
    CGFloat x = MIN(right, MAX(NSMinX(work), NSMaxX(region) - width));
    CGFloat y = MIN(top, MAX(NSMinY(work), NSMaxY(region) - height));
    if (NSMinY(region) - gap - height >= NSMinY(work)) y = NSMinY(region) - gap - height;
    else if (NSMaxY(region) + gap <= top) y = NSMaxY(region) + gap;
    else if (NSMaxX(region) + gap <= right) x = NSMaxX(region) + gap;
    else if (NSMinX(region) - gap - width >= NSMinX(work)) x = NSMinX(region) - gap - width;
    else {
        // A full-display capture has no outside space. Keep the center clear.
        x = MAX(NSMinX(work), x - gap);
        y = MAX(NSMinY(work), y - gap);
    }
    // A selection can include the menu bar or Dock, outside visibleFrame.
    x = MIN(right, MAX(NSMinX(work), x));
    y = MIN(top, MAX(NSMinY(work), y));
    return NSMakeRect(x, y, width, height);
}

// Four thin, mouse-transparent windows avoid a display-sized backing store.
// Only the separate toolbar accepts clicks. No scroll monitor or event tap.
@interface SRScrollPanel : NSPanel
- (instancetype)initWithFrame:(NSRect)frame;
@end

@implementation SRScrollPanel
- (instancetype)initWithFrame:(NSRect)frame {
    self = [super initWithContentRect:frame
        styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
        backing:NSBackingStoreBuffered defer:NO];
    if (!self) return nil;
    self.releasedWhenClosed = NO;
    self.opaque = NO;
    self.backgroundColor = [NSColor colorWithSRGBRed:0.19 green:0.57 blue:1 alpha:1];
    self.hasShadow = NO;
    self.ignoresMouseEvents = YES;
    self.hidesOnDeactivate = NO;
    self.animationBehavior = NSWindowAnimationBehaviorNone;
    self.level = NSPopUpMenuWindowLevel;
    self.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
        NSWindowCollectionBehaviorFullScreenAuxiliary |
        NSWindowCollectionBehaviorCanJoinAllApplications |
        NSWindowCollectionBehaviorIgnoresCycle;
    return self;
}
- (BOOL)canBecomeMainWindow { return NO; }
- (BOOL)canBecomeKeyWindow { return !self.ignoresMouseEvents; }
@end

static NSArray<SRScrollPanel *> *borderPanels(NSRect r) {
    CGFloat line = MIN(2, MIN(NSWidth(r), NSHeight(r)));
    return @[
        [[SRScrollPanel alloc] initWithFrame:NSMakeRect(NSMinX(r), NSMinY(r), NSWidth(r), line)],
        [[SRScrollPanel alloc] initWithFrame:NSMakeRect(NSMinX(r), NSMaxY(r) - line, NSWidth(r), line)],
        [[SRScrollPanel alloc] initWithFrame:NSMakeRect(NSMinX(r), NSMinY(r), line, NSHeight(r))],
        [[SRScrollPanel alloc] initWithFrame:NSMakeRect(NSMaxX(r) - line, NSMinY(r), line, NSHeight(r))]
    ];
}

// The user may have clicked the page to focus its scrolling container.
// A subsequent click on the toolbar must also perform the requested action.
@interface SRScrollButton : NSButton
@end
@implementation SRScrollButton
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
@end

@interface SRScrollBar : SRScrollPanel
@property (nonatomic, readonly) uint64_t token;
- (void)begin:(uint64_t)token editor:(NSView *)editor region:(NSRect)region display:(uint32_t)display;
- (BOOL)canCaptureDisplay:(uint32_t)display screen:(CGRect)screen;
- (void)updateHeight:(uint32_t)height status:(SRScrollStatus)status;
- (void)end;
@end

static SRScrollBar *activeBar;

@implementation SRScrollBar {
    __weak NSView *_editor;
    __weak NSWindow *_source;
    NSRect _sourceFrame;
    NSInteger _targetWindow;
    uint32_t _height;
    CFTimeInterval _lastFocusRepair;
    uint32_t _display;
    CGRect _screenBounds;
    NSArray<SRScrollPanel *> *_edges;
    NSTextField *_hint, *_heightLabel;
    NSButton *_finish, *_cancel;
    BOOL _sourceHidden, _locked, _cancelled, _ending;
}

- (NSButton *)button:(NSString *)symbol hint:(NSString *)hint x:(CGFloat)x action:(SEL)action {
    NSImage *image = [NSImage imageWithSystemSymbolName:symbol accessibilityDescription:hint];
    NSButton *button = [SRScrollButton buttonWithImage:image target:self action:action];
    button.frame = NSMakeRect(x, 6, 28, 28);
    button.toolTip = hint;
    button.bordered = NO;
    button.refusesFirstResponder = YES;
    button.contentTintColor = NSColor.whiteColor;
    [self.contentView addSubview:button];
    return button;
}

- (void)buildControls {
    self.ignoresMouseEvents = NO;
    self.allowsToolTipsWhenApplicationIsInactive = YES;
    self.hasShadow = YES;
    self.backgroundColor = NSColor.clearColor;
    self.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    NSView *bar = self.contentView;
    bar.wantsLayer = YES;
    bar.layer.cornerRadius = 10;
    bar.layer.backgroundColor = [NSColor colorWithWhite:0.15 alpha:0.97].CGColor;
    bar.layer.borderWidth = 1;
    bar.layer.borderColor = [NSColor colorWithWhite:1 alpha:0.16].CGColor;

    _hint = [NSTextField labelWithString:@""];
    _hint.frame = NSMakeRect(10, 11, 90, 18);
    _hint.font = [NSFont systemFontOfSize:12 weight:NSFontWeightMedium];
    [bar addSubview:_hint];
    _heightLabel = [NSTextField labelWithString:@""];
    _heightLabel.frame = NSMakeRect(100, 11, 92, 18);
    _heightLabel.alignment = NSTextAlignmentRight;
    _heightLabel.font = [NSFont monospacedDigitSystemFontOfSize:12 weight:NSFontWeightMedium];
    _heightLabel.textColor = NSColor.whiteColor;
    _heightLabel.toolTip = @"当前图片高度（像素），拼接成功后会增加";
    [bar addSubview:_heightLabel];

    _cancel = [self button:@"xmark" hint:@"取消长截图  Esc" x:198 action:@selector(cancelOperation:)];
    _finish = [self button:@"checkmark" hint:@"完成长截图  ↩" x:230 action:@selector(confirm:)];
    _finish.wantsLayer = YES;
    _finish.layer.cornerRadius = 6;
    _finish.layer.backgroundColor = [NSColor colorWithSRGBRed:0.13 green:0.41 blue:0.85 alpha:1].CGColor;
}

- (void)begin:(uint64_t)token editor:(NSView *)editor region:(NSRect)region display:(uint32_t)display {
    _token = token;
    _editor = editor;
    _source = editor.window;
    _sourceFrame = editor.window.frame;
    _display = display;
    _screenBounds = CGDisplayBounds(display);
    [self buildControls];
    [self updateHeight:0 status:SRScrollInitial];
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    [center addObserver:self selector:@selector(sourceClosing:) name:NSWindowWillCloseNotification
                object:_source];
    [center addObserver:self selector:@selector(sourceMoved:) name:NSWindowDidMoveNotification object:_source];
    [center addObserver:self selector:@selector(sourceMoved:) name:NSWindowDidResizeNotification object:_source];
    [center addObserver:self selector:@selector(screensChanged:)
                name:NSApplicationDidChangeScreenParametersNotification object:nil];
    [center addObserver:self selector:@selector(barResigned:)
                name:NSWindowDidResignKeyNotification object:self];

    // Wait for GPUI to release the editor borrow. Keep the window and its
    // original IOSurface intact; orderOut does not close or replace either.
    dispatch_async(dispatch_get_main_queue(), ^{
        if (activeBar != self || self->_ending) return;
        NSWindow *source = self->_source;
        if (!source.visible || self->_editor.window != source) {
            [self interrupt:NO];
            return;
        }
        self->_edges = borderPanels(region);
        // orderOut can return before WindowServer updates its hit test.
        // Resolve the document below the editor while both are still visible.
        NSPoint center = NSMakePoint(NSMidX(region), NSMidY(region));
        self->_targetWindow = [SRScrollPanel windowNumberAtPoint:center
                                belowWindowWithWindowNumber:source.windowNumber];
        self->_sourceHidden = YES;
        [source orderOut:nil];
        if (activeBar != self || self->_ending) return;
        for (NSWindow *edge in self->_edges) [edge orderFrontRegardless];
        [self makeKeyAndOrderFront:nil];
        if (!self.visible || source.visible) [self interrupt:YES];
        else SRProtectCaptureFocus(self);
    });
}

// A click at the bottom of the document may not produce another frame.
// Wait for the click to finish without monitoring mouse or keyboard events.
- (void)barResigned:(NSNotification *)note {
    if (_ending || _cancelled || activeBar != self) return;
    pid_t front = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
    int64_t delay = NSEvent.pressedMouseButtons ? 150 * NSEC_PER_MSEC : 0;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, delay), dispatch_get_main_queue(), ^{
        if (front && front == NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier)
            [self recoverOverDocument];
    });
}

- (void)recoverOverDocument {
    if (activeBar != self || _ending || _cancelled || !self.visible || self.keyWindow ||
        !_sourceHidden || !_source || _source.visible || NSApp.keyWindow || NSApp.modalWindow ||
        NSEvent.pressedMouseButtons || !self.onActiveSpace) return;
    if (_targetWindow <= 0 || CACurrentMediaTime() - _lastFocusRepair < 0.25 ||
        [SRScrollPanel windowNumberAtPoint:NSEvent.mouseLocation belowWindowWithWindowNumber:0] != _targetWindow)
        return;
    _lastFocusRepair = CACurrentMediaTime();
    [self makeKeyAndOrderFront:nil];
}

// Keep AppKit and Quartz coordinates separate. Hidden windows can lose
// their NSScreen, so retain the start geometry, not a screen object.
- (BOOL)canCaptureDisplay:(uint32_t)display screen:(CGRect)screen {
    NSWindow *source = _source;
    if (!_sourceHidden || _ending || _cancelled || !self.visible || !source || source.visible ||
        _editor.window != source || !NSEqualRects(source.frame, _sourceFrame)) return NO;
    if (display != _display || CGRectIsEmpty(screen) || !CGRectEqualToRect(screen, _screenBounds) ||
        !CGRectEqualToRect(screen, CGDisplayBounds(display))) return NO;
    for (NSWindow *edge in _edges) if (!edge.visible) return NO;
    return _edges.count == 4;
}

- (void)updateHeight:(uint32_t)height status:(SRScrollStatus)status {
    if (_ending || _cancelled || (_locked && status != SRScrollFinishing)) return;
    switch (status) {
        case SRScrollInitial: _hint.stringValue = @"向下滚动"; break;
        case SRScrollAppended: _hint.stringValue = @"继续向下滚动"; break;
        case SRScrollMisaligned: _hint.stringValue = @"未对齐，请回滚"; break;
        case SRScrollLimit: _hint.stringValue = @"已达长度上限"; break;
        case SRScrollFinishing: _hint.stringValue = @"正在完成…"; break;
        default: return;
    }
    _hint.textColor = status == SRScrollMisaligned || status == SRScrollLimit
        ? NSColor.systemOrangeColor : NSColor.whiteColor;
    _hint.toolTip = status == SRScrollMisaligned ? @"向上滚回上次拼接的位置，再缓慢向下滚动" : _hint.stringValue;
    _heightLabel.stringValue = [NSString stringWithFormat:@"高度 %u px", height];
    if (height > _height && (status == SRScrollAppended || status == SRScrollLimit))
        [self recoverOverDocument];
    _height = height;
    if (status == SRScrollFinishing) [self lockControls];
}

- (void)lockControls {
    _locked = YES;
    _finish.enabled = NO;
    _cancel.enabled = !_cancelled;
}

- (void)requestFinish:(BOOL)finish {
    // A submitted Finish still has a final frame and conversion in flight.
    // Let a single Cancel supersede it until Rust commits the result.
    if (_cancelled || (finish && _locked) || _ending || activeBar != self || !self.visible) return;
    _cancelled = !finish;
    [self lockControls];
    sr_scroll_action(_token, finish);
}

- (void)confirm:(id)sender { [self requestFinish:YES]; }
- (void)cancelOperation:(id)sender { [self requestFinish:NO]; }

// Key events local to this nonactivating panel only. Scroll and typing
// in another application must continue to reach that application.
- (void)sendEvent:(NSEvent *)event {
    if (event.type == NSEventTypeKeyDown) {
        BOOL done = event.keyCode == kVK_Return || event.keyCode == kVK_ANSI_KeypadEnter;
        if (done || event.keyCode == kVK_Escape) {
            NSEventModifierFlags modifiers = NSEventModifierFlagCommand | NSEventModifierFlagOption |
                NSEventModifierFlagControl | NSEventModifierFlagShift;
            if (self.keyWindow && !event.isARepeat && !(event.modifierFlags & modifiers))
                [self requestFinish:done];
            return;
        }
    }
    [super sendEvent:event];
}

- (void)sourceClosing:(NSNotification *)note { [self interrupt:NO]; }
- (void)screensChanged:(NSNotification *)note { [self interrupt:YES]; }
- (void)sourceMoved:(NSNotification *)note {
    if (!NSEqualRects(_source.frame, _sourceFrame)) [self interrupt:YES];
}

- (void)interrupt:(BOOL)restore {
    if (activeBar != self) return;
    // A click on Finish locks the buttons but still allows a final frame.
    // An interruption must revoke that request before the session ends.
    BOOL notify = !_cancelled && !_ending;
    _cancelled = YES;
    if (notify && restore) sr_scroll_interrupted(_token);
    else if (notify) sr_scroll_action(_token, false);
    // A display notification can arrive during a GPUI update. Revoke any
    // pending read now, then return focus outside the notification stack.
    // Closing the source must also revoke a previously queued restoration.
    if (restore) [self end];
    else [self restoreEditor:NO];
}

- (void)restoreEditor:(BOOL)restore {
    if (activeBar != self) return;
    [NSNotificationCenter.defaultCenter removeObserver:self];
    for (NSWindow *edge in _edges) [edge close];
    _edges = nil;
    [self close];
    NSView *editor = _editor;
    NSWindow *source = _source;
    if (restore && _sourceHidden && source && editor.window == source) {
        [source makeFirstResponder:editor];
        [editor setNeedsDisplay:YES];
        [source displayIfNeeded];
        [source makeKeyAndOrderFront:nil];
        SRProtectCaptureFocus(source);
    }
    activeBar = nil;
}

- (void)end {
    if (_ending) return;
    _ending = YES;
    dispatch_async(dispatch_get_main_queue(), ^{ [self restoreEditor:YES]; });
}
@end

bool sr_scroll_begin(void *view, uint64_t session, uint32_t display, const double rect[4]) {
    NSCAssert(NSThread.isMainThread, @"Scroll controls require the main thread");
    NSView *editor = (__bridge NSView *)view;
    if (activeBar || !session || !display || !editor.window.visible || editor.window.attachedSheet) return false;
    NSScreen *screen = editor.window.screen;
    if ([screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue] != display) return false;
    NSRect region = scrollFrame(screen.frame, rect);
    if (NSIsEmptyRect(region)) return false;
    NSRect frame = barFrame(region, screen.visibleFrame);
    if (NSIsEmptyRect(frame)) return false;
    activeBar = [[SRScrollBar alloc] initWithFrame:frame];
    [activeBar begin:session editor:editor region:region display:display];
    return activeBar != nil;
}

bool SRScrollCanCapture(uint64_t token, uint32_t display, CGRect screen) {
    NSCAssert(NSThread.isMainThread, @"Scroll capture validation requires the main thread");
    return token && token == activeBar.token && [activeBar canCaptureDisplay:display screen:screen];
}

void sr_scroll_update(uint64_t session, uint32_t height, int status) {
    NSCAssert(NSThread.isMainThread, @"Scroll controls require the main thread");
    if (session && session == activeBar.token) [activeBar updateHeight:height status:status];
}

void sr_scroll_end(uint64_t session) {
    NSCAssert(NSThread.isMainThread, @"Scroll controls require the main thread");
    if (session && session == activeBar.token) [activeBar end];
}
