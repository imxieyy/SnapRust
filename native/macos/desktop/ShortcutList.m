// AppKit only owns layout and controls. The settings controller resolves
// conflicts, updates bindings and publishes a single snapshot per edit.
#import "ShortcutList.h"
#import "KeyChord.h"
#import "../SnapRust.h"

static const CGFloat sectionHeight = 28;
static const CGFloat rowHeight = 36;
static const CGFloat inset = 16;

static NSTextField *label(NSString *text, NSRect frame, CGFloat size, NSColor *color) {
    NSTextField *view = [NSTextField labelWithString:text];
    view.frame = frame;
    view.font = [NSFont systemFontOfSize:size];
    view.textColor = color;
    view.lineBreakMode = NSLineBreakByTruncatingTail;
    return view;
}

// A keycap is still a native button for keyboard navigation and VoiceOver.
// An unbound item uses a lighter outline so it can't be mistaken for a key.
@interface SRKeyButton : NSButton
@property BOOL unbound;
@property BOOL suggested;
@end

@implementation SRKeyButton
- (void)drawRect:(NSRect)dirtyRect {
    BOOL recording = self.bezelColor != nil;
    NSColor *accent = NSColor.controlAccentColor;
    NSBezierPath *shape = [NSBezierPath bezierPathWithRoundedRect:NSInsetRect(self.bounds, 0.5, 0.5)
                                                      xRadius:6 yRadius:6];
    BOOL suggested = self.suggested && !recording;
    NSColor *base = recording || suggested ? accent : NSColor.labelColor;
    CGFloat alpha = recording ? 0.10 : self.unbound ? 0.025 : 0.045;
    [[base colorWithAlphaComponent:self.highlighted ? 0.16 : alpha] setFill];
    [shape fill];
    if (suggested) {
        [shape setLineDash:(CGFloat[]){3, 3} count:2 phase:0];
        [[accent colorWithAlphaComponent:0.42] setStroke];
    } else {
        [(recording ? accent : NSColor.separatorColor) setStroke];
    }
    [shape stroke];
    NSColor *ink = self.unbound && !suggested && !recording ? NSColor.secondaryLabelColor : base;
    NSFont *font = [NSFont systemFontOfSize:13 weight:NSFontWeightMedium];
    NSDictionary *style = @{NSFontAttributeName:font, NSForegroundColorAttributeName:ink};
    NSSize size = [self.title sizeWithAttributes:style];
    [self.title drawAtPoint:NSMakePoint(NSMidX(self.bounds) - size.width / 2,
                                        NSMidY(self.bounds) - size.height / 2)
             withAttributes:style];
}
@end

@implementation SRShortcutList {
    BOOL _firstInSection;
    CGFloat _viewportHeight;
}

- (instancetype)initWithViewport:(NSSize)viewport {
    self = [super initWithFrame:NSMakeRect(0, 0, viewport.width, 0)];
    if (self) _viewportHeight = viewport.height;
    return self;
}

- (BOOL)isFlipped { return YES; }

- (CGFloat)appendHeight:(CGFloat)height {
    NSSize size = self.frame.size;
    [self setFrameSize:NSMakeSize(size.width, size.height + height)];
    return size.height;
}

- (void)addSection:(NSString *)title hint:(NSString *)hint {
    CGFloat y = [self appendHeight:sectionHeight];
    CGFloat width = NSWidth(self.bounds);
    NSBox *band = [[NSBox alloc] initWithFrame:NSMakeRect(0, y, width, sectionHeight)];
    band.boxType = NSBoxCustom;
    band.titlePosition = NSNoTitle;
    band.borderWidth = 0;
    band.fillColor = [NSColor.labelColor colorWithAlphaComponent:0.045];
    band.autoresizingMask = NSViewWidthSizable;
    [self addSubview:band];
    NSTextField *heading = label(title, NSMakeRect(inset, y + 6, 158, 17), 12, NSColor.labelColor);
    heading.font = [NSFont systemFontOfSize:12 weight:NSFontWeightSemibold];
    [self addSubview:heading];
    NSTextField *note = label(hint, NSMakeRect(180, y + 6, width - 180 - inset, 17),
                              11, NSColor.secondaryLabelColor);
    note.alignment = NSTextAlignmentRight;
    note.autoresizingMask = NSViewWidthSizable;
    [self addSubview:note];
    _firstInSection = YES;
}

