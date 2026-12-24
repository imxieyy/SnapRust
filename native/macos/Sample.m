// Offline practice scene. Coordinates below are design pixels, origin at top left.
// No screen, clipboard, external font, image files or network access is needed.
#import "SnapRust.h"
#import "ImageBuffers.h"
#import <AppKit/AppKit.h>
#import <CoreImage/CoreImage.h>
#import <CoreText/CoreText.h>

typedef CGContextRef Canvas;

static const CGSize designSize = {1920, 1200};
static const CGRect ticketBounds = {{384, 180}, {1152, 720}};
static const CGRect cardBounds = {{420, 292}, {1080, 568}};
static const CGFloat cardRadius = 22;
static const unsigned ink = 0x112949;
static const unsigned secondary = 0x60748D;
static const unsigned blue = 0x1764D8;
static const CGFloat leading = 0, centered = 0.5, trailing = 1;

#pragma mark - Drawing primitives

static CGColorRef rgb(unsigned hex, CGFloat alpha) {
    return [NSColor colorWithSRGBRed:((hex >> 16) & 255) / 255.0
                               green:((hex >> 8) & 255) / 255.0
                                blue:(hex & 255) / 255.0
                               alpha:alpha]
        .CGColor;
}

static void box(Canvas c, CGRect rect, CGFloat radius, unsigned color, CGFloat alpha) {
    CGPathRef path = CGPathCreateWithRoundedRect(rect, radius, radius, NULL);
    CGContextAddPath(c, path);
    CGPathRelease(path);
    CGContextSetFillColorWithColor(c, rgb(color, alpha));
    CGContextFillPath(c);
}

static void circle(Canvas c, CGFloat x, CGFloat y, CGFloat r, unsigned color, CGFloat alpha) {
    CGContextSetFillColorWithColor(c, rgb(color, alpha));
    CGContextFillEllipseInRect(c, CGRectMake(x - r, y - r, r * 2, r * 2));
}

static void line(Canvas c, CGPoint a, CGPoint b, CGFloat width, unsigned color, CGFloat alpha) {
    CGContextSetStrokeColorWithColor(c, rgb(color, alpha));
    CGContextSetLineWidth(c, width);
    CGContextMoveToPoint(c, a.x, a.y);
    CGContextAddLineToPoint(c, b.x, b.y);
    CGContextStrokePath(c);
}

static void gradient(Canvas c, CGFloat start, CGFloat end, unsigned top, unsigned bottom) {
    NSArray *colors = @[ (__bridge id)rgb(top, 1), (__bridge id)rgb(bottom, 1) ];
    CGGradientRef g = CGGradientCreateWithColors(NULL, (__bridge CFArrayRef)colors, NULL);
    CGContextDrawLinearGradient(c, g, CGPointMake(0, start), CGPointMake(0, end), 0);
    CGGradientRelease(g);
}

// A ridge is a short polyline, filled down to the horizon. The backdrop and
// miniature train illustration share this geometry without using raster assets.
static void ridge(Canvas c, const CGPoint *points, size_t count, CGFloat bottom, unsigned start,
                  unsigned end) {
    CGFloat top = bottom;
    CGContextSaveGState(c);
    CGContextMoveToPoint(c, points[0].x, bottom);
    for (size_t i = 0; i < count; ++i) {
        top = MIN(top, points[i].y);
        CGContextAddLineToPoint(c, points[i].x, points[i].y);
    }
    CGContextAddLineToPoint(c, points[count - 1].x, bottom);
    CGContextClosePath(c);
    CGContextClip(c);
    gradient(c, top, bottom, start, end);
    CGContextRestoreGState(c);
}

static void label(Canvas c, NSString *text, CGFloat x, CGFloat y, CGFloat size, NSFontWeight weight,
                  unsigned color, CGFloat alignment) {
    NSFont *font = [NSFont systemFontOfSize:size weight:weight];
    NSAttributedString *string = [[NSAttributedString alloc]
        initWithString:text
            attributes:@{
                (__bridge NSString *)kCTFontAttributeName : font,
                (__bridge NSString *)kCTForegroundColorAttributeName : (__bridge id)rgb(color, 1)
            }];
    CTLineRef run = CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)string);
    CGRect bounds = CTLineGetBoundsWithOptions(run, kCTLineBoundsUseGlyphPathBounds);
    CGContextSaveGState(c);
    CGContextTranslateCTM(c, x - bounds.origin.x - bounds.size.width * alignment,
                          y + CGRectGetMidY(bounds));
    CGContextScaleCTM(c, 1, -1);
    CGContextSetTextMatrix(c, CGAffineTransformIdentity);
    CGContextSetTextPosition(c, 0, 0);
    CTLineDraw(run, c);
    CGContextRestoreGState(c);
    CFRelease(run);
}

