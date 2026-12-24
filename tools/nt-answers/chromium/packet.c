/* SPDX-License-Identifier: MIT
 * 直接送字：SendInput 带 KEYEVENTF_UNICODE（文档「KEYBDINPUT」：变成 wParam 是 VK_PACKET 的 WM_KEYDOWN、WM_KEYUP，
 * 交给 TranslateMessage 就投一条 WM_CHAR，字是 wScan）。屏幕键盘、语音输入、自动化工具都这样送中文。
 * 问的是文档没说的：lParam 里放什么，按着 Ctrl、Alt、Shift 时怎样，一次排好几个字会不会乱，自己造的 VK_PACKET 消息出什么字，
 * ToUnicode 认不认，A 版的窗口收到什么。
 * 每行一个答案：PK/<题>\t<答案>。
 * 库：-luser32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
#ifndef VK_PACKET
#define VK_PACKET 0xE7
#endif
#define ANS(name, ...) do { printf("PK/%s\t", name); printf(__VA_ARGS__); printf("\n"); fflush(stdout); } while (0)
static HWND win;
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp) { return DefWindowProcW(w, m, wp, lp); }
static BOOL is_key(UINT m) { return m >= WM_KEYFIRST && m <= WM_KEYLAST; }
static UINT key(WORD vk, WORD scan, DWORD flags)
{
    INPUT in; memset(&in, 0, sizeof in);
    in.type = INPUT_KEYBOARD; in.ki.wVk = vk; in.ki.wScan = scan; in.ki.dwFlags = flags;
    return SendInput(1, &in, sizeof in);
}
/* 取到的按键、字符消息一条一条说；translate：交给 TranslateMessage，说它答几。最多等 0.4 秒没有新的为止 */
static void say(const char *name, BOOL translate, BOOL ansi)
{
    char line[1200] = ""; DWORD last = GetTickCount(); MSG m;
    while (GetTickCount() - last < 400 && strlen(line) < 1000) {
        if (!(ansi ? PeekMessageA(&m, NULL, 0, 0, PM_REMOVE) : PeekMessageW(&m, NULL, 0, 0, PM_REMOVE))) { Sleep(5); continue; }
        if (!is_key(m.message)) { DispatchMessageW(&m); continue; }
        last = GetTickCount();
        sprintf(line + strlen(line), "%s%x,%llx,%llx", *line ? " " : "", m.message, (ULONG64)m.wParam, (ULONG64)m.lParam);
        if (translate && (m.message == WM_KEYDOWN || m.message == WM_KEYUP || m.message == WM_SYSKEYDOWN || m.message == WM_SYSKEYUP))
            sprintf(line + strlen(line), "=%d", TranslateMessage(&m) != 0);
    }
    ANS(name, "%s", line);
}
static void both(WORD c, DWORD more) { key(0, c, KEYEVENTF_UNICODE | more); key(0, c, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP | more); }
int main(void)
{
    WNDCLASSW wc; WNDCLASSA wa; MSG m; WCHAR out[8]; BYTE state[256] = {0}; int n; HWND a;
    memset(&wc, 0, sizeof wc); wc.lpfnWndProc = proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"packet";
    RegisterClassW(&wc);
    win = CreateWindowExW(WS_EX_TOPMOST, L"packet", L"packet", WS_POPUP | WS_VISIBLE, 100, 100, 200, 100, NULL, NULL, wc.hInstance, NULL);
    SetForegroundWindow(win); SetFocus(win);
    for (n = 0; n < 60; n++) { while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(5); }
    ANS("focus", "%d", GetForegroundWindow() == win && GetFocus() == win);

    both(0x4E2D, 0); say("raw", FALSE, FALSE);
    both(0x4E2D, 0); say("zh", TRUE, FALSE);
    both('a', 0); say("a", TRUE, FALSE);
    both('\r', 0); say("enter", TRUE, FALSE);
    both(0, 0); say("zero", TRUE, FALSE);
    both(0xD83D, 0); both(0xDE00, 0); say("emoji", TRUE, FALSE);
    both(0x4E2D, KEYEVENTF_EXTENDEDKEY); say("extended", TRUE, FALSE);
    both(0x4E2D, KEYEVENTF_SCANCODE); say("with_scancode_flag", TRUE, FALSE);
    n = key('B', 0x4E2D, KEYEVENTF_UNICODE); n += key('B', 0x4E2D, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP); ANS("vk_given_sent", "%d", n); say("vk_given", TRUE, FALSE);

    /* 先全排进队列再取：每个字各是各的 */
    both(0x4F60, 0); both(0x597D, 0); both(0x5417, 0); Sleep(100); say("three", TRUE, FALSE);
    /* 按下好几次不松开：第二次算重复吗 */
    key(0, 0x4F60, KEYEVENTF_UNICODE); key(0, 0x597D, KEYEVENTF_UNICODE); key(0, 0x597D, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP); say("down_down_up", TRUE, FALSE);

    /* 取到按下以后，自己看到的 VK_PACKET 按着吗 */
    key(0, 0x4E2D, KEYEVENTF_UNICODE);
    for (n = 0; n < 60 && !PeekMessageW(&m, NULL, WM_KEYFIRST, WM_KEYLAST, PM_REMOVE); n++) Sleep(5);
    ANS("state_down", "%04x %04x", (unsigned)(USHORT)GetKeyState(VK_PACKET), (unsigned)(GetAsyncKeyState(VK_PACKET) & 0x8000));
    key(0, 0x4E2D, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP); say("state_up", FALSE, FALSE);
    ANS("state_after", "%04x", (unsigned)(USHORT)GetKeyState(VK_PACKET) & 0x8000);

    key(VK_CONTROL, 0, 0); both(0x4E2D, 0); both('a', 0); key(VK_CONTROL, 0, KEYEVENTF_KEYUP); say("ctrl", TRUE, FALSE);
    key(VK_SHIFT, 0, 0); both(0x4E2D, 0); both('a', 0); key(VK_SHIFT, 0, KEYEVENTF_KEYUP); say("shift", TRUE, FALSE);
    key(VK_MENU, 0, 0); both(0x4E2D, 0); key(VK_MENU, 0, KEYEVENTF_KEYUP); say("alt", TRUE, FALSE);

    /* 自己造的消息：字从哪来 */
    PostMessageW(win, WM_KEYDOWN, VK_PACKET, 0x4E2D0001); say("posted", TRUE, FALSE);
    PostMessageW(win, WM_KEYDOWN, VK_PACKET, 0x00410001); say("posted_a", TRUE, FALSE);
    PostMessageW(win, WM_KEYUP, VK_PACKET, 0xC0410001); say("posted_up", TRUE, FALSE);
    PostMessageW(win, WM_SYSKEYDOWN, VK_PACKET, 0x20410001); say("posted_sys", TRUE, FALSE);

    /* 字记在哪、记多久：同一条换两次；先取完按下、松开再回头换按下的；只看不取就换；真的按下以后换自己造的；取了下一个字再换上一个 */
    { MSG d, u, d2, u2; char line[400]; int k;
#define TAKE(to) do { memset(&(to), 0, sizeof(to)); for (k = 0; k < 80 && !PeekMessageW(&(to), NULL, WM_KEYFIRST, WM_KEYLAST, PM_REMOVE); k++) Sleep(5); } while (0)
#define CHARS(name) do { *line = 0; while (PeekMessageW(&m, NULL, WM_KEYFIRST, WM_KEYLAST, PM_REMOVE)) sprintf(line + strlen(line), "%x,%llx,%llx ", m.message, (ULONG64)m.wParam, (ULONG64)m.lParam); ANS(name, "%s", line); } while (0)
      both(0x4E2D, 0); TAKE(d); TranslateMessage(&d); TranslateMessage(&d); Sleep(50); CHARS("twice");
      both(0x4E2D, 0); TAKE(d); TAKE(u); TranslateMessage(&d); CHARS("after_up");
      both(0x4E2D, 0); for (k = 0; k < 80 && !PeekMessageW(&d, NULL, WM_KEYFIRST, WM_KEYLAST, PM_NOREMOVE); k++) Sleep(5); Sleep(50); TranslateMessage(&d); CHARS("peeked");
      key(0, 0x4E2D, KEYEVENTF_UNICODE); TAKE(d); d.lParam = 0x410001; d.hwnd = NULL; TranslateMessage(&d); CHARS("changed"); key(0, 0x4E2D, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP); TAKE(u);
      key(0, 0x4E2D, KEYEVENTF_UNICODE); TAKE(d); key(0, 0x4E2D, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP); TAKE(u); PostMessageW(win, WM_KEYDOWN, VK_PACKET, 1); TAKE(d); TranslateMessage(&d); CHARS("posted_after_untranslated");
      both(0x4F60, 0); both(0x597D, 0); TAKE(d); TAKE(u); TAKE(d2); TranslateMessage(&d); TranslateMessage(&d2); TAKE(u2); CHARS("older");
      both(0x4F60, 0); TAKE(d); TranslateMessage(&d); TAKE(u); key('A', 0, 0); key('A', 0, KEYEVENTF_KEYUP); TAKE(d2); TranslateMessage(&d); TAKE(u2); CHARS("after_other_key");
    }
    /* 虚拟键是 0 的 */
    key(0, 0x2D, 0); key(0, 0x2D, KEYEVENTF_KEYUP); say("vk_zero", TRUE, FALSE);
    key(0, 0x2D, KEYEVENTF_EXTENDEDKEY); key(0, 0x2D, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP); say("vk_zero_extended", TRUE, FALSE);
    key(VK_PACKET, 0x4E2D, 0); key(VK_PACKET, 0x4E2D, KEYEVENTF_KEYUP); say("vk_packet_plain", TRUE, FALSE);

    /* ToUnicode、MapVirtualKey */
    memset(out, 0, sizeof out); n = ToUnicode(VK_PACKET, 0x4E2D, state, out, 8, 0); ANS("tounicode", "%d %x %x", n, out[0], out[1]);
    memset(out, 0, sizeof out); n = ToUnicode(VK_PACKET, 0x41, state, out, 8, 0); ANS("tounicode_a", "%d %x %x", n, out[0], out[1]);
    ANS("map", "%x %x %x", MapVirtualKeyW(VK_PACKET, MAPVK_VK_TO_VSC), MapVirtualKeyW(VK_PACKET, MAPVK_VK_TO_CHAR), MapVirtualKeyW(0xE7, 4));

    /* A 版的窗口、A 版的取法：一个放不进代码页的字、一个放得进的 */
    memset(&wa, 0, sizeof wa); wa.lpfnWndProc = DefWindowProcA; wa.hInstance = GetModuleHandleW(NULL); wa.lpszClassName = "packeta";
    RegisterClassA(&wa);
    a = CreateWindowExA(WS_EX_TOPMOST, "packeta", "packeta", WS_POPUP | WS_VISIBLE, 100, 100, 200, 100, NULL, NULL, wa.hInstance, NULL);
    SetForegroundWindow(a); SetFocus(a);
    for (n = 0; n < 60; n++) { while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&m); Sleep(5); }
    both(0xE9, 0); say("ansi_e_acute", TRUE, TRUE);
    both(0x4E2D, 0); say("ansi_zh", TRUE, TRUE);
    return 0;
}
