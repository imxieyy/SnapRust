// Run tests/shortcuts.sh. No system-wide hotkeys, windows or defaults domains.
#import "../native/macos/desktop/Shortcuts.h"
#import "../native/macos/desktop/KeyChord.h"
#import "../native/macos/desktop/ShortcutSettings.h"
#import <Carbon/Carbon.h>
#include <assert.h>

@interface MemoryDefaults : NSObject
@property (nonatomic, copy) NSDictionary *saved;
@end
@implementation MemoryDefaults
- (NSDictionary *)dictionaryForKey:(NSString *)key { return _saved; }
- (void)setObject:(NSDictionary *)data forKey:(NSString *)key { self.saved = data; }
- (void)removeObjectForKey:(NSString *)key { self.saved = nil; }
@end

@interface Receiver : NSObject <SRShortcutTarget>
@property SRShortcutAction action;
@property (copy) NSString *chord;
@end
@implementation Receiver
- (void)invokeKey:(SRShortcutAction)action chord:(NSString *)chord {
    self.action = action;
    self.chord = chord;
}
@end

typedef struct {
    UInt32 code, flags;
    EventHotKeyID key;
} Slot;
static Slot slots[16];
static EventHandlerUPP handler;
static void *callbackContext;
static NSString *systemKey, *editorKey, *occupiedKey;
static BOOL mayShare;
static UInt32 rejectRelease;

static BOOL matches(NSString *chord, UInt32 code, UInt32 flags) {
    UInt32 other, mask;
    return SRParseGlobalChord(chord, &other, &mask) && other == code && mask == flags;
}

BOOL SREditorUsesChord(NSString *chord) { return [chord isEqual:editorKey]; }

OSStatus TestCopySystemKeys(CFArrayRef *keys) {
    UInt32 code, mask;
    NSArray *list = @[];
    if (SRParseGlobalChord(systemKey, &code, &mask)) {
        list = @[@{(__bridge NSString *)kHISymbolicHotKeyEnabled: @YES,
                   (__bridge NSString *)kHISymbolicHotKeyCode: @(code),
                   (__bridge NSString *)kHISymbolicHotKeyModifiers: @(mask)}];
    }
    *keys = CFBridgingRetain(list);
    return noErr;
}

EventTargetRef TestTarget(void) { return NULL; }

OSStatus TestInstallHandler(EventTargetRef target, EventHandlerUPP fn, ItemCount count,
                            const EventTypeSpec *types, void *context, EventHandlerRef *out) {
    assert(!target && !handler && count == 1 && types->eventKind == kEventHotKeyPressed);
    handler = fn;
    callbackContext = context;
    *out = (EventHandlerRef)&handler;
    return noErr;
}

OSStatus TestRemoveHandler(EventHandlerRef ref) {
    assert(ref == (EventHandlerRef)&handler && handler);
    handler = NULL;
    callbackContext = NULL;
    return noErr;
}

OSStatus TestRegisterKey(UInt32 code, UInt32 flags, EventHotKeyID key, EventTargetRef target,
                         OptionBits options, EventHotKeyRef *out) {
    assert(!target && !matches(systemKey, code, flags) && !matches(editorKey, code, flags));
    if (options == kEventHotKeyNoOptions) assert(matches(@"ctrl-1", code, flags));
    if (matches(occupiedKey, code, flags) && (!mayShare || options == kEventHotKeyExclusive))
        return eventHotKeyExistsErr;
    Slot *available = NULL;
    for (size_t i = 0; i < sizeof(slots) / sizeof(slots[0]); ++i) {
        Slot *slot = &slots[i];
        if (!slot->key.id) available = slot;
        else if (slot->code == code && slot->flags == flags) return eventHotKeyExistsErr;
    }
    assert(available && key.id);
    *available = (Slot){code, flags, key};
    *out = (EventHotKeyRef)available;
    return noErr;
}

OSStatus TestUnregisterKey(EventHotKeyRef ref) {
    Slot *slot = (Slot *)ref;
    assert(slot && slot->key.id);
    if (slot->key.id == rejectRelease) return paramErr;
    *slot = (Slot){0};
    return noErr;
}

static EventHotKeyID registration(NSString *chord) {
    for (size_t i = 0; i < sizeof(slots) / sizeof(slots[0]); ++i) {
        if (slots[i].key.id && matches(chord, slots[i].code, slots[i].flags)) return slots[i].key;
    }
    return (EventHotKeyID){0};
}

