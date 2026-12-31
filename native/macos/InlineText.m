// Embed the native text system over GPUI's frozen image. Only the final
// string crosses into Rust. The insertion point and border never get exported.
#import "SnapRust.h"
#import "AnnotationFocus.h"
#import "desktop/KeyChord.h"
#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#import <QuartzCore/QuartzCore.h>

// Give the input method time to activate between selecting T and clicking
// the insertion point. GPUI lends the view only for this main-thread call.
void sr_prepare_inline_text(void *view) {
    __weak NSView *editor = (__bridge NSView *)view;
    dispatch_async(dispatch_get_main_queue(), ^{
        [SRAnnotationFocus activateForEditor:editor.window];
    });
}

typedef NS_ENUM(NSInteger, SRTextOutcome) {
    SRTextCancel, SRTextConfirm, SRTextSave
};

@interface SRAnnotationView : NSTextView
@property (nonatomic, weak) NSView *editor;
@property (nonatomic) uint64_t token;
@property (nonatomic) NSRect available;
- (void)fitText;
- (void)finish:(SRTextOutcome)outcome;
@end

@implementation SRAnnotationView {
    NSUndoManager *_draftUndo;
}

// A window's default undo manager survives individual annotation fields.
// Only this draft should receive Command-Z while the user is typing.
- (NSUndoManager *)undoManager {
    if (!_draftUndo) _draftUndo = [NSUndoManager new];
    return _draftUndo;
}

- (void)fitText {
    NSScrollView *scroll = self.enclosingScrollView;
    if (!scroll) return;
    NSLayoutManager *layout = self.layoutManager;
    [layout ensureLayoutForTextContainer:self.textContainer];
    NSRect used = [layout usedRectForTextContainer:self.textContainer];
    CGFloat line = [layout defaultLineHeightForFont:self.font];
    CGFloat width = MAX(56, ceil(NSMaxX(used)) + 5);
    CGFloat height = MAX(line, MAX(NSMaxY(used), NSMaxY(layout.extraLineFragmentRect))) + 2;

    // Keep the top left fixed when more lines are typed. Text beyond the
    // selection scrolls during editing and is clipped by the crop at export.
    NSRect frame = self.available;
    frame.size.width = MIN(width, NSWidth(frame));
    frame.size.height = MIN(height, NSHeight(frame));
    if (!scroll.superview.flipped) frame.origin.y = NSMaxY(self.available) - NSHeight(frame);
    scroll.frame = frame;
    self.frameSize = NSMakeSize(width, height);
    [self scrollRangeToVisible:self.selectedRange];
}

- (void)didChangeText {
    [super didChangeText];
    [self fitText];
}

- (void)finish:(SRTextOutcome)outcome {
    NSView *editor = self.editor;
    if (!editor) return;
    self.editor = nil;
    NSScrollView *scroll = self.enclosingScrollView;
    uint64_t token = self.token;
    [editor.window makeFirstResponder:editor];
    // Resigning the field lets the input context finalize composition.
    NSString *text = outcome == SRTextCancel ? nil : [self.string copy];
    [_draftUndo removeAllActions];
    [scroll removeFromSuperview];
    if (outcome == SRTextSave) sr_save_annotation(token, text.UTF8String);
    else sr_dialog_done(token, SRInlineText, text.UTF8String);
}

- (void)keyDown:(NSEvent *)event {
    // A composing input method gets first use of Return and Escape.
    if (!self.hasMarkedText) {
        if (event.keyCode == kVK_Escape) {
            if (!event.isARepeat) [self finish:SRTextCancel];
            return;
        }
        if (event.keyCode == kVK_Return || event.keyCode == kVK_ANSI_KeypadEnter) {
            if (event.modifierFlags & NSEventModifierFlagShift) [self insertNewline:nil];
            else [self finish:SRTextConfirm];
            return;
        }
    }
    [super keyDown:event];
}

// The menu-bar app has no standard Edit menu to dispatch these commands.
- (BOOL)editWithCommand:(NSString *)key {
    if ([key isEqual:@"a"]) [self selectAll:nil];
    else if ([key isEqual:@"c"]) [self copy:nil];
    else if ([key isEqual:@"v"]) [self pasteAsPlainText:nil];
    else if ([key isEqual:@"x"]) [self cut:nil];
    else if ([key isEqual:@"z"]) [self.undoManager undo];
    else return NO;
    return YES;
}

- (BOOL)performKeyEquivalent:(NSEvent *)event {
    if (self.window.firstResponder != self) return NO;
    // A bare or Option-modified character can be text even when the user
    // chose that key for Save. Leave composition and typing inside AppKit.
    if (self.hasMarkedText || !(event.modifierFlags & NSEventModifierFlagCommand)) {
        return [super performKeyEquivalent:event];
    }
    NSEventModifierFlags flags = event.modifierFlags & (NSEventModifierFlagCommand |
        NSEventModifierFlagShift | NSEventModifierFlagControl | NSEventModifierFlagOption);
    NSString *key = event.charactersIgnoringModifiers.lowercaseString;
    if (flags == (NSEventModifierFlagCommand | NSEventModifierFlagShift) && [key isEqual:@"z"]) {
        [self.undoManager redo];
        return YES;
    }
    if (flags == NSEventModifierFlagCommand && [self editWithCommand:key]) return YES;
    if (!sr_inline_save_chord(SREditorChord(event).UTF8String)) return [super performKeyEquivalent:event];
    if (!event.isARepeat) [self finish:SRTextSave];
    return YES;
}
@end

