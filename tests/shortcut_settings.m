// Exercise the production settings window without showing it. Only the two
// binding stores and the key-window flag are replaced for this process.
#import "../native/macos/SnapRust.h"
#import "../native/macos/desktop/KeyChord.h"
#import "../native/macos/desktop/ShortcutSettings.h"
#import "../native/macos/desktop/Shortcuts.h"
#import <Carbon/Carbon.h>
#include <assert.h>

@interface SRShortcutSettings (Tests)
- (void)buildWindow;
- (void)switchGroup:(id)sender;
- (void)startRecording:(NSButton *)button;
- (void)resetGroup:(id)sender;
- (void)applySuggestions:(id)sender;
- (void)useSuggestion:(NSButton *)button;
- (void)restoreBinding:(NSButton *)button;
- (void)windowDidResignKey:(NSNotification *)note;
@end

@interface SRSettingsWindow : NSWindow
@end
@implementation SRSettingsWindow (Offscreen)
- (BOOL)isKeyWindow { return YES; }
@end

static NSArray<NSString *> *editorDefaults;
static NSMutableArray<NSString *> *editor;
static NSUInteger changes;

void sr_command(int command) {
    assert(command == SRMenuBindingsChanged);
    ++changes;
}
int sr_editor_key_count(void) { return (int)editor.count; }
// Force a presentation order different from the storage indices.
int sr_editor_key_index(int row) { return row == 0 ? 12 : row == 12 ? 0 : row; }
const char *sr_editor_key_section(int row) { return row < 5 ? "常用操作" : row < 12 ? "标注工具" : "选区与编辑"; }
const char *sr_shortcut_icon(bool local, int index) {
    (void)local;
    (void)index;
    return "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><circle cx='12' cy='12' r='5'/></svg>";
}
const char *sr_editor_key_title(int index) { return index == 0 ? "移动选区" : "编辑工具"; }
const char *sr_editor_key_binding(int index) { return editor[index].UTF8String; }
const char *sr_editor_key_default(int index) { return editorDefaults[index].UTF8String; }
void sr_editor_key_reset(void) { editor = [editorDefaults mutableCopy]; }
const char *sr_editor_key_set(int index, const char *chord) {
    NSString *value = [NSString stringWithUTF8String:chord];
    if (value.length && [editor containsObject:value] && ![editor[index] isEqual:value]) return "已占用";
    editor[index] = value;
    return NULL;
}

// Only the suggestion table comes from Shortcuts.m. All registration and
// persistence operations target these two in-memory stores.
@interface MemoryShortcuts : NSObject
@property (copy) NSArray<NSString *> *actionTitles;
@property (copy) NSArray<NSString *> *defaults;
@property (strong) NSMutableArray<NSString *> *keys;
@property (copy) NSString *captureBackupBinding;
@end

@implementation MemoryShortcuts
- (instancetype)init {
    self = [super init];
    if (!self) return nil;
    _actionTitles = @[@"截图", @"剪贴板贴图", @"显示贴图", @"OCR", @"文字标注", @"贴图", @"保存",
                      @"复制", @"全屏", @"取色", @"二维码", @"长截图", @"历史"];
    _defaults = @[@"ctrl-1", @"shift-cmd-1", @"ctrl-alt-h", @"", @"", @"", @"", @"", @"", @"", @"", @"", @""];
    _keys = [_defaults mutableCopy];
    return self;
}
- (NSString *)defaultBindingAtIndex:(NSUInteger)i { return _defaults[i]; }
- (NSString *)bindingAtIndex:(NSUInteger)i { return _keys[i]; }
- (NSString *)activeBindingAtIndex:(NSUInteger)i { return _keys[i]; }
- (SRShortcutStatus)statusAtIndex:(int)i { return SRShortcutPreferred; }
- (BOOL)setBinding:(NSString *)chord atIndex:(NSUInteger)i error:(NSString **)error {
    if ([chord isEqual:@"ctrl-alt-q"]) {
        if (error) *error = @"其他应用已占用";
        return NO;
    }
    if (chord.length && [_keys containsObject:chord] && ![_keys[i] isEqual:chord]) {
        *error = @"已占用";
        return NO;
    }
    _keys[i] = chord;
    return YES;
}
- (BOOL)restoreDefaults { _keys = [_defaults mutableCopy]; return YES; }
@end

