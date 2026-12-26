/* SPDX-License-Identifier: MIT
 * 没有触摸屏、没有笔的机器上，user32 的触控那一族（文档「Pointer Input Messages and Notifications」）和几个少有人写的函数各答什么。
 * 缺一个函数，晚装（delay load）的程序走到那里就自己停掉：Chromium 找不到 GetPointerDevice。 */
#define _WIN32_WINNT 0x0A00
#include <setjmp.h>
#include <stdio.h>
#include <windows.h>
typedef ULONG_PTR A; typedef A(WINAPI *Any)(A, A, A, A, A, A);
static jmp_buf back; static volatile int armed; static DWORD fault;
static LONG CALLBACK veh(EXCEPTION_POINTERS *e) { if (!armed || e->ExceptionRecord->ExceptionCode < 0xC0000000) return EXCEPTION_CONTINUE_SEARCH; armed = 0; fault = e->ExceptionRecord->ExceptionCode; longjmp(back, 1); }
static A last; static DWORD error; static HWND own, child;
#define NOTE(...) do { printf(__VA_ARGS__); printf("\n"); } while (0)
static void go(const char *tag, const char *name, A a, A b, A c, A d, A e, A f) {
    Any p = (Any)(void *)GetProcAddress(GetModuleHandleA("user32"), name);
    last = 0; if (!p) { NOTE("%s %s 没有这个函数", tag, name); return; }
    armed = 1; if (setjmp(back)) { NOTE("%s %s 出错 %lx", tag, name, fault); return; }
    SetLastError(0xdead); last = p(a, b, c, d, e, f); error = GetLastError(); armed = 0;
    NOTE("%s %s 答 %x 错误 %lx", tag, name, (unsigned)last, error);
}
#define G(tag, name, ...) go6(tag, name, __VA_ARGS__, 0, 0, 0, 0, 0, 0)
#define go6(tag, name, a, b, c, d, e, f, ...) go(tag, name, (A)(a), (A)(b), (A)(c), (A)(d), (A)(e), (A)(f))
static BYTE big[8192];
static void at(const char *tag, int x, int y, int w, int h, UINT flags, RECT *ex) {
    POINT p = { x, y }; SIZE s = { w, h }; RECT r = { -1, -1, -1, -1 };
    G(tag, "CalculatePopupWindowPosition", &p, &s, flags, ex, &r); NOTE("%s 在 %ld %ld %ld %ld", tag, r.left, r.top, r.right, r.bottom);
}
int main(void) {
    setvbuf(stdout, 0, _IONBF, 0); AddVectoredExceptionHandler(1, veh);
    own = CreateWindowA("static", "a", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, 0, 0, 0, 0); child = CreateWindowA("static", "b", WS_CHILD, 0, 0, 10, 10, own, 0, 0, 0);
    UINT n = 0; HANDLE mouse = 0, keyboard = 0; RAWINPUTDEVICELIST list[32]; UINT k = 32; k = GetRawInputDeviceList(list, &k, sizeof *list);
    for (UINT i = 0; i < k && i < 32; i++) { if (list[i].dwType == RIM_TYPEMOUSE) mouse = list[i].hDevice; if (list[i].dwType == RIM_TYPEKEYBOARD) keyboard = list[i].hDevice; }
    NOTE("info_有鼠标 %d 键盘 %d", mouse != 0, keyboard != 0);
    G("空", "GetPointerDevices", 0, 0); n = 77; G("只问个数", "GetPointerDevices", &n, 0); NOTE("个数 %u", n); n = 4; G("要", "GetPointerDevices", &n, big); NOTE("个数 %u", n);
    static const char *per[] = { "GetPointerDevice", "GetPointerDeviceProperties", "GetPointerDeviceCursors", "GetPointerDeviceRects" };
    for (int i = 0; i < 4; i++) {
        HANDLE hs[] = { 0, (HANDLE)1, INVALID_HANDLE_VALUE, mouse, keyboard }; static const char *tags[] = { "0 号", "1 号", "-1 号", "鼠标", "键盘" };
        for (int j = 0; j < 5; j++) { n = 4; if (i == 0) G(tags[j], per[i], hs[j], big); else if (i == 3) G(tags[j], per[i], hs[j], big, big + 64); else { G(tags[j], per[i], hs[j], &n, big); NOTE("个数 %u", n); } }
        G("没地方放", per[i], mouse, 0, 0);
    }
    static const char *one[] = { "GetPointerInfo", "GetPointerPenInfo", "GetPointerTouchInfo", "GetPointerType", "GetPointerCursorId" };
    static const UINT ids[] = { 0, 1, 2, 99 };
    for (int i = 0; i < 5; i++) { for (int j = 0; j < 4; j++) { char t[16]; sprintf(t, "指针 %u", ids[j]); G(t, one[i], ids[j], big); } G("没地方放", one[i], 1, 0); }
    static const char *many[] = { "GetPointerInfoHistory", "GetPointerPenInfoHistory", "GetPointerTouchInfoHistory", "GetPointerFrameInfo", "GetPointerFramePenInfo", "GetPointerFrameTouchInfo" };
    for (int i = 0; i < 6; i++) { n = 4; G("指针 1", many[i], 1, &n, big); NOTE("个数 %u", n); n = 4; G("指针 0", many[i], 0, &n, big); n = 0; G("只问个数", many[i], 1, &n, 0); NOTE("个数 %u", n); G("没地方放个数", many[i], 1, 0, big); }
    static const char *frames[] = { "GetPointerFrameInfoHistory", "GetPointerFramePenInfoHistory", "GetPointerFrameTouchInfoHistory" };
    for (int i = 0; i < 3; i++) { n = 4; UINT m = 4; G("指针 1", frames[i], 1, &n, &m, big); NOTE("个数 %u %u", n, m); G("没地方放个数", frames[i], 1, 0, 0, big); }
    G("指针 1", "SkipPointerFrameMessages", 1); G("指针 0", "SkipPointerFrameMessages", 0); G("指针 1", "GetPointerInputTransform", 1, 1, big); G("指针 1", "GetRawPointerDeviceData", 1, 1, 1, big, big + 64);
    G("自己的", "RegisterPointerInputTarget", own, PT_TOUCH); G("鼠标", "RegisterPointerInputTarget", own, PT_MOUSE); G("空窗口", "RegisterPointerInputTarget", 0, PT_TOUCH); G("自己的", "UnregisterPointerInputTarget", own, PT_TOUCH);
    G("自己的", "RegisterPointerInputTargetEx", own, PT_TOUCH, 0); G("自己的", "UnregisterPointerInputTargetEx", own, PT_TOUCH);
    G("消息在哪", "GetUnpredictedMessagePos", 0); NOTE("和 GetMessagePos 一样 %d", (DWORD)last == GetMessagePos());
    TOUCH_HIT_TESTING_INPUT hit = { 1, { 50, 50 }, { 40, 40, 60, 60 }, { 40, 40, 60, 60 }, 0 }; TOUCH_HIT_TESTING_PROXIMITY_EVALUATION ev = { 0 };
    POINT square[] = { { 30, 30 }, { 70, 30 }, { 70, 70 }, { 30, 70 } }, far_off[] = { { 300, 300 }, { 340, 300 }, { 340, 340 }, { 300, 340 } };
    G("碰得到", "EvaluateProximityToPolygon", 4, square, &hit, &ev); NOTE("分 %x 点 %ld %ld", ev.score, ev.adjustedPoint.x, ev.adjustedPoint.y); G("碰不到", "EvaluateProximityToPolygon", 4, far_off, &hit, &ev); NOTE("分 %x", ev.score); G("没有点", "EvaluateProximityToPolygon", 0, square, &hit, &ev);
    G("不成的个数", "InitializeTouchInjection", 0, 1); G("太多", "InitializeTouchInjection", 257, 1); G("不成的样子", "InitializeTouchInjection", 1, 9);
    G("没准备", "InjectTouchInput", 1, big);
    G("空的", "DestroySyntheticPointerDevice", 0); G("空的", "InjectSyntheticPointerInput", 0, big, 1);
    G("设", "SetDialogControlDpiChangeBehavior", child, 3, 1); G("问", "GetDialogControlDpiChangeBehavior", child); G("设不认的", "SetDialogControlDpiChangeBehavior", child, 0x100, 0x100); G("空窗口", "SetDialogControlDpiChangeBehavior", 0, 1, 1); G("空窗口", "GetDialogControlDpiChangeBehavior", 0);
    G("不是对话框", "SetDialogDpiChangeBehavior", own, 7, 1); G("问", "GetDialogDpiChangeBehavior", own); G("空窗口", "SetDialogDpiChangeBehavior", 0, 1, 1); G("空窗口", "GetDialogDpiChangeBehavior", 0);
    BOOL no = FALSE; DWORD size = 4, got = 7;
    G("没设过", "GetWindowFeedbackSetting", own, 1, 0, &size, &got); NOTE("值 %lx %lu", got, size); G("设", "SetWindowFeedbackSetting", own, 1, 0, 4, &no); size = 4; got = 7; G("设过", "GetWindowFeedbackSetting", own, 1, 0, &size, &got); NOTE("值 %lx %lu", got, size);
    size = 4; got = 7; G("子窗口不带上级", "GetWindowFeedbackSetting", child, 1, 0, &size, &got); size = 4; G("子窗口带上级", "GetWindowFeedbackSetting", child, 1, 1, &size, &got); NOTE("值 %lx", got);
    G("不认的种类", "SetWindowFeedbackSetting", own, 0, 0, 4, &no); G("不认的种类", "SetWindowFeedbackSetting", own, 12, 0, 4, &no); G("有标志", "SetWindowFeedbackSetting", own, 1, 1, 4, &no); G("大小不对", "SetWindowFeedbackSetting", own, 1, 0, 2, &no); G("空窗口", "SetWindowFeedbackSetting", 0, 1, 0, 4, &no); G("撤掉", "SetWindowFeedbackSetting", own, 1, 0, 0, 0); size = 4; got = 7; G("撤掉以后", "GetWindowFeedbackSetting", own, 1, 0, &size, &got);
    G("自己", "IsImmersiveProcess", GetCurrentProcess()); G("空的", "IsImmersiveProcess", 0); G("要", "SetProcessRestrictionExemption", TRUE); G("不要", "SetProcessRestrictionExemption", FALSE);
    WCHAR why[32]; n = 32; G("没说过", "ShutdownBlockReasonQuery", own, why, &n); NOTE("长 %u", n); ShutdownBlockReasonCreate(own, L"saving"); n = 32; G("说过", "ShutdownBlockReasonQuery", own, why, &n); NOTE("长 %u %ls", n, last ? why : L""); n = 3; G("放不下", "ShutdownBlockReasonQuery", own, why, &n); NOTE("长 %u", n); n = 0; G("只问多长", "ShutdownBlockReasonQuery", own, 0, &n); NOTE("长 %u", n);
    G("照自己", "InheritWindowMonitor", own, own); G("照空的", "InheritWindowMonitor", own, 0); G("空窗口", "InheritWindowMonitor", 0, own);
    RECT ex = { 180, 180, 260, 220 };
    at("左上", 200, 200, 50, 40, 0, 0); at("居中", 200, 200, 50, 40, TPM_CENTERALIGN | TPM_VCENTERALIGN, 0); at("右下", 200, 200, 50, 40, TPM_RIGHTALIGN | TPM_BOTTOMALIGN, 0); at("出左上角", 10, 10, 50, 40, TPM_RIGHTALIGN | TPM_BOTTOMALIGN, 0);
    at("躲开 竖", 200, 200, 50, 40, TPM_VERTICAL, &ex); at("躲开 横", 200, 200, 50, 40, TPM_HORIZONTAL, &ex); at("躲开 往上", 200, 200, 50, 40, TPM_VERTICAL | TPM_BOTTOMALIGN, &ex); at("躲开 往左", 200, 200, 50, 40, TPM_HORIZONTAL | TPM_RIGHTALIGN, &ex); at("躲得开的", 200, 230, 50, 40, TPM_VERTICAL, &ex);
    at("躲开 顶上没地方", 20, 20, 50, 40, TPM_VERTICAL | TPM_BOTTOMALIGN, &(RECT){ 0, 10, 100, 30 }); at("躲开 左边没地方", 20, 20, 50, 40, TPM_HORIZONTAL | TPM_RIGHTALIGN, &(RECT){ 10, 0, 40, 100 }); at("出负的", -500, -500, 50, 40, 0, 0); at("工作区", 200, 200, 50, 40, TPM_WORKAREA, 0); at("不认的标志", 200, 200, 50, 40, 0x80000000, 0);
    G("没地方放", "CalculatePopupWindowPosition", &ex, &ex, 0, 0, 0);
    return 0;
}
