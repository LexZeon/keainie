// SPDX-License-Identifier: LGPL-2.1-or-later
// Apple NSSystemClockDidChangeNotification、IOPSNotificationCreateRunLoopSource。
// 在主线程订一次，通知只排队。和其他 Cocoa 接口一样，命令行启动时不装框架。
#import <Foundation/Foundation.h>
#import <IOKit/ps/IOPowerSources.h>
#import <objc/runtime.h>
#import <dlfcn.h>

typedef void (*Notify)(void);
static dispatch_queue_t changes;
static Notify sample;

static void changed(void *unused) {
    dispatch_async(changes, ^{ sample(); });
}

// Apple CFRunLoopAddSource：给主循环的公共模式装上通知源。系统保留它，自己的一份随即放掉。
static void observe_power(void) {
    void *kit = dlopen("/System/Library/Frameworks/IOKit.framework/IOKit", RTLD_NOW);
    if (!kit) return;
    typeof(&IOPSNotificationCreateRunLoopSource) make = dlsym(kit, "IOPSNotificationCreateRunLoopSource");
    typeof(&CFRunLoopGetMain) main_loop = dlsym(RTLD_DEFAULT, "CFRunLoopGetMain");
    typeof(&CFRunLoopAddSource) add = dlsym(RTLD_DEFAULT, "CFRunLoopAddSource");
    typeof(&CFRelease) release = dlsym(RTLD_DEFAULT, "CFRelease");
    const CFStringRef *modes = dlsym(RTLD_DEFAULT, "kCFRunLoopCommonModes");
    if (!make || !main_loop || !add || !release || !modes) return;
    CFRunLoopSourceRef source = make(changed, NULL);
    if (!source) return;
    add(main_loop(), source, *modes);
    release(source);
    sample();
}

void keainie_watch_changes(Notify clock, Notify power) {
    if (changes) return;
    changes = dispatch_queue_create("keainie.changes", DISPATCH_QUEUE_SERIAL);
    sample = power;
    NSString *__unsafe_unretained *name = (NSString *__unsafe_unretained *)dlsym(RTLD_DEFAULT, "NSSystemClockDidChangeNotification");
    if (name) {
        NSNotificationCenter *center = [(Class)objc_getClass("NSNotificationCenter") defaultCenter];
        [center addObserverForName:*name object:nil queue:nil usingBlock:^(NSNotification *note) {
            dispatch_async(changes, ^{ clock(); });
        }];
    }
    dispatch_async(changes, ^{ observe_power(); });
}