static SRShortcutSettings *panel;
static NSWindow *window;
static MemoryShortcuts *global;

// Find controls by their action and stable command index, including after a rebuild.
static NSButton *control(NSInteger index, SEL action) {
    NSScrollView *scroll = [panel valueForKey:@"scroll"];
    for (NSView *view in [scroll.documentView subviews]) {
        if ([view isKindOfClass:NSButton.class] && view.tag == index &&
            ((NSButton *)view).action == action) return (NSButton *)view;
    }
    abort();
}

static NSButton *button(NSInteger index) {
    return control(index, @selector(startRecording:));
}

static void selectGroup(NSInteger index) {
    NSSegmentedControl *groups = [panel valueForKey:@"groups"];
    groups.selectedSegment = index;
    [panel switchGroup:nil];
}

static NSEvent *key(unsigned short code, NSEventModifierFlags flags, BOOL repeat) {
    return [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:flags
        timestamp:0 windowNumber:0 context:nil characters:@"" charactersIgnoringModifiers:@""
        isARepeat:repeat keyCode:code];
}

static void testGlobalRecording(void) {
    selectGroup(0);
    assert([button(SRCaptureKey).title isEqual:@"⌃1"]);
    [panel startRecording:button(SROCRKey)];
    [panel recordRegisteredChord:@"ctrl-1"]; // Carbon forwarded an occupied key.
    assert(panel.isRecording && !changes && !global.keys[SROCRKey].length);
    [window sendEvent:key(kVK_ANSI_T, NSEventModifierFlagCommand, NO)];
    assert(!panel.isRecording && changes == 1 && [global.keys[SROCRKey] isEqual:@"cmd-t"]);

    [panel startRecording:button(SRAnnotateKey)];
    assert([window performKeyEquivalent:key(kVK_ANSI_S, NSEventModifierFlagCommand, NO)]);
    assert(panel.isRecording && changes == 1 && !global.keys[SRAnnotateKey].length);
    [window sendEvent:key(kVK_Escape, 0, NO)];
    assert(!panel.isRecording && changes == 1);

    [panel startRecording:button(SROCRKey)];
    [window sendEvent:key(kVK_Delete, 0, NO)];
    assert(changes == 2 && !global.keys[SROCRKey].length);
    [panel startRecording:button(SRPinKey)];
    [window sendEvent:key(kVK_F19, 0, NO)];
    assert(changes == 3 && [global.keys[SRPinKey] isEqual:@"f19"]);

    [panel startRecording:button(SRSaveKey)];
    [window sendEvent:key(kVK_ANSI_K, 0, NO)];
    assert(panel.isRecording && changes == 3);
    [panel windowDidResignKey:[NSNotification notificationWithName:NSWindowDidResignKeyNotification object:window]];
    assert(!panel.isRecording);
}

static void testEditorRecording(void) {
    selectGroup(1);
    NSEvent *qwertz = [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint
        modifierFlags:NSEventModifierFlagCommand timestamp:1 windowNumber:0 context:nil
        characters:@"z" charactersIgnoringModifiers:@"z" isARepeat:NO keyCode:kVK_ANSI_Y];
    assert([SREditorChord(qwertz) isEqual:@"cmd-z"]);
    [panel startRecording:button(0)];
    global.captureBackupBinding = @"ctrl-alt-2";
    [panel recordRegisteredChord:@"ctrl-1"];
    [panel recordRegisteredChord:@"ctrl-alt-2"];
    [window sendEvent:key(kVK_ANSI_K, 0, YES)];
    assert(panel.isRecording && changes == 3 && [editor[0] isEqual:@"v"]);
    [window sendEvent:key(kVK_ANSI_K, 0, NO)];
    assert(!panel.isRecording && changes == 4 && SREditorUsesChord(@"k"));
    assert(!SREditorUsesChord(@"") && !SREditorUsesChord(@"v"));

    NSScrollView *scroll = [panel valueForKey:@"scroll"];
    [scroll.documentView scrollPoint:NSMakePoint(0, 1000)];
    CGFloat offset = NSMinY(scroll.contentView.bounds);
    assert(offset > 0 && [button(16).title isEqual:@"⇧⌘Z"]);
    [panel startRecording:button(16)];
    [window sendEvent:key(kVK_ANSI_K, NSEventModifierFlagControl, NO)];
    assert([editor[16] isEqual:@"ctrl-k"] && changes == 5);
    assert(fabs(NSMinY(scroll.contentView.bounds) - offset) < 1);
}