// Invoke the handler directly with a private event. Never post a key to macOS.
static OSStatus trigger(EventHotKeyID key) {
    EventRef event = NULL;
    assert(key.id && CreateEvent(NULL, kEventClassKeyboard, kEventHotKeyPressed,
                                  0, kEventAttributeNone, &event) == noErr);
    assert(SetEventParameter(event, kEventParamDirectObject, typeEventHotKeyID,
                             sizeof(key), &key) == noErr);
    OSStatus result = handler(NULL, event, callbackContext);
    ReleaseEvent(event);
    return result;
}

static NSMenuItem *capture;
static Receiver *receiver;
static MemoryDefaults *defaults;

static SRShortcuts *start(void) {
    SRShortcuts *keys = [[SRShortcuts alloc] initWithDefaults:(NSUserDefaults *)defaults];
    capture = [NSMenuItem new];
    receiver = [Receiver new];
    [keys installWithTarget:receiver capture:capture clipboard:[NSMenuItem new]
                 visibility:[NSMenuItem new] history:[NSMenuItem new]];
    assert(keys.actionTitles.count == 13);
    return keys;
}

static void stop(SRShortcuts *keys) {
    [keys uninstall];
    assert(!handler);
    for (size_t i = 0; i < sizeof(slots) / sizeof(slots[0]); ++i) assert(!slots[i].key.id);
}

static void testKeyNames(void) {
    unsigned supported = 0;
    for (unsigned short i = 0; i < 128; ++i) {
        if (!SRKeyName(i).length) continue;
        ++supported;
        for (int flags = 0; flags < 16; ++flags) {
            NSEventModifierFlags modifiers = (flags & 1 ? NSEventModifierFlagControl : 0) |
                (flags & 2 ? NSEventModifierFlagOption : 0) |
                (flags & 4 ? NSEventModifierFlagShift : 0) |
                (flags & 8 ? NSEventModifierFlagCommand : 0);
            NSString *chord = SRChordString(i, modifiers);
            UInt32 code = 0;
            BOOL valid = SRParseGlobalChord(chord, &code, NULL);
            assert(valid == (SRKeyName(i).length > 1 || (flags & 11) != 0));
            if (valid) assert(code == i);
        }
    }
    assert(supported == 55);
    assert([SRChordLabel(@"ctrl-alt-shift-cmd-f19") isEqual:@"⌃⌥⇧⌘F19"]);
    for (NSString *bad in @[@"ctrl", @"escape", @"ctrl-esc", @"F1", @"f20", @"cmd-shift-f",
                            @"cmd-cmd-c", @"shift-a", @"ctrl-:", @"shift-", @"a", @""])
        assert(!SRParseGlobalChord(bad, NULL, NULL));
    NSMenuItem *item = [NSMenuItem new];
    SRDisplayChord(item, @"f19");
    assert([item.keyEquivalent characterAtIndex:0] == NSF19FunctionKey);
}