- (CGFloat)addTitle:(NSString *)title icon:(NSImage *)icon height:(CGFloat)height right:(CGFloat)right {
    CGFloat y = [self appendHeight:height];
    CGFloat center = y + floor(height / 2);
    CGFloat x = inset;
    if (icon) {
        NSImageView *symbol = [NSImageView imageViewWithImage:icon];
        symbol.frame = NSMakeRect(x, center - 9, 18, 18);
        symbol.contentTintColor = NSColor.secondaryLabelColor;
        symbol.imageScaling = NSImageScaleProportionallyUpOrDown;
        [symbol setAccessibilityElement:NO];
        [self addSubview:symbol];
        x += 28;
    }
    if (!_firstInSection) {
        NSBox *line = [[NSBox alloc] initWithFrame:NSMakeRect(x, y, NSWidth(self.bounds) - x - inset, 1)];
        line.boxType = NSBoxSeparator;
        line.autoresizingMask = NSViewWidthSizable;
        [self addSubview:line];
    }
    _firstInSection = NO;
    // Give space to the next column even if the icon is unavailable.
    NSTextField *name = label(title, NSMakeRect(x, center - 9, right - x - 8, 19), 13, NSColor.labelColor);
    name.autoresizingMask = NSViewWidthSizable;
    name.toolTip = title;
    [self addSubview:name];
    return y;
}

- (void)addCommand:(NSUInteger)index title:(NSString *)title icon:(NSImage *)icon
           binding:(NSString *)binding detail:(NSString *)detail
        suggestion:(NSString *)suggestion restore:(BOOL)restore
            target:(id<SRShortcutEditing>)target {
    CGFloat width = NSWidth(self.bounds);
    CGFloat keyX = width - 184;
    CGFloat y = [self addTitle:title icon:icon height:rowHeight right:detail.length ? keyX - 142 : keyX];
    if (suggestion.length) {
        NSString *help = [NSString stringWithFormat:@"启用推荐键 · %@ %@", title, SRChordLabel(suggestion)];
        [self addIcon:@"plus" help:help action:@selector(useSuggestion:) target:target index:index x:width - 39 y:y];
    } else if (detail.length) {
        NSTextField *note = label(detail, NSMakeRect(keyX - 142, y + 10, 128, 17), 11,
                                  NSColor.secondaryLabelColor);
        note.alignment = NSTextAlignmentRight;
        note.toolTip = detail;
        note.autoresizingMask = NSViewMinXMargin;
        [self addSubview:note];
    }

    [self addKeycap:index title:title binding:binding suggestion:suggestion
              frame:NSMakeRect(keyX, y + 5, 112, 26) target:target];

    if (restore) {
        [self addIcon:@"arrow.counterclockwise" help:[@"恢复默认 · " stringByAppendingString:title]
               action:@selector(restoreBinding:) target:target index:index x:width - 65 y:y];
    }
    if (binding.length) {
        [self addIcon:@"xmark" help:[@"清除快捷键 · " stringByAppendingString:title]
               action:@selector(clearBinding:) target:target index:index x:width - 39 y:y];
    }
}

- (void)addKeycap:(NSInteger)index title:(NSString *)title binding:(NSString *)binding
       suggestion:(NSString *)suggestion frame:(NSRect)frame target:(id<SRShortcutEditing>)target {
    SRKeyButton *record = [[SRKeyButton alloc] initWithFrame:frame];
    record.unbound = !binding.length;
    record.bordered = NO;
    record.suggested = suggestion.length > 0;
    record.title = binding.length ? SRChordLabel(binding) : record.suggested ? SRChordLabel(suggestion) : @"未设置";
    record.target = target;
    record.action = @selector(startRecording:);
    record.autoresizingMask = NSViewMinXMargin;
    record.tag = index;
    record.toolTip = [@"录制快捷键 · " stringByAppendingString:title];
    NSString *state = record.suggested ? @"未启用，推荐 " : @"";
    [record setAccessibilityLabel:[NSString stringWithFormat:@"%@，%@%@，点按录制", title, state, record.title]];
    [self addSubview:record];
}