static void SRApplyTextStyle(SRAnnotationView *field, CGFloat size, uint32_t rgb) {
    // Styling is part of the eventual annotation. Do not replace the string,
    // reset the insertion point or add a text edit to the draft undo stack.
    [field.undoManager disableUndoRegistration];
    field.font = [NSFont systemFontOfSize:size];
    field.textColor = [NSColor colorWithSRGBRed:((rgb >> 16) & 255) / 255.0
                                         green:((rgb >> 8) & 255) / 255.0
                                          blue:(rgb & 255) / 255.0 alpha:1];
    field.insertionPointColor = field.textColor;
    [field.undoManager enableUndoRegistration];
}

static void installTextView(NSView *editor, uint64_t token, NSRect bounds, CGFloat size,
                            uint32_t rgb, NSString *initial) {
    NSView *host = editor.superview;
    NSWindow *window = editor.window;
    if (!window || !host || NSIsEmptyRect(bounds)) {
        sr_dialog_done(token, SRInlineText, NULL);
        return;
    }
    if (!editor.flipped) bounds.origin.y = NSHeight(editor.bounds) - NSMaxY(bounds);
    NSRect available = [editor convertRect:bounds toView:host];
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:available];
    scroll.drawsBackground = NO;
    scroll.automaticallyAdjustsContentInsets = NO;
    scroll.wantsLayer = YES;
    scroll.layer.borderWidth = 1;
    scroll.layer.borderColor = [NSColor colorWithSRGBRed:0.26 green:0.65 blue:1 alpha:0.85].CGColor;
    scroll.layer.cornerRadius = 3;

    SRAnnotationView *field = [[SRAnnotationView alloc] initWithFrame:scroll.contentView.bounds];
    field.editor = editor;
    field.token = token;
    field.available = available;
    field.accessibilityLabel = @"文字标注";
    field.drawsBackground = NO;
    field.richText = NO;
    field.allowsUndo = YES;
    field.automaticTextReplacementEnabled = NO;
    field.automaticSpellingCorrectionEnabled = NO;
    field.automaticQuoteSubstitutionEnabled = NO;
    field.automaticDashSubstitutionEnabled = NO;
    field.string = initial;
    SRApplyTextStyle(field, size, rgb);
    // Core Text exports explicit line breaks only, with no wrapping or padding.
    field.textContainerInset = NSZeroSize;
    field.textContainer.lineFragmentPadding = 0;
    field.textContainer.widthTracksTextView = NO;
    field.textContainer.heightTracksTextView = NO;
    field.textContainer.containerSize = NSMakeSize(CGFLOAT_MAX, CGFLOAT_MAX);
    scroll.documentView = field;
    [host addSubview:scroll positioned:NSWindowAbove relativeTo:editor];
    field.selectedRange = NSMakeRange(initial.length, 0);
    [field fitText];

    // The user may have switched apps since selecting T.
    [SRAnnotationFocus activateForEditor:window];
    if (![window makeFirstResponder:field] || window.firstResponder != field) [field finish:SRTextCancel];
}

// GPUI lends the view on the main thread. Wait for its event handler to
// return before changing first responder. A closed editor is never retained.
void sr_begin_inline_text(void *view, uint64_t token, double x, double y,
                          double width, double height, double fontSize, uint32_t rgb,
                          const char *initial) {
    __weak NSView *editor = (__bridge NSView *)view;
    // The block owns the copied string. Rust's pointer expires at return.
    NSString *text = [NSString stringWithUTF8String:initial];
    dispatch_async(dispatch_get_main_queue(), ^{
        installTextView(editor, token, NSMakeRect(x, y, width, height), fontSize, rgb, text);
    });
}

static SRAnnotationView *SRDraft(NSView *editor, uint64_t token) {
    for (NSView *child in editor.superview.subviews) {
        if (![child isKindOfClass:NSScrollView.class]) continue;
        SRAnnotationView *field = ((NSScrollView *)child).documentView;
        if ([field isKindOfClass:SRAnnotationView.class] &&
            field.editor == editor && field.token == token) return field;
    }
    return nil;
}

void sr_commit_inline_text(void *view, uint64_t token) {
    __weak NSView *owner = (__bridge NSView *)view;
    dispatch_async(dispatch_get_main_queue(), ^{
        [SRDraft(owner, token) finish:SRTextConfirm];
    });
}

void sr_style_inline_text(void *view, uint64_t token, double fontSize, uint32_t rgb) {
    // Queue behind installation. Never retain a closed window or its field.
    __weak NSView *owner = (__bridge NSView *)view;
    dispatch_async(dispatch_get_main_queue(), ^{
        SRAnnotationView *field = SRDraft(owner, token);
        if (!field) return;
        SRApplyTextStyle(field, fontSize, rgb);
        [field fitText];
        if (field.window.keyWindow && field.window.firstResponder == owner)
            [field.window makeFirstResponder:field];
    });
}

bool sr_inline_history(void *view, uint64_t token, bool redo, bool apply) {
    SRAnnotationView *field = SRDraft((__bridge NSView *)view, token);
    if (!field || field.hasMarkedText) return false;
    NSUndoManager *undo = field.undoManager;
    if (redo ? !undo.canRedo : !undo.canUndo) return false;
    if (apply) {
        if (redo) [undo redo];
        else [undo undo];
        [field fitText];
    }
    return true;
}
