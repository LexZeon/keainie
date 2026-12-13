// macOS 的输入法什么时候来问「光标在哪」，位置变了以后候选窗口跟不跟着挪（MIT，Keainie，B95）。
//
// 原生小程序，不经过 Wine，但照 Wine 的 Mac 驱动（cocoa_window.m 的 macdrv_ime_process_key）那样用：自己造按键事件，直接交给
// 自己窗口的输入法上下文。所以不往系统里发按键，不要「辅助功能」权限，也不会把字打进别的程序。
//
// 用法：ime-position [输入法编号，默认系统自带的简体拼音]
// 要用 open 启动才能到前台（build.sh 会包成 .app）。屏幕上有要密码的系统窗口时它到不了前台，什么都不测。
// 会到前台约 20 秒，临时切换输入法，结束时都换回去。最近 30 秒有人动过键盘鼠标就不运行。
// 每种情况打两样：macOS 每次来问时正按到第几个键、答的是哪里；候选窗口最后在哪（屏幕坐标，点，左上角为原点）。不截屏。
#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#include <stdio.h>

static const NSRect AT_CORNER = {{0, 0}, {1, 1}}, HERE = {{600, 400}, {2, 20}}, THERE = {{900, 600}, {2, 20}};
static int key; // 正按到第几个键

// 左上角为原点的坐标换成 Cocoa 的（左下角为原点）
static NSRect flipped(NSRect r)
{
    r.origin.y = NSMaxY(NSScreen.screens[0].frame) - NSMaxY(r);
    return r;
}

@interface Client : NSView <NSTextInputClient>
@property NSRect at;
@property BOOL tells; // 像 Wine 那样，每次组字内容变了就说一声「位置可能变了」
@property NSMutableString *marked, *asked;
@end

@implementation Client
- (BOOL)acceptsFirstResponder { return YES; }
- (void)insertText:(id)string replacementRange:(NSRange)range { (void)string; (void)range; [self.marked setString:@""]; }
- (void)doCommandBySelector:(SEL)selector { (void)selector; }
- (void)setMarkedText:(id)string selectedRange:(NSRange)selected replacementRange:(NSRange)range
{
    (void)selected; (void)range;
    [self.marked setString:[string isKindOfClass:NSAttributedString.class] ? [string string] : string];
    if (self.tells) [self.inputContext invalidateCharacterCoordinates];
}
- (void)unmarkText { [self.marked setString:@""]; }
- (NSRange)selectedRange { return NSMakeRange(self.marked.length, 0); }
- (NSRange)markedRange { return self.marked.length ? NSMakeRange(0, self.marked.length) : NSMakeRange(NSNotFound, 0); }
- (BOOL)hasMarkedText { return self.marked.length > 0; }
- (NSAttributedString *)attributedSubstringForProposedRange:(NSRange)range actualRange:(NSRangePointer)actual
{
    range = NSIntersectionRange(range, NSMakeRange(0, self.marked.length));
    if (!range.length) return nil;
    if (actual) *actual = range;
    return [[NSAttributedString alloc] initWithString:[self.marked substringWithRange:range]];
}
- (NSArray *)validAttributesForMarkedText { return @[]; }
- (NSUInteger)characterIndexForPoint:(NSPoint)point { (void)point; return NSNotFound; }
- (NSRect)firstRectForCharacterRange:(NSRange)range actualRange:(NSRangePointer)actual
{
    if (actual) *actual = NSIntersectionRange(range, NSMakeRange(0, self.marked.length));
    [self.asked appendFormat:@" %d:%.0f,%.0f", key, self.at.origin.x, self.at.origin.y];
    return flipped(self.at);
}
@end

static void pause_ms(int ms)
{
    NSDate *end = [NSDate dateWithTimeIntervalSinceNow:ms / 1000.0];
    while (end.timeIntervalSinceNow > 0) {
        NSEvent *e = [NSApp nextEventMatchingMask:NSEventMaskAny untilDate:end inMode:NSDefaultRunLoopMode dequeue:YES];
        if (e && e.type != NSEventTypeKeyDown && e.type != NSEventTypeKeyUp) [NSApp sendEvent:e];
    }
}

static NSArray *on_screen(void)
{
    return CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly, kCGNullWindowID));
}

// 比程序刚开始时多出来的浮动窗口。候选窗口是同一个窗口反复用的，上一种情况收起来以后可能还在屏幕上，
// 所以只在打第一个字以前记一次，每种情况开始前、结束时各看一次
static NSSet *initial;
static NSString *candidates(NSSet *before)
{
    NSMutableString *all = [NSMutableString string];
    for (NSDictionary *w in on_screen()) {
        CGRect r;
        if ([before containsObject:w[(id)kCGWindowNumber]] || [w[(id)kCGWindowLayer] intValue] <= 0) continue;
        CGRectMakeWithDictionaryRepresentation((CFDictionaryRef)w[(id)kCGWindowBounds], &r);
        [all appendFormat:@" %.0f,%.0f(%.0fx%.0f)", r.origin.x, r.origin.y, r.size.width, r.size.height];
    }
    return all.length ? all : @" 没有";
}

