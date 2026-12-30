// SPDX-License-Identifier: LGPL-2.1-or-later
// Apple NSTextInputClient、NSTextInputContext、NSTextView。用系统的选择范围和标记串处理候选、听写、表情。
// 所有带输入上下文的焦点窗口共用一个客户。文字和选择由 Windows 画，候选框跟着它的插入符。
#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#import <dlfcn.h>
#define K(name) ((Class)objc_getClass(#name))

static __weak NSTextView *editor;
static uint32_t focus;
static NSString *original;
static bool typing, consumed, inserting;
static uint64_t held[2];
typedef void (*Commit)(uint32_t, NSString *, NSString *, NSUInteger, NSUInteger);
static Commit commit;
static NSPoint anchor;
static NSRange selection;
typedef void (*Input)(uint32_t,uint32_t,uint16_t,uint32_t,const uint16_t *,size_t,size_t,const uint8_t *);
struct Client { uint32_t hwnd,himc; Input input; };
static struct Client live;
static _Thread_local struct Client stage;
static bool standard, changing;
static double lineWidth,lineHeight;
static uint16_t keyCode=UINT16_MAX;

// Apple「NSTextInputClient」：选区相对于标记串。台子没有 NSWindow，也从这三个方法进来。
// Apple「NSMarkedClauseSegmentAttributeName」「NSUnderlineStyleAttributeName」。
// 台子只有 Foundation，测试键只供台子造 NSAttributedString。
static NSString *attributeKey(bool real, bool clause) {
    if (!real) return [K(NSString) stringWithUTF8String:clause ? "clause" : "underline"];
    NSString *__unsafe_unretained *name=(NSString *__unsafe_unretained *)dlsym(RTLD_DEFAULT,
        clause ? "NSMarkedClauseSegmentAttributeName" : "NSUnderlineStyleAttributeName");
    return name ? *name : nil;
}

// 按有效范围走。两段同样的细线也能有不同的子句号。只有普通下划线、没有转换信息时保留生串。
static uint8_t *attributes(NSAttributedString *value,bool real,NSRange sel) {
    NSUInteger n=value.length;
    if (!n) return NULL;
    uint8_t *attrs=calloc(n,1);
    if (!attrs) return NULL;
    NSString *segment=attributeKey(real,true), *line=attributeKey(real,false);
    id last=nil;
    for (NSUInteger i=0;i<n;) {
        NSRange r;
        NSDictionary *a=[value attributesAtIndex:i effectiveRange:&r];
        id part=segment ? a[segment] : nil;
        id style=line ? a[line] : nil;
        NSInteger underline=[style respondsToSelector:@selector(integerValue)] ? [style integerValue]&0xff : 0;
        NSUInteger end=MIN(n,NSMaxRange(r));
        if (end<=i) break;
        bool target=underline==NSUnderlineStyleThick || (part && sel.length && NSLocationInRange(i,sel));
        memset(attrs+i,target ? 1 : (part && underline==NSUnderlineStyleSingle ? 2 : 0),end-i);
        if (i==0 || (last!=part && ![last isEqual:part])) attrs[i]|=128;
        last=part;
        i=end;
    }
    return attrs;
}

static void emitStyled(NSTextView *t, unsigned kind, NSString *s, NSUInteger pos,const uint8_t *attrs) {
    struct Client client=t ? live : stage;
    if (!client.hwnd || !client.input || s.length>1048576) return;
    unichar *units=calloc(s.length+1,sizeof(*units));
    if (!units) return;
    [s getCharacters:units range:NSMakeRange(0,s.length)];
    client.input(client.hwnd,client.himc,t ? keyCode : UINT16_MAX,kind,units,s.length,pos,attrs);
    free(units);
    if (t) consumed=true;
}

static void emit(NSTextView *t,unsigned kind,NSString *s,NSUInteger pos) {
    emitStyled(t,kind,s,pos,NULL);
}

// Apple「validAttributesForMarkedText」：只声明能传给文档的两项。
static NSArray *validAttributes(NSTextView *t,SEL cmd) {
    NSMutableArray *keys=[K(NSMutableArray) array];
    NSString *clause=attributeKey(true,true), *line=attributeKey(true,false);
    if (clause) [keys addObject:clause];
    if (line) [keys addObject:line];
    return keys;
}

