#import "PinView.h"
#import "MenuItem.h"
#import "PinController.h"
#import <Carbon/Carbon.h>

NSScreen *SRCurrentScreen(void) {
    NSPoint mouse = NSEvent.mouseLocation;
    for (NSScreen *screen in NSScreen.screens) {
        if (NSPointInRect(mouse, screen.frame)) return screen;
    }
    return NSScreen.mainScreen;
}

// AppKit rounds window bounds to whole points. Retain the exact image rectangle
// within an enclosing transparent panel, including half-point Retina edges.
static NSRect SRImageRect(NSRect frame) {
    NSRect panel = NSIntegralRect(frame);
    return NSOffsetRect(frame, -NSMinX(panel), -NSMinY(panel));
}

// Keep a draggable corner reachable. Prefer the smallest correction across
// all displays, including screens to the left of or below the primary screen.
static NSRect SRReachableFrame(NSRect frame) {
    NSRect best = frame;
    CGFloat distance = CGFLOAT_MAX;
    for (NSScreen *screen in NSScreen.screens) {
        NSRect area = screen.visibleFrame;
        if (NSIsEmptyRect(area)) continue;
        CGFloat w = MIN(48, MIN(NSWidth(frame), NSWidth(area)));
        CGFloat h = MIN(48, MIN(NSHeight(frame), NSHeight(area)));
        CGFloat x = MIN(NSMaxX(area) - w, MAX(NSMinX(area) + w - NSWidth(frame), NSMinX(frame)));
        CGFloat y = MIN(NSMaxY(area) - h, MAX(NSMinY(area) + h - NSHeight(frame), NSMinY(frame)));
        CGFloat delta = hypot(x - NSMinX(frame), y - NSMinY(frame));
        if (delta == 0) return frame;
        if (delta < distance) {
            distance = delta;
            best.origin = NSMakePoint(x, y);
        }
    }
    return best;
}

// A pending focus handoff must not take Esc from an editor, OCR sheet or
// native save panel on another display.
static BOOL SRPinFocusBlocked(void) {
    if (NSApp.modalWindow) return YES;
    for (NSWindow *window in NSApp.windows) {
        if (window.visible && (window.attachedSheet || window.sheetParent ||
            window.level == NSPopUpMenuWindowLevel || [window isKindOfClass:NSSavePanel.class]))
            return YES;
    }
    return NO;
}

@implementation SRReferencePanel

- (instancetype)initWithFrame:(NSRect)frame {
    self = [super initWithContentRect:frame
        styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
        backing:NSBackingStoreBuffered defer:NO];
    if (!self) return nil;
    self.releasedWhenClosed = NO;
    self.opaque = NO;
    self.backgroundColor = NSColor.clearColor;
    self.hidesOnDeactivate = NO;
    self.level = NSFloatingWindowLevel;
    self.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
        NSWindowCollectionBehaviorFullScreenAuxiliary |
        NSWindowCollectionBehaviorCanJoinAllApplications |
        NSWindowCollectionBehaviorIgnoresCycle;
    self.animationBehavior = NSWindowAnimationBehaviorNone;
    return self;
}

// Toasts share the floating panel style but must never receive keyboard input.
- (BOOL)canBecomeKeyWindow {
    return [self.contentView isKindOfClass:SRPinView.class] && !SRPinFocusBlocked();
}
- (BOOL)canBecomeMainWindow { return NO; }
@end

NSVisualEffectView *SRPinHUD(NSRect bounds) {
    NSVisualEffectView *hud = [[NSVisualEffectView alloc] initWithFrame:bounds];
    hud.material = NSVisualEffectMaterialHUDWindow;
    hud.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    hud.state = NSVisualEffectStateActive;
    hud.wantsLayer = YES;
    hud.layer.cornerRadius = 9;
    hud.layer.masksToBounds = YES;
    return hud;
}

@implementation SRPinView {
    __weak SRPinController *_controller;
    CGImageRef _image;
    NSSize _original;
    NSRect _imageRect;
    NSPoint _dragStart;
    NSPoint _dragOrigin;
    NSView *_tools;
    BOOL _hovering;
}

