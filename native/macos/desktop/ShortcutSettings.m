#import "ShortcutSettings.h"
#import "KeyChord.h"
#import "Shortcuts.h"
#import "../SnapRust.h"
#import <Carbon/Carbon.h>

// Rust lends each returned UTF-8 buffer until the next editor API call.
static NSString *SRString(const char *value) {
    return value ? [NSString stringWithUTF8String:value] : @"";
}

static NSInteger SREditorOwner(NSString *chord) {
    if (!chord.length) return NSNotFound;
    int count = sr_editor_key_count();
    for (int i = 0; i < count; ++i) {
        if ([chord isEqualToString:SRString(sr_editor_key_binding(i))]) return i;
    }
    return NSNotFound;
}

BOOL SREditorUsesChord(NSString *chord) {
    return SREditorOwner(chord) != NSNotFound;
}

@interface SRShortcutSettings () <NSWindowDelegate>
- (BOOL)handleKey:(NSEvent *)event;
@end

// Capture only events directed to this window, including Command equivalents
// that AppKit would normally route to a menu before calling keyDown:.
@interface SRSettingsWindow : NSWindow
@property (nonatomic, weak) SRShortcutSettings *settings;
@end

@implementation SRSettingsWindow
- (BOOL)performKeyEquivalent:(NSEvent *)event {
    if ([self.settings handleKey:event]) return YES;
    return [super performKeyEquivalent:event];
}

- (void)sendEvent:(NSEvent *)event {
    if (event.type == NSEventTypeKeyDown && [self.settings handleKey:event]) return;
    [super sendEvent:event];
}
@end

@interface SRShortcutList : NSView
@end
@implementation SRShortcutList
- (BOOL)isFlipped { return YES; }
@end

static NSTextField *SRLabel(NSString *text, NSRect frame, CGFloat size, NSColor *color) {
    NSTextField *label = [NSTextField labelWithString:text];
    label.frame = frame;
    label.font = [NSFont systemFontOfSize:size];
    label.textColor = color;
    label.lineBreakMode = NSLineBreakByTruncatingTail;
    return label;
}

static const CGFloat rowHeight = 42;
static const CGFloat panelWidth = 542;
static const CGFloat panelHeight = 554;
static const CGFloat margin = 22;

@implementation SRShortcutSettings {
    SRShortcuts *_shortcuts;
    SRSettingsWindow *_window;
    NSSegmentedControl *_groups;
    NSTextField *_hint;
    NSTextField *_status;
    NSScrollView *_scroll;
    NSButton *_recordingButton;
    NSString *_previousTitle;
    NSButton *_reset;
}

- (instancetype)initWithShortcuts:(SRShortcuts *)shortcuts {
    self = [super init];
    if (self) _shortcuts = shortcuts;
    return self;
}

- (BOOL)editingLocalKeys { return _groups.selectedSegment == 1; }

- (NSUInteger)rowCount {
    return self.editingLocalKeys ? (NSUInteger)sr_editor_key_count() : _shortcuts.actionTitles.count;
}

- (NSString *)titleAtIndex:(NSUInteger)index {
    return self.editingLocalKeys ? SRString(sr_editor_key_title((int)index)) : _shortcuts.actionTitles[index];
}

- (NSString *)bindingAtIndex:(NSUInteger)index {
    return self.editingLocalKeys ? SRString(sr_editor_key_binding((int)index)) : [_shortcuts bindingAtIndex:index];
}

- (NSString *)defaultAtIndex:(NSUInteger)index {
    return self.editingLocalKeys ? SRString(sr_editor_key_default((int)index)) : [_shortcuts defaultBindingAtIndex:index];
}

#pragma mark - Window and rows