static void mark(NSTextView *t,SEL cmd,id value,NSRange sel,NSRange range) {
    NSString *s=[value isKindOfClass:K(NSAttributedString)] ? [value string] : value;
    if (![s isKindOfClass:K(NSString)]) return;
    if (t) {
        if (t!=editor || !focus || changing) return;
        if (range.location!=NSNotFound && (range.location>t.string.length ||
            range.length>t.string.length-range.location)) return;
        IMP base=class_getMethodImplementation(K(NSTextView),cmd);
        changing=true;
        ((void (*)(id,SEL,id,NSRange,NSRange))base)(t,cmd,value,sel,range);
        changing=false;
        if (t!=editor) return;
    }
    uint8_t *attrs=[value isKindOfClass:K(NSAttributedString)] ? attributes(value,t!=nil,sel) : NULL;
    emitStyled(t,s.length?0:2,s,sel.location,attrs);
    free(attrs);
}

static void unmark(NSTextView *t,SEL cmd) {
    if (t) {
        bool notify=t==editor && t.hasMarkedText && !changing && !inserting;
        IMP base=class_getMethodImplementation(K(NSTextView),cmd);
        ((void (*)(id,SEL))base)(t,cmd);
        if (!notify) return;
        // NSTextInputClient.unmarkText：模型交回原来的选区，不让隐藏视图残留拼音。
        changing=true;
        if (original) { t.string=original; t.selectedRange=selection; }
        changing=false;
    }
    emit(t,2,nil,0);
}

void keainie_discard(uint32_t hwnd) {
    if (!hwnd || hwnd!=focus) return;
    NSTextView *t=editor;
    changing=true;
    [t.inputContext discardMarkedText];
    [t unmarkText];
    if (original) { t.string=original; t.selectedRange=selection; }
    changing=false;
}

// Apple「Text Input Source Services」「NSTextInputContextKeyboardSelectionDidChangeNotification」。
// ADR 0338：普通布局的死键和后一个键必须都交布局表。已在组字时让输入法收尾。
static bool layout;
static void sourceChanged(void) {
    NSTextView *t=editor;
    if (t.hasMarkedText) {
        emit(t,2,nil,0);
        keainie_discard(focus);
    }
    layout=false;
    const void *(*copySource)(void)=dlsym(RTLD_DEFAULT,"TISCopyCurrentKeyboardInputSource");
    const void *(*property)(const void *,const void *)=dlsym(RTLD_DEFAULT,"TISGetInputSourceProperty");
    const void **key=dlsym(RTLD_DEFAULT,"kTISPropertyInputSourceType");
    const void **type=dlsym(RTLD_DEFAULT,"kTISTypeKeyboardLayout");
    if (copySource && property && key && type) {
        id source=(__bridge_transfer id)copySource();
        if (source) layout=[(__bridge id)property((__bridge const void *)source,*key) isEqual:(__bridge id)*type];
    }
}

void keainie_edit_cancel(void) {
    if (editor.hasMarkedText) {
        emit(editor,2,nil,0);
        keainie_discard(focus);
    }
}

// Apple「NSWindow.contentLayoutRect」：拖标题栏不会改文档选区，保留正在组的字。
void keainie_edit_click(NSEvent *event) {
    if (!event.window) return;
    NSPoint p=event.locationInWindow;
    NSRect r=event.window.contentLayoutRect;
    if (p.x>=NSMinX(r) && p.x<NSMaxX(r) && p.y>=NSMinY(r) && p.y<NSMaxY(r))
        keainie_edit_cancel();
}

void keainie_edit_leave(void) {
    held[0]=held[1]=0;
    keainie_edit_cancel();
}

static NSRect candidate(NSTextView *t, SEL cmd, NSRange range, NSRangePointer actual) {
    if (actual) *actual = range;
    return [t.window convertRectToScreen:NSMakeRect(anchor.x,anchor.y,lineWidth,lineHeight)];
}

