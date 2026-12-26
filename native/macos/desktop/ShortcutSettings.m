#import "ShortcutSettings.h"
#import "KeyChord.h"
#import "Shortcuts.h"
#import "ShortcutList.h"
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

@interface SRShortcutSettings () <NSWindowDelegate, SRShortcutEditing>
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

@interface SRSettingsContent : NSView
@end
@implementation SRSettingsContent
- (BOOL)isFlipped { return YES; }
- (void)drawRect:(NSRect)dirtyRect {
    [NSColor.windowBackgroundColor setFill];
    NSRectFill(dirtyRect);
}
@end

static NSTextField *SRLabel(NSString *text, NSRect frame, CGFloat size, NSColor *color) {
    NSTextField *label = [NSTextField labelWithString:text];
    label.frame = frame;
    label.font = [NSFont systemFontOfSize:size];
    label.textColor = color;
    label.lineBreakMode = NSLineBreakByTruncatingTail;
    return label;
}

static const CGFloat panelWidth = 574;
static const CGFloat margin = 20;
typedef NS_ENUM(NSInteger, SRShortcutTab) {
    SRToolbarTab, SRGlobalTab, SREditorTab, SRReferenceTab
};

@implementation SRShortcutSettings {
    SRShortcuts *_shortcuts;
    SRSettingsWindow *_window;
    NSSegmentedControl *_groups;
    NSSegmentedControl *_toolbarKind;
    NSTextField *_hint;
    NSTextField *_status;
    NSScrollView *_scroll;
    NSButton *_recordingButton;
    NSString *_previousTitle;
    NSButton *_reset;
    NSButton *_suggest;
    NSMutableDictionary<NSNumber *, NSImage *> *_icons;
}

- (instancetype)initWithShortcuts:(SRShortcuts *)shortcuts {
    self = [super init];
    if (self) _shortcuts = shortcuts;
    return self;
}

- (BOOL)editingToolbar { return _groups.selectedSegment == SRToolbarTab; }
- (BOOL)editingLocalKeys {
    return _groups.selectedSegment == SREditorTab ||
        (self.editingToolbar && _toolbarKind.selectedSegment == 0);
}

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
    CGFloat visible = NSHeight(NSScreen.mainScreen.visibleFrame);
    CGFloat panelHeight = visible ? MIN(704, MAX(420, visible - 72)) : 704;
    _icons = [NSMutableDictionary dictionary];
    _window = [[SRSettingsWindow alloc] initWithContentRect:NSMakeRect(0, 0, panelWidth, panelHeight)
        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
        backing:NSBackingStoreBuffered defer:NO];
    _window.releasedWhenClosed = NO;
    _window.title = @"设置";
    _window.settings = self;
    _window.delegate = self;
    NSView *root = [[SRSettingsContent alloc] initWithFrame:_window.contentView.bounds];
    _window.contentView = root;
    CGFloat width = panelWidth - 2 * margin;

    _groups = [NSSegmentedControl segmentedControlWithLabels:@[@"工具栏顺序", @"全局快捷键", @"截图编辑", @"操作速查"]
        trackingMode:NSSegmentSwitchTrackingSelectOne target:self action:@selector(switchGroup:)];
    _groups.frame = NSMakeRect((panelWidth - 414) / 2, 10, 414, 30);
    _groups.selectedSegment = SRToolbarTab;
    [root addSubview:_groups];
    _toolbarKind = [NSSegmentedControl segmentedControlWithLabels:@[@"选区工具栏", @"浮动工具栏"]
        trackingMode:NSSegmentSwitchTrackingSelectOne target:self action:@selector(switchGroup:)];
    _toolbarKind.frame = NSMakeRect((panelWidth - 216) / 2, 42, 216, 26);
    _toolbarKind.selectedSegment = 0;
    [root addSubview:_toolbarKind];
    _hint = SRLabel(@"", NSMakeRect(margin, 47, width, 18), 12, NSColor.secondaryLabelColor);
    _hint.alignment = NSTextAlignmentCenter;
    [root addSubview:_hint];

    NSBox *card = [[NSBox alloc] initWithFrame:NSMakeRect(margin, 74, width, panelHeight - 150)];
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

    _status = SRLabel(@"", NSMakeRect(margin, panelHeight - 68, width, 20), 12, NSColor.secondaryLabelColor);
    [root addSubview:_status];
    _reset = [NSButton buttonWithTitle:@"恢复默认" target:self action:@selector(resetGroup:)];
    _reset.frame = NSMakeRect(margin - 6, panelHeight - 44, 124, 32);
    [root addSubview:_reset];
    _suggest = [NSButton buttonWithTitle:@"补齐推荐键" target:self action:@selector(applySuggestions:)];
    _suggest.frame = NSMakeRect(margin + 120, panelHeight - 44, 110, 32);
    _suggest.toolTip = @"只给未设置的操作添加推荐键，跳过冲突，保留已有快捷键";
    [root addSubview:_suggest];
    NSButton *done = [NSButton buttonWithTitle:@"完成" target:_window action:@selector(performClose:)];
    done.frame = NSMakeRect(panelWidth - margin - 84, panelHeight - 44, 90, 32);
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
    _suggest.hidden = _groups.selectedSegment != SRGlobalTab;
    _reset.hidden = _groups.selectedSegment == SRReferenceTab;
    _reset.title = self.editingToolbar ? @"恢复本栏默认" : @"恢复本组默认";
    _reset.toolTip = self.editingToolbar ? @"仅恢复当前工具栏的顺序，保留快捷键" : nil;
    _toolbarKind.hidden = !self.editingToolbar;
    _hint.hidden = self.editingToolbar;
    switch (_groups.selectedSegment) {
        case SRToolbarTab:
            break;
        case SRGlobalTab:
            _hint.stringValue = @"⌃ Control       ⌥ Option       ⇧ Shift       ⌘ Command";
            break;
        case SREditorTab:
            _hint.stringValue = @"框选后按字母使用工具，输入文字时不触发。";
            break;
        case SRReferenceTab:
            _hint.stringValue = @"这些按键根据当前操作生效，无需设置。";
            break;
    }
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

