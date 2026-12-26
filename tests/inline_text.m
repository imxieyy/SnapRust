// Exercise the real editor inside an offscreen AppKit window. Input goes
// straight to its first responder, never to the application event queue.
#import "../native/macos/SnapRust.h"
#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#include <assert.h>

// Observe the request without taking focus from the user's application.
@interface TestApplication : NSApplication
@property NSUInteger activations;
@end
@implementation TestApplication
- (void)activate { self.activations++; }
@end

@interface CapturePanel : NSPanel
@property BOOL shown;
@property BOOL focused;
@end
@implementation CapturePanel
- (BOOL)isVisible { return self.shown; }
- (BOOL)isKeyWindow { return self.focused; }
@end

@interface EditorView : NSView
@end
@implementation EditorView
- (BOOL)acceptsFirstResponder { return YES; }
@end

static uint64_t expectedToken;
static NSUInteger replies;
static NSString *result;

void sr_dialog_done(uint64_t token, int kind, const char *text) {
    assert(NSThread.isMainThread && token == expectedToken && kind == SRInlineText);
    assert(replies == 0);
    ++replies;
    result = text ? [NSString stringWithUTF8String:text] : nil;
}

static void drain(void) {
    __block BOOL done = NO;
    dispatch_async(dispatch_get_main_queue(), ^{ done = YES; });
    for (int i = 0; i < 20 && !done; ++i) CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, true);
    assert(done);
}

static void testTextToolFocus(EditorView *editor, CapturePanel *panel) {
    TestApplication *app = (TestApplication *)NSApp;
    NSUInteger before = app.activations;
    panel.shown = YES;
    panel.focused = YES;
    sr_prepare_inline_text((__bridge void *)editor);
    drain();
    assert(app.activations == before + 1 && panel.firstResponder == editor);

    // Focus can change between the GPUI action and the AppKit callback.
    sr_prepare_inline_text((__bridge void *)editor);
    panel.focused = NO;
    drain();
    panel.focused = YES;
    panel.shown = NO;
    sr_prepare_inline_text((__bridge void *)editor);
    drain();
    panel.focused = NO;
    assert(app.activations == before + 1);
}

static NSTextView *begin(NSView *editor, uint64_t token, NSString *initial) {
    expectedToken = token;
    replies = 0;
    result = nil;
    sr_begin_inline_text((__bridge void *)editor, token, 63, 47, 220, 100, 22, 0xff5147,
                         initial.UTF8String);
    drain();
    NSWindow *window = editor.window;
    assert(!window.visible && !window.attachedSheet && !replies);
    NSTextView *field = (NSTextView *)window.firstResponder;
    assert([field isKindOfClass:NSTextView.class] && field.window == window);
    assert(field.editable && !field.richText && field.font.pointSize == 22);
    assert([field.string isEqual:initial]);
    assert(NSEqualRanges(field.selectedRange, NSMakeRange(initial.length, 0)));

    // The insertion point, rather than any border or inset, follows the click.
    NSPoint anchor = field.textContainerOrigin;
    anchor.x += field.textContainer.lineFragmentPadding;
    NSPoint at = [editor convertPoint:anchor fromView:field];
    CGFloat top = editor.flipped ? at.y : NSHeight(editor.bounds) - at.y;
    assert(fabs(at.x - 63) <= 1 && fabs(top - 47) <= 1);
    return field;
}

static void key(NSTextView *field, unsigned short code, NSEventModifierFlags flags) {
    NSString *chars = code == kVK_Escape ? @"\x1b" : @"\r";
    NSEvent *event = [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint
        modifierFlags:flags timestamp:1 windowNumber:field.window.windowNumber context:nil
        characters:chars charactersIgnoringModifiers:chars isARepeat:NO keyCode:code];
    [field keyDown:event];
    drain();
}

static void checkFinished(NSView *editor, NSTextView *field, NSString *text) {
    assert(replies == 1 && (text ? [result isEqual:text] : !result));
    assert(!field.window && editor.window.firstResponder == editor);
    assert(!editor.window.visible && !editor.window.attachedSheet);
}