static void insert(NSTextView *t, SEL cmd, id value, NSRange range) {
    if (t && (changing || inserting || t != editor || !focus || !original)) return;
    NSString *s = [value isKindOfClass:K(NSAttributedString)] ? [value string] : value;
    if (![s isKindOfClass:K(NSString)]) return;
    if (!t) { emit(nil,1,s,0); return; }
    // 普通键仍走原来的键盘路径。面板或听写即使只交一个英文字也要接。
    if (typing && !t.hasMarkedText && range.location == NSNotFound &&
        s.length == 1 && [s characterAtIndex:0] < 128) return;
    if (range.location != NSNotFound &&
        (range.location > t.string.length || range.length > t.string.length-range.location)) return;
    // 普通上字由 IMM 处理。听写改写选区外文字时，仍让 NSTextView 算实际替换范围。
    if (!standard || t.hasMarkedText || (range.location==NSNotFound && typing)) {
        emit(t,1,s,0);
        changing=true;
        [t unmarkText];
        t.string=original;
        t.selectedRange=selection;
        changing=false;
        return;
    }
    NSRange hint = t.hasMarkedText ? selection : (range.location == NSNotFound ? t.selectedRange : range);
    // 让 NSTextView 自己处理替换范围相对于标记文字的位置。它给出提交后的全文。
    IMP base = class_getMethodImplementation(K(NSTextView),@selector(insertText:replacementRange:));
    if (!base) return;
    inserting = true;
    ((void (*)(id,SEL,id,NSRange))base)(t,@selector(insertText:replacementRange:),s,range);
    inserting = false;
    if (t != editor || !original) return;
    consumed = true;
    NSString *after = [t.string copy];
    commit(focus,original,after,hint.location,hint.length);
    original = after;
    selection = t.selectedRange;
}
static void simple(NSTextView *t, SEL cmd, id s) { insert(t,cmd,s,NSMakeRange(NSNotFound,0)); }

void keainie_editor(NSWindow *window, uint32_t hwnd, const uint16_t *text, size_t count,
                    size_t start, size_t end, double x, double y, Commit action,uint32_t himc,bool isStandard,double width,double height,Input inputAction) {
    NSTextView *t = editor;
    if (focus != hwnd || live.himc!=himc || t.window != window) {
        focus = 0;
        live=(struct Client){0};
        original = nil;
        editor = nil;
        [t.inputContext discardMarkedText];
        [t removeFromSuperview];
        t = nil;
    }
    if (!hwnd || !window || end > count || start > end) return;
    if (!t) {
        static Class input;
        if (!input) {
            input = objc_allocateClassPair(K(NSTextView),"KeainieEditInput",0);
            if (!input) return;
            class_addMethod(input,@selector(setMarkedText:selectedRange:replacementRange:),(IMP)mark,
                            "v@:@{_NSRange=QQ}{_NSRange=QQ}");
            class_addMethod(input,@selector(validAttributesForMarkedText),(IMP)validAttributes,"@@:");
            class_addMethod(input,@selector(unmarkText),(IMP)unmark,"v@:");
            class_addMethod(input,@selector(insertText:replacementRange:),(IMP)insert,"v@:@{_NSRange=QQ}");
            class_addMethod(input,@selector(insertText:),(IMP)simple,"v@:@");
            class_addMethod(input,@selector(firstRectForCharacterRange:actualRange:),(IMP)candidate,
                            "{CGRect={CGPoint=dd}{CGSize=dd}}@:{_NSRange=QQ}^{_NSRange=QQ}");
            objc_registerClassPair(input);
            NSString *__unsafe_unretained *name=(NSString *__unsafe_unretained *)dlsym(RTLD_DEFAULT,"NSTextInputContextKeyboardSelectionDidChangeNotification");
            if (name) {
                [[K(NSNotificationCenter) defaultCenter] addObserverForName:*name object:nil
                    queue:[K(NSOperationQueue) mainQueue] usingBlock:^(NSNotification *n){ sourceChanged(); }];
                sourceChanged();
            }
        }
        t = [[input alloc] initWithFrame:NSMakeRect(-2,-2,1,1)];
        t.richText = NO;
        t.drawsBackground = NO;
        t.automaticQuoteSubstitutionEnabled = NO;
        t.automaticDashSubstitutionEnabled = NO;
        t.automaticSpellingCorrectionEnabled = NO;
        [t unregisterDraggedTypes];
        [window.contentView addSubview:t];
        editor = t;
        focus = hwnd;
        commit = action;
    }
    live=(struct Client){hwnd,himc,inputAction};
    standard=isStandard;
    lineWidth=width;
    lineHeight=height;
    anchor = [window convertPointFromScreen:NSMakePoint(x,y)];
    if (!t.hasMarkedText) {
        original = [K(NSString) stringWithCharacters:text length:count];
        selection = NSMakeRange(start,end-start);
        if (![original isEqualToString:t.string]) [t setString:original];
        t.selectedRange = selection;
    }
    if (window.firstResponder != t) [window makeFirstResponder:t];
    [t.inputContext invalidateCharacterCoordinates];
}