// Rust lends each UTF-8 string for this call only. NSImage receives a
// private copy and AppKit tints its alpha mask for the current appearance.
- (NSImage *)iconAtIndex:(NSUInteger)index {
    NSNumber *key = @(self.editingLocalKeys ? -(NSInteger)index - 1 : (NSInteger)index);
    if (_icons[key]) return _icons[key];
    NSString *svg = SRString(sr_shortcut_icon(self.editingLocalKeys, (int)index));
    if (!svg.length) return nil;
    NSImage *icon = [[NSImage alloc] initWithData:[svg dataUsingEncoding:NSUTF8StringEncoding]];
    icon.template = YES;
    if (icon) _icons[key] = icon;
    return icon;
}

- (void)addRow:(NSUInteger)index toList:(SRShortcutList *)list {
    NSString *binding = [self bindingAtIndex:index];
    NSString *original = [self defaultAtIndex:index];
    NSString *suggestion = !self.editingLocalKeys && !binding.length
        ? SRRecommendedChord((SRShortcutAction)index) : @"";
    if (suggestion.length) _suggest.enabled = YES;
    [list addCommand:index title:[self titleAtIndex:index] icon:[self iconAtIndex:index]
              binding:binding detail:[self detailForIndex:index binding:binding]
           suggestion:suggestion restore:original.length && ![original isEqual:binding] target:self];
}

- (void)addGlobalRows:(SRShortcutList *)list {
    // Presentation groups never change Carbon registration or snapshot order.
    [list addSection:@"截图入口" hint:@"推荐用数字 1"];
    [self addRow:SRCaptureKey toList:list];
    [self addRow:SRFullKey toList:list];
    [self addRow:SRClipboardKey toList:list];
    [list addSection:@"快速处理" hint:@"推荐用 ⌃⌥ + 功能字母"];
    for (NSNumber *index in @[@(SRPinKey), @(SRCopyKey), @(SRSaveKey), @(SROCRKey),
                              @(SRScrollKey), @(SRAnnotateKey), @(SRQRKey), @(SRColorKey)]) {
        [self addRow:index.unsignedIntegerValue toList:list];
    }
    [list addSection:@"贴图与历史" hint:@"推荐用 ⌃⌥ + 功能字母"];
    [self addRow:SRToggleKey toList:list];
    [self addRow:SRHistoryKey toList:list];
}

- (void)addEditorRows:(SRShortcutList *)list {
    NSString *previous = @"";
    for (int row = 0; row < sr_editor_key_count(); ++row) {
        NSString *section = SRString(sr_editor_key_section(row));
        if (![section isEqualToString:previous]) {
            [list addSection:section hint:@""];
            previous = section;
        }
        int index = sr_editor_key_index(row);
        if (index >= 0) [self addRow:(NSUInteger)index toList:list];
    }
}

