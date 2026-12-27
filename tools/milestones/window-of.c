// SPDX-License-Identifier: MIT
// 打出进程 <pid> 在屏幕上最大的那个窗口的窗口号、宽、高，多给一个参数 title 时再打标题（给 `screencapture -x -o -l <窗口号>` 截 Metal 画的画面用，
// 多给 all 时每个窗口打一行：窗口号、宽、高、左、上，从前往后；假输入的 shot 只读得到 GDI 那层）。没有录屏权限时打 noaccess：只用 CGPreflightScreenCaptureAccess 查，不问、不弹框。
// 编：clang -O2 -o window-of window-of.c -framework CoreGraphics -framework CoreFoundation
#include <CoreGraphics/CoreGraphics.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static long number_of(CFDictionaryRef w, CFStringRef key)
{
    long v = 0;
    CFNumberRef n = CFDictionaryGetValue(w, key);
    if (n) CFNumberGetValue(n, kCFNumberLongType, &v);
    return v;
}

int main(int argc, char **argv)
{
    if (argc < 2) {
        fprintf(stderr, "用法：window-of <pid> [title|all]\n");
        return 2;
    }
    if (!CGPreflightScreenCaptureAccess()) {
        printf("noaccess\n");
        return 3;
    }
    int every = argc > 2 && !strcmp(argv[2], "all");
    long pid = strtol(argv[1], NULL, 10), best = 0, best_w = 0, best_h = 0;
    char title[512] = "";
    CFArrayRef all = CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly, kCGNullWindowID);
    for (CFIndex i = 0; all && i < CFArrayGetCount(all); i++) {
        CFDictionaryRef w = CFArrayGetValueAtIndex(all, i);
        CGRect r;
        CFDictionaryRef bounds = CFDictionaryGetValue(w, kCGWindowBounds);
        if (number_of(w, kCGWindowOwnerPID) != pid || !bounds || !CGRectMakeWithDictionaryRepresentation(bounds, &r)) continue;
        if (every)
            printf("%ld %.0f %.0f %.0f %.0f\n", number_of(w, kCGWindowNumber), r.size.width, r.size.height, r.origin.x,
                   r.origin.y);
        if (r.size.width * r.size.height > (double)best_w * best_h) {
            best = number_of(w, kCGWindowNumber);
            best_w = (long)r.size.width;
            best_h = (long)r.size.height;
            CFStringRef name = CFDictionaryGetValue(w, kCGWindowName);
            if (!name || !CFStringGetCString(name, title, sizeof(title), kCFStringEncodingUTF8)) title[0] = 0;
        }
    }
    if (all) CFRelease(all);
    if (!best) {
        printf("none\n");
        return 1;
    }
    if (every) return 0;
    if (argc > 2) printf("%ld %ld %ld %s\n", best, best_w, best_h, title);
    else printf("%ld %ld %ld\n", best, best_w, best_h);
    return 0;
}
