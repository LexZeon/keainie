// SPDX-License-Identifier: MIT
// 替手：从系统入口（CGEventPost）按键、点鼠标，给系统交给谁就是谁（tools/milestones/two-fronts.py 用）。
//   hand front                      现在最前面的是哪个进程
//   hand trusted                    有没有发事件要的「辅助功能」权限（只看，不问）
//   hand key <进程,进程> <键码…>    按几下；最前面的不是这几个进程就停，免得打进别人的程序
//   hand click <进程> title|client  点这个进程的窗口的标题栏、中间；那一点上最上面的不是它就停
//   hand cursor                     光标在哪（完了好放回去）；hand warp x y 放回去
#import <AppKit/AppKit.h>
#include <stdio.h>
static pid_t front(void) { return NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier; }
static void sleep_ms(int ms) { usleep(ms * 1000); }
static void mouse(CGEventType type, CGPoint at)
{
    CGEventRef e = CGEventCreateMouseEvent(NULL, type, at, kCGMouseButtonLeft);
    if (type != kCGEventMouseMoved) CGEventSetIntegerValueField(e, kCGMouseEventClickState, 1);
    CGEventPost(kCGHIDEventTap, e); CFRelease(e); sleep_ms(40);
}
// 这一点在哪块屏上去掉程序坞和菜单栏以后剩下的地方里（CoreGraphics 的坐标从主屏左上角往下数，AppKit 的从左下角往上数）
static BOOL usable(CGPoint at) {
    CGFloat top = NSMaxY(NSScreen.screens.firstObject.frame);
    for (NSScreen *screen in NSScreen.screens) if (NSPointInRect(NSMakePoint(at.x, top - at.y), screen.visibleFrame)) return YES;
    return NO;
}

int main(int argc, char **argv)
{
    @autoreleasepool {
        if (argc < 2) return 1;
        NSString *what = @(argv[1]);
        if ([what isEqual:@"front"]) { printf("%d\n", front()); return 0; }
        if ([what isEqual:@"trusted"]) { printf("%d\n", AXIsProcessTrusted()); return 0; }
        if ([what isEqual:@"cursor"]) { CGEventRef e = CGEventCreate(NULL); CGPoint p = CGEventGetLocation(e); CFRelease(e); printf("%g %g\n", p.x, p.y); return 0; }
        if ([what isEqual:@"warp"] && argc > 3) { CGWarpMouseCursorPosition(CGPointMake(atof(argv[2]), atof(argv[3]))); return 0; }
        if ([what isEqual:@"key"] && argc > 3) {
            NSArray *ours = [@(argv[2]) componentsSeparatedByString:@","];
            for (int i = 3; i < argc; i++) {
                if (![ours containsObject:[NSString stringWithFormat:@"%d", front()]]) { printf("stop: 最前面的是 %d\n", front()); return 3; }
                for (int down = 1; down >= 0; down--) {
                    CGEventRef e = CGEventCreateKeyboardEvent(NULL, (CGKeyCode)atoi(argv[i]), down);
                    CGEventSetFlags(e, 0); CGEventPost(kCGHIDEventTap, e); CFRelease(e); sleep_ms(20);
                }
            }
            return 0;
        }
        if ([what isEqual:@"click"] && argc > 3) {
            pid_t pid = atoi(argv[2]); BOOL title = !strcmp(argv[3], "title");
            NSArray *all = CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID));
            CGPoint at = { 0, 0 }; BOOL found = NO;
            for (NSDictionary *w in all) if ([w[(id)kCGWindowOwnerPID] intValue] == pid && ![w[(id)kCGWindowLayer] intValue]) {
                CGRect r; CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)w[(id)kCGWindowBounds], &r);
                at = CGPointMake(CGRectGetMidX(r), title ? r.origin.y + 10 : CGRectGetMidY(r) + 40); found = YES; break;
            }
            if (!found) { printf("stop: 没有它的窗口\n"); return 4; }
            for (NSDictionary *w in all) { // 从最上面的往下，头一个盖着这一点的要是它（菜单栏、程序坞这些高层的不算普通窗口，也要不挡着）
                CGRect r; CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)w[(id)kCGWindowBounds], &r);
                if (!CGRectContainsPoint(r, at) || [w[(id)kCGWindowAlpha] doubleValue] == 0) continue;
                // 程序坞在哪块屏上，就在那块屏上铺着一层看不见的、和屏一样大的窗口，点得穿；露出来的那一条由下面的 usable 挡着
                if ([w[(id)kCGWindowLayer] intValue] == CGWindowLevelForKey(kCGDockWindowLevelKey) && usable(at)) continue;
                if ([w[(id)kCGWindowOwnerPID] intValue] != pid) { printf("stop: 那一点上是 %s\n", [w[(id)kCGWindowOwnerName] UTF8String]); return 5; }
                break;
            }
            mouse(kCGEventMouseMoved, at); mouse(kCGEventLeftMouseDown, at); mouse(kCGEventLeftMouseUp, at);
            printf("%g %g\n", at.x, at.y); return 0;
        }
    }
    return 1;
}