- (void)addToolbarRows:(SRShortcutList *)list {
    BOOL launcher = !self.editingLocalKeys;
    [list addSection:@"工具栏从左到右" hint:launcher ? @"点按键位修改全局快捷键" : @"点按键位修改截图编辑快捷键"];
    int count = sr_toolbar_load(launcher);
    for (int row = 0; row < count; ++row) {
        SRToolbarItem item = sr_toolbar_item(row);
        NSString *title = SRString(item.title);
        BOOL editable = item.shortcut >= 0 && (NSUInteger)item.shortcut < self.rowCount;
        NSImage *icon = editable ? [self iconAtIndex:item.shortcut] :
            [NSImage imageWithSystemSymbolName:launcher ? @"gearshape" : @"xmark" accessibilityDescription:title];
        NSString *binding = editable ? [self bindingAtIndex:item.shortcut] : launcher ? @"—" : @"Esc";
        [list addToolbarItem:row count:count title:title icon:icon
                    shortcut:editable ? item.shortcut : -1 binding:binding target:self];
    }
}

- (void)applyMove:(SRToolbarMove)move row:(NSInteger)row {
    [self stopRecording];
    SRToolbarResult result = sr_toolbar_move(!self.editingLocalKeys, (int32_t)row, move);
    if (result.error) {
        // Other windows may have changed this row. Copy the borrowed error
        // before reloading the current positions through the same bridge.
        NSString *message = SRString(result.error);
        [self reloadRowsAtOffset:NSMinY(_scroll.contentView.bounds)];
        [self showStatus:message error:YES];
        return;
    }
    [self bindingsChanged:move == SRToolbarReset ? @"已恢复本栏默认顺序，快捷键保持不变。" : @"工具栏顺序已保存。"];
    for (NSView *view in _scroll.documentView.subviews) {
        if ([view isKindOfClass:NSSegmentedControl.class] && view.tag == result.row) {
            [view scrollRectToVisible:view.bounds];
            break;
        }
    }
}

- (void)moveToolbarItem:(NSSegmentedControl *)control {
    NSInteger segment = control.selectedSegment;
    if (!self.editingToolbar || segment < SRToolbarFirst || segment > SRToolbarLast ||
        ![control isEnabledForSegment:segment]) return;
    [self applyMove:(SRToolbarMove)segment row:control.tag];
}

- (void)reloadRowsAtOffset:(CGFloat)offset {
    NSRect bounds = NSMakeRect(0, 0, _scroll.contentSize.width, 0);
    SRShortcutList *list = [[SRShortcutList alloc] initWithFrame:bounds];
    _suggest.enabled = NO;
    switch (_groups.selectedSegment) {
        case SRToolbarTab: [self addToolbarRows:list]; break;
        case SRGlobalTab: [self addGlobalRows:list]; break;
        case SREditorTab: [self addEditorRows:list]; break;
        case SRReferenceTab: [list addReferenceRows]; break;
    }
    list.autoresizingMask = NSViewWidthSizable;
    _scroll.documentView = list;
    // Always-visible scrollbars reduce the available width on some Macs.
    [list setFrameSize:NSMakeSize(_scroll.contentSize.width, NSHeight(list.frame))];
    [list scrollPoint:NSMakePoint(0, offset)];
}

#pragma mark - Window-local recording

- (BOOL)isRecording {
    return _recordingButton != nil && _window.keyWindow;
}

- (void)windowDidResignKey:(NSNotification *)note { [self stopRecording]; }
- (void)windowDidBecomeKey:(NSNotification *)note {
    // A toolbar can also be rearranged directly while settings is inactive.
    if (self.editingToolbar) [self reloadRowsAtOffset:NSMinY(_scroll.contentView.bounds)];
}
- (void)windowWillClose:(NSNotification *)note { [self stopRecording]; }

