#pragma once

#import <CoreGraphics/CGImage.h>
#import <Foundation/Foundation.h>
#include <stdint.h>

@class VNImageRequestHandler;

// Call on any thread. The image is borrowed for this call only. Vision holds
// its own reference until processing finishes and reports on the main queue.
void SRRecognizeOCRImage(CGImageRef image, uint64_t token);

// Prepare Vision without any screen data. A new screenshot can reuse only
// the short window following a completed OCR request.
typedef enum { SROCRRequested, SRNextCapture } SROCRIntent;
void SRPrepareTextRecognition(SROCRIntent intent);

// Local OCR helper entry point and serial-queue client. The client returns
// nil on transport errors, allowing the caller to retry in-process.
int SRRunOCRWorker(void);
void SRPrepareWorker(dispatch_queue_t queue, SROCRIntent intent, NSTimeInterval requestedAt);
NSString *SRRecognizeInWorker(CGImageRef image, dispatch_queue_t queue);

// Both backends borrow their request handler only for the synchronous call.
NSString *SRReadOCRText(VNImageRequestHandler *handler);