- (instancetype)initWithImage:(CGImageRef)image frame:(NSRect)frame
                  controller:(SRPinController *)controller {
    self = [super initWithFrame:(NSRect){NSZeroPoint, NSIntegralRect(frame).size}];
    if (!self) return nil;
    _controller = controller;
    _image = CGImageRetain(image);
    _original = frame.size;
    _imageRect = SRImageRect(frame);
    self.toolTip = @"拖动移动 · 滚动缩放 · ⌥ 滚动调透明度 · 双击还原 · Esc 关闭 · 右键更多";
    [self addTrackingArea:[[NSTrackingArea alloc] initWithRect:NSZeroRect
        options:NSTrackingMouseEnteredAndExited | NSTrackingActiveAlways | NSTrackingInVisibleRect
        owner:self userInfo:nil]];
    return self;
}

- (void)dealloc { CGImageRelease(_image); }

// Create the hidden hover controls only when the pointer first enters.
// Small strips still expose every command through the context menu.
- (void)installTools {
    _tools = SRPinHUD(NSMakeRect(0, 0, 90, 32));
    _tools.hidden = YES;
    [self addSubview:_tools];
    [self addTool:@"doc.on.doc" label:@"复制原图 (⌘C)" action:@selector(copyPin:)];
    [self addTool:@"ellipsis.circle" label:@"更多操作" action:@selector(showMenu:)];
    [self addTool:@"xmark" label:@"关闭贴图 (Esc)" action:@selector(closePin:)];
}

- (void)addTool:(NSString *)symbol label:(NSString *)label action:(SEL)action {
    NSImage *icon = [NSImage imageWithSystemSymbolName:symbol accessibilityDescription:label];
    NSButton *button = [NSButton buttonWithImage:icon target:self action:action];
    button.frame = NSMakeRect(3 + 28 * _tools.subviews.count, 2, 28, 28);
    button.bordered = NO;
    button.refusesFirstResponder = YES;
    button.toolTip = label;
    [_tools addSubview:button];
}

- (void)layout {
    [super layout];
    BOOL visible = _hovering && NSWidth(self.bounds) >= 102 && NSHeight(self.bounds) >= 44;
    if (visible && !_tools) [self installTools];
    [_tools setFrameOrigin:NSMakePoint(NSWidth(self.bounds) - 96, NSHeight(self.bounds) - 38)];
    _tools.hidden = !visible;
}

- (void)drawRect:(NSRect)dirtyRect {
    CGContextRef context = NSGraphicsContext.currentContext.CGContext;
    CGContextClearRect(context, self.bounds);
    CGContextSetInterpolationQuality(context, kCGInterpolationHigh);
    CGContextDrawImage(context, _imageRect, _image);
    _hasDrawnImage = YES;
}

- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (BOOL)acceptsFirstResponder { return YES; }
- (BOOL)needsPanelToBecomeKey { return YES; }

// AppKit delivers keys only to this view while its nonactivating panel has
// focus. No global Escape registration, event monitor or input permission.
- (BOOL)handlePinShortcut:(NSEvent *)event {
    NSEventModifierFlags modifiers = NSEventModifierFlagCommand | NSEventModifierFlagControl |
        NSEventModifierFlagOption | NSEventModifierFlagShift;
    NSWindow *panel = self.window;
    if ((event.modifierFlags & modifiers) != NSEventModifierFlagCommand ||
        !panel.visible || !panel.keyWindow || panel.firstResponder != self ||
        !panel.canBecomeKeyWindow) return NO;
    NSString *key = event.charactersIgnoringModifiers.lowercaseString;
    if ([key isEqualToString:@"c"]) {
        if (!event.isARepeat) [self copyPin:nil];
    } else if ([key isEqualToString:@"s"]) {
        if (!event.isARepeat) [self savePin:nil];
    } else if ([key isEqualToString:@"0"]) {
        if (!event.isARepeat) [self resetPin:nil];
    } else {
        return NO;
    }
    return YES;
}

- (BOOL)performKeyEquivalent:(NSEvent *)event {
    return [self handlePinShortcut:event] || [super performKeyEquivalent:event];
}

