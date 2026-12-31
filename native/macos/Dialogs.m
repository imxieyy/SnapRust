#import "SnapRust.h"
#import "CaptureFocus.h"
#import <AppKit/AppKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

#pragma mark - Clipboard

bool sr_copy_text(const char *text) {
    NSPasteboard *board = NSPasteboard.generalPasteboard;
    [board clearContents];
    return [board setString:[NSString stringWithUTF8String:text] forType:NSPasteboardTypeString];
}

int64_t sr_clipboard_version(void) {
    return NSPasteboard.generalPasteboard.changeCount;
}

bool sr_copy_png(const uint8_t *bytes, size_t count, int64_t version) {
    // Preserve anything copied while Rust was encoding the PNG.
    if (sr_clipboard_version() != version) return false;
    NSData *data = [NSData dataWithBytes:bytes length:count];
    NSPasteboard *board = NSPasteboard.generalPasteboard;
    [board clearContents];
    return [board setData:data forType:NSPasteboardTypePNG];
}

#pragma mark - Alerts and editor sheets

void sr_message(const char *message) {
    NSString *info = [NSString stringWithUTF8String:message];
    dispatch_async(dispatch_get_main_queue(), ^{
        NSAlert *alert = [NSAlert new];
        alert.messageText = @"SnapRust";
        alert.informativeText = info;
        alert.alertStyle = NSAlertStyleInformational;
        [alert addButtonWithTitle:@"知道了"].keyEquivalent = @"\x1b";
        [alert runModal];
    });
}

typedef void (^SRSheetCompletion)(NSString *value);

static void presentSaveSheet(NSWindow *parent, SRSheetCompletion finish) {
    NSSavePanel *panel = NSSavePanel.savePanel;
    panel.allowedContentTypes = @[UTTypePNG];
    panel.canCreateDirectories = YES;
    NSDateFormatter *date = [NSDateFormatter new];
    date.dateFormat = @"yyyy-MM-dd HH.mm.ss";
    NSString *timestamp = [date stringFromDate:NSDate.date];
    panel.nameFieldStringValue = [NSString stringWithFormat:@"SnapRust %@.png", timestamp];
    [panel beginSheetModalForWindow:parent completionHandler:^(NSModalResponse response) {
        finish(response == NSModalResponseOK ? panel.URL.path : nil);
    }];
}

#pragma mark - Read-only text shared by QR and OCR

@interface SRResultTextView : NSTextView
@property(nonatomic, weak) NSButton *confirmButton;
+ (instancetype)installInScroll:(NSScrollView *)scroll text:(NSString *)text;
- (NSString *)selectedText;
@end

@implementation SRResultTextView
+ (instancetype)installInScroll:(NSScrollView *)scroll text:(NSString *)text {
    scroll.hasVerticalScroller = YES;
    scroll.borderType = NSBezelBorder;
    SRResultTextView *field = [[self alloc] initWithFrame:scroll.contentView.bounds];
    field.font = [NSFont systemFontOfSize:15];
    field.richText = NO;
    field.editable = NO;
    field.selectable = YES;
    field.verticallyResizable = YES;
    field.horizontallyResizable = NO;
    field.autoresizingMask = NSViewWidthSizable;
    field.textContainer.widthTracksTextView = YES;
    field.textContainerInset = NSMakeSize(8, 8);
    field.automaticLinkDetectionEnabled = NO;
    field.automaticTextReplacementEnabled = NO;
    field.automaticSpellingCorrectionEnabled = NO;
    field.string = text;
    field.selectedRange = NSMakeRange(0, 0);
    scroll.documentView = field;
    return field;
}

- (void)selectionChanged:(NSNotification *)notification {
    self.confirmButton.enabled = self.selectedRange.length > 0;
}

- (NSString *)selectedText {
    // AppKit and NSString both use UTF-16 ranges. Never fall back to the full
    // document if the selection has disappeared.
    NSMutableArray<NSString *> *parts = [NSMutableArray array];
    for (NSValue *value in self.selectedRanges) {
        NSRange range = value.rangeValue;
        if (range.length) [parts addObject:[self.string substringWithRange:range]];
    }
    return parts.count ? [parts componentsJoinedByString:@"\n"] : nil;
}

- (void)copy:(id)sender {
    NSButton *button = self.confirmButton;
    if (!button) {
        [super copy:sender]; // QR keeps native text selection.
    } else if (button.enabled && self.selectedRange.length) {
        [button sendAction:button.action to:button.target];
    }
}

