#import "SnapRust.h"
#import "ImageBuffers.h"
#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#import <QuartzCore/QuartzCore.h>
#import <IOSurface/IOSurface.h>

static NSScreen *screenForDisplay(uint32_t displayID) {
    for (NSScreen *screen in NSScreen.screens) {
        if ([screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue] == displayID) {
            return screen;
        }
    }
    return nil;
}

static NSScreen *launcherScreen(NSWindow *window) {
    NSScreen *fallback = window.screen ?: NSScreen.mainScreen;
    for (NSScreen *screen in NSScreen.screens) {
        if (NSPointInRect(NSEvent.mouseLocation, screen.frame)) return screen;
    }
    return fallback;
}

static void presentWindow(NSWindow *window, NSView *content, NSRect frame) {
    [window setFrame:frame display:YES];
    [window makeFirstResponder:content];
    [window makeKeyAndOrderFront:nil];
}

// The GPUI layer keeps receiving input and rendering the interactive UI.
// The frozen surface sits immediately behind it and never enters the atlas.
@interface SRBackdrop : NSView
@end

@implementation SRBackdrop
- (NSView *)hitTest:(NSPoint)point { (void)point; return nil; }
- (void)windowClosing:(NSNotification *)note {
    (void)note;
    self.layer.contents = nil;
    [self removeFromSuperview];
}
@end

bool sr_backdrop(void *view, void *surface, const double frame[4]) {
    NSView *editor = (__bridge NSView *)view;
    NSView *host = editor.superview;
    // A moved or expanded selection replaces its backing. Never leave old
    // pixels behind when the replacement uses a GPUI texture instead.
    for (NSView *child in host.subviews) {
        if ([child isKindOfClass:SRBackdrop.class]) {
            [NSNotificationCenter.defaultCenter removeObserver:child];
            child.layer.contents = nil;
            [child removeFromSuperview];
            break;
        }
    }
    if (!surface || !frame || !host || !editor.window ||
        ![editor.layer isKindOfClass:CAMetalLayer.class]) return false;
    NSRect local = NSMakeRect(frame[0], frame[1], frame[2], frame[3]);
    if (!editor.flipped) local.origin.y = NSHeight(editor.bounds) - NSMaxY(local);
    NSRect placement = [editor convertRect:local toView:host];
    SRBackdrop *backdrop = [[SRBackdrop alloc] initWithFrame:placement];
    backdrop.autoresizingMask = NSViewMaxXMargin | (host.flipped ? NSViewMaxYMargin : NSViewMinYMargin);
    CALayer *layer = CALayer.layer;
    layer.contentsGravity = kCAGravityResize;
    layer.contentsScale = editor.window.backingScaleFactor;
    layer.contents = (__bridge id)surface;
    backdrop.layer = layer;
    backdrop.wantsLayer = YES;
    [host addSubview:backdrop positioned:NSWindowBelow relativeTo:editor];
    if (backdrop.superview != host || !backdrop.layer.contents) {
        [backdrop removeFromSuperview];
        return false;
    }
    // Preview patches on the Metal layer should match the sRGB base even
    // when the display uses a wider color gamut.
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    if (space) {
        ((CAMetalLayer *)editor.layer).colorspace = space;
        CGColorSpaceRelease(space);
    }
    [NSNotificationCenter.defaultCenter addObserver:backdrop selector:@selector(windowClosing:)
        name:NSWindowWillCloseNotification object:editor.window];
    return true;
}

void sr_overlay(void *view, uint32_t displayID, uint64_t token) {
    NSView *content = (__bridge NSView *)view;
    NSWindow *window = content.window;
    // Style and frame changes can reenter GPUI through the resize delegate.
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!window || content.window != window) return;
        NSScreen *screen = screenForDisplay(displayID);
        if (!screen) {
            sr_lost_screen(token);
            return;
        }
        window.hidesOnDeactivate = NO;
        window.hasShadow = NO;
        window.animationBehavior = NSWindowAnimationBehaviorNone;
        window.styleMask = NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel;
        window.acceptsMouseMovedEvents = YES;
        window.level = NSPopUpMenuWindowLevel;
        window.movable = NO;
        presentWindow(window, content, screen.frame);
    });
}

