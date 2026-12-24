#import "PickerProbe.h"
#import "../OCRSelection.h"
#import "../SnapRust.h"
#import <Carbon/Carbon.h>
#import <unistd.h>

@implementation SRPickerProbe {
    id<SRShortcutTarget> _target;
    SRShortcuts *_keys;
    NSTimeInterval _eventTime, _commandTime;
    unsigned _round;
    BOOL _finished;
}

- (void)stop:(const char *)reason {
    if (_finished) return;
    _finished = YES;
    if (reason) fprintf(stderr, "picker_error=%s\n", reason);
    SRCancelSelection();
    sr_command(SRMenuQuit);
}

- (void)begin:(NSTimeInterval)eventTime {
    if (_finished || _commandTime) return;
    _commandTime = GetCurrentEventTime();
    if (_keys && (!isfinite(eventTime) || eventTime <= 0 || eventTime > _commandTime)) {
        [self stop:"invalid_event_time"];
        return;
    }
    _eventTime = eventTime;
    [_target invokeKey:SRCaptureKey chord:@"ctrl-1"];
}

- (void)nextCommand {
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 400 * NSEC_PER_MSEC),
                   dispatch_get_main_queue(), ^{ [self begin:0]; });
}

- (void)completed:(NSTimeInterval)presentedAt {
    if (_finished) return;
    if (!presentedAt || !_commandTime) {
        [self stop:"cancelled"];
        return;
    }
    ++_round;
    fprintf(stderr, "round=%u command_to_picker_ms=%.3f", _round, 1000 * (presentedAt - _commandTime));
    if (_keys) fprintf(stderr, " hotkey_to_picker_ms=%.3f", 1000 * (presentedAt - _eventTime));
    fputc('\n', stderr);
    _commandTime = 0;
    if (_keys || _round == 3) [self stop:NULL];
    else [self nextCommand];
}

- (BOOL)start:(BOOL)manual target:(id<SRShortcutTarget>)target {
    _target = target;
    __weak SRPickerProbe *probe = self;
    if (manual) {
        for (NSRunningApplication *app in [NSRunningApplication
             runningApplicationsWithBundleIdentifier:@"local.snaprust.desktop"]) {
            if (app.processIdentifier != getpid()) {
                fprintf(stderr, "picker_error=snaprust_running\n");
                return NO;
            }
        }
        _keys = [SRShortcuts new];
        if (![_keys installCaptureProbe:^(NSTimeInterval time) { [probe begin:time]; }]) {
            fprintf(stderr, "picker_error=hotkey_unavailable\n");
            return NO;
        }
        fprintf(stderr, "waiting_for=Control+1 timeout_s=30\n");
    } else {
        [self nextCommand];
    }
    SRMeasurePickerOnly(^(NSTimeInterval time) { [probe completed:time]; });
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (manual ? 30 : 10) * NSEC_PER_SEC),
                   dispatch_get_main_queue(), ^{ [probe stop:"timeout"]; });
    return YES;
}

- (void)uninstall {
    _finished = YES;
    [_keys uninstall];
    SRCancelSelection();
}
@end
