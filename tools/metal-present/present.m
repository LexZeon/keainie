// SPDX-License-Identifier: MIT
// 原生 Metal 出图测速：不经过 Wine，直接用 CAMetalLayer 在窗口（或全屏）里尽快出图，
// 用来区分「出图帧率上限」是 macOS 的还是翻译层的（BACKLOG B16）。
//
// 用法：metal-present [秒数=5] [垂直同步 0/1=0] [drawable 个数=3] [全屏 0/1/2=0（2：盖满主屏的无边框窗口）] [宽=1280] [高=720] [display link 帧率=0]
// display link 帧率不为 0 时，给窗口挂一个要求这个帧率的 display link（回调什么也不做），看合成器会不会跟着提速。
#import <Cocoa/Cocoa.h>
#import <Metal/Metal.h>
#import <QuartzCore/QuartzCore.h>
#include <mach/mach_time.h>

static double now_s(void) {
    static mach_timebase_info_data_t tb;
    if (!tb.denom) mach_timebase_info(&tb);
    return (double)mach_absolute_time() * tb.numer / tb.denom / 1e9;
}

@interface Tick : NSObject
- (void)tick:(id)link;
@end
@implementation Tick
- (void)tick:(id)link {
}
@end

static void pump(double seconds) {
    double end = now_s() + seconds;
    do {
        NSEvent *ev;
        while ((ev = [NSApp nextEventMatchingMask:NSEventMaskAny untilDate:[NSDate dateWithTimeIntervalSinceNow:0.01]
                                           inMode:NSDefaultRunLoopMode dequeue:YES]))
            [NSApp sendEvent:ev];
    } while (now_s() < end);
}

int main(int argc, char **argv) {
    @autoreleasepool {
        double seconds = argc > 1 ? atof(argv[1]) : 5;
        int vsync = argc > 2 ? atoi(argv[2]) : 0;
        int drawables = argc > 3 ? atoi(argv[3]) : 3;
        int fullscreen = argc > 4 ? atoi(argv[4]) : 0;
        int w = argc > 5 ? atoi(argv[5]) : 1280, h = argc > 6 ? atoi(argv[6]) : 720;
        float link_fps = argc > 7 ? atof(argv[7]) : 0;

        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
        [NSApp finishLaunching];
        for (NSScreen *s in [NSScreen screens]) {
            CGDirectDisplayID id = [s.deviceDescription[@"NSScreenNumber"] unsignedIntValue];
            CGDisplayModeRef mode = CGDisplayCopyDisplayMode(id);
            printf("screen %s max_fps=%ld mode_hz=%.1f min_interval=%.4f max_interval=%.4f granularity=%.4f\n",
                   s.localizedName.UTF8String, (long)s.maximumFramesPerSecond, CGDisplayModeGetRefreshRate(mode),
                   s.minimumRefreshInterval, s.maximumRefreshInterval, s.displayUpdateGranularity);
            CGDisplayModeRelease(mode);
        }

        NSWindow *win;
        if (fullscreen == 2) {
            win = [[NSWindow alloc] initWithContentRect:[NSScreen mainScreen].frame
                                              styleMask:NSWindowStyleMaskBorderless
                                                backing:NSBackingStoreBuffered
                                                  defer:NO];
            win.level = NSMainMenuWindowLevel + 1;
        } else {
            win = [[NSWindow alloc]
                initWithContentRect:NSMakeRect(100, 100, w, h)
                          styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskResizable
                            backing:NSBackingStoreBuffered
                              defer:NO];
        }
        win.title = @"metal-present";
        win.collectionBehavior = NSWindowCollectionBehaviorFullScreenPrimary;
        id<MTLDevice> dev = MTLCreateSystemDefaultDevice();
        CAMetalLayer *layer = [CAMetalLayer layer];
        layer.device = dev;
        layer.pixelFormat = MTLPixelFormatBGRA8Unorm;
        layer.framebufferOnly = YES;
        layer.opaque = YES;
        layer.displaySyncEnabled = vsync != 0;
        layer.maximumDrawableCount = drawables;
        NSView *view = win.contentView;
        view.wantsLayer = YES;
        view.layer = layer;
        [win makeKeyAndOrderFront:nil];
        [NSApp activate];
        // 等它成为前台应用（最多 10 秒）：macOS 14 起后台启动的程序不一定能抢到焦点，结果里会注明 active。
        for (int i = 0; i < 100 && !NSApp.isActive; i++) pump(0.1);
        if (fullscreen == 1) {
            [win toggleFullScreen:nil];
            pump(2.0);
        } else {
            pump(0.5);
        }
        Tick *tick = [Tick new];
        if (link_fps > 0) {
            CADisplayLink *link = [view displayLinkWithTarget:tick selector:@selector(tick:)];
            link.preferredFrameRateRange = CAFrameRateRangeMake(link_fps, link_fps, link_fps);
            [link addToRunLoop:[NSRunLoop mainRunLoop] forMode:NSRunLoopCommonModes];
            pump(0.3);
        }
        CGFloat scale = win.backingScaleFactor;
        NSSize sz = view.bounds.size;
        layer.contentsScale = scale;
        layer.drawableSize = CGSizeMake(sz.width * scale, sz.height * scale);
        printf("window on %s, drawable %.0fx%.0f, vsync=%d drawables=%d fullscreen=%d link=%.0f active=%d key=%d\n",
               win.screen.localizedName.UTF8String, layer.drawableSize.width, layer.drawableSize.height, vsync,
               drawables, fullscreen, link_fps, NSApp.isActive, win.isKeyWindow);

        id<MTLCommandQueue> q = [dev newCommandQueue];
        long frames = 0;
        double waited = 0, start = 0, warm_end = now_s() + 1.0;
        for (;;) {
            @autoreleasepool {
                NSEvent *ev;
                while ((ev = [NSApp nextEventMatchingMask:NSEventMaskAny untilDate:nil inMode:NSDefaultRunLoopMode
                                                  dequeue:YES]))
                    [NSApp sendEvent:ev];
                double t0 = now_s();
                id<CAMetalDrawable> d = [layer nextDrawable];
                double t1 = now_s();
                if (!d) continue;
                MTLRenderPassDescriptor *rp = [MTLRenderPassDescriptor renderPassDescriptor];
                rp.colorAttachments[0].texture = d.texture;
                rp.colorAttachments[0].loadAction = MTLLoadActionClear;
                rp.colorAttachments[0].storeAction = MTLStoreActionStore;
                double c = (frames % 120) / 120.0;
                rp.colorAttachments[0].clearColor = MTLClearColorMake(c, 0.3, 1.0 - c, 1);
                id<MTLCommandBuffer> cmd = [q commandBuffer];
                [[cmd renderCommandEncoderWithDescriptor:rp] endEncoding];
                [cmd presentDrawable:d];
                [cmd commit];
                if (start == 0) {
                    if (t1 >= warm_end) start = t1;
                    continue;
                }
                frames++;
                waited += t1 - t0;
                if (t1 - start >= seconds) break;
            }
        }
        double total = now_s() - start;
        printf("frames=%ld seconds=%.2f fps=%.1f wait_next_drawable=%.0f%% active_at_end=%d\n", frames, total,
               frames / total, 100 * waited / total, NSApp.isActive);
        fflush(stdout);
        if (fullscreen == 1) {
            [win toggleFullScreen:nil];
            pump(1.5);
        }
    }
    return 0;
}
