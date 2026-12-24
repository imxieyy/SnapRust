#pragma once

#import "Shortcuts.h"

// A separate diagnostic process has no status item, pin controller, shared
// shortcuts or screen capture access checks. All callbacks run on the main queue.
@interface SRPickerProbe : NSObject
- (BOOL)start:(BOOL)manual target:(id<SRShortcutTarget>)target;
- (void)uninstall;
@end
