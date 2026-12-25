#import "Vision.h"
#import "SnapRust.h"
#import "VisionBuffer.h"
#import <Vision/Vision.h>
#include <fcntl.h>
#include <libproc.h>
#include <poll.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <unistd.h>

// Local wire format: two u32 dimensions + tightly packed sRGB triples,
// followed by one u32 byte count and UTF-8. No file names or image providers.
typedef struct { uint32_t width, height; } Dimensions;
enum {
    MaxPixels = 64 * 1024 * 1024,
    MaxAnswerBytes = 8 * 1024 * 1024,
    PipeTimeoutMilliseconds = 30000,
    TransferChunkPages = 64,
    WorkerIdleSeconds = 3,
    // A dense crop can retain more Vision scratch space than a sparse
    // full screen. Limit the idle child as well as the input dimensions.
    RetireAfterPixels = 2 * 1024 * 1024,
    MaxRetainedBytes = 96 * 1024 * 1024,
    WireBytesPerPixel = 3,
};

static bool transfer(int fd, void *bytes, size_t remaining, bool sending) {
    struct pollfd pipe = {fd, sending ? POLLOUT : POLLIN, 0};
    while (remaining) {
        int ready = poll(&pipe, 1, PipeTimeoutMilliseconds);
        if (ready < 0 && errno == EINTR) continue;
        if (ready <= 0 || !(pipe.revents & pipe.events)) return false;
        ssize_t transferred = sending ? write(fd, bytes, remaining) : read(fd, bytes, remaining);
        if (transferred < 0 && (errno == EINTR || errno == EAGAIN)) continue;
        if (transferred <= 0) return false;
        bytes = (uint8_t *)bytes + transferred;
        remaining -= transferred;
    }
    return true;
}

static bool sameProgram(pid_t pid) {
    char own[PROC_PIDPATHINFO_MAXSIZE], other[PROC_PIDPATHINFO_MAXSIZE];
    return pid > 1 && proc_pidpath(getpid(), own, sizeof own) > 0 &&
        proc_pidpath(pid, other, sizeof other) > 0 && !strcmp(own, other);
}

#pragma mark - Child process

// The sender composites over white. Only the constant alpha byte is omitted.
// Decode backwards into the same storage, allowing for Core Video row padding.
static void expandBGRA(uint8_t *pixels, size_t stride, Dimensions d) {
    const uint8_t *src = pixels + (size_t)d.width * d.height * WireBytesPerPixel;
    for (size_t y = d.height; y-- > 0;) {
        uint8_t *row = pixels + y * stride;
        for (size_t x = d.width; x-- > 0;) {
            src -= WireBytesPerPixel;
            uint8_t color[4] = {src[2], src[1], src[0], 255};
            memcpy(row + SRPixelBytes * x, color, sizeof color);
        }
    }
}

// Read directly into a private, native-format Vision input. Only the pipe
// crosses the process boundary. Core Video owns the backing store.
static CVPixelBufferRef receiveCrop(int input, Dimensions d) CF_RETURNS_RETAINED {
    return SRCreateVisionBuffer(d.width, d.height, ^bool(uint8_t *pixels, size_t stride, CGColorSpaceRef space) {
        (void)space;
        size_t length = (size_t)d.width * d.height * WireBytesPerPixel;
        if (!transfer(input, pixels, length, false)) return false;
        expandBGRA(pixels, stride, d);
        return true;
    });
}

static bool serveImage(void) {
    Dimensions d;
    if (!transfer(STDIN_FILENO, &d, sizeof d, false) || !SRValidImageSize(d.width, d.height)
        || (size_t)d.width * d.height > MaxPixels) return false;
    CVPixelBufferRef buffer = receiveCrop(STDIN_FILENO, d);
    if (!buffer) return false;
    VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithCVPixelBuffer:buffer options:@{}];
    NSString *text = SRReadOCRText(handler);
    CVPixelBufferRelease(buffer);
    NSData *data = [text dataUsingEncoding:NSUTF8StringEncoding];
    if (!data || data.length > MaxAnswerBytes) return false;
    uint32_t length = (uint32_t)data.length;
    return transfer(STDOUT_FILENO, &length, sizeof length, true)
        && transfer(STDOUT_FILENO, (void *)data.bytes, length, true);
}

