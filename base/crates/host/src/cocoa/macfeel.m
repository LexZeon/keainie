// SPDX-License-Identifier: LGPL-2.1-or-later
// Apple「Supporting Dark Mode in Your Interface」「NSAppearance.bestMatchFromAppearances:」
// 「Key-Value Observing Programming Guide」「NSWorkspace.openURL:」。只在主线程用。
#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#import <dlfcn.h>

#define K(name) ((Class)objc_getClass(#name))
static NSString *str(const char *s) { return [K(NSString) stringWithUTF8String:s]; }
static bool dark(NSApplication *app) {
    NSString *__unsafe_unretained *light = (NSString *__unsafe_unretained *)dlsym(RTLD_DEFAULT,"NSAppearanceNameAqua");
    NSString *__unsafe_unretained *night = (NSString *__unsafe_unretained *)dlsym(RTLD_DEFAULT,"NSAppearanceNameDarkAqua");
    if (!light || !night) return false;
    NSArray *choices = [K(NSArray) arrayWithObjects:*light,*night,nil];
    return [[app.effectiveAppearance bestMatchFromAppearancesWithNames:choices] isEqualToString:*night];
}
typedef void (*Tell)(bool);
@interface KeainieAppearance : NSObject
@property(nonatomic) Tell tell;
@end
@implementation KeainieAppearance
- (void)observeValueForKeyPath:(NSString *)path ofObject:(id)app change:(NSDictionary *)change context:(void *)context {
    self.tell(dark(app));
}
@end

bool keainie_watch_appearance(Tell tell) {
    static KeainieAppearance *observer;
    NSApplication *app = [K(NSApplication) sharedApplication];
    observer = [KeainieAppearance new];
    observer.tell = tell;
    [app addObserver:observer forKeyPath:str("effectiveAppearance") options:0 context:NULL];
    return dark(app);
}

// Apple「NSWindow」「NSAppearanceCustomization」：给窗口自己的 appearance，标题栏跟着变；nil 是跟着 App。
void keainie_window_dark(NSWindow *window, int how) {
    void *name = how < 0 ? NULL : dlsym(RTLD_DEFAULT,how ? "NSAppearanceNameDarkAqua" : "NSAppearanceNameAqua");
    window.appearance = name ? [K(NSAppearance) appearanceNamed:*(NSString *__unsafe_unretained *)name] : nil;
}

bool keainie_open_link(NSString *text) {
    NSURL *url = [K(NSURL) URLWithString:text];
    NSString *scheme = url.scheme.lowercaseString;
    if ((![scheme isEqualToString:str("http")] && ![scheme isEqualToString:str("https")]) ||
        !url.host.length || url.user || url.password) return false;
    return [[K(NSWorkspace) sharedWorkspace] openURL:url];
}

// Apple NSWorkspace 的 notificationCenter 和 willSleep、didWake、screensDidWake。
// 只有屏幕也醒来或有输入才当用户回来，后台维护唤醒只发自动恢复。
void keainie_sleep(void (*tell)(unsigned)) {
    static bool installed;
    if (installed) return;
    installed = true;
    NSNotificationCenter *center = [K(NSWorkspace) sharedWorkspace].notificationCenter;
    const char *names[] = {"NSWorkspaceWillSleepNotification","NSWorkspaceDidWakeNotification",
                           "NSWorkspaceScreensDidWakeNotification"};
    for (unsigned i = 0; i < 3; ++i) {
        NSString *__unsafe_unretained *name = (NSString *__unsafe_unretained *)dlsym(RTLD_DEFAULT,names[i]);
        if (name) [center addObserverForName:*name object:nil queue:[K(NSOperationQueue) mainQueue]
                usingBlock:^(NSNotification *note){tell(i);}];
    }
    // Apple NSDate 的 NSSystemClockDidChangeNotification 走默认中心，不走工作区。
    NSString *__unsafe_unretained *clock = (NSString *__unsafe_unretained *)dlsym(RTLD_DEFAULT,"NSSystemClockDidChangeNotification");
    if (clock) [[K(NSNotificationCenter) defaultCenter] addObserverForName:*clock object:nil
            queue:[K(NSOperationQueue) mainQueue] usingBlock:^(NSNotification *note){tell(3);}];
}