static void testAssignments(void) {
    SRShortcuts *keys = start();
    assert(!defaults.saved && [[keys activeBindingAtIndex:0] isEqual:@"ctrl-1"]);
    assert([[keys activeBindingAtIndex:1] isEqual:@"shift-cmd-1"]);
    assert([[keys activeBindingAtIndex:2] isEqual:@"ctrl-alt-h"]);
    for (unsigned index = SROCRKey; index <= SRHistoryKey; ++index) {
        assert(![keys bindingAtIndex:index].length);
        NSString *chord = [NSString stringWithFormat:@"f%u", index - SROCRKey + 1];
        assert([keys setBinding:chord atIndex:index error:NULL]);
        assert(trigger(registration(chord)) == noErr && receiver.action == index);
    }
    EventHotKeyID old = registration(@"ctrl-1");
    assert([keys setBinding:@"alt-cmd-z" atIndex:0 error:NULL]);
    assert(trigger(old) == eventNotHandledErr);
    assert([capture.keyEquivalent isEqual:@"z"]);
    assert(capture.keyEquivalentModifierMask == (NSEventModifierFlagOption | NSEventModifierFlagCommand));
    NSDictionary *saved = defaults.saved;
    editorKey = @"cmd-s";
    occupiedKey = @"ctrl-k";
    systemKey = @"alt-3";
    for (NSString *bad in @[@"cmd-s", @"ctrl-k", @"alt-3", @"shift-cmd-1", @"f3", @"r",
                            @"cmd-w", @"cmd-y", @"cmd-a", @"cmd-q", @"cmd-tab",
                            @"cmd-h", @"cmd-m", @"cmd-x", @"cmd-v", @"ctrl-cmd-q"]) {
        NSString *error = nil;
        assert(![keys setBinding:bad atIndex:0 error:&error] && error.length);
        assert([defaults.saved isEqual:saved]);
        assert(trigger(registration(@"alt-cmd-z")) == noErr && receiver.action == SRCaptureKey);
    }
    assert([keys setBinding:@"" atIndex:1 error:NULL]);
    assert(!registration(@"shift-cmd-1").id);
    stop(keys);
    keys = start();
    assert([[keys activeBindingAtIndex:0] isEqual:@"alt-cmd-z"]);
    assert(![keys bindingAtIndex:1].length && ![keys activeBindingAtIndex:1].length);
    assert(trigger(registration(@"f10")) == noErr && receiver.action == SRHistoryKey);
    NSDictionary *beforeReset = defaults.saved;
    rejectRelease = registration(@"f1").id;
    assert(rejectRelease && ![keys restoreDefaults]);
    assert([beforeReset isEqual:defaults.saved] && registration(@"f1").id == rejectRelease);
    assert(trigger(registration(@"alt-cmd-z")) == noErr && receiver.action == SRCaptureKey);
    assert(trigger(registration(@"f1")) == noErr && receiver.action == SROCRKey);
    rejectRelease = 0;
    assert([keys restoreDefaults]);
    assert(!defaults.saved && [capture.keyEquivalent isEqual:@"1"]);
    assert(!registration(@"f10").id && registration(@"shift-cmd-1").id);
    stop(keys);
    systemKey = editorKey = occupiedKey = nil;
}

static void testOptionalRecommendations(void) {
    NSArray *titles = @[@"自由截图", @"剪贴板贴图", @"隐藏或恢复贴图", @"OCR 识别文字",
                        @"文字标注", @"截图贴图", @"截图保存", @"截图复制", @"全屏截图",
                        @"屏幕取色", @"读取二维码", @"长截图", @"截图历史"];
    NSArray *suggestions = @[@"", @"", @"", @"ctrl-alt-o", @"ctrl-alt-t", @"ctrl-alt-p",
                             @"ctrl-alt-s", @"ctrl-alt-c", @"ctrl-shift-1", @"ctrl-alt-i",
                             @"ctrl-alt-q", @"ctrl-alt-l", @"ctrl-alt-r"];
    SRShortcuts *keys = start();
    assert([keys.actionTitles isEqual:titles]);
    assert(!SRRecommendedChord((SRShortcutAction)UINT_MAX).length);
    for (unsigned i = 0; i < titles.count; ++i) {
        NSString *chord = SRRecommendedChord(i);
        assert([chord isEqual:suggestions[i]]);
        if (!chord.length) continue;
        assert(![keys defaultBindingAtIndex:i].length && ![keys bindingAtIndex:i].length);
        assert(!registration(chord).id);
        assert([keys setBinding:chord atIndex:i error:NULL]);
        assert(trigger(registration(chord)) == noErr && receiver.action == i);
    }
    assert(defaults.saved.count == 10);
    stop(keys);
    keys = start();
    SRShortcuts *mirror = [[SRShortcuts alloc] initWithDefaults:nil];
    assert([mirror applySnapshot:keys.snapshot]);
    for (unsigned i = SROCRKey; i <= SRHistoryKey; ++i) {
        assert([[mirror activeBindingAtIndex:i] isEqual:suggestions[i]]);
        assert(trigger(registration(suggestions[i])) == noErr && receiver.action == i);
    }
    assert([keys restoreDefaults]);
    assert(!defaults.saved);
    for (unsigned i = SROCRKey; i <= SRHistoryKey; ++i) {
        assert(![keys bindingAtIndex:i].length && !registration(suggestions[i]).id);
    }
    stop(keys);
}

