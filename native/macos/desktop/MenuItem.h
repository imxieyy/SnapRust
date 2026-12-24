#pragma once
#import <AppKit/AppKit.h>

static inline NSMenuItem *SRAddMenuItem(NSMenu *menu, NSString *title, NSString *symbol, id target, SEL action) {
    NSMenuItem *item = [menu addItemWithTitle:title action:action keyEquivalent:@""];
    item.target = target;
    if (symbol) item.image = [NSImage imageWithSystemSymbolName:symbol accessibilityDescription:title];
    return item;
}