// Vision loads its text models on the first performRequests call. Run it
// on a private blank buffer while the user selects text. Neither the input
// pipe nor the reply pipe participates in this best-effort preparation.
static void prepareTextModel(void) {
    enum { Width = 96, Height = 48 };
    CVPixelBufferRef blank = SRCreateVisionBuffer(Width, Height,
        ^bool(uint8_t *pixels, size_t stride, CGColorSpaceRef space) {
            (void)space;
            memset(pixels, 255, stride * Height);
            return true;
        });
    if (!blank) return;
    VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithCVPixelBuffer:blank options:@{}];
    (void)SRReadOCRText(handler);
    CVPixelBufferRelease(blank);
}

int32_t sr_session_parent(void) {
    struct stat in, out;
    pid_t parent = getppid();
    if (!sameProgram(parent) || fstat(STDIN_FILENO, &in) || fstat(STDOUT_FILENO, &out)
        || !S_ISFIFO(in.st_mode) || !S_ISFIFO(out.st_mode) || parent != getppid()) return 0;
    return parent;
}

int SRRunOCRWorker(void) {
    if (!sr_session_parent()) return 1;
    @autoreleasepool {
        if ([NSProcessInfo.processInfo.arguments containsObject:@"--prepare"]) prepareTextModel();
    }
    while (true) {
        @autoreleasepool {
            if (!serveImage()) return 0;
        }
    }
}

#pragma mark - Parent process (serial Vision queue)

static NSTask *worker;
static NSUInteger generation;
static NSTimeInterval retiredAt;

static bool startWorker(bool prepare) {
    NSTask *task = [NSTask new];
    task.executableURL = NSBundle.mainBundle.executableURL;
    task.arguments = prepare ? @[@"--ocr-worker", @"--prepare"] : @[@"--ocr-worker"];
    NSPipe *input = NSPipe.pipe;
    task.standardInput = input;
    task.standardOutput = NSPipe.pipe;
    task.standardError = NSFileHandle.fileHandleWithNullDevice;
    int fd = input.fileHandleForWriting.fileDescriptor;
    if (fcntl(fd, F_SETNOSIGPIPE, 1) < 0 || fcntl(fd, F_SETFL, O_NONBLOCK) < 0
        || ![task launchAndReturnError:nil]) return false;
    if (!sameProgram(task.processIdentifier)) {
        [task terminate];
        return false;
    }
    worker = task;
    return true;
}

// Compact in place. Source and destination overlap in the first pixels.
static bool sendRGB(int input, uint8_t *pixels, size_t length) {
    size_t count = length / SRPixelBytes;
    for (size_t i = 0; i < count; ++i) {
        memmove(pixels + i * WireBytesPerPixel, pixels + i * SRPixelBytes, WireBytesPerPixel);
    }
    return transfer(input, pixels, count * WireBytesPerPixel, true);
}