#pragma mark - Landscape

// Deterministic noise keeps the same practice scene across launches.
static CGFloat sampleNoise(uint32_t *seed) {
    *seed = *seed * 1664525u + 1013904223u;
    return (*seed >> 8) / 16777216.0;
}

static void drawSky(Canvas c, CGPoint sun, uint32_t *seed) {
    gradient(c, 0, 295, 0x263F89, 0x898DCB);
    gradient(c, 295, 525, 0x898DCB, 0xFFA590);
    gradient(c, 525, 770, 0xFFA590, 0xFFE6A9);
    for (int i = 0; i < 150; ++i) {
        CGFloat x = sampleNoise(seed) * designSize.width, y = sampleNoise(seed) * 290;
        circle(c, x, y, 0.5 + sampleNoise(seed), 0xFFFFFF, 0.7 * (1 - y / 290));
    }

    NSArray *glow = @[ (__bridge id)rgb(0xFFF1A5, 0.83), (__bridge id)rgb(0xFFD884, 0) ];
    CGGradientRef light = CGGradientCreateWithColors(NULL, (__bridge CFArrayRef)glow, NULL);
    CGContextDrawRadialGradient(c, light, sun, 68, sun, 373, 0);
    CGGradientRelease(light);
    circle(c, sun.x, sun.y, 82, 0xFFF7CF, 1);

    // Thin high clouds and a flock silhouetted against the light.
    for (int i = 0; i < 45; ++i) {
        CGFloat x = sampleNoise(seed) * 2180 - 130, y = 330 + sampleNoise(seed) * 285;
        CGFloat span = 40 + sampleNoise(seed) * 220, thickness = 1 + sampleNoise(seed) * 4;
        box(c, CGRectMake(x, y, span, thickness), thickness / 2, 0xFFF0D7, 0.23);
    }
    for (int i = 0; i < 5; ++i) {
        CGFloat x = 102 + i * 38, y = 334 - i * 22 + sampleNoise(seed) * 40;
        CGFloat w = 8 + 8 * sampleNoise(seed);
        CGContextMoveToPoint(c, x - w, y - 3);
        CGContextAddQuadCurveToPoint(c, x - w * 0.3, y - 4, x, y + 2);
        CGContextAddQuadCurveToPoint(c, x + w * 0.3, y - 5, x + w, y - 7);
        CGContextSetStrokeColorWithColor(c, rgb(0x363F74, 0.8));
        CGContextSetLineWidth(c, 2.5);
        CGContextStrokePath(c);
    }
}

static void drawMountains(Canvas c) {
    const CGPoint far[] = {{0, 524},    {133, 570},  {259, 511},  {296, 530},  {430, 466},  {1390, 560},
                           {1500, 510}, {1588, 588}, {1668, 627}, {1755, 593}, {1840, 549}, {1920, 495}};
    const CGPoint middle[] = {{0, 391},    {121, 492},  {159, 484},  {231, 554},
                              {350, 590},  {410, 638},  {1230, 610}, {1490, 650},
                              {1599, 686}, {1670, 664}, {1780, 622}, {1920, 641}};
    const CGPoint near[] = {{0, 550},    {130, 629},  {236, 671},  {344, 696},  {502, 777},
                            {1410, 776}, {1591, 743}, {1730, 706}, {1853, 641}, {1920, 586}};
    ridge(c, far, sizeof(far) / sizeof(far[0]), 772, 0xAC7599, 0xFFC3A0);
    ridge(c, middle, sizeof(middle) / sizeof(middle[0]), 772, 0x514B91, 0xC28CA7);
    ridge(c, near, sizeof(near) / sizeof(near[0]), 772, 0x383D7A, 0x7867A1);
}