- (void)stopRecording {
    if (_recordingButton) {
        _recordingButton.title = _previousTitle;
        _previousTitle = nil;
        _recordingButton.bezelColor = nil;
        _recordingButton = nil;
    }
    if (self.editingToolbar) {
        [self showStatus:@"点按键位录制，Delete 清除。调整顺序只影响当前工具栏。" error:NO];
    } else if (_groups.selectedSegment == SRReferenceTab) {
        [self showStatus:@"⌃ Control      ⌥ Option      ⇧ Shift      ⌘ Command" error:NO];
    } else if (self.editingLocalKeys) {
        [self showStatus:@"点按键位录制，× 清除绑定。滚动查看更多操作。" error:NO];
    } else {
        [self showStatus:@"虚线框为推荐键，点 ＋ 启用。点按键位可自行录制。" error:NO];
    }
}

- (void)startRecording:(NSButton *)button {
    BOOL cancel = _recordingButton == button;
    [self stopRecording];
    if (cancel) return;
    _recordingButton = button;
    _previousTitle = button.title;
    button.title = @"请按键…";
    button.bezelColor = NSColor.controlAccentColor;
    [button scrollRectToVisible:button.bounds];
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

- (void)restoreBinding:(NSButton *)button {
    [self stopRecording];
    NSString *chord = [self defaultAtIndex:button.tag];
    NSString *error = [self applyBinding:chord atIndex:button.tag];
    if (error) {
        // A single edit uses exclusive registration and never trades a
        // working key for a fallback without the user's knowledge.
        [self showStatus:[NSString stringWithFormat:@"未更改按键。%@", error] error:YES];
        return;
    }
    [self bindingsChanged:@"已恢复此项的默认快捷键。"];
}

- (void)useSuggestion:(NSButton *)button {
    [self stopRecording];
    if (_groups.selectedSegment != SRGlobalTab || [self bindingAtIndex:button.tag].length) return;
    NSString *chord = SRRecommendedChord((SRShortcutAction)button.tag);
    if (chord.length) [self changeBinding:chord atIndex:button.tag];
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

- (NSString *)applyBinding:(NSString *)chord atIndex:(NSUInteger)index {
    if (!self.editingLocalKeys && chord.length && !SRParseGlobalChord(chord, NULL, NULL)) {
        return @"请搭配 ⌃、⌥ 或 ⌘ 使用字母或数字，或单按 F1–F19。";
    }
    NSString *error = [self otherGroupConflict:chord];
    if (error) return error;
    if (self.editingLocalKeys) {
        const char *message = sr_editor_key_set((int)index, chord.UTF8String);
        if (message) return SRString(message);
    } else if (![_shortcuts setBinding:chord atIndex:index error:&error]) {
        return error ?: @"快捷键未能注册，请换一个组合。";
    }
    return nil;
}

- (void)changeBinding:(NSString *)chord atIndex:(NSUInteger)index {
    NSString *error = [self applyBinding:chord atIndex:index];
    if (error) {
        [self showStatus:error error:YES];
        return;
    }
    [self bindingsChanged:chord.length ? @"快捷键已保存。" : @"已清除该快捷键。"];
}

- (void)applySuggestions:(id)sender {
    [self stopRecording];
    if (_groups.selectedSegment != SRGlobalTab) return;
    NSUInteger applied = 0;
    NSMutableArray<NSString *> *skipped = [NSMutableArray array];
    for (NSUInteger index = 0; index < self.rowCount; ++index) {
        NSString *chord = SRRecommendedChord((SRShortcutAction)index);
        if (!chord.length || [self bindingAtIndex:index].length) continue;
        if ([self applyBinding:chord atIndex:index]) [skipped addObject:[self titleAtIndex:index]];
        else ++applied;
    }
    // Publish only once, after all successful registrations are in place.
    NSString *message = [NSString stringWithFormat:@"已启用 %lu 个推荐键，已有快捷键保持不变。", (unsigned long)applied];
    if (applied) [self bindingsChanged:message];
    if (skipped.count) {
        [self showStatus:[NSString stringWithFormat:@"已启用 %lu 项，跳过 %lu 项。请为 %@ 另行录制。",
                          (unsigned long)applied, (unsigned long)skipped.count,
                          [skipped componentsJoinedByString:@"、"]] error:YES];
    }
}

- (void)bindingsChanged:(NSString *)message {
    CGFloat offset = NSMinY(_scroll.contentView.bounds);
    [self stopRecording];
    [self reloadRowsAtOffset:offset];
    [self showStatus:message error:NO];
    sr_command(SRMenuBindingsChanged);
}

- (void)resetGroup:(id)sender {
    if (_groups.selectedSegment == SRReferenceTab) return;
    if (self.editingToolbar) {
        [self applyMove:SRToolbarReset row:0];
        return;
    }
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
