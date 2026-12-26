#import "Shortcuts.h"
#import "KeyChord.h"
#import "ShortcutSettings.h"
#import <Carbon/Carbon.h>

// The preferences use stable names rather than the order of the settings rows.
// An absent value uses the default. An explicit empty string disables a key.
static NSString *const preferencesKey = @"SnapRust.GlobalShortcuts.v1";
static const struct {
    __unsafe_unretained NSString *identifier;
    __unsafe_unretained NSString *title;
    __unsafe_unretained NSString *preferred;
    __unsafe_unretained NSString *fallback;
    __unsafe_unretained NSString *suggestion;
} actions[] = {
    [SRCaptureKey]   = {@"capture",   @"自由截图",       @"ctrl-1",      @"ctrl-alt-2",     @""},
    [SRClipboardKey] = {@"clipboard", @"剪贴板贴图",     @"shift-cmd-1", @"ctrl-alt-1",     @""},
    [SRToggleKey]    = {@"toggle",    @"隐藏或恢复贴图", @"ctrl-alt-h",  @"ctrl-alt-cmd-h", @""},
    [SROCRKey]       = {@"ocr",       @"OCR 识别文字",   @"", @"", @"ctrl-alt-o"},
    [SRAnnotateKey]  = {@"annotate",  @"文字标注",       @"", @"", @"ctrl-alt-t"},
    [SRPinKey]       = {@"pin",       @"截图贴图",       @"", @"", @"ctrl-alt-p"},
    [SRSaveKey]      = {@"save",      @"截图保存",       @"", @"", @"ctrl-alt-s"},
    [SRCopyKey]      = {@"copy",      @"截图复制",       @"", @"", @"ctrl-alt-c"},
    [SRFullKey]      = {@"full",      @"全屏截图",       @"", @"", @"ctrl-shift-1"},
    [SRColorKey]     = {@"color",     @"屏幕取色",       @"", @"", @"ctrl-alt-i"},
    [SRQRKey]        = {@"qr",        @"读取二维码",     @"", @"", @"ctrl-alt-q"},
    [SRScrollKey]    = {@"scroll",    @"长截图",         @"", @"", @"ctrl-alt-l"},
    [SRHistoryKey]   = {@"history",   @"截图历史",       @"", @"", @"ctrl-alt-r"},
};
enum { actionCount = sizeof(actions) / sizeof(actions[0]), eventSignature = 0x5352504E };

NSString *SRRecommendedChord(SRShortcutAction action) {
    return action < actionCount ? actions[action].suggestion : @"";
}

// A fresh token distinguishes delayed Carbon events after a reassignment and
// identifies the additional capture key while Control+1 is shared.
typedef struct {
    EventHotKeyRef handle;
    UInt32 token;
    NSString *__strong chord;
    SRShortcutStatus status;
} Registration;

static BOOL SRReleaseKey(Registration *binding) {
    if (binding->handle && UnregisterEventHotKey(binding->handle) != noErr) return NO;
    *binding = (Registration){0};
    return YES;
}

static NSArray *SRSystemKeys(void) {
    CFArrayRef keys = NULL;
    if (CopySymbolicHotKeys(&keys) != noErr) return nil;
    return CFBridgingRelease(keys);
}

static BOOL SRSystemUses(NSArray *keys, UInt32 code, UInt32 flags) {
    for (NSDictionary *entry in keys) {
        if ([entry[(__bridge NSString *)kHISymbolicHotKeyEnabled] boolValue] &&
            [entry[(__bridge NSString *)kHISymbolicHotKeyCode] unsignedIntValue] == code &&
            [entry[(__bridge NSString *)kHISymbolicHotKeyModifiers] unsignedIntValue] == flags)
            return YES;
    }
    return NO;
}

@interface SRShortcuts ()
- (BOOL)deliverToken:(UInt32)token event:(EventRef)event;
@end

// The desktop owns the shortcut controller until the handler is removed.
// Registration, dispatch and teardown run on the main thread.
static OSStatus SRHotkeyHandler(EventHandlerCallRef next, EventRef event, void *context) {
    (void)next;
    EventHotKeyID key;
    OSStatus result = GetEventParameter(event, kEventParamDirectObject, typeEventHotKeyID,
                                       NULL, sizeof(key), NULL, &key);
    if (result != noErr || key.signature != eventSignature) return eventNotHandledErr;
    SRShortcuts *shortcuts = (__bridge SRShortcuts *)context;
    return [shortcuts deliverToken:key.id event:event] ? noErr : eventNotHandledErr;
}

