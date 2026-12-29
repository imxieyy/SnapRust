#pragma once

#import <AppKit/AppKit.h>

// These indices are also used by the settings list and the launcher.
typedef NS_ENUM(unsigned, SRShortcutAction) {
    SRCaptureKey,
    SRToggleKey,
    SROCRKey,
    SRAnnotateKey,
    SRPinKey,
    SRSaveKey,
    SRCopyKey,
    SRFullKey,
    SRColorKey,
    SRQRKey,
    SRScrollKey,
};

// An optional suggestion for the settings window. It is never registered
// automatically and does not change the result of restoring defaults.
NSString *SRRecommendedChord(SRShortcutAction action);

// These values are returned by sr_shortcut_status and sr_retry_capture.
typedef NS_ENUM(int, SRShortcutStatus) {
    SRShortcutUnavailable = 0,
    SRShortcutPreferred = 1,
    SRShortcutFallback = 2,
    SRShortcutShared = 3,
};

@protocol SRShortcutTarget <NSObject>
- (void)invokeKey:(SRShortcutAction)action chord:(NSString *)chord;
@end

@interface SRShortcuts : NSObject
@property (nonatomic, readonly) NSArray<NSString *> *actionTitles;
@property (nonatomic, readonly) NSString *captureBackupBinding;

- (instancetype)initWithDefaults:(NSUserDefaults *)defaults;
// Entries with this selector carry their SRShortcutAction in the tag.
- (void)installWithTarget:(id<SRShortcutTarget>)target menu:(NSMenu *)menu keyAction:(SEL)keyAction;
// Explicit diagnostics only. Register just Control+1, exclusively or not at all.
// The controller owns the main-thread callback until uninstall.
- (BOOL)installCaptureProbe:(void (^)(NSTimeInterval eventTime))callback;
- (void)uninstall;
- (SRShortcutStatus)statusAtIndex:(int)index;
- (SRShortcutStatus)retryCapture;

// Mirror display state only. The UI session never registers a Carbon key.
- (NSString *)snapshot;
- (BOOL)applySnapshot:(NSString *)snapshot;

- (NSString *)defaultBindingAtIndex:(NSUInteger)index;
- (NSString *)bindingAtIndex:(NSUInteger)index;
- (NSString *)activeBindingAtIndex:(NSUInteger)index;
- (BOOL)setBinding:(NSString *)chord atIndex:(NSUInteger)index error:(NSString **)error;
- (BOOL)restoreDefaults;
@end
