#import "SnapRust.h"
#import "ImageBuffers.h"
#import <CoreText/CoreText.h>

// Measurement and export share the same font, fallback glyphs and baselines.
// Passing an ink rectangle measures the lines without allocating a bitmap.
static bool layoutLines(CGContextRef context, CGRect *ink, CGPoint anchor, float fontSize,
                        const uint8_t *text, size_t length) {
    NSString *string = [[NSString alloc] initWithBytes:text length:length
                                              encoding:NSUTF8StringEncoding];
    if (!string) return false;
    CTFontRef font = CTFontCreateUIFontForLanguage(kCTFontUIFontSystem, fontSize, NULL);
    if (!font) return false;
    NSDictionary *attributes = @{
        (__bridge NSString *)kCTFontAttributeName: (__bridge id)font,
        (__bridge NSString *)kCTForegroundColorFromContextAttributeName: @YES
    };
    CGFloat ascent = CTFontGetAscent(font);
    CGFloat advance = ceil(ascent + CTFontGetDescent(font) + CTFontGetLeading(font));
    CGFloat baseline = anchor.y - ascent;
    CFRelease(font);
    for (NSString *row in [string componentsSeparatedByString:@"\n"]) {
        if (baseline + ascent < 0) break;
        NSAttributedString *rich = [[NSAttributedString alloc] initWithString:row
                                                                   attributes:attributes];
        CTLineRef line = CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)rich);
        if (!line) return false;
        if (ink) {
            CGRect bounds = CTLineGetImageBounds(line, NULL);
            CFRelease(line);
            if (CGRectIsNull(bounds) || CGRectIsInfinite(bounds)) return false;
            if (!CGRectIsEmpty(bounds)) {
                *ink = CGRectUnion(*ink, CGRectOffset(bounds, anchor.x, baseline));
            }
        } else {
            CGContextSetTextPosition(context, anchor.x, baseline);
            CTLineDraw(line, context);
            CFRelease(line);
        }
        baseline -= advance;
    }
    return true;
}

bool sr_text_bounds(float x, float y, float fontSize, const uint8_t *text, size_t length,
                    const uint32_t crop[4], uint32_t result[4]) {
    @autoreleasepool {
        CGRect clip = CGRectMake(crop[0], crop[1], crop[2], crop[3]);
        CGFloat bottom = CGRectGetMaxY(clip);
        CGRect ink = CGRectNull;
        if (!layoutLines(NULL, &ink, CGPointMake(x, bottom - y), fontSize, text, length)) return false;
        if (!CGRectIsNull(ink)) {
            // Ideal glyph bounds exclude antialiasing and pixel snapping.
            ink.origin.y = bottom - CGRectGetMaxY(ink);
            ink = CGRectIntersection(clip, CGRectIntegral(CGRectInset(ink, -2, -2)));
        }
        if (CGRectIsEmpty(ink)) ink = CGRectZero;
        result[0] = ink.origin.x;
        result[1] = ink.origin.y;
        result[2] = ink.size.width;
        result[3] = ink.size.height;
        return true;
    }
}

// All buffers are borrowed synchronously on the rendering thread.
void sr_draw_text(uint8_t *pixels, uint32_t width, uint32_t height, float x, float y,
                  float fontSize, const uint8_t *rgb, const uint8_t *text, size_t length) {
    @autoreleasepool {
        CGContextRef context = SRCreateBitmapContext(pixels, width, height);
        if (!context) return;

        CGContextSetRGBFillColor(context, rgb[0] / 255.0, rgb[1] / 255.0, rgb[2] / 255.0, 1);
        // Convert the upper-left annotation anchor to Quartz coordinates.
        layoutLines(context, NULL, CGPointMake(x, height - y), fontSize, text, length);
        CGContextRelease(context);
    }
}
