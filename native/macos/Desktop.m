// AppKit operations stay on the main thread. In split mode the resident
// owns the status menu and hotkeys, and the UI session owns all pin windows.
#import "SnapRust.h"
#import "desktop/PickerProbe.h"
#import <libproc.h>
#import <sys/resource.h>
#import <unistd.h>
#import "desktop/MenuItem.h"
#import "desktop/KeyChord.h"
#import "desktop/ShortcutSettings.h"
#import "desktop/PinController.h"
#import "desktop/PinView.h"
#import "desktop/Shortcuts.h"
#import "desktop/StatusIcon.h"

typedef NS_ENUM(NSUInteger, SRDesktopRole) {
    SRResidentDesktop,
    SRSessionDesktop,
};

static const SRMenuCommand commandForKey[] = {
    [SRCaptureKey] = SRMenuCapture,
    [SRClipboardKey] = SRMenuPinClipboard,
    [SRToggleKey] = SRMenuTogglePins,
    [SROCRKey] = SRMenuOCR,
    [SRAnnotateKey] = SRMenuAnnotate,
    [SRPinKey] = SRMenuPin,
    [SRSaveKey] = SRMenuSave,
    [SRCopyKey] = SRMenuCopy,
    [SRFullKey] = SRMenuFull,
    [SRColorKey] = SRMenuColor,
    [SRQRKey] = SRMenuQR,
    [SRScrollKey] = SRMenuScroll,
    [SRHistoryKey] = SRMenuHistory,
};

@interface SRDesktop : NSObject <SRShortcutTarget>
@property (nonatomic, readonly) SRDesktopRole role;
@property (nonatomic, readonly) SRPinController *pins;
@property (nonatomic, readonly) SRShortcuts *shortcuts;
- (void)install:(SRDesktopRole)role;
- (void)uninstall;
- (void)offerRecoveryMenu;
- (void)updatePinMenu:(NSUInteger)count hidden:(BOOL)hidden;
- (void)applyGlobalKeys:(NSString *)snapshot;
- (NSMenu *)moreToolsMenu;
- (void)showSettings:(id)sender;
@end

@implementation SRDesktop {
    NSStatusItem *_status;
    SRShortcutSettings *_settings;
    NSMenuItem *_clipboard;
    NSMenuItem *_visibility;
    NSMenuItem *_closeAll;
}

- (void)install:(SRDesktopRole)role {
    _role = role;
    NSMenu *menu = [[NSMenu alloc] initWithTitle:@"SnapRust"];
    menu.autoenablesItems = NO;

    NSMenuItem *capture = SRAddMenuItem(menu, @"截图（自由框选）", @"viewfinder", self, @selector(keyItem:));
    _clipboard = SRAddMenuItem(menu, @"剪贴板贴图", @"pin", self, @selector(keyItem:));
    _visibility = SRAddMenuItem(menu, @"隐藏全部贴图", @"eye.slash", self, @selector(keyItem:));
    capture.tag = SRCaptureKey;
    _clipboard.tag = SRClipboardKey;
    _visibility.tag = SRToggleKey;
    _closeAll = SRAddMenuItem(menu, @"关闭全部贴图", @"xmark.rectangle", self, @selector(closeAll:));
    [self updatePinMenu:0 hidden:NO];
    if (role != SRResidentDesktop) {
        _pins = [SRPinController new];
        __weak SRDesktop *owner = self;
        _pins.onChange = ^(NSUInteger count, BOOL hidden, BOOL busy) {
            [owner updatePinMenu:count hidden:hidden];
            if (role == SRSessionDesktop) sr_session_pins_changed((uint32_t)count, hidden, busy);
        };
        [_pins observeScreens];
    }

    // A session copies the pin menu items into its More menu. Only the
    // resident may read system registrations or acquire Carbon handles.
    if (role == SRSessionDesktop) {
        _shortcuts = [[SRShortcuts alloc] initWithDefaults:nil];
        return;
    }
    _shortcuts = [SRShortcuts new];
    _status = [NSStatusBar.systemStatusBar statusItemWithLength:NSSquareStatusItemLength];
    _status.button.image = SRStatusIcon();
    _status.button.toolTip = _status.button.image.accessibilityDescription;

    [menu addItem:NSMenuItem.separatorItem];
    NSMenu *history = [[NSMenu alloc] initWithTitle:@"截图历史"];
    history.autoenablesItems = NO;
    SRAddMenuItem(menu, @"截图历史", @"clock", nil, NULL).submenu = history;
    NSMenuItem *viewHistory = SRAddMenuItem(history, @"查看历史…", @"clock", self, @selector(command:));
    viewHistory.tag = SRMenuHistory;
    [_shortcuts installWithTarget:self capture:capture clipboard:_clipboard
                        visibility:_visibility history:viewHistory];
    SRAddMenuItem(history, @"记录截图历史（仅本次运行）", nil, self, @selector(command:)).tag = SRMenuToggleHistory;
    SRAddMenuItem(history, @"清空历史", @"trash", self, @selector(command:)).tag = SRMenuClearHistory;
    SRAddMenuItem(menu, @"快捷键设置…", @"keyboard", self, @selector(showSettings:));
    SRAddMenuItem(menu, @"打开 SnapRust", @"macwindow", self, @selector(command:)).tag = SRMenuHome;
    [menu addItem:NSMenuItem.separatorItem];
    SRAddMenuItem(menu, @"退出 SnapRust", @"power", self, @selector(command:)).tag = SRMenuQuit;
    _status.menu = menu;
}