// Draw only the visible crop, even when its provider spans the full display.
// Release sent pages as the worker fills its mapping. The page-aligned
// chunks preserve all three channels produced by a single sRGB draw.
static bool sendCrop(CGImageRef image, Dimensions d, int input) {
    size_t length = (size_t)d.width * d.height * SRPixelBytes;
    void *pixels = mmap(NULL, length, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    if (pixels == MAP_FAILED) return false;
    CGContextRef context = SRCreateBitmapContext(pixels, d.width, d.height);
    if (!context) {
        munmap(pixels, length);
        return false;
    }
    CGRect region = CGRectMake(0, 0, d.width, d.height);
    CGContextSetRGBFillColor(context, 1, 1, 1, 1);
    CGContextFillRect(context, region);
    CGContextDrawImage(context, region, image);
    CGContextRelease(context);
    uint8_t *next = pixels;
    // Only unmap full pages until the last write. A page always contains
    // a whole number of four-byte pixels, even if a row spans two chunks.
    const size_t chunkBytes = TransferChunkPages * (size_t)getpagesize();
    bool ok = transfer(input, &d, sizeof d, true);
    while (ok && length > chunkBytes) {
        ok = sendRGB(input, next, chunkBytes);
        munmap(next, chunkBytes);
        next += chunkBytes;
        length -= chunkBytes;
    }
    ok = ok && sendRGB(input, next, length);
    munmap(next, length);
    return ok;
}

static NSString *exchange(CGImageRef image, Dimensions d) {
    int input = [(NSPipe *)worker.standardInput fileHandleForWriting].fileDescriptor;
    int output = [(NSPipe *)worker.standardOutput fileHandleForReading].fileDescriptor;
    uint32_t answerBytes;
    if (!sendCrop(image, d, input) || !transfer(output, &answerBytes, sizeof answerBytes, false)
        || answerBytes > MaxAnswerBytes) return nil;
    NSMutableData *answer = [NSMutableData dataWithLength:answerBytes];
    if (!transfer(output, answer.mutableBytes, answerBytes, false)) return nil;
    return [[NSString alloc] initWithData:answer encoding:NSUTF8StringEncoding];
}

// An idle child exits its read loop on EOF. Failed exchanges terminate it
// explicitly because it may still be processing an incomplete request.
static void retireWorker(void) {
    [[(NSPipe *)worker.standardInput fileHandleForWriting] closeAndReturnError:nil];
    worker = nil;
}

// All worker state belongs to the serial Vision queue. An expired timer
// must not close a later request or a replacement process.
static void scheduleRetirement(dispatch_queue_t queue, bool preparing) {
    NSUInteger ticket = ++generation;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, WorkerIdleSeconds * NSEC_PER_SEC), queue, ^{
        if (ticket != generation) return;
        // A slow model load cannot observe EOF until it returns. On this
        // serial queue any real exchange has already replaced the timer.
        if (preparing && worker.running) [worker terminate];
        retireWorker();
    });
}

static bool withinReuseWindow(NSTimeInterval requestedAt, NSTimeInterval now) {
    return retiredAt > 0 && requestedAt >= retiredAt && now < retiredAt + WorkerIdleSeconds;
}

void SRPrepareWorker(dispatch_queue_t queue, SROCRIntent intent, NSTimeInterval requestedAt) {
    NSTimeInterval now = NSProcessInfo.processInfo.systemUptime;
    if (now - requestedAt >= WorkerIdleSeconds) return;
    if (intent == SRNextCapture && (worker.running || !withinReuseWindow(requestedAt, now))) return;

    // Consume at most one opportunity. A screenshot never renews this window.
    retiredAt = 0;
    if (worker.running || startWorker(true)) scheduleRetirement(queue, true);
}

static bool canReuseWorker(size_t pixels, uint64_t footprint) {
    return pixels < RetireAfterPixels && footprint <= MaxRetainedBytes;
}

static uint64_t workerFootprint(void) {
    struct rusage_info_v4 usage;
    if (proc_pid_rusage(worker.processIdentifier, RUSAGE_INFO_V4, (rusage_info_t *)&usage) != 0) {
        // Preserve the original size-based policy if the counter is unavailable.
        return 0;
    }
    return usage.ri_phys_footprint;
}

NSString *SRRecognizeInWorker(CGImageRef image, dispatch_queue_t queue) {
    Dimensions d = {(uint32_t)CGImageGetWidth(image), (uint32_t)CGImageGetHeight(image)};
    size_t pixels = (size_t)d.width * d.height;
    if (pixels > MaxPixels) return nil;
    retiredAt = 0;
    if (!worker.running && !startWorker(false)) return nil;
    NSString *answer = exchange(image, d);
    if (!answer) {
        if (worker.running) [worker terminate];
        worker = nil;
        return nil;
    }
    if (canReuseWorker(pixels, workerFootprint())) {
        scheduleRetirement(queue, false);
    } else {
        // Release before the user pins or saves the picture. Only another
        // confirmed capture within the normal grace period can restart it.
        retiredAt = NSProcessInfo.processInfo.systemUptime;
        retireWorker();
    }
    return answer;
}