static void drawLake(Canvas c, CGFloat reflectionX, uint32_t *seed) {
    gradient(c, 771, 933, 0xE5A4AC, 0x776FA7);
    gradient(c, 933, designSize.height, 0x776FA7, 0x143264);
    for (int i = 0; i < 920; ++i) {
        CGFloat t = sampleNoise(seed), y = 773 + 427 * t;
        CGFloat x = sampleNoise(seed) * 2000 - 80, span = sampleNoise(seed) * (25 + t * 133);
        line(c, CGPointMake(x, y), CGPointMake(x + span, y), 0.8 + t * 2, i % 2 ? 0xFFCCDC : 0x252A6F,
             0.07 + sampleNoise(seed) * 0.19);
    }
    for (int i = 0; i < 140; ++i) {
        CGFloat t = sampleNoise(seed), y = 774 + 270 * t;
        CGFloat x = reflectionX + (sampleNoise(seed) - 0.5) * (60 + 220 * t);
        CGFloat span = 3 + sampleNoise(seed) * 90;
        line(c, CGPointMake(x - span / 2, y), CGPointMake(x + span / 2, y), 1 + sampleNoise(seed) * 3,
             0xFFEDB9, 0.85 * (1 - t));
    }
}

static void drawShore(Canvas c, uint32_t *seed) {
    const CGPoint coast[] = {{0, 690},   {135, 751}, {235, 790}, {410, 826},
                             {550, 853}, {680, 879}, {780, 887}};
    const CGPoint cliff[] = {{1920, 883}, {1864, 917},  {1796, 961},
                             {1697, 997}, {1627, 1013}, {1517, 1035}};
    const CGPoint shore[] = {{0, 862},    {145, 971},  {260, 1007}, {366, 1028},
                             {472, 1083}, {642, 1110}, {816, 1168}, {1080, 1204}};
    ridge(c, coast, sizeof(coast) / sizeof(coast[0]), 888, 0x252F68, 0x444883);
    ridge(c, cliff, sizeof(cliff) / sizeof(cliff[0]), 1036, 0x2D3166, 0x393D76);
    ridge(c, shore, sizeof(shore) / sizeof(shore[0]), 1205, 0x172A59, 0x111F45);
    // Interpolate the shore at each pine's horizontal location.
    for (int i = 0; i < 68; ++i) {
        CGFloat t = sampleNoise(seed), x = 530 * t;
        size_t j = 1;
        while (j + 1 < sizeof(shore) / sizeof(shore[0]) && shore[j].x < x) {
            ++j;
        }
        CGPoint a = shore[j - 1], b = shore[j];
        CGFloat fraction = (x - a.x) / (b.x - a.x);
        CGFloat y = a.y + (b.y - a.y) * fraction + 6;
        CGFloat h = (0.2 + sampleNoise(seed)) * (155 - 119 * t);
        for (int tier = 0; tier < 4; ++tier) {
            CGFloat tip = y - h + tier * h * 0.2, w = h * (0.058 + tier * 0.022);
            CGContextMoveToPoint(c, x, tip);
            CGContextAddLineToPoint(c, x - w, tip + h * 0.44);
            CGContextAddLineToPoint(c, x + w, tip + h * 0.44);
            CGContextSetFillColorWithColor(c, rgb(0x172959, 1));
            CGContextFillPath(c);
        }
    }
}

static void wallpaper(Canvas c) {
    uint32_t seed = 9014;
    CGPoint sun = CGPointMake(1693, 522);
    drawSky(c, sun, &seed);
    drawMountains(c);
    drawLake(c, sun.x, &seed);
    drawShore(c, &seed);
}

#pragma mark - Ticket