- (void)addToolbarItem:(NSInteger)row count:(NSInteger)count title:(NSString *)title
                  icon:(NSImage *)icon shortcut:(NSInteger)shortcut binding:(NSString *)binding
                target:(id<SRShortcutEditing>)target {
    NSString *numbered = [NSString stringWithFormat:@"%02ld  %@", (long)row + 1, title];
    // Fit both complete toolbars on a standard display. Keep the controls
    // usable on shorter screens and let NSScrollView handle any overflow.
    CGFloat available = floor((_viewportHeight - sectionHeight) / MAX(1, count));
    CGFloat height = MAX(30, MIN(rowHeight, available));
    CGFloat width = NSWidth(self.bounds);
    CGFloat keyX = width - 305;
    CGFloat y = [self addTitle:numbered icon:icon height:height right:keyX];
    CGFloat center = y + floor(height / 2);
    NSRect keyFrame = NSMakeRect(keyX, center - 12, 98, 24);
    if (shortcut >= 0) {
        // Use the command ID for recording, never its current toolbar position.
        [self addKeycap:shortcut title:title binding:binding suggestion:@"" frame:keyFrame target:target];
    } else {
        NSTextField *fixed = label(binding, NSMakeRect(keyX, center - 9, NSWidth(keyFrame), 19), 13, NSColor.secondaryLabelColor);
        fixed.alignment = NSTextAlignmentCenter;
        fixed.autoresizingMask = NSViewMinXMargin;
        fixed.toolTip = @"此操作没有可修改的快捷键";
        [self addSubview:fixed];
    }

    NSSegmentedControl *move = [NSSegmentedControl segmentedControlWithLabels:@[@"首位", @"上移", @"下移", @"末位"]
        trackingMode:NSSegmentSwitchTrackingMomentary target:target action:@selector(moveToolbarItem:)];
    move.tag = row;
    move.frame = NSMakeRect(width - 198, center - 14, 180, 28);
    move.autoresizingMask = NSViewMinXMargin;
    [move setAccessibilityLabel:[@"调整位置 · " stringByAppendingString:title]];
    [move setEnabled:row > 0 forSegment:SRToolbarFirst];
    [move setEnabled:row > 0 forSegment:SRToolbarUp];
    [move setEnabled:row + 1 < count forSegment:SRToolbarDown];
    [move setEnabled:row + 1 < count forSegment:SRToolbarLast];
    [self addSubview:move];
}

- (void)addIcon:(NSString *)name help:(NSString *)help action:(SEL)action
         target:(id)target index:(NSUInteger)index x:(CGFloat)x y:(CGFloat)y {
    NSImage *icon = [NSImage imageWithSystemSymbolName:name accessibilityDescription:help];
    NSButton *button = [NSButton buttonWithImage:icon target:target action:action];
    button.frame = NSMakeRect(x, y + 6, 24, 24);
    button.autoresizingMask = NSViewMinXMargin;
    button.bordered = NO;
    button.contentTintColor = action == @selector(useSuggestion:)
        ? NSColor.controlAccentColor : NSColor.tertiaryLabelColor;
    button.tag = index;
    button.toolTip = help;
    [button setAccessibilityLabel:help];
    [self addSubview:button];
}

- (void)addReference:(NSString *)title keys:(NSString *)keys {
    CGFloat keyX = NSWidth(self.bounds) - 202;
    CGFloat y = [self addTitle:title icon:nil height:rowHeight right:keyX];
    NSTextField *key = label(keys, NSMakeRect(keyX, y + 9, 186, 19),
                             13, NSColor.secondaryLabelColor);
    key.alignment = NSTextAlignmentRight;
    key.autoresizingMask = NSViewMinXMargin;
    [self addSubview:key];
}

- (void)addReferenceRows {
    [self addSection:@"框选与调整" hint:@"方向键按原图像素移动"];
    [self addReference:@"选择整个屏幕或整张图片" keys:@"⌘A"];
    [self addReference:@"移动选区或标注 1 像素 / 10 像素" keys:@"方向键 / ⇧ 方向键"];
    [self addReference:@"复制选区 / 取消" keys:@"回车 / Esc"];
    [self addReference:@"工具栏排序 / 移动图标" keys:@"右键点图标 / ← →"];
    [self addReference:@"结束排序" keys:@"回车 / Esc"];
    [self addSection:@"标注与识别" hint:@"文字输入时保留输入法按键"];
    [self addReference:@"删除标注 / 取消选中" keys:@"Delete / Esc"];
    [self addReference:@"修改已有文字" keys:@"双击文字"];
    [self addReference:@"确认文字 / 换行" keys:@"回车 / ⇧ 回车"];
    [self addReference:@"复制所选文字 / 识别整个选区" keys:@"⌘C / ⌘A"];
    [self addReference:@"取消本段文字或退出选字" keys:@"Esc"];
    [self addReference:@"关闭编辑器" keys:@"⌘W"];
    [self addReference:@"重做" keys:@"⌘Y"];
    [self addSection:@"长截图与贴图" hint:@"按键只作用于当前窗口"];
    [self addReference:@"完成长截图 / 取消拼接" keys:@"回车 / Esc"];
    [self addReference:@"切换长图全览与细节" keys:@"空格"];
    [self addReference:@"缩放贴图 / 调整透明度" keys:@"滚动 / ⌥ 滚动"];
    [self addReference:@"复制原图 / 另存贴图" keys:@"⌘C / ⌘S"];
    [self addReference:@"还原贴图 / 关闭当前贴图" keys:@"双击或 ⌘0 / Esc"];
}
@end