void sr_show_launcher(void *view) {
    __weak NSView *weakView = (__bridge NSView *)view;
    dispatch_async(dispatch_get_main_queue(), ^{
        NSView *content = weakView;
        NSWindow *window = content.window;
        if (!window) return;

        const CGFloat topInset = 72;
        NSSize size = content.bounds.size;
        NSRect work = launcherScreen(window).visibleFrame;
        window.styleMask = NSWindowStyleMaskBorderless;
        window.opaque = NO;
        window.backgroundColor = NSColor.clearColor;
        window.hasShadow = YES;
        window.hidesOnDeactivate = YES;
        window.level = NSFloatingWindowLevel;
        window.movable = YES;
        window.acceptsMouseMovedEvents = YES;
        window.animationBehavior = NSWindowAnimationBehaviorNone;
        NSRect frame = NSMakeRect(round(NSMidX(work) - size.width / 2),
                                  round(NSMaxY(work) - size.height - topInset),
                                  size.width, size.height);
        presentWindow(window, content, frame);
    });
}

// AppKit can display tooltips beyond the bounds of the compact GPUI launcher.
@interface SRStripHints : NSObject <NSViewToolTipOwner>
@property(nonatomic, strong) NSMutableDictionary<NSNumber *, NSString *> *labels;
@end

@implementation SRStripHints
- (NSString *)view:(NSView *)view stringForToolTip:(NSToolTipTag)tag
             point:(NSPoint)point userData:(void *)data {
    return self.labels[@(tag)] ?: @"";
}
@end

void sr_launcher_tips(void *view, const float (*spans)[2], const char *const *labels, size_t count) {
    NSView *content = (__bridge NSView *)view;
    static char hintsKey;
    [content removeAllToolTips];
    SRStripHints *hints = [SRStripHints new];
    hints.labels = [NSMutableDictionary dictionaryWithCapacity:count];
    // AppKit does not retain its tooltip owner.
    objc_setAssociatedObject(content, &hintsKey, hints, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    for (size_t i = 0; i < count; ++i) {
        NSRect area = NSMakeRect(spans[i][0], 0, spans[i][1], NSHeight(content.bounds));
        NSToolTipTag tag = [content addToolTipRect:area owner:hints userData:NULL];
        hints.labels[@(tag)] = [NSString stringWithUTF8String:labels[i]];
    }
}

// GPUI tints the symbol using the alpha channel of this bitmap.
bool sr_symbol(const char *name, uint8_t *buffer, int side) {
    NSString *symbolName = [NSString stringWithUTF8String:name];
    NSImage *symbol = [NSImage imageWithSystemSymbolName:symbolName accessibilityDescription:nil];
    if (!symbol) return false;

    const CGFloat padding = 1;
    NSInteger stride = (NSInteger)side * SRPixelBytes;
    NSBitmapImageRep *bitmap = [[NSBitmapImageRep alloc]
        initWithBitmapDataPlanes:NULL
                     pixelsWide:side
                     pixelsHigh:side
                  bitsPerSample:SRChannelBits
                samplesPerPixel:SRChannelsPerPixel
                       hasAlpha:YES
                       isPlanar:NO
                 colorSpaceName:NSDeviceRGBColorSpace
                    bytesPerRow:stride
                   bitsPerPixel:SRPixelBits];
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
    CGFloat scale = (side - 2 * padding) / MAX(symbol.size.width, symbol.size.height);
    CGFloat width = symbol.size.width * scale;
    CGFloat height = symbol.size.height * scale;
    [symbol drawInRect:NSMakeRect((side - width) / 2, (side - height) / 2, width, height)];
    [NSGraphicsContext restoreGraphicsState];
    memcpy(buffer, bitmap.bitmapData, stride * side);
    return true;
}

// Store only explicit editor overrides. An empty string means "unbound";
// a missing key inherits that command's default in the installed version.
static NSString *editorPreferenceKey(const char *identifier) {
    return [@"SnapRust.EditorKey.v1." stringByAppendingString:[NSString stringWithUTF8String:identifier]];
}

const char *sr_editor_preference(const char *identifier) {
    NSString *value = [NSUserDefaults.standardUserDefaults stringForKey:editorPreferenceKey(identifier)];
    return value.UTF8String;
}

void sr_save_editor_preference(const char *identifier, const char *value) {
    NSString *key = editorPreferenceKey(identifier);
    if (value) [NSUserDefaults.standardUserDefaults setObject:[NSString stringWithUTF8String:value] forKey:key];
    else [NSUserDefaults.standardUserDefaults removeObjectForKey:key];
}
