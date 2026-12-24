#import "StatusIcon.h"

// Use an 18-point grid with enough space between the letter and the frame
// to keep them separate on both standard and Retina displays.
static void drawViewfinder(CGContextRef context) {
    CGContextSaveGState(context);
    CGContextTranslateCTM(context, 9, 9);
    CGContextSetLineWidth(context, 1.94);
    CGContextSetLineCap(context, kCGLineCapRound);
    for (int corner = 0; corner < 4; corner++) {
        CGContextMoveToPoint(context, -7, -3.8);
        CGContextAddArcToPoint(context, -7, -7, -3.8, -7, 2.25);
        CGContextAddLineToPoint(context, -3.8, -7);
        CGContextRotateCTM(context, M_PI_2);
    }
    CGContextStrokePath(context);
    CGContextRestoreGState(context);
}

static void drawLetterR(CGContextRef context) {
    CGContextMoveToPoint(context, 5.25, 13.35);
    CGContextAddLineToPoint(context, 5.25, 5.1);
    CGContextAddQuadCurveToPoint(context, 5.25, 4.15, 6.2, 4.15);
    CGContextAddLineToPoint(context, 9.3, 4.15);
    CGContextAddCurveToPoint(context, 11.6, 4.15, 13, 5.35, 13, 7.5);
    CGContextAddCurveToPoint(context, 13, 9, 12.3, 10.01, 11.05, 10.43);
    CGContextAddLineToPoint(context, 13.1, 13.24);
    CGContextAddQuadCurveToPoint(context, 13.55, 13.85, 12.8, 13.85);
    CGContextAddLineToPoint(context, 11.2, 13.85);
    CGContextAddQuadCurveToPoint(context, 10.7, 13.85, 10.43, 13.4);
    CGContextAddLineToPoint(context, 8.65, 10.73);
    CGContextAddLineToPoint(context, 7.5, 10.73);
    CGContextAddLineToPoint(context, 7.5, 13.35);
    CGContextAddQuadCurveToPoint(context, 7.5, 13.85, 7, 13.85);
    CGContextAddLineToPoint(context, 5.75, 13.85);
    CGContextAddQuadCurveToPoint(context, 5.25, 13.85, 5.25, 13.35);
    CGContextClosePath(context);

    // Keep the center transparent so AppKit can tint the entire symbol.
    CGContextMoveToPoint(context, 7.5, 6);
    CGContextAddLineToPoint(context, 7.5, 8.9);
    CGContextAddLineToPoint(context, 9.2, 8.9);
    CGContextAddCurveToPoint(context, 11.25, 8.9, 11.25, 6, 9.2, 6);
    CGContextClosePath(context);
    CGContextEOFillPath(context);
}

NSImage *SRStatusIcon(void) {
    // AppKit may redraw this image at another scale. The block captures no
    // application state and only borrows the current drawing context.
    NSImage *icon = [NSImage imageWithSize:NSMakeSize(18, 18) flipped:YES drawingHandler:^BOOL(NSRect rect) {
        CGContextRef context = NSGraphicsContext.currentContext.CGContext;
        CGContextSaveGState(context);
        CGContextTranslateCTM(context, NSMinX(rect), NSMinY(rect));
        CGContextSetGrayStrokeColor(context, 0, 1);
        CGContextSetGrayFillColor(context, 0, 1);
        CGContextBeginPath(context);
        drawViewfinder(context);
        drawLetterR(context);
        CGContextRestoreGState(context);
        return YES;
    }];
    icon.template = YES;
    icon.accessibilityDescription = @"SnapRust · 截图与贴图";
    return icon;
}
