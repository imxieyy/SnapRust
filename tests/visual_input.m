// Built only for the offscreen GPUI runner. Deliver text to this hidden
// window's actual first responder, without posting any system input.
#import <AppKit/AppKit.h>

void sr_type_sample(void *view);

void sr_type_sample(void *view) {
    __weak NSView *editor = (__bridge NSView *)view;
    dispatch_async(dispatch_get_main_queue(), ^{
        NSWindow *window = editor.window;
        if (!window || window.visible || window.attachedSheet ||
            ![window.firstResponder isKindOfClass:NSTextView.class]) abort();
        NSTextView *field = (NSTextView *)window.firstResponder;
        NSString *original = @"SnapRust 截图\n第二行";
        if (field.string.length) {
            // A double-click must carry the exact original into AppKit.
            if (![field.string isEqualToString:original]) abort();
            [field insertText:@"修改后的中文\n第二行" replacementRange:NSMakeRange(0, original.length)];
        } else {
            [field insertText:original replacementRange:NSMakeRange(NSNotFound, 0)];
        }
    });
}

// Exercise the real AppKit settings, Rust groups and SVG bridge without
// reading user preferences, registering hotkeys or ordering a window.
#import "../native/macos/desktop/ShortcutSettings.h"
#import "../native/macos/desktop/Shortcuts.h"

@interface SRShortcutSettings (Preview)
- (void)buildWindow;
- (void)switchGroup:(id)sender;
@end

@interface SRPreviewKeys : SRShortcuts
@end
@implementation SRPreviewKeys
- (NSString *)activeBindingAtIndex:(NSUInteger)index { return [self bindingAtIndex:index]; }
- (SRShortcutStatus)statusAtIndex:(int)index {
    return [self bindingAtIndex:index].length ? SRShortcutPreferred : SRShortcutUnavailable;
}
@end

// Build menus on a fresh desktop without installing a status item or
// touching the system hotkey registry. Rust consumes these commands
// without allowing a capture or picker to start.
@interface SRDesktop : NSObject
- (NSMenu *)statusMenu;
- (NSMenu *)moreToolsMenu;
- (void)updatePinMenu:(NSUInteger)count hidden:(BOOL)hidden;
@end

static void checkStatusMenu(void) {
    SRDesktop *desktop = [SRDesktop new];
    NSMenu *menu = [desktop statusMenu];
    NSArray<NSString *> *titles = @[@"截图（自由框选）", @"全屏截图", @"OCR 识别文字", @"识别二维码"];
    const SRShortcutAction actions[] = {SRCaptureKey, SRFullKey, SROCRKey, SRQRKey};
    for (NSUInteger i = 0; i < titles.count; ++i) {
        NSMenuItem *item = [menu itemAtIndex:i];
        if (![item.title isEqualToString:titles[i]] || item.tag != actions[i] ||
            !item.enabled || !item.image || item.submenu || item.target != desktop) abort();
    }
    for (NSMenu *list in @[menu, [desktop moreToolsMenu]]) {
        if ([list itemWithTitle:@"剪贴板贴图"] || [list itemWithTitle:@"截图历史"]) abort();
    }
    NSMenuItem *visibility = [menu itemWithTitle:@"隐藏全部贴图"];
    if (!visibility || visibility.enabled) abort();
    [desktop updatePinMenu:1 hidden:YES];
    if (!visibility.enabled || ![visibility.title isEqualToString:@"恢复全部贴图"]) abort();
    [desktop updatePinMenu:0 hidden:NO];
    for (NSUInteger i = 0; i < titles.count; ++i) [menu performActionForItemAtIndex:i];
}

void sr_render_shortcuts(const char *directory);

void sr_render_shortcuts(const char *directory) {
    @autoreleasepool {
        checkStatusMenu();
        SRShortcuts *keys = [[SRPreviewKeys alloc] initWithDefaults:nil];
        SRShortcutSettings *panel = [[SRShortcutSettings alloc] initWithShortcuts:keys];
        [panel buildWindow];
        NSWindow *window = [panel valueForKey:@"window"];
        NSSegmentedControl *tabs = [panel valueForKey:@"groups"];
        NSSegmentedControl *bars = [panel valueForKey:@"toolbarKind"];
        NSView *root = window.contentView;
        if (!root || window.visible || tabs.segmentCount != 4 || bars.segmentCount != 2) abort();
        NSArray<NSString *> *names = @[@"toolbar-order", @"launcher-order", @"shortcuts", @"editor-keys", @"key-reference"];
        const NSUInteger expectedIcons[] = {17, 12, 11, 17, 0};
        NSString *folder = [NSString stringWithUTF8String:directory];
        for (NSString *appearance in @[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]) {
            window.appearance = [NSAppearance appearanceNamed:appearance];
            for (NSUInteger i = 0; i < names.count; ++i) {
                tabs.selectedSegment = i == 0 ? 0 : i - 1;
                bars.selectedSegment = i == 1 ? 1 : 0;
                [panel switchGroup:nil];
                [root layoutSubtreeIfNeeded];
                NSScrollView *scroll = [panel valueForKey:@"scroll"];
                NSUInteger icons = 0;
                for (NSView *view in scroll.documentView.subviews) {
                    if ([view isKindOfClass:NSImageView.class]) ++icons;
                }
                if (icons != expectedIcons[i] || window.visible) abort();
                NSBitmapImageRep *bitmap = [root bitmapImageRepForCachingDisplayInRect:root.bounds];
                [root cacheDisplayInRect:root.bounds toBitmapImageRep:bitmap];
                NSData *png = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
                NSString *filename = [names[i] stringByAppendingString:
                    [appearance isEqualToString:NSAppearanceNameAqua] ? @".png" : @"-dark.png"];
                if (![png writeToFile:[folder stringByAppendingPathComponent:filename] atomically:YES]) abort();
            }
        }
        [window close];
    }
}