@implementation SRShortcuts {
    NSUserDefaults *_defaults;
    NSString *_wanted[actionCount];
    Registration _active[actionCount];
    Registration _backup;
    UInt32 _nextToken;
    EventHandlerRef _handler;
    void (^_captureProbe)(NSTimeInterval);
    __weak id<SRShortcutTarget> _target;
    NSMenuItem *_items[actionCount];
}

- (instancetype)init {
    return [self initWithDefaults:NSUserDefaults.standardUserDefaults];
}

- (instancetype)initWithDefaults:(NSUserDefaults *)defaults {
    self = [super init];
    if (!self) return nil;
    _defaults = defaults;
    NSDictionary *stored = [defaults dictionaryForKey:preferencesKey];
    NSMutableArray *titles = [NSMutableArray arrayWithCapacity:actionCount];
    for (NSUInteger i = 0; i < actionCount; ++i) {
        [titles addObject:actions[i].title];
        NSString *value = stored[actions[i].identifier];
        BOOL valid = [value isKindOfClass:NSString.class] &&
                     (!value.length || SRParseGlobalChord(value, NULL, NULL));
        _wanted[i] = valid ? [value copy] : actions[i].preferred;
    }
    _actionTitles = [titles copy];
    return self;
}

- (NSString *)defaultBindingAtIndex:(NSUInteger)index {
    return index < actionCount ? actions[index].preferred : @"";
}

- (NSString *)bindingAtIndex:(NSUInteger)index {
    return index < actionCount ? _wanted[index] : @"";
}

- (NSString *)activeBindingAtIndex:(NSUInteger)index {
    return index < actionCount ? (_active[index].chord ?: @"") : @"";
}

- (NSString *)captureBackupBinding { return _backup.chord ?: @""; }

- (SRShortcutStatus)statusAtIndex:(int)index {
    return index >= 0 && index < actionCount ? _active[index].status : SRShortcutUnavailable;
}

