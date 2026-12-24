#pragma once

#import <AppKit/AppKit.h>

// Physical ANSI keys with modifiers in ctrl-alt-shift-cmd order.
// Unknown keys have no name. Global bindings additionally require a modifier
// other than Shift, unless the key is F1 through F19.
NSString *SRKeyName(unsigned short keyCode);
NSString *SRChordString(unsigned short keyCode, NSEventModifierFlags flags);
NSString *SREditorChord(NSEvent *event);
NSString *SRChordLabel(NSString *chord);
BOOL SRParseGlobalChord(NSString *chord, UInt32 *code, UInt32 *modifiers);
void SRDisplayChord(NSMenuItem *item, NSString *chord);