- (void)buildWindow {
    _window = [[SRSettingsWindow alloc] initWithContentRect:NSMakeRect(0, 0, panelWidth, panelHeight)
        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
        backing:NSBackingStoreBuffered defer:NO];
    _window.releasedWhenClosed = NO;
    _window.title = @"快捷键设置";
    _window.settings = self;
    _window.delegate = self;
    NSView *root = [[SRShortcutList alloc] initWithFrame:_window.contentView.bounds];
    _window.contentView = root;
    CGFloat width = panelWidth - 2 * margin;

    _groups = [NSSegmentedControl segmentedControlWithLabels:@[@"全局快捷键", @"截图编辑器"]
        trackingMode:NSSegmentSwitchTrackingSelectOne target:self action:@selector(switchGroup:)];
    _groups.frame = NSMakeRect((panelWidth - 246) / 2, 14, 246, 30);
    _groups.selectedSegment = 0;
    [root addSubview:_groups];
    _hint = SRLabel(@"", NSMakeRect(margin, 53, width, 20), 12, NSColor.secondaryLabelColor);
    _hint.alignment = NSTextAlignmentCenter;
    [root addSubview:_hint];

    NSBox *card = [[NSBox alloc] initWithFrame:NSMakeRect(margin, 84, width, rowHeight * 9 + 2)];
    card.boxType = NSBoxCustom;
    card.titlePosition = NSNoTitle;
    card.contentViewMargins = NSZeroSize;
    card.fillColor = NSColor.controlBackgroundColor;
    card.borderColor = NSColor.separatorColor;
    card.borderWidth = 1;
    card.cornerRadius = 10;
    [root addSubview:card];

    _scroll = [[NSScrollView alloc] initWithFrame:card.contentView.bounds];
    _scroll.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    _scroll.drawsBackground = NO;
    _scroll.hasVerticalScroller = YES;
    _scroll.autohidesScrollers = YES;
    [card.contentView addSubview:_scroll];

    _status = SRLabel(@"", NSMakeRect(margin, 475, width, 20), 12, NSColor.secondaryLabelColor);
    [root addSubview:_status];
    _reset = [NSButton buttonWithTitle:@"恢复默认" target:self action:@selector(resetGroup:)];
    _reset.frame = NSMakeRect(margin - 6, 505, 142, 32);
    [root addSubview:_reset];
    NSButton *done = [NSButton buttonWithTitle:@"完成" target:_window action:@selector(performClose:)];
    done.frame = NSMakeRect(panelWidth - margin - 84, 505, 90, 32);
    done.keyEquivalent = @"\r";
    [root addSubview:done];
    [_window center];
}

- (void)show {
    if (!_window) [self buildWindow];
    [self switchGroup:nil];
    [NSApp activate];
    [_window makeKeyAndOrderFront:nil];
}

- (void)switchGroup:(id)sender {
    [self stopRecording];
    _hint.stringValue = self.editingLocalKeys
        ? @"仅在截图编辑器内生效。可单独使用字母、数字或 F1–F19。"
        : @"在其他应用中也能使用。字母和数字需搭配 ⌃、⌥ 或 ⌘，F1–F19 可单独使用。";
    _reset.title = self.editingLocalKeys ? @"恢复编辑器默认值" : @"恢复全局默认值";
    [self reloadRowsAtOffset:0];
}

- (void)showStatus:(NSString *)message error:(BOOL)error {
    _status.stringValue = message;
    _status.toolTip = message;
    _status.textColor = error ? NSColor.systemRedColor : NSColor.secondaryLabelColor;
}

- (NSString *)detailForIndex:(NSUInteger)index binding:(NSString *)binding {
    if (!self.editingLocalKeys && binding.length) {
        NSString *active = [_shortcuts activeBindingAtIndex:index];
        if (!active.length) return @"暂不可用";
        if (![binding isEqualToString:active]) {
            return [@"当前使用 " stringByAppendingString:SRChordLabel(active)];
        }
        if ([_shortcuts statusAtIndex:(int)index] == SRShortcutShared) {
            NSString *backup = _shortcuts.captureBackupBinding;
            return backup.length ? [@"备用 " stringByAppendingString:SRChordLabel(backup)] : @"可能冲突";
        }
    }
    NSString *original = [self defaultAtIndex:index];
    if (!original.length || [binding isEqualToString:original]) return @"";
    return [@"默认 " stringByAppendingString:SRChordLabel(original)];
}

