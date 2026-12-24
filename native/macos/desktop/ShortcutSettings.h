#pragma once
#import <AppKit/AppKit.h>

@class SRShortcuts;

// Keep global shortcut registration clear of editor bindings, even at startup.
BOOL SREditorUsesChord(NSString *chord);

@interface SRShortcutSettings : NSObject
- (instancetype)initWithShortcuts:(SRShortcuts *)shortcuts;
- (void)show;
@property (nonatomic, readonly) BOOL isRecording;

// Carbon may consume a registered keystroke before NSWindow receives it.
- (void)recordRegisteredChord:(NSString *)chord;
@end
