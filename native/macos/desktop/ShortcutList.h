#pragma once
#import <AppKit/AppKit.h>

// A row's tag is the command index, independent of its position on screen.
@protocol SRShortcutEditing <NSObject>
- (void)startRecording:(NSButton *)button;
- (void)clearBinding:(NSButton *)button;
- (void)restoreBinding:(NSButton *)button;
- (void)useSuggestion:(NSButton *)button;
- (void)moveToolbarItem:(NSSegmentedControl *)control;
@end

@interface SRShortcutList : NSView
- (instancetype)initWithViewport:(NSSize)viewport;
- (void)addSection:(NSString *)title hint:(NSString *)hint;
- (void)addToolbarItem:(NSInteger)row count:(NSInteger)count title:(NSString *)title
                  icon:(NSImage *)icon shortcut:(NSInteger)shortcut binding:(NSString *)binding
                target:(id<SRShortcutEditing>)target;
- (void)addCommand:(NSUInteger)index title:(NSString *)title icon:(NSImage *)icon
           binding:(NSString *)binding detail:(NSString *)detail
        suggestion:(NSString *)suggestion restore:(BOOL)restore
            target:(id<SRShortcutEditing>)target;
- (void)addReferenceRows;
@end