- (void)addRow:(NSUInteger)index toList:(NSView *)list {
    CGFloat y = index * rowHeight;
    CGFloat width = NSWidth(list.bounds);
    NSString *title = [self titleAtIndex:index];
    NSString *binding = [self bindingAtIndex:index];

    if (index) {
        NSBox *divider = [[NSBox alloc] initWithFrame:NSMakeRect(14, y, width - 28, 1)];
        divider.boxType = NSBoxSeparator;
        divider.autoresizingMask = NSViewWidthSizable;
        [list addSubview:divider];
    }
    [list addSubview:SRLabel(title, NSMakeRect(16, y + 12, 176, 20), 13, NSColor.labelColor)];
    NSString *detail = [self detailForIndex:index binding:binding];
    NSTextField *note = SRLabel(detail, NSMakeRect(width - 284, y + 13, 116, 18), 11, NSColor.secondaryLabelColor);
    note.alignment = NSTextAlignmentRight;
    note.autoresizingMask = NSViewMinXMargin;
    [list addSubview:note];

    NSString *label = binding.length ? SRChordLabel(binding) : @"未设置";
    NSButton *button = [NSButton buttonWithTitle:label target:self action:@selector(startRecording:)];
    button.frame = NSMakeRect(width - 162, y + 6, 122, 32);
    button.autoresizingMask = NSViewMinXMargin;
    button.tag = (NSInteger)index;
    button.toolTip = [@"录制快捷键 · " stringByAppendingString:title];
    [button setAccessibilityLabel:[NSString stringWithFormat:@"%@，%@", title, label]];
    [list addSubview:button];

    NSString *help = [@"清除快捷键 · " stringByAppendingString:title];
    NSImage *icon = [NSImage imageWithSystemSymbolName:@"xmark.circle.fill" accessibilityDescription:help];
    NSButton *clear = [NSButton buttonWithImage:icon target:self action:@selector(clearBinding:)];
    clear.frame = NSMakeRect(width - 38, y + 9, 24, 24);
    clear.autoresizingMask = NSViewMinXMargin;
    clear.bordered = NO;
    clear.contentTintColor = NSColor.secondaryLabelColor;
    clear.enabled = binding.length > 0;
    clear.tag = (NSInteger)index;
    clear.toolTip = help;
    [list addSubview:clear];
}

- (void)reloadRowsAtOffset:(CGFloat)offset {
    NSUInteger count = self.rowCount;
    NSRect bounds = NSMakeRect(0, 0, _scroll.contentSize.width, count * rowHeight);
    NSView *list = [[SRShortcutList alloc] initWithFrame:bounds];
    list.autoresizingMask = NSViewWidthSizable;
    for (NSUInteger i = 0; i < count; ++i) [self addRow:i toList:list];
    _scroll.documentView = list;
    [list scrollPoint:NSMakePoint(0, offset)];
}

#pragma mark - Window-local recording

- (BOOL)isRecording {
    return _recordingButton != nil && _window.keyWindow;
}

- (void)windowDidResignKey:(NSNotification *)note { [self stopRecording]; }
- (void)windowWillClose:(NSNotification *)note { [self stopRecording]; }

- (void)stopRecording {
    if (_recordingButton) {
        _recordingButton.title = _previousTitle;
        _previousTitle = nil;
        _recordingButton.bezelColor = nil;
        _recordingButton = nil;
    }
    NSString *help = [NSString stringWithFormat:@"共 %lu 项，可滚动查看。点按右侧按键录制，修改自动保存。",
                      (unsigned long)self.rowCount];
    [self showStatus:help error:NO];
}

- (void)startRecording:(NSButton *)button {
    BOOL cancel = _recordingButton == button;
    [self stopRecording];
    if (cancel) return;
    _recordingButton = button;
    _previousTitle = button.title;
    button.title = @"请按键…";
    button.bezelColor = NSColor.controlAccentColor;
    [self showStatus:@"按下新快捷键，Esc 取消，Delete 清除当前绑定。" error:NO];
}

