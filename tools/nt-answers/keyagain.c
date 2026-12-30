// SPDX-License-Identifier: MIT
// 微软《KeyboardProc》《PeekMessageW》《PostMessageW》《PostQuitMessage》，Window/hook_keyboard_noremove。
// 只在隔离桌面跑，只给自己这条线程装钩子。看 F23 时投一条消息或再取一次，
// 返回非零后，原键、后来的投递、第二次按下分别还在不在。
#include <windows.h>
#include <stdio.h>

enum action { PASS, BLOCK, POST, AGAIN, QUIT };
static enum action action;
static HWND child;
static int called, posted, nested;

static char read_one(HWND filter, UINT flags)
{
    MSG m;
    if (!PeekMessageW(&m, filter, WM_KEYDOWN, WM_KEYDOWN, flags)) return '-';
    if (m.message == WM_QUIT) return m.wParam == 37 ? 'Q' : '?';
    if (m.hwnd != child || m.message != WM_KEYDOWN) return '?';
    if (m.wParam == VK_F23) return 'K';
    return m.wParam == 'B' && m.lParam == 123 ? 'P' : '?';
}

static LRESULT CALLBACK keyboard(int code, WPARAM wp, LPARAM lp)
{
    if (code == HC_NOREMOVE && wp == VK_F23 && ++called == 1) {
        if (action == POST) posted = !!PostMessageW(child, WM_KEYDOWN, 'B', 123);
        if (action == AGAIN) nested = read_one(child, PM_REMOVE);
        if (action == QUIT) PostQuitMessage(37);
        if (action != PASS) return 1;
    }
    return CallNextHookEx(NULL, code, wp, lp);
}

static int check(const char *name, HWND filter, enum action how)
{
    INPUT input[4] = {0};
    MSG m;
    UINT count = how == AGAIN ? 4 : 2;
    for (UINT i = 0; i < count; ++i) {
        input[i].type = INPUT_KEYBOARD;
        input[i].ki.wVk = VK_F23;
        input[i].ki.dwFlags = i % 2 ? KEYEVENTF_KEYUP : 0;
    }
    called = posted = 0;
    nested = '-';
    action = how;
    if (GetForegroundWindow() != GetParent(child) || GetFocus() != child) return 0;
    if (SendInput(count, input, sizeof(INPUT)) != count) return 0;
    // 等本线程的输入到队，不取消息。
    if (MsgWaitForMultipleObjectsEx(0, NULL, 1000, QS_KEY, MWMO_INPUTAVAILABLE) != WAIT_OBJECT_0) return 0;
    char seen = read_one(filter, PM_NOREMOVE);
    char left[5] = {0};
    int n = 0;
    for (; n < 4; ++n) {
        char c = read_one(NULL, PM_REMOVE);
        if (c == '-') break;
        left[n] = c;
    }
    int up = 0;
    while (up < 4 && PeekMessageW(&m, NULL, WM_KEYUP, WM_KEYUP, PM_REMOVE)) {
        if (m.message != WM_KEYUP || m.wParam != VK_F23) return 0;
        ++up;
    }
    printf("KeyAgain/%s\tcalls=%d post=%d inner=%c seen=%c left=%s up=%d\n",
           name, called, posted, nested, seen, n ? left : "-", up);
    return called && n < 4 && up == (int)count / 2;
}

int main(void)
{
    HINSTANCE self = GetModuleHandleW(NULL);
    HWND top = CreateWindowW(L"STATIC", L"", WS_OVERLAPPEDWINDOW, 60, 60, 260, 160, NULL, NULL, self, NULL);
    if (!top) return 1;
    child = CreateWindowW(L"STATIC", L"", WS_CHILD | WS_VISIBLE, 0, 0, 30, 30, top, NULL, self, NULL);
    if (!child) return 1;
    ShowWindow(top, SW_SHOW);
    SetForegroundWindow(top);
    SetFocus(child);
    HHOOK hook = SetWindowsHookExW(WH_KEYBOARD, keyboard, NULL, GetCurrentThreadId());
    if (!hook) return 1;
    int ok = check("pass", top, PASS) && check("block", top, BLOCK)
          && check("post", top, POST) && check("direct", child, POST)
          && check("again", top, AGAIN) && check("quit", NULL, QUIT);
    UnhookWindowsHookEx(hook);
    DestroyWindow(top);
    return !ok;
}