// A menu bar app has no standard Edit menu to dispatch these shortcuts.
- (BOOL)performKeyEquivalent:(NSEvent *)event {
    NSEventModifierFlags flags = event.modifierFlags & (NSEventModifierFlagCommand |
        NSEventModifierFlagShift | NSEventModifierFlagControl | NSEventModifierFlagOption);
    if (flags == NSEventModifierFlagCommand) {
        NSString *key = event.charactersIgnoringModifiers.lowercaseString;
        if ([key isEqualToString:@"a"]) {
            [self selectAll:nil];
            return YES;
        }
        if ([key isEqualToString:@"c"]) {
            [self copy:nil];
            return YES;
        }
    }
    return [super performKeyEquivalent:event];
}
@end

static void presentQRSheet(NSWindow *parent, NSString *text, SRSheetCompletion finish) {
    NSAlert *alert = [NSAlert new];
    alert.alertStyle = NSAlertStyleInformational;
    alert.messageText = @"二维码内容";
    [alert addButtonWithTitle:@"复制全部"];
    [alert addButtonWithTitle:@"取消"].keyEquivalent = @"\x1b";
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(0, 0, 392, 228)];
    SRResultTextView *field = [SRResultTextView installInScroll:scroll text:text];
    alert.accessoryView = scroll;
    alert.window.initialFirstResponder = field;
    [alert beginSheetModalForWindow:parent completionHandler:^(NSModalResponse response) {
        finish(response == NSAlertFirstButtonReturn ? field.string : nil);
    }];
}

#pragma mark - OCR panel

@interface SROCRPanel : NSPanel
@property(nonatomic, weak, readonly) NSView *editor;
@property(nonatomic, readonly) SRResultTextView *field;
- (instancetype)initWithText:(NSString *)text editor:(NSView *)editor token:(uint64_t)token;
- (void)acceptSelection:(id)sender;
@end

// The main thread owns one active panel. Closing it clears the string and
// sends at most one completion to the session that requested the result.
static SROCRPanel *activeOCR;

@implementation SROCRPanel {
    uint64_t _token;
    BOOL _finished;
}

- (instancetype)initWithText:(NSString *)text editor:(NSView *)editor token:(uint64_t)token {
    NSRect frame = NSMakeRect(0, 0, 476, 316);
    self = [super initWithContentRect:frame styleMask:NSWindowStyleMaskTitled |
        NSWindowStyleMaskClosable | NSWindowStyleMaskNonactivatingPanel
        backing:NSBackingStoreBuffered defer:NO];
    if (!self) return nil;
    _editor = editor;
    _token = token;
    self.releasedWhenClosed = NO;
    self.title = @"识别文字";
    self.animationBehavior = NSWindowAnimationBehaviorNone;
    self.level = NSPopUpMenuWindowLevel;
    self.hidesOnDeactivate = NO;
    self.collectionBehavior = NSWindowCollectionBehaviorMoveToActiveSpace |
                              NSWindowCollectionBehaviorFullScreenAuxiliary;

    NSTextField *hint = [NSTextField labelWithString:@"拖选文字后按 ⌘C 复制，⌘A 全选"];
    hint.textColor = NSColor.secondaryLabelColor;
    hint.frame = NSMakeRect(18, 281, 440, 20);
    [self.contentView addSubview:hint];
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(18, 57, 440, 216)];
    _field = [SRResultTextView installInScroll:scroll text:text];
    [self.contentView addSubview:scroll];
    self.initialFirstResponder = _field;

    NSButton *cancel = [NSButton buttonWithTitle:@"取消" target:self action:@selector(cancelOperation:)];
    cancel.frame = NSMakeRect(267, 12, 84, 32);
    cancel.keyEquivalent = @"\x1b";
    [self.contentView addSubview:cancel];
    NSButton *confirm = [NSButton buttonWithTitle:@"复制所选" target:self action:@selector(acceptSelection:)];
    confirm.frame = NSMakeRect(354, 12, 110, 32);
    confirm.keyEquivalent = @"\r";
    confirm.enabled = NO;
    [self.contentView addSubview:confirm];
    _field.confirmButton = confirm;
    [NSNotificationCenter.defaultCenter addObserver:_field selector:@selector(selectionChanged:)
        name:NSTextViewDidChangeSelectionNotification object:_field];
    return self;
}

- (BOOL)canBecomeKeyWindow { return YES; }

- (BOOL)performKeyEquivalent:(NSEvent *)event {
    if ([event.charactersIgnoringModifiers isEqual:@"\x1b"]) {
        if (!event.isARepeat) [self cancelOperation:nil];
        return YES;
    }
    return [super performKeyEquivalent:event];
}

