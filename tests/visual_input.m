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

void sr_render_shortcuts(const char *directory);

void sr_render_shortcuts(const char *directory) {
    @autoreleasepool {
        SRShortcuts *keys = [[SRPreviewKeys alloc] initWithDefaults:nil];
        SRShortcutSettings *panel = [[SRShortcutSettings alloc] initWithShortcuts:keys];
        [panel buildWindow];
        NSWindow *window = [panel valueForKey:@"window"];
        NSSegmentedControl *tabs = [panel valueForKey:@"groups"];
        NSSegmentedControl *bars = [panel valueForKey:@"toolbarKind"];
        NSView *root = window.contentView;
        if (!root || window.visible || tabs.segmentCount != 4 || bars.segmentCount != 2) abort();
        NSArray<NSString *> *names = @[@"toolbar-order", @"launcher-order", @"shortcuts", @"editor-keys", @"key-reference"];
        const NSUInteger expectedIcons[] = {17, 14, 13, 17, 0};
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