static void testOptionalKeyConflicts(void) {
    defaults.saved = @{@"history": @"ctrl-alt-p", @"ocr": @"ctrl-alt-2", @"scroll": @"f9"};
    systemKey = @"ctrl-1";
    SRShortcuts *keys = start();
    assert([keys statusAtIndex:SRCaptureKey] == SRShortcutUnavailable);
    assert(trigger(registration(@"ctrl-alt-2")) == noErr && receiver.action == SROCRKey);
    assert(![keys setBinding:SRRecommendedChord(SRPinKey) atIndex:SRPinKey error:NULL]);
    assert(trigger(registration(@"ctrl-alt-p")) == noErr && receiver.action == SRHistoryKey);

    NSDictionary *before = defaults.saved;
    NSString *chord = SRRecommendedChord(SRScrollKey);
    systemKey = chord;
    assert(![keys setBinding:chord atIndex:SRScrollKey error:NULL]);
    systemKey = nil;
    editorKey = chord;
    assert(![keys setBinding:chord atIndex:SRScrollKey error:NULL]);
    editorKey = nil;
    occupiedKey = chord;
    assert(![keys setBinding:chord atIndex:SRScrollKey error:NULL]);
    occupiedKey = nil;
    assert([before isEqual:defaults.saved] && !registration(chord).id);
    assert(trigger(registration(@"f9")) == noErr && receiver.action == SRScrollKey);
    stop(keys);
}

static void testStandardEditingKeys(void) {
    // Even if no local action owns these keys, keep them available in other
    // apps. An existing explicit override survives unrelated settings edits.
    defaults.saved = @{@"ocr": @"cmd-c"};
    SRShortcuts *keys = start();
    assert(trigger(registration(@"cmd-c")) == noErr && receiver.action == SROCRKey);
    assert([keys setBinding:@"ctrl-alt-p" atIndex:SRPinKey error:NULL]);
    assert([defaults.saved[@"ocr"] isEqual:@"cmd-c"]);
    assert([keys setBinding:@"" atIndex:SROCRKey error:NULL]);
    for (NSString *chord in @[@"cmd-c", @"cmd-s", @"cmd-z", @"shift-cmd-z"]) {
        NSString *problem = nil;
        assert(![keys setBinding:chord atIndex:SRPinKey error:&problem]);
        assert(problem.length && !registration(chord).id);
        assert(trigger(registration(@"ctrl-alt-p")) == noErr && receiver.action == SRPinKey);
    }
    assert([keys restoreDefaults]);
    stop(keys);
}

static void testInvalidPreferences(void) {
    defaults.saved = @{@"capture": @"cmd-q", @"clipboard": @13, @"ocr": @"ctrl-esc",
                       @"save": @"cmd-y", @"history": @"shift-cmd-x"};
    SRShortcuts *keys = start();
    assert(!registration(@"cmd-q").id && !registration(@"cmd-y").id);
    assert(![keys activeBindingAtIndex:SROCRKey].length);
    assert([[keys activeBindingAtIndex:SRClipboardKey] isEqual:@"shift-cmd-1"]);
    assert(trigger(registration(@"shift-cmd-x")) == noErr && receiver.action == SRHistoryKey);
    assert(![keys setBinding:@"f5" atIndex:NSUIntegerMax error:NULL]);
    [keys restoreDefaults];
    stop(keys);
}

static void testBackupAndSharing(void) {
    systemKey = @"ctrl-1";
    SRShortcuts *keys = start();
    assert([keys statusAtIndex:0] == SRShortcutFallback);
    assert([capture.keyEquivalent isEqual:@"2"]);
    assert([capture keyEquivalentModifierMask] == (NSEventModifierFlagControl | NSEventModifierFlagOption));
    systemKey = nil;
    occupiedKey = @"ctrl-1";
    mayShare = YES;
    assert([keys retryCapture] == SRShortcutShared);
    assert([keys.captureBackupBinding isEqual:@"ctrl-alt-2"]);
    assert(trigger(registration(@"ctrl-1")) == noErr && [receiver.chord isEqual:@"ctrl-1"]);
    assert(trigger(registration(@"ctrl-alt-2")) == noErr && [receiver.chord isEqual:@"ctrl-alt-2"]);
    assert(![keys setBinding:@"ctrl-alt-2" atIndex:SROCRKey error:NULL]);
    assert([keys setBinding:@"ctrl-alt-2" atIndex:SRCaptureKey error:NULL]);
    assert(!keys.captureBackupBinding.length && !registration(@"ctrl-1").id);
    assert(trigger(registration(@"ctrl-alt-2")) == noErr && receiver.action == SRCaptureKey);
    editorKey = @"ctrl-alt-2";
    [keys restoreDefaults];
    assert([keys statusAtIndex:0] == SRShortcutShared && !keys.captureBackupBinding.length);
    editorKey = occupiedKey = nil;
    assert([keys retryCapture] == SRShortcutPreferred);
    assert([keys setBinding:@"ctrl-alt-2" atIndex:SROCRKey error:NULL]);
    stop(keys);
    systemKey = @"ctrl-1";
    keys = start();
    assert([keys statusAtIndex:0] == SRShortcutUnavailable);
    assert(trigger(registration(@"ctrl-alt-2")) == noErr && receiver.action == SROCRKey);
    stop(keys);
    systemKey = nil;
}