// Apple「NSScreen.visibleFrame」：除掉菜单栏和程序坞的那一块；「NSDeviceDescriptionKey」的 NSScreenNumber 是显示器编号。
// 交回去每块屏左、上、右、下各被占了多少点。
unsigned keainie_edges(unsigned *ids, double (*sides)[4], unsigned most) {
    unsigned count = 0;
    for (NSScreen *screen in [K(NSScreen) screens]) {
        if (count == most) break;
        NSRect whole = screen.frame, free = screen.visibleFrame;
        ids[count] = [[screen.deviceDescription objectForKey:str("NSScreenNumber")] unsignedIntValue];
        sides[count][0] = NSMinX(free) - NSMinX(whole);
        sides[count][1] = NSMaxY(whole) - NSMaxY(free);
        sides[count][2] = NSMaxX(whole) - NSMaxX(free);
        sides[count][3] = NSMinY(free) - NSMinY(whole);
        ++count;
    }
    return count;
}

// Apple NSWindow.didMoveNotification、didResizeNotification、contentRect(forFrameRect:) 和
// NSApplication.didChangeScreenParametersNotification。只往输入线程送，不在通知里摆窗。
void keainie_displays(void (*tell)(void *,double,double,double,double)) {
    static bool installed;
    if (installed) return;
    installed = true;
    NSNotificationCenter *center = [K(NSNotificationCenter) defaultCenter];
    const char *names[] = {"NSApplicationDidChangeScreenParametersNotification","NSWindowDidMoveNotification",
                           "NSWindowDidResizeNotification"};
    for (unsigned i = 0; i < 3; ++i) {
        NSString *__unsafe_unretained *name = (NSString *__unsafe_unretained *)dlsym(RTLD_DEFAULT,names[i]);
        if (!name) continue;
        [center addObserverForName:*name object:nil queue:[K(NSOperationQueue) mainQueue]
                       usingBlock:^(NSNotification *note) {
            if (!i) { tell(NULL,0,0,0,0); return; }
            NSWindow *window = note.object;
            NSRect r = [window contentRectForFrameRect:window.frame];
            tell((__bridge void *)window,NSMinX(r),NSMaxY(r),NSWidth(r),NSHeight(r));
        }];
    }
}

// Apple NSAlert.beginSheetModalForWindow:completionHandler:。不跑应用级模态循环，
// 同一个窗口只开一次。等待是默认选择，关闭表单和取消都不结束进程。
static char hung_key;
void keainie_ask_hung(NSWindow *window, unsigned hwnd, uint64_t since, NSString *title,
                      NSString *detail, NSString *wait, NSString *end, bool rtl,
                      void (*finish)(void *,unsigned,uint64_t)) {
    if (!window.visible || window.attachedSheet) return;
    NSAlert *alert = [K(NSAlert) new];
    alert.messageText = title;
    alert.informativeText = detail;
    [alert addButtonWithTitle:wait];
    [alert addButtonWithTitle:end].hasDestructiveAction = YES;
    // Apple NSView.userInterfaceLayoutDirection。保持按钮编号与默认操作不变。
    alert.window.contentView.userInterfaceLayoutDirection = rtl ? NSUserInterfaceLayoutDirectionRightToLeft : NSUserInterfaceLayoutDirectionLeftToRight;
    objc_setAssociatedObject(alert.window, &hung_key, title, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    [alert beginSheetModalForWindow:window completionHandler:^(NSModalResponse answer) {
        if (answer == NSAlertSecondButtonReturn) finish((__bridge void *)window,hwnd,since);
    }];
}

bool keainie_hung_event(NSEvent *event) {
    NSWindow *window = event.window;
    if (!window) return false;
    NSWindow *sheet = window.attachedSheet;
    return objc_getAssociatedObject(window, &hung_key) ||
           (sheet && objc_getAssociatedObject(sheet, &hung_key));
}