- (void)keyDown:(NSEvent *)event {
    if ([self handlePinShortcut:event]) return;
    if (event.keyCode != kVK_Escape) {
        [super keyDown:event];
        return;
    }
    NSWindow *panel = self.window;
    NSEventModifierFlags modifiers = NSEventModifierFlagCommand | NSEventModifierFlagControl |
        NSEventModifierFlagOption | NSEventModifierFlagShift;
    if (event.isARepeat || (event.modifierFlags & modifiers) || !panel.visible ||
        !panel.keyWindow || panel.firstResponder != self || !panel.canBecomeKeyWindow) return;
    [_controller closePanel:panel];
}

- (void)mouseEntered:(NSEvent *)event {
    _hovering = YES;
    self.needsLayout = YES;
}

- (void)hideTools {
    _hovering = NO;
    _tools.hidden = YES;
}

- (void)mouseExited:(NSEvent *)event { [self hideTools]; }

- (void)mouseDown:(NSEvent *)event {
    [_controller focusPin:self.window];
    if (event.clickCount == 2) [self resetPin:nil];
    _dragStart = [self.window convertPointToScreen:event.locationInWindow];
    _dragOrigin = self.window.frame.origin;
}

- (void)mouseDragged:(NSEvent *)event {
    NSPoint cursor = [self.window convertPointToScreen:event.locationInWindow];
    NSRect frame = self.window.frame;
    frame.origin = NSMakePoint(_dragOrigin.x + cursor.x - _dragStart.x,
                               _dragOrigin.y + cursor.y - _dragStart.y);
    [self.window setFrameOrigin:SRReachableFrame(frame).origin];
}

- (CGFloat)scale { return NSWidth(_imageRect) / _original.width; }

- (CGFloat)boundedScale:(CGFloat)scale {
    // Bound the backing store even for a full Retina display at high magnification.
    NSSize screen = (self.window.screen ?: SRCurrentScreen()).frame.size;
    CGFloat fit = MIN(screen.width / _original.width, screen.height / _original.height);
    CGFloat maxScale = MAX(1, MIN(5, fit * 1.5));
    CGFloat minScale = MIN(1, MAX(0.1, 1 / MIN(_original.width, _original.height)));
    return MIN(maxScale, MAX(minScale, scale));
}

- (NSRect)imageFrame {
    NSPoint origin = self.window.frame.origin;
    return NSOffsetRect(_imageRect, origin.x, origin.y);
}

- (void)zoom:(CGFloat)scale anchor:(NSPoint)anchor {
    NSRect frame = self.imageFrame;
    scale = [self boundedScale:scale];
    CGFloat ratio = scale / self.scale;
    frame.origin.x = anchor.x + (frame.origin.x - anchor.x) * ratio;
    frame.origin.y = anchor.y + (frame.origin.y - anchor.y) * ratio;
    frame.size = NSMakeSize(_original.width * scale, _original.height * scale);
    // Keep sub-pixel precision between zoom steps so repeated zoom/reset
    // cycles do not move the image. Snap only when restoring the native size.
    if (scale == 1) {
        CGFloat backing = MAX(1, self.window.backingScaleFactor);
        frame.origin.x = round(frame.origin.x * backing) / backing;
        frame.origin.y = round(frame.origin.y * backing) / backing;
    }
    frame = SRReachableFrame(frame);
    _imageRect = SRImageRect(frame);
    self.needsDisplay = YES;
    [self.window setFrame:NSIntegralRect(frame) display:YES];
}

- (void)scrollWheel:(NSEvent *)event {
    if (event.momentumPhase != NSEventPhaseNone) return;
    CGFloat delta = event.scrollingDeltaY * (event.hasPreciseScrollingDeltas ? 0.008 : 0.10);
    if (event.modifierFlags & NSEventModifierFlagOption) {
        self.window.alphaValue = MIN(1, MAX(0.2, self.window.alphaValue + delta));
    } else {
        [self zoom:self.scale * exp(delta) anchor:NSEvent.mouseLocation];
    }
}

- (void)magnifyWithEvent:(NSEvent *)event {
    [self zoom:self.scale * (1 + event.magnification) anchor:NSEvent.mouseLocation];
}