- (void)acceptSelection:(id)sender {
    NSString *selected = _field.selectedText;
    if (selected.length) [self finish:selected];
}
- (void)cancelOperation:(id)sender { [self close]; }
- (void)close { [self finish:nil]; }

- (void)parentFocused:(NSNotification *)note {
    // A click on the frozen image must not strand Escape in a blocked editor.
    dispatch_async(dispatch_get_main_queue(), ^{
        if (activeOCR == self && self.visible && self.editor.window.keyWindow) {
            [self makeKeyWindow];
        }
    });
}

- (void)parentClosing:(NSNotification *)note {
    _editor = nil;
    [self close];
}

- (void)finish:(NSString *)selected {
    if (_finished) return;
    _finished = YES;
    [NSNotificationCenter.defaultCenter removeObserver:self];
    NSWindow *parent = _editor.window;
    [self.parentWindow removeChildWindow:self];
    [super close];
    _field.string = @"";
    if (parent.visible) {
        [parent makeKeyWindow];
        [parent makeFirstResponder:_editor];
        SRProtectCaptureFocus(parent);
    }
    sr_dialog_done(_token, SRDialogOCR, selected.UTF8String);
    if (activeOCR == self) activeOCR = nil;
}
@end

static void presentOCR(NSView *editor, NSScreen *screen, uint64_t token, NSString *text) {
    if (!screen || !text.length) {
        sr_dialog_done(token, SRDialogOCR, NULL);
        return;
    }
    [activeOCR close];
    SROCRPanel *panel = [[SROCRPanel alloc] initWithText:text editor:editor token:token];
    if (!panel) {
        sr_dialog_done(token, SRDialogOCR, NULL);
        return;
    }
    activeOCR = panel;
    NSRect work = screen.visibleFrame;
    [panel setFrameOrigin:NSMakePoint(round(NSMidX(work) - NSWidth(panel.frame) / 2),
                                      round(NSMidY(work) - NSHeight(panel.frame) / 2))];
    if (editor) {
        [NSNotificationCenter.defaultCenter addObserver:panel selector:@selector(parentClosing:)
            name:NSWindowWillCloseNotification object:editor.window];
        [NSNotificationCenter.defaultCenter addObserver:panel selector:@selector(parentFocused:)
            name:NSWindowDidBecomeKeyNotification object:editor.window];
        [editor.window addChildWindow:panel ordered:NSWindowAbove];
    }
    [panel makeFirstResponder:panel.field];
    [panel makeKeyAndOrderFront:nil];
    SRProtectCaptureFocus(panel);
}

void sr_show_ocr(uint64_t token, uint32_t display, const char *text) {
    NSString *value = text ? [NSString stringWithUTF8String:text] : nil;
    dispatch_async(dispatch_get_main_queue(), ^{
        NSScreen *screen = display ? nil : NSScreen.mainScreen;
        for (NSScreen *candidate in NSScreen.screens) {
            if ([candidate.deviceDescription[@"NSScreenNumber"] unsignedIntValue] == display) {
                screen = candidate;
                break;
            }
        }
        presentOCR(nil, screen, token, value);
    });
}

bool sr_measure_visible(void *view, bool sheet) {
    NSView *editor = (__bridge NSView *)view;
    if (sheet) return activeOCR.editor == editor && activeOCR.visible;
    return editor.window.visible && editor.window.level == NSPopUpMenuWindowLevel;
}

void sr_measure_cancel_sheet(void *view) {
    SROCRPanel *panel = activeOCR;
    if (!panel || panel.editor != (__bridge NSView *)view) return;
    dispatch_async(dispatch_get_main_queue(), ^{
        if (panel == activeOCR && panel.visible) [panel close];
    });
}

void sr_dialog(void *view, uint64_t token, int kind, const char *value) {
    NSView *editor = (__bridge NSView *)view;
    NSWindow *parent = editor.window;
    NSString *initial = [NSString stringWithUTF8String:value];

    // Wait until GPUI releases its current window borrow.
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!parent.isVisible || editor.window != parent) {
            sr_dialog_done(token, kind, NULL);
            return;
        }
        if (kind == SRDialogOCR) {
            presentOCR(editor, parent.screen, token, initial);
            return;
        }
        SRSheetCompletion finish = ^(NSString *result) {
            [parent makeFirstResponder:editor];
            sr_dialog_done(token, kind, result.UTF8String);
        };
        if (kind == SRDialogSave) presentSaveSheet(parent, finish);
        else if (kind == SRDialogQR) presentQRSheet(parent, initial, finish);
        else finish(nil);
    });
}
