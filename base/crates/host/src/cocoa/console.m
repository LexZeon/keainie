// SPDX-License-Identifier: LGPL-2.1-or-later
// AppKit「NSTextInputContext」「NSTextView」「NSView.drawRect:」「High Resolution Guidelines」。
// 输入法的标记文字由系统编辑，确认才交给 Windows。高分屏按点摆格子，由 AppKit 按实际像素画。
// 和 notifications.m 一样，只有已经开了窗口才找 AppKit 的类和常量。
#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#import <dlfcn.h>

#define K(name) ((Class)objc_getClass(#name))
static __weak NSView *canvas;
static __weak NSTextView *editor;
static NSData *picture;
static NSString *fontKey, *inkKey;
static NSFont *font;
static void (*commit)(uint16_t);
static void (*resizeView)(uint16_t, uint16_t);
static int first = -1, last = -1;
static BOOL interpreted;
static uint64_t swallowed[2];

typedef struct {
    uint32_t cols, rows, left, top, x, y, cursor, mode, title;
    uint16_t active, height;
    struct { uint32_t glyph, fg, bg; } cells[];
} Frame;

static NSColor *color(uint32_t value) {
    return [K(NSColor) colorWithSRGBRed:(value & 255)/255.0 green:((value>>8)&255)/255.0
                                  blue:((value>>16)&255)/255.0 alpha:1];
}
static void draw(NSView *v, SEL cmd, NSRect dirty) {
    const Frame *f = picture.bytes;
    if (!f || v.window.backingScaleFactor <= 1) return;
    // conwin/windows-2025 的底色。整幅先铺一次，避免每个空格都另建颜色。
    [color(0x0c0c0c) setFill];
    [K(NSBezierPath) fillRect:dirty];
    NSMutableDictionary *attrs = [K(NSMutableDictionary) dictionary];
    attrs[fontKey] = font;
    for (int y = 0; y < f->rows; ++y) {
        CGFloat bottom = v.bounds.size.height - (y+1)*16;
        if (bottom >= dirty.origin.y + dirty.size.height || bottom+16 <= dirty.origin.y) continue;
        for (int x = 0; x < f->cols; ++x) {
            int i = y*f->cols + x;
            uint32_t glyph = f->cells[i].glyph, c = glyph & 0x1fffff;
            if (glyph & (1<<25)) continue;
            BOOL reverse = first <= i && i <= last;
            uint32_t fg = reverse ? f->cells[i].bg : f->cells[i].fg;
            uint32_t bg = reverse ? f->cells[i].fg : f->cells[i].bg;
            NSRect cell = NSMakeRect(x*8, bottom, glyph & (1<<24) ? 16 : 8, 16);
            if (bg != 0x0c0c0c) {
                [color(bg) setFill];
                [K(NSBezierPath) fillRect:cell];
            }
            if (c > 32 && c <= 0x10ffff) {
                unichar words[2] = {(unichar)c, 0};
                if (c > 65535) {
                    words[0] = 0xd800 + ((c-65536)>>10);
                    words[1] = 0xdc00 + (c & 1023);
                }
                attrs[inkKey] = color(fg);
                NSString *s = [K(NSString) stringWithCharacters:words length:c > 65535 ? 2 : 1];
                [s drawInRect:cell withAttributes:attrs];
            }
            if (glyph & (1<<26)) {
                [color(fg) setFill];
                [K(NSBezierPath) fillRect:NSMakeRect(cell.origin.x,bottom,cell.size.width,1)];
            }
        }
    }
    if ((f->cursor>>16) && f->x>=f->left && f->y>=f->top && f->x-f->left<f->cols && f->y-f->top<f->rows) {
        [color(0xffffff) setFill];
        [K(NSBezierPath) fillRect:NSMakeRect((f->x-f->left)*8,v.bounds.size.height-(f->y-f->top+1)*16,
                                             8,MAX(1,16*(f->cursor&65535)/100))];
    }
}
static void resized(NSView *v, SEL cmd) {
    NSSize size = v.bounds.size;
    resizeView(MAX(1,MIN(size.width/8,32767)),MAX(1,MIN(size.height/16,32767)));
}
// 文档「NSTextInputClient.insertText:replacementRange:」。这里只存正在组的那一段。
static void inserted(NSTextView *view, SEL cmd, id text, NSRange range) {
    NSString *s = [text isKindOfClass:K(NSAttributedString)] ? [text string] : text;
    BOOL marked = view.hasMarkedText;
    [view unmarkText];
    [view setString:[K(NSString) string]];
    // 没有组字的普通美式键仍交原来的键盘路径，保留虚拟键、扫描码和修饰键。
    if (!marked && s.length == 1 && [s characterAtIndex:0] < 128) return;
    interpreted = YES;
    for (NSUInteger i = 0; i < s.length; ++i) commit([s characterAtIndex:i]);
}

