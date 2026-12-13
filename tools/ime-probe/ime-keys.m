// 给输入法探针送按键，并报告候选窗口在哪（MIT，Keainie，B95）。
//
// 用法：ime-keys <进程号> <步骤…>
//   字母串（如 nihao）    逐个按键
//   :space :return :esc :back :1 :shift    单个特殊键
//   :wait                 等 0.5 秒
//   :show                 列出开始以后多出来的浮动窗口，也就是候选窗口（屏幕坐标，点，左上角为原点）
//   :idle                 30 秒内有人动过电脑就不发（没人看着、自动跑的时候放在最前面）
//   :pinyin               切到系统自带的简体拼音，退出时切回原来的输入法
// 按键用 CGEventPostToPid 只发给这一个进程。两道限制，免得把字打进用户别的程序：
// 进程的命令行里没有 ime-probe 就拒绝（传错进程号时拦住，2026-12-12 出过一次）；它不在前台也立刻停下。
// 要「辅助功能」权限（由运行它的终端程序提供）。只读窗口的位置和大小，不截屏。
#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#include <stdio.h>
#include <string.h>

static const char letters[] = "asdfhgzxcv\0bqweryt"; // 下标就是美式键盘的键码 0～17

static int keycode(char c)
{
    switch (c) { // 18 以后不连续，单独列
    case 'o': return 31; case 'u': return 32; case 'i': return 34; case 'p': return 35; case 'l': return 37;
    case 'j': return 38; case 'k': return 40; case 'n': return 45; case 'm': return 46;
    }
    for (int i = 0; i < (int)sizeof(letters) - 1; i++)
        if (letters[i] == c) return i;
    return -1;
}

// 目标是不是输入法探针：看命令行第一段（程序名），不看参数
static BOOL is_probe(pid_t pid)
{
    char cmd[64], line[4096] = "";
    snprintf(cmd, sizeof(cmd), "/bin/ps -o command= -p %d", pid);
    FILE *f = popen(cmd, "r");
    if (!f) return NO;
    if (!fgets(line, sizeof(line), f)) line[0] = 0;
    pclose(f);
    char *exe = strstr(line, ".exe");
    if (!exe) return NO;
    *exe = 0;
    return strstr(line, "ime-probe-") != NULL && !strchr(line, ' ');
}

static double idle_seconds(void)
{
    return CGEventSourceSecondsSinceLastEventType(kCGEventSourceStateHIDSystemState, kCGAnyInputEventType);
}

// 切输入法是整台机器的，退出时（包括中途停下）切回去
static TISInputSourceRef previous;
static void restore_input(void)
{
    if (!previous) return;
    TISSelectInputSource(previous);
    CFRelease(previous);
    previous = NULL;
}
static BOOL select_input(NSString *wanted)
{
    NSDictionary *filter = @{(__bridge NSString *)kTISPropertyInputSourceID : wanted};
    NSArray *list = CFBridgingRelease(TISCreateInputSourceList((__bridge CFDictionaryRef)filter, false));
    if (!list.count) return NO;
    if (!previous) {
        previous = TISCopyCurrentKeyboardInputSource();
        atexit(restore_input);
    }
    return TISSelectInputSource((__bridge TISInputSourceRef)list[0]) == noErr;
}

static BOOL in_front(pid_t pid) { return NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier == pid; }

static void pause_ms(int ms) { [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:ms / 1000.0]]; }

static void press(pid_t pid, int code)
{
    if (!in_front(pid)) { printf("stop: 测试窗口不在前台\n"); exit(3); }
    for (int down = 1; down >= 0; down--) {
        CGEventRef e = CGEventCreateKeyboardEvent(NULL, (CGKeyCode)code, down);
        CGEventSetFlags(e, 0);
        CGEventPostToPid(pid, e);
        CFRelease(e);
        pause_ms(60);
    }
}

static NSArray *on_screen(void)
{
    return CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly, kCGNullWindowID));
}

// 候选窗口属于哪个进程随系统版本变，所以不按名字认：开始时没有、现在多出来的浮动窗口（层级大于 0）就是
static void show(NSSet *before)
{
    int n = 0;
    for (NSDictionary *w in on_screen()) {
        CGRect r;
        if ([before containsObject:w[(id)kCGWindowNumber]] || [w[(id)kCGWindowLayer] intValue] <= 0) continue;
        CGRectMakeWithDictionaryRepresentation((CFDictionaryRef)w[(id)kCGWindowBounds], &r);
        printf("candidate %s id=%d layer=%d %.0f,%.0f %.0fx%.0f alpha=%.1f\n", [w[(id)kCGWindowOwnerName] UTF8String] ?: "?",
               [w[(id)kCGWindowNumber] intValue], [w[(id)kCGWindowLayer] intValue], r.origin.x, r.origin.y, r.size.width, r.size.height,
               [w[(id)kCGWindowAlpha] doubleValue]);
        n++;
    }
    if (!n) printf("candidate none\n");
}

int main(int argc, char **argv)
{
    @autoreleasepool {
        if (argc < 3) { fprintf(stderr, "ime-keys <pid> <step...>\n"); return 2; }
        pid_t pid = atoi(argv[1]);
        NSMutableSet *before = [NSMutableSet set];
        for (NSDictionary *w in on_screen()) [before addObject:w[(id)kCGWindowNumber]];
        if (pid <= 0 || !is_probe(pid)) { printf("stop: 进程 %d 不是输入法探针，不发按键\n", pid); return 5; }
        if (!CGPreflightPostEventAccess()) { printf("stop: 没有「辅助功能」权限\n"); return 4; }
        for (int i = 2; i < argc; i++) {
            const char *s = argv[i];
            if (!strcmp(s, ":wait")) pause_ms(500);
            else if (!strcmp(s, ":idle")) {
                if (idle_seconds() < 30) { printf("stop: %.0f 秒前还有人在用电脑\n", idle_seconds()); return 3; }
            } else if (!strcmp(s, ":pinyin")) {
                if (!select_input(@"com.apple.inputmethod.SCIM.ITABC")) { printf("stop: 切不到简体拼音\n"); return 6; }
                pause_ms(300);
            }
            else if (!strcmp(s, ":show")) show(before);
            else if (!strcmp(s, ":space")) press(pid, 49);
            else if (!strcmp(s, ":return")) press(pid, 36);
            else if (!strcmp(s, ":esc")) press(pid, 53);
            else if (!strcmp(s, ":back")) press(pid, 51);
            else if (!strcmp(s, ":1")) press(pid, 18);
            else if (!strcmp(s, ":shift")) press(pid, 56);
            else for (; *s; s++) {
                int code = keycode(*s);
                if (code < 0) { printf("stop: 不认识的键 %c\n", *s); return 2; }
                press(pid, code);
            }
        }
    }
    return 0;
}
