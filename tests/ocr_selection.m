// Exercise actual AppKit selection and the production completion path in
// hidden windows. No desktop pixels, system key events or real clipboard.
#import "../native/macos/SnapRust.h"
#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#include <assert.h>

@interface SRResultTextView : NSTextView
@property(nonatomic, weak) NSButton *confirmButton;
+ (instancetype)installInScroll:(NSScrollView *)scroll text:(NSString *)text;
@end
@interface SROCRPanel : NSPanel
@property(nonatomic, readonly) SRResultTextView *field;
- (void)acceptSelection:(id)sender;
@end

static SROCRPanel *panel;
static NSString *result;
static uint64_t completed;
static NSUInteger completions;

// Never order a real window. AppKit is otherwise responsible for routing
// actions, maintaining text selection, and closing the panel.
@implementation SROCRPanel (Offscreen)
- (void)makeKeyAndOrderFront:(id)sender { panel = self; }
- (BOOL)isVisible { return panel == self; }
@end

@interface HiddenParent : NSPanel
@property(nonatomic) BOOL restored;
@end
@implementation HiddenParent
- (BOOL)isVisible { return YES; }
- (NSScreen *)screen { return NSScreen.mainScreen; }
- (void)makeKeyWindow { self.restored = YES; }
- (void)addChildWindow:(NSWindow *)child ordered:(NSWindowOrderingMode)order {
    assert(order == NSWindowAbove && child.level >= self.level);
}
@end

void sr_dialog_done(uint64_t token, int kind, const char *text) {
    assert(kind == SRDialogOCR);
    completed = token;
    result = text ? [NSString stringWithUTF8String:text] : nil;
    ++completions;
}

static void drain(void) {
    __block BOOL done = NO;
    dispatch_async(dispatch_get_main_queue(), ^{ done = YES; });
    for (int i=0; i<20 && !done; ++i) CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, true);
    assert(done);
}

static void command(NSString *key, unsigned short code) {
    NSEvent *event = [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint
        modifierFlags:NSEventModifierFlagCommand timestamp:1 windowNumber:panel.windowNumber
        context:nil characters:key charactersIgnoringModifiers:key isARepeat:NO keyCode:code];
    assert([panel.field performKeyEquivalent:event]);
}

static void openOCR(uint64_t token, NSString *text) {
    sr_show_ocr(token, 0, text.UTF8String);
    drain();
    assert(sr_measure_visible(NULL, true));
    assert(panel.animationBehavior == NSWindowAnimationBehaviorNone);
    assert(panel.firstResponder == panel.field);
    assert(panel.field.selectable && !panel.field.editable && !panel.field.richText);
    assert(!panel.field.selectedRange.length);
    assert(!panel.field.confirmButton.enabled);
    assert([panel.field.confirmButton.title isEqual:@"复制所选"]);
}

static void testSelection(void) {
    NSString *text = @"照片 📷 中文第一行\n第二行 text\n备注";
    openOCR(1, text);
    command(@"c", kVK_ANSI_C);
    [panel acceptSelection:nil];
    assert(!completions);

    NSString *partial = @"第一行\n第二行";
    panel.field.selectedRange = [text rangeOfString:partial];
    assert(panel.field.confirmButton.enabled);
    panel.field.selectedRange = NSMakeRange(0, 0);
    assert(!panel.field.confirmButton.enabled);
    [panel.field copy:nil];
    assert(!completions);
    panel.field.selectedRange = [text rangeOfString:partial];
    command(@"c", kVK_ANSI_C);
    assert([result isEqual:partial] && completed == 1 && completions == 1);
    assert(!sr_measure_visible(NULL, true) && !panel.field.string.length);
    [panel close];
    assert(completions == 1);

    openOCR(2, text);
    command(@"a", kVK_ANSI_A);
    command(@"c", kVK_ANSI_C);
    assert([result isEqual:text] && completed == 2);

    openOCR(3, text);
    panel.field.selectedRanges = @[[NSValue valueWithRange:[text rangeOfString:@"📷"]],
                                   [NSValue valueWithRange:[text rangeOfString:@"备注"]]];
    [panel.field copy:nil];
    assert([result isEqual:@"📷\n备注"] && completed == 3);

    openOCR(4, text);
    panel.field.selectedRange = [text rangeOfString:@"中文"];
    [panel.field.confirmButton performClick:nil];
    assert([result isEqual:@"中文"] && completed == 4);

    openOCR(5, text);
    command(@"a", kVK_ANSI_A);
    NSEvent *escape = [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint
        modifierFlags:0 timestamp:1 windowNumber:panel.windowNumber context:nil
        characters:@"\x1b" charactersIgnoringModifiers:@"\x1b" isARepeat:NO keyCode:kVK_Escape];
    assert([panel performKeyEquivalent:escape]);
    assert(!result && completed == 5 && completions == 5);
}

static void testLifecycle(void) {
    openOCR(6, @"A");
    SROCRPanel *old = panel;
    openOCR(7, @"B");
    assert(!result && completed == 6 && !old.field.string.length);
    [old close];
    assert(sr_measure_visible(NULL, true));
    sr_measure_cancel_sheet(NULL);
    drain();
    assert(!result && completed == 7 && completions == 7);

    HiddenParent *parent = [[HiddenParent alloc] initWithContentRect:NSMakeRect(-5000,-5000,900,600)
        styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
    parent.level = NSPopUpMenuWindowLevel;
    NSView *view = parent.contentView;
    void *owner = (__bridge void *)view;
    sr_dialog(owner, 8, SRDialogOCR, "editor");
    drain();
    assert(sr_measure_visible(owner, false) && sr_measure_visible(owner, true));
    assert(!sr_measure_visible(NULL, true));
    sr_measure_cancel_sheet(NULL);
    drain();
    assert(sr_measure_visible(owner, true));
    sr_measure_cancel_sheet(owner);
    drain();
    assert(!sr_measure_visible(owner, true) && parent.restored && completed == 8);
    sr_dialog(owner, 9, SRDialogOCR, "closing");
    drain();
    [NSNotificationCenter.defaultCenter postNotificationName:NSWindowWillCloseNotification object:parent];
    assert(!result && completed == 9 && !panel.field.string.length && completions == 9);
}

static void testQR(void) {
    NSString *payload = @"https://example.invalid/path";
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(0,0,392,228)];
    SRResultTextView *field = [SRResultTextView installInScroll:scroll text:payload];
    field.selectedRange = [payload rangeOfString:@"path"];
    assert(!field.confirmButton && !field.editable && field.selectable);
    assert([field.string isEqual:payload]);
}

int main(void) {
    @autoreleasepool {
        [[NSApplication sharedApplication] setActivationPolicy:NSApplicationActivationPolicyProhibited];
        testSelection();
        testLifecycle();
        testQR();
        puts("PASS: hidden OCR panel, selection, keyboard, callback token, cleanup, focus, QR");
    }
    return 0;
}