static void press(Client *view, int code)
{
    CGEventRef c = CGEventCreateKeyboardEvent(NULL, (CGKeyCode)code, true);
    CGEventSetFlags(c, 0);
    NSEvent *e = [NSEvent eventWithCGEvent:c];
    CFRelease(c);
    key++;
    [view.inputContext handleEvent:e];
    pause_ms(80);
}

static void nihao(Client *view, int from, int to)
{
    static const int codes[] = {45, 34, 4, 0, 31}; // n i h a o
    for (int i = from; i < to; i++) press(view, codes[i]);
}

static double idle_seconds(void)
{
    return CGEventSourceSecondsSinceLastEventType(kCGEventSourceStateHIDSystemState, kCGAnyInputEventType);
}

static void try_it(Client *view, const char *what, void (^type)(void))
{
    static BOOL stopped;
    if (stopped || (stopped = idle_seconds() < 5)) { printf("stop: 有人回来用电脑了，跳过：%s\n", what); return; }
    NSString *already = candidates(initial);
    key = 0;
    [view.asked setString:@""];
    type();
    pause_ms(600);
    printf("%s\n  来问位置（第几个键:答的位置）：%s\n  候选窗口：%s（开始前：%s）\n", what, view.asked.UTF8String,
           candidates(initial).UTF8String, already.UTF8String + 1);
    [view.inputContext discardMarkedText];
    [view.marked setString:@""];
    pause_ms(600);
}

int main(int argc, char **argv)
{
    @autoreleasepool {
        setvbuf(stdout, NULL, _IOLBF, 0);
        NSString *wanted = argc > 1 ? @(argv[1]) : @"com.apple.inputmethod.SCIM.ITABC";
        if (idle_seconds() < 30) { printf("stop: %.0f 秒前还有人在用电脑\n", idle_seconds()); return 3; }
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
        NSRunningApplication *front = NSWorkspace.sharedWorkspace.frontmostApplication;
        TISInputSourceRef old = TISCopyCurrentKeyboardInputSource();

        NSWindow *window = [[NSWindow alloc] initWithContentRect:flipped(NSMakeRect(500, 300, 500, 400))
            styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
        window.releasedWhenClosed = NO;
        window.title = @"Keainie 输入法位置测试（马上自己关）";
        Client *view = [[Client alloc] initWithFrame:NSMakeRect(0, 0, 500, 400)];
        view.marked = [NSMutableString string];
        view.asked = [NSMutableString string];
        window.contentView = view;
        [window makeFirstResponder:view];
        [window makeKeyAndOrderFront:nil];
        [NSApp finishLaunching];
        [NSApp activateIgnoringOtherApps:YES];
        pause_ms(800);
        [view.inputContext activate];
        view.inputContext.selectedKeyboardInputSource = wanted;
        pause_ms(800);
        printf("前台 %d，键盘焦点 %d，输入法 %s，别的程序开了安全输入 %d\n", NSApp.active, window.keyWindow,
               view.inputContext.selectedKeyboardInputSource.UTF8String ?: "?", IsSecureEventInputEnabled());

        if (NSApp.active && window.keyWindow) {
            __weak Client *v = view;
            NSMutableSet *windows = [NSMutableSet set];
            for (NSDictionary *w in on_screen()) [windows addObject:w[(id)kCGWindowNumber]];
            initial = windows;
            try_it(view, "1 一开始就答对", ^{ v.at = HERE; nihao(v, 0, 5); });
            view.tells = YES;
            try_it(view, "2 一开始答左上角，第一个键以后改对，每次组字都说一声（现在的 Wine）", ^{
                v.at = AT_CORNER;
                nihao(v, 0, 1);
                v.at = HERE;
                nihao(v, 1, 5);
            });
            view.tells = NO;
            try_it(view, "3 同 2，但从不说", ^{
                v.at = AT_CORNER;
                nihao(v, 0, 1);
                v.at = HERE;
                nihao(v, 1, 5);
            });
            try_it(view, "4 同 2，改对的那一刻说一声", ^{
                v.at = AT_CORNER;
                nihao(v, 0, 1);
                v.at = HERE;
                [v.inputContext invalidateCharacterCoordinates];
                nihao(v, 1, 5);
            });
            try_it(view, "5 打完才改，改了说一声，不再按键", ^{
                v.at = AT_CORNER;
                nihao(v, 0, 5);
                v.at = HERE;
                [v.inputContext invalidateCharacterCoordinates];
            });
            try_it(view, "6 打到一半从一处搬到另一处，搬的时候说一声（窗口移动）", ^{
                v.at = HERE;
                nihao(v, 0, 3);
                v.at = THERE;
                [v.inputContext invalidateCharacterCoordinates];
                nihao(v, 3, 5);
            });
            try_it(view, "7 高和宽都是 1（程序只给一个点）", ^{ v.at = NSMakeRect(600, 400, 1, 1); nihao(v, 0, 5); });
        }
        TISSelectInputSource(old);
        CFRelease(old);
        [window close];
        [front activateWithOptions:0];
        pause_ms(200);
    }
    return 0;
}