static void trainBanner(Canvas c) {
    CGContextSaveGState(c);
    CGContextClipToRect(c, CGRectMake(420, 292, 1080, 164));
    gradient(c, 292, 456, 0x1962D6, 0x2692FC);
    circle(c, 1327, 357, 43, 0xFFD887, 1);
    const CGPoint hills[] = {{807, 457},  {948, 378},  {983, 396},  {1101, 319}, {1190, 362},
                             {1210, 352}, {1293, 388}, {1442, 320}, {1500, 349}};
    const CGPoint blueHills[] = {{853, 456},  {1001, 406}, {1052, 416},
                                 {1215, 379}, {1329, 412}, {1500, 370}};
    ridge(c, hills, sizeof(hills) / sizeof(hills[0]), 458, 0x609FEF, 0xA2DAFF);
    ridge(c, blueHills, sizeof(blueHills) / sizeof(blueHills[0]), 458, 0x2D75D4, 0x478FEE);

    // A coastal train crossing a viaduct.
    box(c, CGRectMake(876, 422, 624, 7), 0, 0x194CA3, 1);
    for (int x = 957; x < 1500; x += 86) {
        box(c, CGRectMake(x, 429, 11, 30), 0, 0x194CA3, 1);
    }
    CGContextMoveToPoint(c, 902, 420);
    CGContextAddCurveToPoint(c, 910, 405, 976, 387, 1004, 387);
    CGContextAddLineToPoint(c, 1500, 387);
    CGContextAddLineToPoint(c, 1500, 420);
    CGContextClosePath(c);
    CGContextSetFillColorWithColor(c, rgb(0xF3FBFF, 1));
    CGContextFillPath(c);
    line(c, CGPointMake(930, 413), CGPointMake(1500, 413), 3, 0x3582D5, 1);
    for (int x = 1000; x < 1500; x += 126) {
        for (int i = 0; i < 5; ++i) {
            box(c, CGRectMake(x + i * 19, 396, 13, 9), 2, 0x194CA3, 1);
        }
        box(c, CGRectMake(x + 98, 393, 12, 22), 2, 0xB5D6F8, 1);
        line(c, CGPointMake(x + 118, 387), CGPointMake(x + 118, 420), 2, 0x83ADDC, 1);
    }
    CGContextMoveToPoint(c, 933, 405);
    CGContextAddLineToPoint(c, 964, 395);
    CGContextAddLineToPoint(c, 986, 395);
    CGContextAddLineToPoint(c, 977, 405);
    CGContextSetFillColorWithColor(c, rgb(0x194CA3, 1));
    CGContextFillPath(c);
    CGContextRestoreGState(c);
}

static void practiceCode(Canvas c) {
    NSData *payload = [@"SNAPRUST DEMO D2637 03-08A" dataUsingEncoding:NSASCIIStringEncoding];
    CIFilter *generator =
        [CIFilter filterWithName:@"CIQRCodeGenerator"
             withInputParameters:@{@"inputMessage" : payload, @"inputCorrectionLevel" : @"M"}];
    CIImage *code = generator.outputImage;
    if (!code) return;
    CIContext *renderer = [CIContext contextWithOptions:@{kCIContextUseSoftwareRenderer : @YES}];
    CGImageRef image = [renderer createCGImage:code fromRect:code.extent];
    if (!image) return;
    // Keep each module an integer number of design pixels.
    const CGFloat maximumSide = 224;
    CGFloat side = floor(maximumSide / code.extent.size.width) * code.extent.size.width;
    CGContextSaveGState(c);
    CGContextSetInterpolationQuality(c, kCGInterpolationNone);
    CGContextTranslateCTM(c, round(1325 - side / 2), round(657 + side / 2));
    CGContextScaleCTM(c, 1, -1);
    CGContextDrawImage(c, CGRectMake(0, 0, side, side), image);
    CGContextRestoreGState(c);
    CGImageRelease(image);
}

static void ticketWindow(Canvas c) {
    CGContextSaveGState(c);
    CGContextSetShadowWithColor(c, CGSizeMake(0, -20), 51, rgb(0x09163B, 0.41));
    box(c, ticketBounds, 28, 0xF1F5FB, 1);
    CGContextRestoreGState(c);
    box(c, CGRectMake(384, 180, 1152, 76), 28, 0xFFFFFF, 1);
    box(c, CGRectMake(384, 215, 1152, 41), 0, 0xFFFFFF, 1);
    circle(c, 425, 218, 10, 0xFF6058, 1);
    circle(c, 458, 218, 10, 0xFFBD44, 1);
    circle(c, 491, 218, 10, 0x29CA42, 1);
    label(c, @"我的车票", 960, 218, 27, NSFontWeightSemibold, ink, centered);
    for (int i = 0; i < 3; ++i) {
        circle(c, 1464 + i * 12, 218, 3.5, secondary, 1);
    }
}