// If the resident unexpectedly quits, leave hidden references hidden.
// The user can still show or close them without another global hotkey.
- (void)offerRecoveryMenu {
    if (_role != SRSessionDesktop || _status) return;
    NSMenu *menu = [[NSMenu alloc] initWithTitle:@"SnapRust"];
    menu.autoenablesItems = NO;
    [_visibility.menu removeItem:_visibility];
    [_closeAll.menu removeItem:_closeAll];
    [menu addItem:_visibility];
    [menu addItem:_closeAll];
    SRAddMenuItem(menu, @"退出 SnapRust", @"power", self, @selector(command:)).tag = SRMenuQuit;
    _status = [NSStatusBar.systemStatusBar statusItemWithLength:NSSquareStatusItemLength];
    _status.button.image = SRStatusIcon();
    _status.menu = menu;
}

- (void)uninstall {
    [_shortcuts uninstall];
    if (_status) [NSStatusBar.systemStatusBar removeStatusItem:_status];
    [_pins invalidate];
}

- (void)applyGlobalKeys:(NSString *)snapshot {
    if (_role != SRSessionDesktop || ![_shortcuts applySnapshot:snapshot]) return;
    SRDisplayChord(_clipboard, [_shortcuts activeBindingAtIndex:SRClipboardKey]);
    SRDisplayChord(_visibility, [_shortcuts activeBindingAtIndex:SRToggleKey]);
}

- (void)updatePinMenu:(NSUInteger)count hidden:(BOOL)hidden {
    _visibility.enabled = _closeAll.enabled = count > 0;
    _visibility.title = hidden ? @"恢复全部贴图" : @"隐藏全部贴图";
    _visibility.image = [NSImage imageWithSystemSymbolName:hidden ? @"eye" : @"eye.slash"
                                  accessibilityDescription:_visibility.title];
    _closeAll.title = count ? [NSString stringWithFormat:@"关闭全部贴图（%lu）",
                                    (unsigned long)count] : @"关闭全部贴图";
}

- (void)showSettings:(id)sender {
    if (_role == SRSessionDesktop) {
        sr_command(SRMenuSettings);
        return;
    }
    if (!_settings) _settings = [[SRShortcutSettings alloc] initWithShortcuts:self.shortcuts];
    [_settings show];
}

- (void)addAction:(SRShortcutAction)action toMenu:(NSMenu *)menu title:(NSString *)title symbol:(NSString *)symbol {
    NSMenuItem *item = SRAddMenuItem(menu, title, symbol, self, @selector(keyItem:));
    item.tag = action;
    SRDisplayChord(item, [_shortcuts activeBindingAtIndex:action]);
}