- (BOOL)handleKey:(NSEvent *)event {
    if (event.type != NSEventTypeKeyDown || !_window.keyWindow) return NO;
    if (!self.isRecording) {
        if (event.keyCode != kVK_Escape) return NO;
        if (!event.isARepeat) [_window performClose:nil];
        return YES;
    }
    if (event.isARepeat) return YES;
    switch (event.keyCode) {
        case kVK_Escape:
            [self stopRecording];
            break;
        case kVK_Delete:
        case kVK_ForwardDelete:
            [self clearBinding:_recordingButton];
            break;
        default: {
            NSString *chord = self.editingLocalKeys ? SREditorChord(event)
                                                   : SRChordString(event.keyCode, event.modifierFlags);
            if (chord.length) [self recordRegisteredChord:chord];
            else [self showStatus:@"请使用字母、数字或 F1–F19，可搭配修饰键。" error:YES];
        }
    }
    return YES;
}

- (void)recordRegisteredChord:(NSString *)chord {
    if (self.isRecording && chord.length) [self changeBinding:chord atIndex:_recordingButton.tag];
}

- (void)clearBinding:(NSButton *)button {
    [self changeBinding:@"" atIndex:button.tag];
}

#pragma mark - Validation and persistence

- (NSString *)otherGroupConflict:(NSString *)chord {
    if (!chord.length) return nil;
    NSString *owner = nil;
    if (self.editingLocalKeys) {
        for (NSUInteger i = 0; i < _shortcuts.actionTitles.count; ++i) {
            if ([chord isEqualToString:[_shortcuts bindingAtIndex:i]] ||
                [chord isEqualToString:[_shortcuts activeBindingAtIndex:i]]) {
                owner = _shortcuts.actionTitles[i];
                break;
            }
        }
        if ([chord isEqualToString:_shortcuts.captureBackupBinding]) owner = @"备用截图";
    } else {
        NSInteger index = SREditorOwner(chord);
        if (index != NSNotFound) owner = SRString(sr_editor_key_title((int)index));
    }
    if (!owner) return nil;
    NSString *scope = self.editingLocalKeys ? @"全局" : @"编辑器";
    return [NSString stringWithFormat:@"%@ 已用于%@「%@」，请先修改或清除它。", SRChordLabel(chord), scope, owner];
}

- (void)changeBinding:(NSString *)chord atIndex:(NSUInteger)index {
    if (!self.editingLocalKeys && chord.length && !SRParseGlobalChord(chord, NULL, NULL)) {
        [self showStatus:@"请搭配 ⌃、⌥ 或 ⌘ 使用字母或数字，或单按 F1–F19。" error:YES];
        return;
    }
    NSString *error = [self otherGroupConflict:chord];
    if (!error && self.editingLocalKeys) {
        const char *message = sr_editor_key_set((int)index, chord.UTF8String);
        if (message) error = SRString(message);
    } else if (!error && ![_shortcuts setBinding:chord atIndex:index error:&error]) {
        error = error ?: @"快捷键未能注册，请换一个组合。";
    }
    if (error) {
        [self showStatus:error error:YES];
        return;
    }
    [self bindingsChanged:@"快捷键已保存。"];
}

- (void)bindingsChanged:(NSString *)message {
    CGFloat offset = NSMinY(_scroll.contentView.bounds);
    [self stopRecording];
    [self reloadRowsAtOffset:offset];
    [self showStatus:message error:NO];
    sr_command(SRMenuBindingsChanged);
}

- (void)resetGroup:(id)sender {
    [self stopRecording];
    // Check every default first. A conflict must leave the entire group intact.
    for (NSUInteger i = 0; i < self.rowCount; ++i) {
        NSString *error = [self otherGroupConflict:[self defaultAtIndex:i]];
        if (error) {
            [self showStatus:error error:YES];
            return;
        }
    }
    if (self.editingLocalKeys) {
        sr_editor_key_reset();
    } else if (![_shortcuts restoreDefaults]) {
        [self reloadRowsAtOffset:NSMinY(_scroll.contentView.bounds)];
        [self showStatus:@"无法释放原快捷键，未更改设置。请重试。" error:YES];
        sr_command(SRMenuBindingsChanged);
        return;
    }
    [self bindingsChanged:@"已恢复本组默认快捷键。"];
}
@end
