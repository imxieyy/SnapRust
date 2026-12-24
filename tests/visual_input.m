// Built only for the offscreen GPUI runner. Deliver text to this hidden
// window's actual first responder, without posting any system input.
#import <AppKit/AppKit.h>

void sr_type_sample(void *view);

void sr_type_sample(void *view) {
    __weak NSView *editor = (__bridge NSView *)view;
    dispatch_async(dispatch_get_main_queue(), ^{
        NSWindow *window = editor.window;
        if (!window || window.visible || window.attachedSheet ||
            ![window.firstResponder isKindOfClass:NSTextView.class]) abort();
        NSTextView *field = (NSTextView *)window.firstResponder;
        [field insertText:@"SnapRust 截图\n第二行" replacementRange:NSMakeRange(NSNotFound, 0)];
    });
}
