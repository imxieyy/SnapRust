#import "SnapRust.h"
#import "ImageBuffers.h"
#import "Vision.h"
#import "VisionBuffer.h"
#import <Vision/Vision.h>

// Editor and standalone requests share one worker so separate captures do
// not run multiple Vision pipelines concurrently.
static dispatch_queue_t visionQueue(void) {
    static dispatch_once_t once;
    static dispatch_queue_t queue;
    dispatch_once(&once, ^{
        dispatch_queue_attr_t attributes = dispatch_queue_attr_make_with_qos_class(
            DISPATCH_QUEUE_SERIAL, QOS_CLASS_USER_INITIATED, 0);
        queue = dispatch_queue_create("snaprust.vision", attributes);
    });
    return queue;
}

void SRPrepareTextRecognition(SROCRIntent intent) {
    // A previous recognition can still be running when the user closes
    // the editor and captures again. Preserve the actual order of events.
    NSTimeInterval requestedAt = NSProcessInfo.processInfo.systemUptime;
    dispatch_queue_t queue = visionQueue();
    dispatch_async(queue, ^{ SRPrepareWorker(queue, intent, requestedAt); });
}

// A negative kind preserves the request type while reporting a failure.
static void finishRecognition(uint64_t token, int mode, NSString *text, NSData *boxes) {
    dispatch_async(dispatch_get_main_queue(), ^{
        sr_recognized(token, mode, text.UTF8String, boxes.bytes, SRRectCount(boxes));
    });
}

static VNRecognizeTextRequest *textRequest(BOOL correctLanguage) {
    VNRecognizeTextRequest *request = [VNRecognizeTextRequest new];
    request.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
    request.usesLanguageCorrection = correctLanguage;

    NSArray *supported = [request supportedRecognitionLanguagesAndReturnError:nil];
    NSMutableArray<NSString *> *languages = [NSMutableArray array];
    for (NSString *code in @[@"zh-Hans", @"en-US", @"zh-Hant"]) {
        if ([supported containsObject:code]) [languages addObject:code];
    }
    if (languages.count) request.recognitionLanguages = languages;
    return request;
}

// Vision normalizes from the bottom left of the submitted image. Both
// selection and redaction use pixels from the top left of that same crop.
static CGRect pixelRect(CGRect box, CGSize size) {
    return CGRectMake(box.origin.x * size.width, (1 - CGRectGetMaxY(box)) * size.height,
                      box.size.width * size.width, box.size.height * size.height);
}

static CGRect textRect(CGRect box, CGSize size) {
    if (CGRectIsEmpty(box)) return CGRectNull;
    return CGRectIntersection(CGRectIntegral(pixelRect(box, size)), (CGRect){CGPointZero, size});
}

static NSData *layoutBoxes(NSArray<VNTextObservation *> *observations, CGSize size) {
    NSMutableData *boxes = [NSMutableData data];
    for (VNTextObservation *line in observations) {
        NSUInteger start = boxes.length;
        for (VNRectangleObservation *character in line.characterBoxes) {
            SRAppendRect(boxes, textRect(character.boundingBox, size));
        }
        // Vision can locate a text region without resolving any characters.
        if (boxes.length == start) SRAppendRect(boxes, textRect(line.boundingBox, size));
    }
    return boxes;
}

static CGRect maskRect(CGRect box, CGSize size, CGFloat paddingRatio) {
    const CGFloat minimumPadding = 2;
    CGRect pixels = pixelRect(box, size);
    CGFloat padding = MAX(minimumPadding, pixels.size.height * paddingRatio);
    CGRect padded = CGRectIntegral(CGRectInset(pixels, -padding, -padding));
    return CGRectIntersection(padded, (CGRect){CGPointZero, size});
}

static NSRegularExpression *sensitivePattern(void) {
    // Include spaces and dashes inserted by OCR. Mask plausible identifiers
    // even when they fail a checksum.
    NSString *pattern =
        @"[\\w.%+-]+\\s*[@＠]\\s*[\\w-]+(?:\\s*[.．]\\s*[\\w-]+)+"
         "|(?<!\\d)(?:"
         "\\d(?:[\\s-]*\\d){16}[\\s-]*[Xx]"
         "|\\d(?:[\\s-]*\\d){12,18}"
         "|(?:\\+?86[\\s-]*)?1[\\s-]*[3-9](?:[\\s-]*\\d){9}"
         "|0\\d{2,3}[\\s-]*\\d{7,8}"
         ")(?!\\d)";
    return [NSRegularExpression regularExpressionWithPattern:pattern options:0 error:nil];
}