- (void)scalePin:(NSMenuItem *)sender {
    NSRect frame = self.imageFrame;
    [self zoom:sender.tag / 100.0 anchor:NSMakePoint(NSMidX(frame), NSMidY(frame))];
}

- (void)alphaPin:(NSMenuItem *)sender { self.window.alphaValue = sender.tag / 100.0; }

- (void)resetPin:(id)sender {
    NSRect frame = self.imageFrame;
    [self zoom:1 anchor:NSMakePoint(NSMidX(frame), NSMidY(frame))];
    self.window.alphaValue = 1;
}

- (void)copyPin:(id)sender { [_controller exportImage:_image toURL:nil]; }

- (void)savePin:(id)sender { [_controller saveImage:_image]; }

- (void)closePin:(id)sender { [_controller closePanel:self.window]; }

- (void)showMenu:(NSButton *)button {
    [[self pinMenu] popUpMenuPositioningItem:nil atLocation:button.frame.origin inView:_tools];
}

- (NSMenu *)menuForEvent:(NSEvent *)event { return [self pinMenu]; }

- (NSMenu *)pinMenu {
    NSMenu *menu = [[NSMenu alloc] initWithTitle:@"贴图"];
    NSString *info = [NSString stringWithFormat:@"%zu × %zu 像素  ·  %.0f%%",
                      CGImageGetWidth(_image), CGImageGetHeight(_image), self.scale * 100];
    [menu addItem:[NSMenuItem sectionHeaderWithTitle:info]];
    SRAddMenuItem(menu, @"复制图片", @"doc.on.doc", self, @selector(copyPin:)).keyEquivalent = @"c";
    SRAddMenuItem(menu, @"另存为 PNG…", @"square.and.arrow.down", self, @selector(savePin:)).keyEquivalent = @"s";
    [menu addItem:NSMenuItem.separatorItem];
    NSMenu *sizes = [NSMenu new];
    for (NSNumber *value in @[@25, @50, @75, @100, @125, @150, @200, @300]) {
        CGFloat proposed = value.doubleValue / 100.0;
        if ([self boundedScale:proposed] != proposed) continue;
        NSMenuItem *item = SRAddMenuItem(sizes, [value.stringValue stringByAppendingString:@"%"],
                                  nil, self, @selector(scalePin:));
        item.tag = value.integerValue;
        item.state = item.tag == lround(self.scale * 100) ? NSControlStateValueOn : NSControlStateValueOff;
    }
    SRAddMenuItem(menu, @"显示大小", @"plus.magnifyingglass", nil, NULL).submenu = sizes;
    NSMenu *alpha = [NSMenu new];
    for (NSNumber *value in @[@25, @50, @75, @100]) {
        NSMenuItem *item = SRAddMenuItem(alpha, [value.stringValue stringByAppendingString:@"%"],
                                  nil, self, @selector(alphaPin:));
        item.tag = value.integerValue;
        item.state = item.tag == lround(self.window.alphaValue * 100) ? NSControlStateValueOn : NSControlStateValueOff;
    }
    SRAddMenuItem(menu, @"不透明度", @"circle.lefthalf.filled", nil, NULL).submenu = alpha;
    SRAddMenuItem(menu, @"还原大小和透明度", @"arrow.counterclockwise", self, @selector(resetPin:)).keyEquivalent = @"0";
    [menu addItem:NSMenuItem.separatorItem];
    SRAddMenuItem(menu, @"关闭贴图", @"xmark", self, @selector(closePin:));
    return menu;
}
@end

NSSet<NSNumber *> *SRVisiblePinWindowIDs(void) {
    NSCAssert(NSThread.isMainThread, @"Pin windows belong to the main thread");
    NSMutableSet<NSNumber *> *ids = [NSMutableSet set];
    for (NSWindow *window in NSApp.windows) {
        // Toasts share SRReferencePanel with pins. Only SRPinView is artwork.
        if (!window.visible || window.miniaturized || window.alphaValue <= 0 ||
            ![window.contentView isKindOfClass:SRPinView.class]) continue;
        SRPinView *pin = (SRPinView *)window.contentView;
        if (pin.hidden || window.windowNumber <= 0) continue;
        [pin hideTools];
        [ids addObject:@(window.windowNumber)];
    }
    return [ids copy];
}
