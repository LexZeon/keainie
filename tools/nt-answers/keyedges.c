/* SPDX-License-Identifier: MIT
 * 微软 WM_UNICHAR、WM_KEYDOWN、WM_CHAR、GetKeyState、GetKeyboardLayoutList、
 * GetKeyNameTextW、ToUnicodeEx。无参数只问自己的隐藏窗口和当前布局。
 * --isolated 在可丢弃的 Windows 桌面装入德语，--manual 只看本窗口的试按。
 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <string.h>

static int manual;

static void list(const char *when)
{
    int total = GetKeyboardLayoutList(0, NULL);
    printf("list/%s count=%d current=%08x\n", when, total, (unsigned)(ULONG_PTR)GetKeyboardLayout(0));
    for (int n = 0; n <= 8; n = n ? n * 2 : 1) {
        HKL buf[9];
        memset(buf, 0xa5, sizeof buf);
        SetLastError(0xdeadbeef);
        int got = GetKeyboardLayoutList(n, buf);
        printf("list/%s/%d %d %08lx", when, n, got, GetLastError());
        for (int i = 0; i <= n; ++i) printf(" %08x", (unsigned)(ULONG_PTR)buf[i]);
        puts("");
    }
}

static void stroke(HKL h, unsigned vk, unsigned mods, unsigned flags, int room)
{
    BYTE state[256] = {0};
    WCHAR text[4] = {0xaaaa,0xbbbb,0xcccc,0xdddd};
    static const BYTE keys[] = {VK_SHIFT,VK_CONTROL,VK_MENU,VK_RMENU,VK_LCONTROL,VK_RCONTROL,VK_LSHIFT,VK_RSHIFT,VK_LMENU};
    for (unsigned i = 0; i < sizeof keys; ++i) if (mods & (1u << i)) state[keys[i]] = 128;
    state[VK_NUMLOCK] = (mods >> 9) & 1;
    int n = ToUnicodeEx(vk, MapVirtualKeyExW(vk, 0, h), state, text, room, flags, h);
    printf("type/%02x/%03x/%x/%d %d %04x %04x %04x %04x\n",
           vk, mods, flags, room, n, text[0], text[1], text[2], text[3]);
}

static int isolated(void)
{
    HKL old = GetKeyboardLayout(0), de = LoadKeyboardLayoutW(L"00000407", 0);
    WCHAR klid[KL_NAMELENGTH] = {0};
    list("load");
    if (!de || !ActivateKeyboardLayout(de, 0) || GetKeyboardLayout(0) != de ||
        !GetKeyboardLayoutNameW(klid) || lstrcmpiW(klid, L"00000407")) {
        puts("error/de");
        ActivateKeyboardLayout(old, 0);
        return 1;
    }
    list("de");
    for (int room = 0; room <= 3; ++room) {
        stroke(de, VK_SPACE, 0, 0, 4);
        stroke(de, VK_OEM_6, 0, 4, room);
        stroke(de, 'E', 0, 0, 4);
        stroke(de, VK_OEM_6, 0, 0, 4);
        stroke(de, 'X', 0, 4, room);
        stroke(de, 'X', 0, 0, room);
        stroke(de, 'E', 0, 0, 4);
        WCHAR name[4] = {0xaaaa,0xbbbb,0xcccc,0xdddd};
        int n = GetKeyNameTextW(0x000d0000, name, room);
        printf("name/%d %d %04x %04x %04x %04x\n", room, n, name[0], name[1], name[2], name[3]);
    }
    stroke(de, VK_OEM_6, 0, 0, 4);
    stroke(de, VK_NUMPAD5, 1, 0, 4);
    stroke(de, 'E', 0, 0, 4);
    for (unsigned m = 0; m < 512; ++m) stroke(de, 'E', m, 4, 4);
    if (!ActivateKeyboardLayout(old, 0)) return 1;
    list("back");
    return 0;
}

static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM key, LPARAM flags)
{
    if (msg == WM_CHAR || msg == WM_DEADCHAR || msg == WM_SYSCHAR || msg == WM_SYSDEADCHAR ||
        msg == WM_UNICHAR || msg == WM_KEYDOWN || msg == WM_KEYUP || msg == WM_SYSKEYDOWN || msg == WM_SYSKEYUP) {
        printf("msg/%04x %06x %08x", msg, (unsigned)key, (unsigned)flags);
        if (manual) {
            static const int mods[] = {VK_SHIFT,VK_LSHIFT,VK_RSHIFT,VK_CONTROL,VK_LCONTROL,VK_RCONTROL,
                                      VK_MENU,VK_LMENU,VK_RMENU,VK_NUMLOCK};
            for (unsigned i = 0; i < sizeof mods / sizeof *mods; ++i)
                printf(" %02x", (BYTE)GetKeyState(mods[i]));
        }
        puts("");
        fflush(stdout);
        if (msg == WM_CHAR || msg == WM_SYSCHAR) return 0;
    }
    if (msg == WM_DESTROY && manual) PostQuitMessage(0);
    return IsWindowUnicode(w) ? DefWindowProcW(w, msg, key, flags) : DefWindowProcA(w, msg, key, flags);
}

static int messages(int wide)
{
    HINSTANCE me = GetModuleHandleW(NULL);
    WNDCLASSW wc = {0};
    WNDCLASSA ac = {0};
    wc.lpfnWndProc = ac.lpfnWndProc = proc;
    wc.hInstance = ac.hInstance = me;
    wc.lpszClassName = L"KeysW";
    ac.lpszClassName = "KeysA";
    ATOM a = wide ? RegisterClassW(&wc) : RegisterClassA(&ac);
    if (!a) return 1;
    HWND w = CreateWindowW((LPCWSTR)(ULONG_PTR)a, L"Keys", WS_OVERLAPPEDWINDOW,
                           CW_USEDEFAULT, CW_USEDEFAULT, 400, 180, NULL, NULL, me, NULL);
    if (!w) return 1;
    MSG msg;
    if (manual) {
        ShowWindow(w, SW_SHOW);
        while (GetMessageW(&msg, NULL, 0, 0) > 0) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        return 0;
    }
    static const unsigned values[] = {UNICODE_NOCHAR, 'q', 0x20ac, 0x1f600, 0xd800, 0x110000};
    for (unsigned i = 0; i < sizeof values / sizeof *values; ++i) {
        LRESULT r = SendMessageW(w, WM_UNICHAR, values[i], 0x401e0003);
        printf("return/%c/%x %lld\n", wide ? 'W' : 'A', values[i], (long long)r);
        while (PeekMessageW(&msg, w, WM_CHAR, WM_UNICHAR, PM_REMOVE)) DispatchMessageW(&msg);
    }
    DestroyWindow(w);
    return 0;
}

int main(int argc, char **argv)
{
    list("start");
    if (argc == 2 && !strcmp(argv[1], "--isolated")) return isolated();
    if (argc == 2 && !strcmp(argv[1], "--manual")) {
        manual = 1;
        return messages(1);
    }
    if (argc != 1) return 2;
    HKL h = GetKeyboardLayout(0);
    for (unsigned m = 0; m < 8; ++m)
        for (unsigned k = VK_NUMPAD0; k <= VK_DIVIDE; ++k) {
            stroke(h, k, m, 4, 4);
            stroke(h, k, m | 512, 4, 4);
        }
    return messages(1) || messages(0);
}