bool keainie_edit_key(NSEvent *event, bool up) {
    NSTextView *t = editor;
    if (event.keyCode >= 128) return false;
    uint64_t mask = 1ull<<(event.keyCode%64);
    uint64_t *slot = &held[event.keyCode/64];
    if (up) { bool was = *slot & mask; *slot &= ~mask; return was; }
    if (!t || t.window != event.window || event.modifierFlags & NSEventModifierFlagControl) return false;
    bool marked = t.hasMarkedText;
    if (layout && !marked) return false;
    if (!marked && event.characters.length) {
        unichar c = [event.characters characterAtIndex:0];
        if (c < 32 || c == 127 || (c >= 0xf700 && c <= 0xf8ff)) return false;
    }
    struct Client active=live;
    keyCode=event.keyCode;
    typing = true;
    consumed = false;
    [t.inputContext activate];
    BOOL handled=[t.inputContext handleEvent:event];
    // Apple「handleEvent:」「discardMarkedText」：输入法未处理 Esc 时，客户撤掉剩余标记。
    if (marked && !handled && !consumed && event.keyCode==53) keainie_edit_cancel();
    typing = false;
    keyCode=UINT16_MAX;
    if (!consumed && !marked && !t.hasMarkedText) return false;
    // Apple「handleEvent:」：一次按键的所有同步回调收齐后再投递。
    if (active.input) active.input(active.hwnd,active.himc,event.keyCode,3,NULL,0,event.isARepeat,NULL);
    *slot |= mask;
    return true;
}

// 台子直接调注册给 AppKit 的方法实现，不建 NSApplication，不碰现场的编辑框。
void keainie_stage_ime(uint32_t hwnd,uint32_t himc,unsigned kind,const unichar *s,
                       size_t len,size_t pos,const uint8_t *attrs,Input action) {
    @autoreleasepool {
        stage=(struct Client){hwnd,himc,action};
        NSString *text=[K(NSString) stringWithCharacters:s length:len];
        NSRange none=NSMakeRange(NSNotFound,0);
        if (kind==0 && attrs) {
            NSMutableAttributedString *styled=[[K(NSMutableAttributedString) alloc] initWithString:text];
            NSUInteger part=0;
            for (NSUInteger i=0;i<len;) {
                NSUInteger end=i+1;
                while (end<len && !(attrs[end]&128)) end++;
                NSRange r=NSMakeRange(i,end-i);
                [styled addAttribute:attributeKey(false,true) value:[K(NSNumber) numberWithUnsignedInteger:part++] range:r];
                NSInteger line=(attrs[i]&3)==1 ? NSUnderlineStyleThick : (attrs[i]&3)==2 ? NSUnderlineStyleSingle : 0;
                [styled addAttribute:attributeKey(false,false) value:[K(NSNumber) numberWithInteger:line] range:r];
                i=end;
            }
            mark(nil,@selector(setMarkedText:selectedRange:replacementRange:),styled,NSMakeRange(pos,0),none);
        }
        else if (kind==0) mark(nil,@selector(setMarkedText:selectedRange:replacementRange:),text,NSMakeRange(pos,0),none);
        else if (kind==1) insert(nil,@selector(insertText:replacementRange:),text,none);
        else unmark(nil,@selector(unmarkText));
        stage=(struct Client){0};
    }
}
