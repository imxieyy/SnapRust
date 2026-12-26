#pragma once
#import <AppKit/AppKit.h>

// The image retains the provider for its lifetime. Caller releases the image.
// Pins accept packed RGBA exports or the original packed BGRA long image.
CGImageRef SRCreatePinImage(CGDataProviderRef provider, uint32_t width, uint32_t height,
                           bool bgra) CF_RETURNS_RETAINED;

// Owns the floating windows and their focus handoff on the main thread.
@interface SRPinController : NSObject
// A hidden pin and work finishing after the last panel closes both keep
// the UI session alive. Delivery is synchronous on the main thread.
@property (nonatomic, copy) void (^onChange)(NSUInteger count, BOOL hidden, BOOL busy);

- (void)observeScreens;
- (void)invalidate;
// Main-thread shutdown guard. Ordinary open or hidden pins are not work.
- (BOOL)hasPendingOperations;
- (void)pinClipboard;
- (BOOL)showImage:(CGImageRef)image frame:(NSRect)frame closing:(NSWindow *)source;
- (void)toggleVisibility;
- (void)closeAll;
- (void)dismissToast;

// The view retains the original image, the controller retains the window.
- (void)trackPin:(NSWindow *)panel closing:(NSWindow *)source;
- (void)focusPin:(NSWindow *)panel;
- (void)closePanel:(NSWindow *)panel;
- (void)saveImage:(CGImageRef)image;
- (void)exportImage:(CGImageRef)image toURL:(NSURL *)destination;
@end
