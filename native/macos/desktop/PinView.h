#pragma once
#import <AppKit/AppKit.h>

@class SRPinController;

NSScreen *SRCurrentScreen(void);
NSVisualEffectView *SRPinHUD(NSRect bounds);

@interface SRReferencePanel : NSPanel
- (instancetype)initWithFrame:(NSRect)frame;
@end

@interface SRPinView : NSView
@property(nonatomic, readonly) BOOL hasDrawnImage;
- (instancetype)initWithImage:(CGImageRef)image frame:(NSRect)frame
                  controller:(SRPinController *)controller;
@end