// The first element is the optional extra backup for shared Control+1.
// Rows follow SRShortcutAction order. An empty preferred key means disabled.
- (NSString *)snapshot {
    NSMutableArray *keys = [NSMutableArray arrayWithObject:self.captureBackupBinding];
    for (NSUInteger i = 0; i < actionCount; ++i) {
        [keys addObject:@[_wanted[i], [self activeBindingAtIndex:i], @(_active[i].status)]];
    }
    NSData *data = [NSJSONSerialization dataWithJSONObject:keys options:0 error:nil];
    return [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
}

static BOOL validChordOrEmpty(id value) {
    return [value isEqual:@""] || SRParseGlobalChord(value, NULL, NULL);
}

- (BOOL)applySnapshot:(NSString *)snapshot {
    // Only a session created without a preferences store can accept a mirror.
    // Validate the complete message before changing any displayed shortcut.
    if (_handler || _defaults || !snapshot.length || snapshot.length > 1024) return NO;
    NSData *data = [snapshot dataUsingEncoding:NSUTF8StringEncoding];
    NSArray *keys = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    if (![keys isKindOfClass:NSArray.class] || keys.count != actionCount + 1 ||
        !validChordOrEmpty(keys.firstObject)) return NO;
    for (NSUInteger i = 0; i < actionCount; ++i) {
        NSArray *row = keys[i + 1];
        if (![row isKindOfClass:NSArray.class] || row.count != 3 ||
            !validChordOrEmpty(row[0]) || !validChordOrEmpty(row[1]) ||
            ![row[2] isKindOfClass:NSNumber.class] ||
            ![@[@(SRShortcutUnavailable), @(SRShortcutPreferred),
                @(SRShortcutFallback), @(SRShortcutShared)] containsObject:row[2]]) return NO;
    }
    _backup.chord = keys.firstObject;
    for (NSUInteger i = 0; i < actionCount; ++i) {
        NSArray *row = keys[i + 1];
        _wanted[i] = row[0];
        _active[i].chord = row[1];
        _active[i].status = [row[2] intValue];
    }
    return YES;
}

- (BOOL)deliverToken:(UInt32)token event:(EventRef)event {
    if (!token) return NO;
    if (token == _backup.token) {
        [_target invokeKey:SRCaptureKey chord:_backup.chord];
        return YES;
    }
    for (unsigned i = 0; i < actionCount; ++i) {
        if (token == _active[i].token) {
            // The Carbon event is borrowed only during this call.
            if (_captureProbe) _captureProbe(GetEventTime(event));
            else [_target invokeKey:(SRShortcutAction)i chord:_active[i].chord];
            return YES;
        }
    }
    return NO;
}

- (void)refreshItem:(NSUInteger)index {
    NSMenuItem *item = _items[index];
    if (!item) return;
    SRDisplayChord(item, [self activeBindingAtIndex:index]);
    switch (_active[index].status) {
        case SRShortcutPreferred:
            item.toolTip = nil;
            break;
        case SRShortcutShared:
            item.toolTip = _backup.handle ? @"Control + 1 有冲突时可用 ⌃⌥2" : @"Control + 1 可能被其他应用占用";
            break;
        case SRShortcutFallback:
            item.toolTip = @"默认快捷键已被占用，当前使用备用快捷键";
            break;
        case SRShortcutUnavailable:
            item.toolTip = _wanted[index].length ? @"快捷键已被占用，请在快捷键设置中重新录制" : nil;
            break;
    }
}

// Reserve both configured and live fallback keys. Restoring preferences in a
// different order must not let an automatic backup steal a user's assignment.
- (NSString *)conflictForChord:(NSString *)chord excluding:(NSUInteger)index {
    // These fixed editor and application commands are not configurable rows.
    if ([@[@"cmd-a", @"cmd-w", @"cmd-y"] containsObject:chord])
        return @"这是编辑器保留的快捷键，请换一个组合";
    if ([@[@"cmd-q", @"cmd-h", @"cmd-m", @"cmd-v", @"cmd-x", @"ctrl-cmd-q"] containsObject:chord])
        return @"这是 macOS 常用快捷键，请换一个组合";
    for (NSUInteger i = 0; i < actionCount; ++i) {
        if (i != index && ([_wanted[i] isEqual:chord] || [_active[i].chord isEqual:chord])) {
            return [NSString stringWithFormat:@"已用于「%@」，请先清除原快捷键", actions[i].title];
        }
    }
    if (index != SRCaptureKey && [_backup.chord isEqual:chord]) return @"已用于备用截图，请换一个组合";
    if (SREditorUsesChord(chord)) return @"已用于截图编辑，请换一个组合";
    return nil;
}

// Only the original default Control+1 can be shared. A user edit always
// requires an exclusive registration so a failed edit keeps the current key.
- (Registration)registerChord:(NSString *)chord reserved:(NSArray *)reserved share:(BOOL)share {
    UInt32 code, flags;
    if (!_handler || !SRParseGlobalChord(chord, &code, &flags) || SRSystemUses(reserved, code, flags))
        return (Registration){0};
    EventHotKeyID identity = {eventSignature, ++_nextToken};
    EventHotKeyRef handle = NULL;
    OSStatus result = RegisterEventHotKey(code, flags, identity, GetApplicationEventTarget(),
                                          kEventHotKeyExclusive, &handle);
    SRShortcutStatus status = SRShortcutPreferred;
    if (share && reserved && result == eventHotKeyExistsErr) {
        result = RegisterEventHotKey(code, flags, identity, GetApplicationEventTarget(),
                                     kEventHotKeyNoOptions, &handle);
        status = SRShortcutShared;
    }
    if (result != noErr) return (Registration){0};
    return (Registration){handle, identity.id, [chord copy], status};
}

- (void)bind:(NSUInteger)index reserved:(NSArray *)reserved {
    NSString *chord = _wanted[index];
    BOOL original = [chord isEqual:actions[index].preferred];
    if (chord.length && ![self conflictForChord:chord excluding:index]) {
        _active[index] = [self registerChord:chord reserved:reserved share:original && index == SRCaptureKey];
    }
    NSString *fallback = actions[index].fallback;
    BOOL shared = _active[index].status == SRShortcutShared;
    if (original && fallback.length && !(index == SRCaptureKey && _backup.handle) &&
        (!_active[index].handle || shared) &&
        ![self conflictForChord:fallback excluding:index]) {
        Registration spare = [self registerChord:fallback reserved:reserved share:NO];
        if (spare.handle) {
            spare.status = SRShortcutFallback;
            if (shared) _backup = spare;
            else _active[index] = spare;
        }
    }
    [self refreshItem:index];
}

- (void)bindAll {
    NSArray *reserved = SRSystemKeys();
    for (NSUInteger i = 0; i < actionCount; ++i) [self bind:i reserved:reserved];
}

- (void)installHandler {
    EventTypeSpec type = {kEventClassKeyboard, kEventHotKeyPressed};
    InstallApplicationEventHandler(SRHotkeyHandler, 1, &type, (__bridge void *)self, &_handler);
}

- (BOOL)installCaptureProbe:(void (^)(NSTimeInterval))callback {
    if (_handler || !callback) return NO;
    NSArray *reserved = SRSystemKeys();
    if (!reserved) return NO;
    [self installHandler];
    _active[SRCaptureKey] = [self registerChord:@"ctrl-1" reserved:reserved share:NO];
    if (!_active[SRCaptureKey].handle) {
        [self uninstall];
        return NO;
    }
    _captureProbe = [callback copy];
    return YES;
}

- (void)installWithTarget:(id<SRShortcutTarget>)target
                  capture:(NSMenuItem *)capture
                clipboard:(NSMenuItem *)clipboard
               visibility:(NSMenuItem *)visibility
                  history:(NSMenuItem *)history {
    _target = target;
    _items[SRCaptureKey] = capture;
    _items[SRClipboardKey] = clipboard;
    _items[SRToggleKey] = visibility;
    _items[SRHistoryKey] = history;
    [self installHandler];
    [self bindAll];
}

- (void)uninstall {
    _target = nil;
    _captureProbe = nil;
    SRReleaseKey(&_backup);
    for (NSUInteger i = 0; i < actionCount; ++i) SRReleaseKey(&_active[i]);
    if (_handler) RemoveEventHandler(_handler);
    _handler = NULL;
}

- (SRShortcutStatus)retryCapture {
    if (_active[SRCaptureKey].status != SRShortcutPreferred &&
        SRReleaseKey(&_backup) && SRReleaseKey(&_active[SRCaptureKey])) {
        [self bind:SRCaptureKey reserved:SRSystemKeys()];
    }
    return _active[SRCaptureKey].status;
}

- (void)saveBindings {
    NSMutableDictionary *overrides = [NSMutableDictionary dictionary];
    for (NSUInteger i = 0; i < actionCount; ++i) {
        if (![_wanted[i] isEqual:actions[i].preferred]) overrides[actions[i].identifier] = _wanted[i];
    }
    if (overrides.count) [_defaults setObject:overrides forKey:preferencesKey];
    else [_defaults removeObjectForKey:preferencesKey];
}

- (BOOL)setBinding:(NSString *)chord atIndex:(NSUInteger)index error:(NSString **)error {
    NSString *problem = nil;
    if (index >= actionCount || ![chord isKindOfClass:NSString.class]) {
        problem = @"快捷键无效";
    } else if (chord.length) {
        if (!SRParseGlobalChord(chord, NULL, NULL)) {
            problem = @"请搭配 ⌃、⌥ 或 ⌘ 使用字母或数字，或单按 F1–F19";
        } else if (![chord isEqual:_wanted[index]] &&
                   [@[@"cmd-c", @"cmd-s", @"cmd-z", @"shift-cmd-z"] containsObject:chord]) {
            // A local remap must not free standard editing keys for global
            // registration. Preserve explicit assignments from older versions.
            problem = @"这是 macOS 常用编辑快捷键，请换一个组合";
        } else {
            problem = [self conflictForChord:chord excluding:index];
        }
    }
    if (!problem) problem = [self replaceAtIndex:index withChord:chord];
    if (error) *error = problem;
    return !problem;
}

- (NSString *)replaceAtIndex:(NSUInteger)index withChord:(NSString *)chord {
    Registration *current = &_active[index];
    BOOL same = [current->chord isEqual:chord];
    if (same && [_wanted[index] isEqual:chord]) return nil;
    BOOL promoteBackup = index == SRCaptureKey && [_backup.chord isEqual:chord];
    Registration replacement = {0};
    if (same) replacement = *current;
    else if (promoteBackup) replacement = _backup;
    else if (chord.length) {
        replacement = [self registerChord:chord reserved:SRSystemKeys() share:NO];
        if (!replacement.handle) return @"系统或其他应用已占用此快捷键，请换一个组合";
    }

    // Acquire before releasing, including the case where the user chooses the
    // already-active backup as the new primary shortcut.
    if ((index == SRCaptureKey && !promoteBackup && !SRReleaseKey(&_backup)) ||
        (!same && !SRReleaseKey(current))) {
        if (!promoteBackup && !same) SRReleaseKey(&replacement);
        return @"未能更换快捷键，请重试";
    }
    if (promoteBackup) _backup = (Registration){0};
    if (replacement.handle) replacement.status = SRShortcutPreferred;
    *current = replacement;
    _wanted[index] = [chord copy];
    [self refreshItem:index];
    [self saveBindings];
    return nil;
}

- (BOOL)restoreDefaults {
    // Never overwrite a live Carbon handle, even on a failed reset. Keep
    // preferences unchanged until every old registration has been released.
    NSUInteger released = 0;
    while (released < actionCount && SRReleaseKey(&_active[released])) ++released;
    if (released != actionCount || !SRReleaseKey(&_backup)) {
        NSArray *reserved = SRSystemKeys();
        for (NSUInteger i = 0; i < released; ++i) [self bind:i reserved:reserved];
        return NO;
    }

    for (NSUInteger i = 0; i < actionCount; ++i) _wanted[i] = actions[i].preferred;
    [self saveBindings];
    [self bindAll];
    return YES;
}
@end