- (NSMenu *)moreToolsMenu {
    NSMenu *menu = [[NSMenu alloc] initWithTitle:@"更多工具"];
    menu.autoenablesItems = NO;
    // Copy the current labels, enabled states and registered shortcuts.
    // An NSMenuItem cannot belong to two menus at the same time.
    for (NSMenuItem *source in @[_clipboard, _visibility]) {
        NSMenuItem *item = [source copy];
        item.target = self;
        [menu addItem:item];
    }
    [menu addItem:NSMenuItem.separatorItem];
    [self addAction:SRFullKey toMenu:menu title:@"全屏截图" symbol:@"display"];
    [self addAction:SRColorKey toMenu:menu title:@"屏幕取色" symbol:@"eyedropper"];
    [self addAction:SRQRKey toMenu:menu title:@"识别二维码" symbol:@"qrcode.viewfinder"];
    [self addAction:SRScrollKey toMenu:menu title:@"长截图" symbol:@"arrow.up.and.down.square"];
    [menu addItem:NSMenuItem.separatorItem];
    [self addAction:SRHistoryKey toMenu:menu title:@"截图历史" symbol:@"clock"];
    SRAddMenuItem(menu, @"示例练习", @"photo", self, @selector(command:)).tag = SRMenuPractice;

    [menu addItem:NSMenuItem.separatorItem];
    SRAddMenuItem(menu, @"快捷键设置…", @"keyboard", self, @selector(showSettings:));
    NSString *preferred = [_shortcuts bindingAtIndex:SRCaptureKey];
    SRShortcutStatus status = [_shortcuts statusAtIndex:SRCaptureKey];
    if (status == SRShortcutShared) {
        if (_shortcuts.captureBackupBinding.length) {
            NSMenuItem *backup = SRAddMenuItem(menu, @"备用截图", @"viewfinder", self, @selector(keyItem:));
            backup.tag = SRCaptureKey;
            SRDisplayChord(backup, _shortcuts.captureBackupBinding);
        }
        SRAddMenuItem(menu, @"Control + 1 可能被其他应用占用", nil, nil, NULL).enabled = NO;
    }
    if (preferred.length && status != SRShortcutPreferred) {
        NSString *name = [preferred isEqual:@"ctrl-1"] ? @"Control + 1" : SRChordLabel(preferred);
        NSString *title = [@"重试 " stringByAppendingString:name];
        NSMenuItem *retry = SRAddMenuItem(menu, title, @"arrow.clockwise", self, @selector(command:));
        retry.tag = SRMenuRetry;
        retry.toolTip = status == SRShortcutFallback ? @"当前使用备用快捷键 ⌃⌥2" : @"快捷键未能注册，请解除占用后重试";
    }
    return menu;
}

- (void)command:(NSMenuItem *)item {
    if (item.tag == SRMenuToggleHistory) {
        item.state = item.state == NSControlStateValueOn ? NSControlStateValueOff : NSControlStateValueOn;
    }
    sr_command((int)item.tag);
}

- (void)keyItem:(NSMenuItem *)item { [self runAction:(SRShortcutAction)item.tag]; }

- (void)closeAll:(id)sender {
    if (_role == SRResidentDesktop) sr_command(SRMenuClosePins);
    else [_pins closeAll];
}

- (void)invokeKey:(SRShortcutAction)action chord:(NSString *)chord {
    // Carbon consumes registered shortcuts before the recorder receives keyDown.
    if (_settings.isRecording) {
        [_settings recordRegisteredChord:chord];
        return;
    }
    [self runAction:action];
}

- (void)runAction:(SRShortcutAction)action {
    if (_pins && action == SRClipboardKey) [_pins pinClipboard];
    else if (_pins && action == SRToggleKey) [_pins toggleVisibility];
    else if (action <= SRHistoryKey) {
        [_pins dismissToast];
        sr_command(commandForKey[action]);
    }
}
@end

static SRDesktop *desktop;

static SRPickerProbe *pickerProbe;

bool sr_measure_picker_start(bool manual) {
    if (desktop || pickerProbe) return false;
    SRPickerProbe *probe = [SRPickerProbe new];
    if (![probe start:manual target:[SRDesktop new]]) return false;
    pickerProbe = probe;
    return true;
}

// The explicit live measurement runs in its own process. It uses the same
// on-screen panels as a normal session but never takes over global hotkeys.
static SRPinController *measurementPins;

bool sr_measure_start(void) {
    if (desktop || !CGPreflightScreenCaptureAccess()) return false;
    measurementPins = [SRPinController new];
    return true;
}

bool sr_measure_pin_visible(void) {
    if (!measurementPins) return false;
    for (NSWindow *panel in NSApp.windows) {
        if ([panel.contentView isKindOfClass:SRPinView.class] &&
            ((SRPinView *)panel.contentView).hasDrawnImage && panel.visible) return true;
    }
    return false;
}

void sr_close_measurement_pin(void) {
    [measurementPins closeAll];
}

void sr_report_memory(void) {
    struct rusage_info_v4 usage;
    if (proc_pid_rusage(getpid(), RUSAGE_INFO_V4, (rusage_info_t *)&usage) == 0) {
        fprintf(stderr, "physical_bytes=%llu peak_bytes=%llu\n",
                usage.ri_phys_footprint, usage.ri_lifetime_max_phys_footprint);
    }
}

static void installDesktop(SRDesktopRole role) {
    if (desktop || pickerProbe) return;
    desktop = [SRDesktop new];
    [desktop install:role];
}

void sr_install_resident(void) { installDesktop(SRResidentDesktop); }
void sr_install_session(void) { installDesktop(SRSessionDesktop); }

void sr_session_pin_menu(uint32_t count, bool hidden) {
    if (desktop.role == SRResidentDesktop) [desktop updatePinMenu:count hidden:hidden];
}