static NSData *sensitiveBoxes(NSArray<VNRecognizedTextObservation *> *lines,
                              NSArray<VNFaceObservation *> *faces, CGSize size) {
    const CGFloat facePadding = 0.18;
    const CGFloat textPadding = 0.12;
    NSRegularExpression *pattern = sensitivePattern();
    NSMutableData *boxes = [NSMutableData data];
    for (VNFaceObservation *face in faces) {
        SRAppendRect(boxes, maskRect(face.boundingBox, size, facePadding));
    }
    for (VNRecognizedTextObservation *line in lines) {
        VNRecognizedText *best = [line topCandidates:1].firstObject;
        NSString *text = best.string;
        if (!text.length) continue;

        NSRange fullLine = NSMakeRange(0, text.length);
        NSArray *matches = [pattern matchesInString:text options:0 range:fullLine];
        for (NSTextCheckingResult *match in matches) {
            VNRectangleObservation *part = [best boundingBoxForRange:match.range error:nil];
            CGRect rect = part && !CGRectIsEmpty(part.boundingBox)
                ? part.boundingBox : line.boundingBox;
            SRAppendRect(boxes, maskRect(rect, size, textPadding));
        }
    }
    return boxes;
}

static void finishText(uint64_t token, SRRecognitionKind kind, NSArray<NSString *> *lines) {
    if (!lines.count) {
        NSString *message = kind == SRRecognitionText
            ? @"未识别到文字，请框选更清晰的文字。"
            : @"未读到二维码内容，请完整框选清晰的二维码。";
        finishRecognition(token, -kind, message, nil);
        return;
    }
    NSString *result = [lines componentsJoinedByString:@"\n"];
    // A QR payload may contain embedded C string terminators.
    result = [result stringByReplacingOccurrencesOfString:@"\0" withString:@"�"];
    finishRecognition(token, kind, result, nil);
}

NSString *SRReadOCRText(VNImageRequestHandler *handler) {
    VNRecognizeTextRequest *request = textRequest(YES);
    if (![handler performRequests:@[request] error:nil]) return nil;
    NSMutableArray<NSString *> *lines = [NSMutableArray array];
    for (VNRecognizedTextObservation *line in request.results) {
        NSString *text = [line topCandidates:1].firstObject.string;
        if (text.length) [lines addObject:text];
    }
    return [lines componentsJoinedByString:@"\n"];
}

// A failed exchange can fall back to local Vision. An empty answer is a
// successful recognition with no text and must not run the request twice.
static void recognizeText(CGImageRef image, uint64_t token) {
    NSString *result = SRRecognizeInWorker(image, visionQueue());
#ifdef SR_REQUIRE_WORKER
    if (!result) abort();
#endif
    if (!result) {
        VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithCGImage:image options:@{}];
        result = SRReadOCRText(handler);
    }
    if (!result) {
        finishRecognition(token, -SRRecognitionText, @"本地识别失败，请调整选区后重试。", nil);
        return;
    }
    finishText(token, SRRecognitionText, result.length ? @[result] : @[]);
}

// Detection stays on the serial Vision queue. Only text layout needs the
// temporary BGRA surface. If allocation fails, Vision can use the image.
static BOOL performDetection(CGImageRef image, SRRecognitionKind kind, NSArray<VNRequest *> *requests) {
    CVPixelBufferRef buffer = kind == SRRecognitionLayout ? SRCreateLayoutBuffer(image) : NULL;
    VNImageRequestHandler *handler = buffer
        ? [[VNImageRequestHandler alloc] initWithCVPixelBuffer:buffer options:@{}]
        : [[VNImageRequestHandler alloc] initWithCGImage:image options:@{}];
    BOOL completed = [handler performRequests:requests error:nil];
    if (buffer) CVPixelBufferRelease(buffer);
    return completed;
}

