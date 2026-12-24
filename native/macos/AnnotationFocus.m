#import "AnnotationFocus.h"
#import <objc/runtime.h>

static char focusKey;

@implementation SRAnnotationFocus {
    NSRunningApplication *_previous;
}

- (void)observeWindow:(NSWindow *)window {
    objc_setAssociatedObject(window, &focusKey, self, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(windowClosing:)
        name:NSWindowWillCloseNotification object:window];
}

- (void)windowClosing:(NSNotification *)note {
    [NSNotificationCenter.defaultCenter removeObserver:self];
    // Respect a user switching apps or another SnapRust window taking focus.
    if (NSApp.keyWindow && NSApp.keyWindow != note.object) return;
    NSRunningApplication *front = NSWorkspace.sharedWorkspace.frontmostApplication;
    if (![front isEqual:NSRunningApplication.currentApplication]) return;
    if (!_previous.terminated && !_previous.hidden) [_previous activateWithOptions:0];
}

+ (void)activateForEditor:(NSWindow *)window {
    if (!window.visible || !window.keyWindow) return;
    // A nonactivating panel can be key while another app is frontmost.
    // Some input methods only compose text in the frontmost application.
    NSRunningApplication *front = NSWorkspace.sharedWorkspace.frontmostApplication;
    if ([front isEqual:NSRunningApplication.currentApplication]) return;

    SRAnnotationFocus *focus = objc_getAssociatedObject(window, &focusKey);
    if (!focus) {
        focus = [SRAnnotationFocus new];
        [focus observeWindow:window];
    }
    if (front) focus->_previous = front;
    [NSApp activate];
}

+ (void)transferFromEditor:(NSWindow *)editor toPin:(NSWindow *)pin {
    SRAnnotationFocus *focus = objc_getAssociatedObject(editor, &focusKey);
    if (!focus) return;
    // Restoring the previous app when the editor closes would race the
    // pin's request for keyboard focus and sometimes lose its first Esc.
    [NSNotificationCenter.defaultCenter removeObserver:focus];
    [focus observeWindow:pin];
    objc_setAssociatedObject(editor, &focusKey, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
}
@end
