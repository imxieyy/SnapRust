#pragma once
#import <AppKit/AppKit.h>

// Main thread only. The window owns the handoff until it closes or passes
// focus to a pin. No editor, pin or GPUI view is retained by the observer.
@interface SRAnnotationFocus : NSObject
+ (void)activateForEditor:(NSWindow *)window;
+ (void)transferFromEditor:(NSWindow *)editor toPin:(NSWindow *)pin;
@end
