#pragma once
#import <AppKit/AppKit.h>

@class SRPinController;

NSScreen *SRCurrentScreen(void);
NSVisualEffectView *SRPinHUD(NSRect bounds);
// Main thread only. Dismiss hover controls and snapshot visible pin IDs so
// the capture worker never has to inspect an AppKit view.
NSSet<NSNumber *> *SRVisiblePinWindowIDs(void);

@interface SRReferencePanel : NSPanel
- (instancetype)initWithFrame:(NSRect)frame;
@end

@interface SRPinView : NSView
@property(nonatomic, readonly) BOOL hasDrawnImage;
- (instancetype)initWithImage:(CGImageRef)image frame:(NSRect)frame
                  controller:(SRPinController *)controller;
@end