static void testTyping(NSView *editor) {
    NSTextView *field = begin(editor, 41, @"");
    CGFloat firstHeight = NSHeight(field.enclosingScrollView.frame);
    NSRange insertion = NSMakeRange(NSNotFound, 0);
    [field insertText:@"SnapRust " replacementRange:insertion];
    // Exercise the marked-text protocol without changing the user's input method.
    [field setMarkedText:@"jie" selectedRange:NSMakeRange(3, 0) replacementRange:insertion];
    assert(field.hasMarkedText && !replies);
    [field insertText:@"截图" replacementRange:insertion];
    assert(!field.hasMarkedText);
    key(field, kVK_Return, NSEventModifierFlagShift);
    assert(!replies && [field.string isEqual:@"SnapRust 截图\n"]);
    [field insertText:@"第二行" replacementRange:insertion];
    assert(NSHeight(field.enclosingScrollView.frame) > firstHeight);
    key(field, kVK_Return, 0);
    checkFinished(editor, field, @"SnapRust 截图\n第二行");
}

static void testCancellation(NSView *editor) {
    NSTextView *field = begin(editor, 42, @"已存在的文字");
    [field insertText:@"取消这一段" replacementRange:NSMakeRange(NSNotFound, 0)];
    key(field, kVK_Escape, 0);
    checkFinished(editor, field, nil);
}

static void testReopen(NSView *editor) {
    NSTextView *field = begin(editor, 44, @"第一行 😊\n第二行");
    [field insertText:@"追加" replacementRange:NSMakeRange(NSNotFound, 0)];
    key(field, kVK_Return, 0);
    checkFinished(editor, field, @"第一行 😊\n第二行追加");
}

static void testCommit(NSView *editor) {
    NSTextView *field = begin(editor, 43, @"");
    // Overflow scrolls inside the crop without moving the top-left anchor,
    // adding line breaks or dropping the text outside the visible bounds.
    NSString *text = [@"A very long line of text 超过选区的文字\n"
        stringByPaddingToLength:260 withString:@"跨越多行的文字\n" startingAtIndex:0];
    [field insertText:text replacementRange:NSMakeRange(NSNotFound, 0)];
    NSScrollView *scroll = field.enclosingScrollView;
    NSRect visible = [editor convertRect:scroll.bounds fromView:scroll];
    CGFloat top = editor.flipped ? NSMinY(visible) : NSHeight(editor.bounds) - NSMaxY(visible);
    assert(fabs(NSMinX(visible) - 63) <= 1 && fabs(top - 47) <= 1);
    assert(NSWidth(visible) <= 220 && NSHeight(visible) <= 100);
    assert(NSWidth(field.frame) > NSWidth(visible) && NSHeight(field.frame) > NSHeight(visible));
    sr_commit_inline_text((__bridge void *)editor, 42);
    drain();
    assert(!replies && editor.window.firstResponder == field);
    sr_commit_inline_text((__bridge void *)editor, 43);
    sr_commit_inline_text((__bridge void *)editor, 43);
    drain();
    checkFinished(editor, field, text);
}

int main(void) {
    @autoreleasepool {
        [[TestApplication sharedApplication] setActivationPolicy:NSApplicationActivationPolicyProhibited];
        CapturePanel *window = [[CapturePanel alloc] initWithContentRect:NSMakeRect(-40000, -40000, 480, 320)
            styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
            backing:NSBackingStoreBuffered defer:NO];
        EditorView *editor = [[EditorView alloc] initWithFrame:NSMakeRect(15, 12, 420, 275)];
        [window.contentView addSubview:editor];
        assert([window makeFirstResponder:editor]);
        testTextToolFocus(editor, window);
        testTyping(editor);
        testCancellation(editor);
        testReopen(editor);
        testCommit(editor);
        puts("PASS: text tool activation, placement, marked text, multiline input, Escape, focus and single commit");
    }
    return 0;
}
