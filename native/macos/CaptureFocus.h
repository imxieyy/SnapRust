#pragma once
#import <AppKit/AppKit.h>

// A nonactivating panel can receive a delayed deactivation just after
// another panel goes away. Repair only the first loss during the handoff.
// Observe this window's lifecycle on the main thread, never global keys.
static inline void SRProtectCaptureFocus(NSWindow *window) {
    pid_t front = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
    if (!front || !window.visible) return;
    __weak NSWindow *target = window;
    __block BOOL attempted = NO;
    void (^recover)(void) = ^{
        if (attempted) return;
        attempted = YES;
        // Resigning and ordering windows can reenter AppKit and GPUI.
        dispatch_async(dispatch_get_main_queue(), ^{
            NSWindow *panel = target;
            if (!panel.visible || panel.keyWindow || !panel.onActiveSpace ||
                panel.attachedSheet || NSApp.modalWindow || NSApp.keyWindow ||
                NSEvent.pressedMouseButtons ||
                NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != front) return;
            [panel makeKeyAndOrderFront:nil];
        });
    };
    if (!window.keyWindow) {
        recover();
        return;
    }
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    id observer = [center addObserverForName:NSWindowDidResignKeyNotification object:window
                                     queue:nil usingBlock:^(NSNotification *note) {
        (void)note;
        recover();
    }];
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 250 * NSEC_PER_MSEC),
                   dispatch_get_main_queue(), ^{ [center removeObserver:observer]; });
}