static void testCaptureProbe(void) {
    NSDictionary *before = defaults.saved;
    SRShortcuts *keys = [[SRShortcuts alloc] initWithDefaults:(NSUserDefaults *)defaults];
    __block unsigned calls = 0;
    void (^probe)(NSTimeInterval) = ^(NSTimeInterval time) {
        (void)time;
        ++calls;
    };
    systemKey = @"ctrl-1";
    assert(![keys installCaptureProbe:probe] && !handler);
    systemKey = nil;
    occupiedKey = @"ctrl-1";
    mayShare = YES;
    assert(![keys installCaptureProbe:probe] && !handler);
    occupiedKey = nil;
    assert([keys installCaptureProbe:probe]);
    assert(!registration(@"ctrl-alt-2").id && !registration(@"shift-cmd-1").id);
    assert(!registration(@"ctrl-alt-h").id && !registration(@"f1").id);
    assert(trigger(registration(@"ctrl-1")) == noErr && calls == 1);
    stop(keys);
    assert(defaults.saved == before);
}

static void testSessionSnapshot(void) {
    defaults.saved = nil;
    systemKey = @"ctrl-1";
    SRShortcuts *resident = start();
    SRShortcuts *session = [[SRShortcuts alloc] initWithDefaults:nil];
    assert([session applySnapshot:resident.snapshot]);
    assert([session statusAtIndex:SRCaptureKey] == SRShortcutFallback);
    assert([[session bindingAtIndex:SRCaptureKey] isEqual:@"ctrl-1"]);
    assert([[session activeBindingAtIndex:SRCaptureKey] isEqual:@"ctrl-alt-2"]);
    assert(!session.captureBackupBinding.length);

    systemKey = nil;
    occupiedKey = @"ctrl-1";
    mayShare = YES;
    assert([resident retryCapture] == SRShortcutShared);
    assert([resident setBinding:@"" atIndex:SRClipboardKey error:NULL]);
    assert([resident setBinding:@"ctrl-alt-shift-cmd-f19" atIndex:SRHistoryKey error:NULL]);
    NSString *snapshot = resident.snapshot;
    assert(snapshot.length && snapshot.length < 1024);
    assert([session applySnapshot:snapshot]);
    assert([session statusAtIndex:SRCaptureKey] == SRShortcutShared);
    assert([session.captureBackupBinding isEqual:@"ctrl-alt-2"]);
    assert(![session activeBindingAtIndex:SRClipboardKey].length);
    assert([session statusAtIndex:SRClipboardKey] == SRShortcutUnavailable);
    assert([[session activeBindingAtIndex:SRHistoryKey] isEqual:@"ctrl-alt-shift-cmd-f19"]);

    // A partial, malformed or misdirected update cannot overwrite live keys.
    assert(![resident applySnapshot:snapshot]);
    assert(![session applySnapshot:@"[]"] && ![session applySnapshot:@"broken"]);
    assert(![session applySnapshot:[snapshot stringByReplacingOccurrencesOfString:@"f19" withString:@"f20"]]);
    assert([session.snapshot isEqual:snapshot]);
    [session uninstall];
    assert(trigger(registration(@"ctrl-1")) == noErr && receiver.action == SRCaptureKey);
    assert(trigger(registration(@"ctrl-alt-2")) == noErr && receiver.action == SRCaptureKey);
    stop(resident);
    occupiedKey = nil;
}

int main(void) {
    @autoreleasepool {
        defaults = [MemoryDefaults new];
        testKeyNames();
        testAssignments();
        testOptionalRecommendations();
        testOptionalKeyConflicts();
        testStandardEditingKeys();
        testInvalidPreferences();
        testBackupAndSharing();
        testCaptureProbe();
        testSessionSnapshot();
        puts("PASS: global shortcuts, opt-in recommendations, recording tokens, defaults, conflicts, shared keys and session snapshots");
    }
    return 0;
}