static void ticketCard(Canvas c) {
    CGContextSaveGState(c);
    CGContextSetShadowWithColor(c, CGSizeMake(0, -4), 13, rgb(0x2A4977, 0.12));
    box(c, cardBounds, cardRadius, 0xFFFFFF, 1);
    CGContextRestoreGState(c);

    CGContextSaveGState(c);
    CGPathRef shape = CGPathCreateWithRoundedRect(cardBounds, cardRadius, cardRadius, NULL);
    CGContextAddPath(c, shape);
    CGPathRelease(shape);
    CGContextClip(c);
    trainBanner(c);
    label(c, @"海岸线列车", 469, 353, 45, NSFontWeightBold, 0xFFFFFF, leading);
    label(c, @"COASTAL EXPRESS", 470, 407, 24, NSFontWeightMedium, 0xFFFFFF, leading);
    CGFloat dash[] = {8, 8};
    CGContextSetLineDash(c, 0, dash, 2);
    line(c, CGPointMake(1150, 456), CGPointMake(1150, 860), 2, 0xCBDBEC, 1);
    CGContextSetLineDash(c, 0, NULL, 0);
    circle(c, 1150, 860, 18, 0xF1F5FB, 1);
    CGContextRestoreGState(c);
}

static void itinerary(Canvas c) {
    label(c, @"2027 年 5 月 16 日   周日", 470, 506, 24, NSFontWeightMedium, secondary, leading);
    box(c, CGRectMake(995, 485, 106, 42), 21, 0xEAF4FF, 1);
    label(c, @"已出票", 1048, 506, 21, NSFontWeightSemibold, blue, centered);
    label(c, @"青岛", 466, 571, 48, NSFontWeightSemibold, ink, leading);
    label(c, @"威海", 1101, 571, 48, NSFontWeightSemibold, ink, trailing);
    label(c, @"Qingdao", 470, 618, 24, NSFontWeightMedium, secondary, leading);
    label(c, @"Weihai", 1101, 618, 24, NSFontWeightMedium, secondary, trailing);
    label(c, @"08:20", 468, 678, 54, NSFontWeightBold, ink, leading);
    label(c, @"10:06", 1101, 678, 54, NSFontWeightBold, ink, trailing);
    label(c, @"D2637", 785, 576, 29, NSFontWeightBold, blue, centered);
    line(c, CGPointMake(690, 616), CGPointMake(880, 616), 3, blue, 1);
    line(c, CGPointMake(866, 605), CGPointMake(880, 616), 3, blue, 1);
    circle(c, 690, 616, 5, blue, 1);
    label(c, @"1 小时 46 分", 785, 677, 23, NSFontWeightRegular, secondary, centered);
}

static void passengerDetails(Canvas c) {
    line(c, CGPointMake(470, 728), CGPointMake(1100, 728), 1.5, 0xD8E3F0, 1);
    label(c, @"乘车人", 470, 768, 21, NSFontWeightRegular, secondary, leading);
    label(c, @"座位", 635, 768, 21, NSFontWeightRegular, secondary, leading);
    label(c, @"联系邮箱", 835, 768, 21, NSFontWeightRegular, secondary, leading);
    label(c, @"林小夏", 470, 811, 25, NSFontWeightSemibold, ink, leading);
    label(c, @"03 车 08A", 635, 811, 25, NSFontWeightSemibold, ink, leading);
    label(c, @"linxia@example.com", 835, 811, 25, NSFontWeightMedium, ink, leading);
}

static void ticket(Canvas c) {
    ticketWindow(c);
    ticketCard(c);
    itinerary(c);
    passengerDetails(c);
    label(c, @"乘车码", 1325, 506, 26, NSFontWeightSemibold, ink, centered);
    practiceCode(c);
    label(c, @"仅供截图练习", 1325, 810, 21, NSFontWeightRegular, secondary, centered);
}

// The caller owns a writable width*height*4 buffer. The context cannot escape
// the synchronous call. The ticket hit target is (0.20, 0.15, 0.60, 0.60).
void sr_sample(uint8_t *rgba, uint32_t width, uint32_t height) {
    if (!rgba || !SRValidImageSize(width, height)) return;
    @autoreleasepool {
        Canvas c = SRCreateBitmapContext(rgba, width, height);
        if (!c) return;
        CGContextTranslateCTM(c, 0, height);
        CGContextScaleCTM(c, width / designSize.width, -(height / designSize.height));
        CGContextSetLineCap(c, kCGLineCapRound);
        box(c, (CGRect){CGPointZero, designSize}, 0, 0x263F89, 1);
        wallpaper(c);
        ticket(c);
        CGContextRelease(c);
    }
}