static void testResetConflicts(void) {
    // Restoring an entire group must not partially replace bindings if a
    // default was reassigned to the other group.
    global.keys[SRSaveKey] = @"cmd-s";
    [panel resetGroup:nil];
    assert(changes == 5 && [editor[0] isEqual:@"k"] && [editor[16] isEqual:@"ctrl-k"]);
    global.keys[SRSaveKey] = @"";
    [panel resetGroup:nil];
    assert(changes == 6 && [editor isEqual:editorDefaults]);

    [panel startRecording:button(0)];
    selectGroup(0);
    assert(!panel.isRecording);
    global.keys[SRCaptureKey] = @"cmd-j";
    editor[0] = @"ctrl-1";
    [panel resetGroup:nil];
    assert(changes == 6 && [global.keys[SRCaptureKey] isEqual:@"cmd-j"]);
    editor[0] = @"v";
    [panel resetGroup:nil];
    assert(changes == 7 && [global.keys isEqual:global.defaults]);
}

static void testSuggestionsAndIndividualReset(void) {
    selectGroup(0);
    assert(NSMinY(button(SRFullKey).frame) < NSMinY(button(SRClipboardKey).frame));
    NSUInteger before = changes;
    global.keys[SROCRKey] = @"ctrl-8";
    editor[1] = @"ctrl-alt-s";
    assert([button(SRScrollKey).title isEqual:@"⌃⌥L"] && !global.keys[SRScrollKey].length);
    [control(SRScrollKey, @selector(useSuggestion:)) performClick:nil];
    assert(changes == before + 1 && [global.keys[SRScrollKey] isEqual:@"ctrl-alt-l"]);
    [panel applySuggestions:nil];
    assert(changes == before + 2); // Notify the running session exactly once.
    assert([global.keys[SROCRKey] isEqual:@"ctrl-8"]);
    assert([global.keys[SRPinKey] isEqual:@"ctrl-alt-p"]);
    assert([global.keys[SRFullKey] isEqual:@"ctrl-shift-1"]);
    assert(!global.keys[SRSaveKey].length && !global.keys[SRQRKey].length);
    assert([editor[1] isEqual:@"ctrl-alt-s"]);
    [panel applySuggestions:nil];
    assert(changes == before + 2);
    [panel startRecording:button(SRCaptureKey)];
    [panel recordRegisteredChord:@"ctrl-9"];
    [control(SRCaptureKey, @selector(restoreBinding:)) performClick:nil];
    assert([global.keys[SRCaptureKey] isEqual:@"ctrl-1"]);
    assert([global.keys[SROCRKey] isEqual:@"ctrl-8"]);
    selectGroup(1);
    assert(NSMinY(button(12).frame) < NSMinY(button(0).frame));
    [control(1, @selector(restoreBinding:)) performClick:nil];
    assert([editor[1] isEqual:@"r"]);
    [panel startRecording:button(10)];
    NSUInteger unchanged = changes;
    selectGroup(2);
    assert(!panel.isRecording && [[panel valueForKey:@"reset"] isHidden]);
    assert([[panel valueForKey:@"suggest"] isHidden]);
    [panel applySuggestions:nil];
    [panel resetGroup:nil];
    [panel recordRegisteredChord:@"ctrl-9"];
    assert(unchanged == changes);
}

int main(void) {
    @autoreleasepool {
        [[NSApplication sharedApplication] setActivationPolicy:NSApplicationActivationPolicyProhibited];
        editorDefaults = @[@"v", @"r", @"e", @"a", @"b", @"t", @"m", @"x", @"o", @"q", @"l",
                           @"i", @"p", @"cmd-s", @"cmd-c", @"cmd-z", @"shift-cmd-z"];
        sr_editor_key_reset();
        global = [MemoryShortcuts new];
        panel = [[SRShortcutSettings alloc] initWithShortcuts:(SRShortcuts *)global];
        [panel buildWindow];
        window = [panel valueForKey:@"window"];
        assert(!window.visible);
        testGlobalRecording();
        testEditorRecording();
        testResetConflicts();
        testSuggestionsAndIndividualReset();
        assert(!window.visible);
        puts("PASS: hidden settings, recording, grouping, recommendation buttons, conflicts, resets and reference tab");
    }
}