static void recognizeImage(CGImageRef image, SRRecognitionKind kind, uint64_t token) {
    // Each successful branch sends one reply. A failed detection falls through
    // to the common error reply below.
    switch (kind) {
        case SRRecognitionText:
            recognizeText(image, token);
            return;
        case SRRecognitionLayout: {
            // Locate selectable text without transcribing the screenshot.
            VNDetectTextRectanglesRequest *layout = [VNDetectTextRectanglesRequest new];
            layout.reportCharacterBoxes = YES;
            if (!performDetection(image, kind, @[layout])) break;
            CGSize size = CGSizeMake(CGImageGetWidth(image), CGImageGetHeight(image));
            finishRecognition(token, kind, nil, layoutBoxes(layout.results, size));
            return;
        }
        case SRRecognitionSensitive: {
            VNRecognizeTextRequest *ocr = textRequest(NO);
            VNDetectFaceRectanglesRequest *faces = [VNDetectFaceRectanglesRequest new];
            if (!performDetection(image, kind, @[ocr, faces])) break;
            CGSize size = CGSizeMake(CGImageGetWidth(image), CGImageGetHeight(image));
            NSData *boxes = sensitiveBoxes(ocr.results, faces.results, size);
            if (boxes.length) {
                finishRecognition(token, kind, nil, boxes);
            } else {
                finishRecognition(token, -kind, @"未发现敏感信息，请检查并手动遮盖遗漏处。", nil);
            }
            return;
        }
        case SRRecognitionQR: {
            VNDetectBarcodesRequest *codes = [VNDetectBarcodesRequest new];
            codes.symbologies = @[VNBarcodeSymbologyQR];
            if (!performDetection(image, kind, @[codes])) break;
            NSMutableArray<NSString *> *lines = [NSMutableArray array];
            for (VNBarcodeObservation *barcode in codes.results) {
                if (barcode.payloadStringValue.length) [lines addObject:barcode.payloadStringValue];
            }
            finishText(token, kind, lines);
            return;
        }
    }
    finishRecognition(token, -kind, @"本地识别失败，请调整选区后重试。", nil);
}

void SRRecognizeOCRImage(CGImageRef image, uint64_t token) {
    if (!image || !SRValidImageSize(CGImageGetWidth(image), CGImageGetHeight(image))) {
        finishRecognition(token, -SRRecognitionText, @"图像无效，请重新框选。", nil);
        return;
    }
    CGImageRetain(image);
    dispatch_async(visionQueue(), ^{
        @autoreleasepool {
            recognizeImage(image, SRRecognitionText, token);
            CGImageRelease(image);
        }
    });
}

void sr_recognize(CGDataProviderRef provider, uint32_t width, uint32_t height,
                  size_t stride, const uint32_t *crop, int mode, uint64_t token) {
    if (mode < SRRecognitionText || mode > SRRecognitionLayout) {
        finishRecognition(token, -SRRecognitionText, @"不支持该识别模式。", nil);
        return;
    }
    CGRect full = CGRectMake(0, 0, width, height);
    CGRect region = crop ? CGRectMake(crop[0], crop[1], crop[2], crop[3]) : full;
    if (!provider || !SRValidImageSize(width, height) ||
        CGRectIsEmpty(region) || !CGRectContainsRect(full, region)) {
        finishRecognition(token, -mode, @"图像无效，请重新框选。", nil);
        return;
    }

    // Copy geometry, never a pointer to Rust's stack. The worker owns one
    // provider reference until the CGImage takes over, including on failure.
    bool bgra = crop != NULL;
    if (mode == SRRecognitionLayout) SRPrepareTextRecognition(SROCRRequested);
    CGDataProviderRetain(provider);
    dispatch_async(visionQueue(), ^{
        @autoreleasepool {
            CGImageRef image = SRImageWithStride(provider, width, height, stride, bgra);
            CGDataProviderRelease(provider);
            if (image && !CGRectEqualToRect(full, region)) {
                // CGImage subimages use top-left pixels. Vision sees only the crop.
                CGImageRef selection = CGImageCreateWithImageInRect(image, region);
                CGImageRelease(image);
                image = selection;
            }
            if (!image) {
                finishRecognition(token, -mode, @"图像读取失败，请重新框选。", nil);
                return;
            }
            recognizeImage(image, (SRRecognitionKind)mode, token);
            CGImageRelease(image);
        }
    });
}