static NSString *constant(const char *name) {
    NSString *__unsafe_unretained *p = (NSString *__unsafe_unretained *)dlsym(RTLD_DEFAULT, name);
    return p ? *p : nil;
}

void keainie_console_install(NSView *parent, void (*unit)(uint16_t), void (*size)(uint16_t,uint16_t)) {
    if (!parent || canvas) return;
    static Class backing, edit;
    if (!backing) {
        backing = objc_allocateClassPair(K(NSView), "KeainieConsoleSurface", 0);
        edit = objc_allocateClassPair(K(NSTextView), "KeainieConsoleInput", 0);
        if (!backing || !edit) return;
        class_addMethod(backing, @selector(drawRect:), (IMP)draw, "v@:{CGRect={CGPoint=dd}{CGSize=dd}}");
        class_addMethod(backing, @selector(viewDidEndLiveResize), (IMP)resized, "v@:");
        class_addMethod(edit, @selector(insertText:replacementRange:), (IMP)inserted, "v@:@{_NSRange=QQ}");
        objc_registerClassPair(backing);
        objc_registerClassPair(edit);
    }
    commit = unit;
    resizeView = size;
    fontKey = constant("NSFontAttributeName");
    inkKey = constant("NSForegroundColorAttributeName");
    font = [K(NSFont) monospacedSystemFontOfSize:13 weight:0];
    if (!fontKey || !inkKey || !font) return;
    NSView *v = [[backing alloc] initWithFrame:parent.bounds];
    v.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    [parent addSubview:v];
    canvas = v;
    NSTextView *t = [[edit alloc] initWithFrame:NSMakeRect(0,0,200,18)];
    t.drawsBackground = NO;
    t.richText = NO;
    t.font = font;
    t.textColor = color(0xffffff);
    t.automaticQuoteSubstitutionEnabled = NO;
    t.automaticDashSubstitutionEnabled = NO;
    [v addSubview:t];
    editor = t;
}

void keainie_console_picture(const void *bytes, size_t size, int start, int end) {
    NSView *v = canvas;
    if (bytes && size >= sizeof(Frame)) picture = [K(NSData) dataWithBytes:bytes length:size];
    const Frame *f = picture.bytes;
    if (!v || !f || (uint64_t)f->cols*f->rows > (picture.length-sizeof(Frame))/12) return;
    first = MIN(start,end);
    last = MAX(start,end);
    [editor setFrameOrigin:NSMakePoint(((int)f->x-(int)f->left)*8,
                                      v.bounds.size.height-((int)f->y-(int)f->top+1)*16)];
    [editor.inputContext invalidateCharacterCoordinates];
    v.needsDisplay = YES;
}

bool keainie_console_event(NSEvent *event, bool up, bool plain) {
    NSTextView *t = editor;
    if (!t || event.window != t.window || event.keyCode >= 128) return false;
    uint64_t bit = 1ull << (event.keyCode%64);
    uint64_t *held = &swallowed[event.keyCode/64];
    if (up) {
        BOOL taken = (*held & bit) != 0;
        *held &= ~bit;
        return taken;
    }
    if (event.modifierFlags & NSEventModifierFlagControl) return false;
    BOOL marked = t.hasMarkedText;
    // ADR 0338：键盘布局直接走 TranslateMessage，输入法已有的组字仍由 AppKit 收尾。
    if (!marked && plain) return false;
    if (!marked) {
        NSString *s = event.characters;
        if (!s.length) return false;
        unichar c = [s characterAtIndex:0];
        if (c < 32 || c == 127 || (c >= 0xf700 && c <= 0xf8ff)) return false;
    }
    interpreted = NO;
    [t.inputContext activate];
    [t.inputContext handleEvent:event];
    if (!interpreted && !marked && !t.hasMarkedText) return false;
    *held |= bit;
    return true;
}