// Main thread only. Rust copies the borrowed bytes before the next call.
const char *sr_session_global_keys(void) {
    static NSString *snapshot;
    snapshot = [desktop.shortcuts snapshot];
    return snapshot.UTF8String ?: "";
}

void sr_session_apply_global_keys(const char *snapshot) {
    if (snapshot) [desktop applyGlobalKeys:[NSString stringWithUTF8String:snapshot]];
}

void sr_uninstall(void) {
    [pickerProbe uninstall];
    pickerProbe = nil;
    [desktop uninstall];
    desktop = nil;
}

static NSRect SRPinFrame(NSRect display, double x, double y, double width, double height) {
    // Display-local top-left points to AppKit global bottom-left points.
    if (!isfinite(x) || !isfinite(y) || !isfinite(width) || !isfinite(height) ||
        x < 0 || y < 0 || width <= 0 || height <= 0 ||
        x + width > NSWidth(display) + 1e-6 || y + height > NSHeight(display) + 1e-6)
        return NSZeroRect;
    return NSMakeRect(NSMinX(display) + x, NSMaxY(display) - y - height, width, height);
}

// False leaves the editor and history untouched. A disconnected display must
// never redirect the selected pixels to another screen without user intent.
bool sr_pin(CGDataProviderRef provider, uint32_t w, uint32_t h, bool bgra, uint32_t display_id,
            double x, double y, double point_width, double point_height, void *sourceView) {
    SRPinController *pins = desktop.pins ?: measurementPins;
    if (!pins || !provider || !w || !h) return false;
    NSRect frame = NSZeroRect;
    if (display_id) {
        for (NSScreen *screen in NSScreen.screens) {
            if ([screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue] != display_id) continue;
            frame = SRPinFrame(screen.frame, x, y, point_width, point_height);
            break;
        }
        if (NSIsEmptyRect(frame)) return false;
    }
    CGImageRef image = SRCreatePinImage(provider, w, h, bgra);
    if (!image) return false;
    // Borrow GPUI's NSView only for this call. The pending focus operation
    // keeps a weak reference to its window, never the borrowed pointer.
    NSWindow *source = ((__bridge NSView *)sourceView).window;
    BOOL shown = [pins showImage:image frame:frame closing:source];
    CGImageRelease(image);
    return shown;
}

void sr_pin_clipboard(void) { [desktop.pins pinClipboard]; }

void sr_toggle_pins(void) { [desktop.pins toggleVisibility]; }

void sr_close_all_pins(void) { [desktop.pins closeAll]; }

bool sr_pin_io_pending(void) { return desktop.pins.hasPendingOperations; }

void sr_recover_session_menu(void) { [desktop offerRecoveryMenu]; }

void sr_show_settings(void) {
    dispatch_async(dispatch_get_main_queue(), ^{ [desktop showSettings:nil]; });
}

// Rust copies this borrowed UTF-8 string synchronously on the main thread.
// -1 selects the extra backup registration for shared Control+1.
const char *sr_active_shortcut(int index) {
    NSString *value = index == -1 ? desktop.shortcuts.captureBackupBinding
                                  : [desktop.shortcuts activeBindingAtIndex:(NSUInteger)index];
    return value.UTF8String ?: "";
}

// Mirrors SRShortcutStatus. Before install and after uninstall this returns 0.
int sr_shortcut_status(int index) {
    return [desktop.shortcuts statusAtIndex:index];
}

// Main-thread only. Re-check the system reservations at the user's request.
int sr_retry_capture(void) {
    if (desktop.role == SRSessionDesktop) {
        sr_command(SRMenuRetry);
        return [desktop.shortcuts statusAtIndex:SRCaptureKey];
    }
    return [desktop.shortcuts retryCapture];
}

// GPUI lends the NSView on the main thread. Menu tracking enters an AppKit
// run loop, so wait until GPUI releases its borrow and skip a closed home bar.
void sr_more_tools(void *view) {
    __weak NSView *anchor = (__bridge NSView *)view;
    __weak NSWindow *origin = anchor.window;
    dispatch_async(dispatch_get_main_queue(), ^{
        NSView *content = anchor;
        NSWindow *window = origin;
        if (!desktop || !window.visible || window.miniaturized ||
            content.window != window || content.hiddenOrHasHiddenAncestor) return;
        NSRect bounds = content.bounds;
        CGFloat x = MAX(NSMinX(bounds), NSMaxX(bounds) - 60);
        CGFloat y = content.isFlipped ? NSMaxY(bounds) + 4 : NSMinY(bounds) - 4;
        [[desktop moreToolsMenu] popUpMenuPositioningItem:nil atLocation:NSMakePoint(x, y) inView:content];
    });
}
