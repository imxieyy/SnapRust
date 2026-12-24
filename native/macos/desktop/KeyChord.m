#import "KeyChord.h"
#import <Carbon/Carbon.h>

#define ANSI(key, name) [kVK_ANSI_ ## key] = @#name
#define FUNCTION(number) [kVK_F ## number] = @"f" #number
static NSString *const keyNames[] = {
    ANSI(A,a), ANSI(B,b), ANSI(C,c), ANSI(D,d), ANSI(E,e), ANSI(F,f),
    ANSI(G,g), ANSI(H,h), ANSI(I,i), ANSI(J,j), ANSI(K,k), ANSI(L,l),
    ANSI(M,m), ANSI(N,n), ANSI(O,o), ANSI(P,p), ANSI(Q,q), ANSI(R,r),
    ANSI(S,s), ANSI(T,t), ANSI(U,u), ANSI(V,v), ANSI(W,w), ANSI(X,x),
    ANSI(Y,y), ANSI(Z,z), ANSI(0,0), ANSI(1,1), ANSI(2,2), ANSI(3,3),
    ANSI(4,4), ANSI(5,5), ANSI(6,6), ANSI(7,7), ANSI(8,8), ANSI(9,9),
    FUNCTION(1), FUNCTION(2), FUNCTION(3), FUNCTION(4), FUNCTION(5),
    FUNCTION(6), FUNCTION(7), FUNCTION(8), FUNCTION(9), FUNCTION(10),
    FUNCTION(11), FUNCTION(12), FUNCTION(13), FUNCTION(14), FUNCTION(15),
    FUNCTION(16), FUNCTION(17), FUNCTION(18), FUNCTION(19),
};
#undef ANSI
#undef FUNCTION

static const struct {
    __unsafe_unretained NSString *name;
    __unsafe_unretained NSString *symbol;
    NSEventModifierFlags appKit;
    UInt32 carbon;
} modifiers[] = {
    {@"ctrl",  @"⌃", NSEventModifierFlagControl, controlKey},
    {@"alt",   @"⌥", NSEventModifierFlagOption, optionKey},
    {@"shift", @"⇧", NSEventModifierFlagShift, shiftKey},
    {@"cmd",   @"⌘", NSEventModifierFlagCommand, cmdKey},
};

enum {
    keyCount = sizeof(keyNames) / sizeof(keyNames[0]),
    modifierCount = sizeof(modifiers) / sizeof(modifiers[0]),
};

NSString *SRKeyName(unsigned short keyCode) {
    return keyCode < keyCount ? (keyNames[keyCode] ?: @"") : @"";
}

static NSString *chordWithKey(NSString *key, NSEventModifierFlags flags) {
    if (!key.length) return @"";
    NSMutableString *chord = [NSMutableString string];
    for (NSUInteger i = 0; i < modifierCount; ++i) {
        if (flags & modifiers[i].appKit) [chord appendFormat:@"%@-", modifiers[i].name];
    }
    [chord appendString:key];
    return chord;
}

NSString *SRChordString(unsigned short keyCode, NSEventModifierFlags flags) {
    return chordWithKey(SRKeyName(keyCode), flags);
}

NSString *SREditorChord(NSEvent *event) {
    // The editor receives layout characters from GPUI. In particular the
    // physical ANSI Y key produces Z on QWERTZ layouts.
    NSString *key = event.charactersIgnoringModifiers.lowercaseString;
    if (key.length == 1) {
        unichar c = [key characterAtIndex:0];
        if ((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9')) {
            return chordWithKey(key, event.modifierFlags);
        }
    }
    // Function keys and shifted number symbols do not have an ASCII letter.
    return SRChordString(event.keyCode, event.modifierFlags);
}

NSString *SRChordLabel(NSString *chord) {
    if (!chord.length) return @"";
    NSArray<NSString *> *parts = [chord componentsSeparatedByString:@"-"];
    NSMutableString *label = [NSMutableString string];
    for (NSUInteger i = 0; i < modifierCount; ++i) {
        if ([parts containsObject:modifiers[i].name]) [label appendString:modifiers[i].symbol];
    }
    [label appendString:parts.lastObject.uppercaseString];
    return label;
}

BOOL SRParseGlobalChord(NSString *chord, UInt32 *code, UInt32 *flags) {
    if (![chord isKindOfClass:NSString.class] || !chord.length || chord.length > 22) return NO;
    NSArray<NSString *> *parts = [chord componentsSeparatedByString:@"-"];
    NSString *key = parts.lastObject;
    UInt32 index = 0;
    while (index < keyCount && ![keyNames[index] isEqualToString:key]) ++index;
    if (index == keyCount) return NO;

    UInt32 carbon = 0;
    NSUInteger next = 0;
    for (NSUInteger i = 0; i < modifierCount; ++i) {
        if (![parts[next] isEqualToString:modifiers[i].name]) continue;
        carbon |= modifiers[i].carbon;
        ++next;
    }
    // Reject duplicates, unknown modifiers and out-of-order preference data.
    if (next != parts.count - 1) return NO;
    if (key.length == 1 && !(carbon & (controlKey | optionKey | cmdKey))) return NO;
    if (code) *code = index;
    if (flags) *flags = carbon;
    return YES;
}

void SRDisplayChord(NSMenuItem *item, NSString *chord) {
    UInt32 code = 0, carbon = 0;
    if (!SRParseGlobalChord(chord, &code, &carbon)) {
        item.keyEquivalent = @"";
        item.keyEquivalentModifierMask = 0;
        return;
    }
    NSEventModifierFlags flags = 0;
    for (NSUInteger i = 0; i < modifierCount; ++i) {
        if (carbon & modifiers[i].carbon) flags |= modifiers[i].appKit;
    }
    NSString *key = keyNames[code];
    if (key.length > 1) {
        unichar character = NSF1FunctionKey + [key substringFromIndex:1].intValue - 1;
        key = [NSString stringWithCharacters:&character length:1];
    }
    item.keyEquivalent = key;
    item.keyEquivalentModifierMask = flags;
}
