/* SPDX-License-Identifier: MIT
 * Mac 的程序来读 Windows 程序放的剪贴板（clipmac.sh 跑它，clipmac/read.m 是读的那一边）。第一个参数：
 * - bad：CF_TEXT 里有换不了的字节，一个代码页放一回，标准输入来一行换下一回；
 * - slow：说好要了才给，主人取了信、做一份要 5 秒；
 * - busy：说好要了才给，主人先忙 7 秒不收消息；
 * - own：同上，忙 4 秒，忙完了还没收消息就自己来要；
 * - quit：主人是另一个看不见的窗口，不理 WM_CLOSE，主窗口关了、消息循环完了才毁它。
 * 收到 WM_RENDERFORMAT、WM_RENDERALLFORMATS 打一行，放好了打一行 ready */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HWND top, owner;
static int slow;

static HGLOBAL bytes(const void *data, size_t size)
{
    HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE, size);
    memcpy(GlobalLock(h), data, size);
    GlobalUnlock(h);
    return h;
}

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_RENDERFORMAT) {
        printf("render %d\n", (int)wp);
        Sleep(slow);
        SetClipboardData((UINT)wp, bytes("kept", 5));
        return 0;
    }
    if (m == WM_RENDERALLFORMATS) {
        printf("render all\n");
        if (OpenClipboard(w)) {
            SetClipboardData(CF_TEXT, bytes("kept", 5));
            CloseClipboard();
        }
        return 0;
    }
    if (m == WM_CLOSE && w == owner) return 0;
    if (m == WM_DESTROY && w == top) PostQuitMessage(0);
    return DefWindowProcA(w, m, wp, lp);
}

int main(int argc, char **argv)
{
    /* 第 0 个是语言，后面是字 */
    static const struct { LCID language; const char *text; } bad[] = {
        {0x0804, "\xd6\xd0\xff\xce\xc4\xd6"}, {0x0411, "\x82\xa0\xfd\x82 z"}, {0x0412, "\xb0\xa1\xff z\xb0"}, {0x0404, "\xa4\xa4\xff z\xa4"},
        {0x0409, "c\xe9\x81\x8d\x8f\x90\x9d"},  {0x0408, "\xe1\xaa\xd2\xff"},   {0x041e, "\xa1\xdb\xff"},
    };
    const char *mode = argc > 1 ? argv[1] : "";
    WNDCLASSA wc;
    char line[16];
    size_t i;
    MSG m;

    setvbuf(stdout, NULL, _IONBF, 0);
    memset(&wc, 0, sizeof wc);
    wc.lpfnWndProc = proc, wc.lpszClassName = "clipmac", wc.hInstance = GetModuleHandleA(NULL);
    RegisterClassA(&wc);
    top = CreateWindowA("clipmac", "main", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 50, 50, 300, 200, NULL, NULL, NULL, NULL);
    owner = CreateWindowA("clipmac", "owner", WS_POPUP, 0, 0, 10, 10, NULL, NULL, NULL, NULL);
    if (!strcmp(mode, "bad")) {
        for (i = 0; i < sizeof bad / sizeof *bad; i++) {
            OpenClipboard(owner);
            EmptyClipboard();
            SetClipboardData(CF_LOCALE, bytes(&bad[i].language, 4));
            SetClipboardData(CF_TEXT, bytes(bad[i].text, strlen(bad[i].text) + 1));
            CloseClipboard();
            printf("ready %04lx\n", (unsigned long)bad[i].language);
            if (!fgets(line, sizeof line, stdin)) break;
        }
        return 0;
    }
    OpenClipboard(owner);
    EmptyClipboard();
    SetClipboardData(CF_TEXT, NULL);
    CloseClipboard();
    printf("ready\n");
    slow = !strcmp(mode, "slow") ? 5000 : 0;
    if (!strcmp(mode, "busy")) Sleep(7000);
    if (!strcmp(mode, "own")) {
        Sleep(4000);
        OpenClipboard(owner);
        printf("own %d\n", GetClipboardData(CF_TEXT) != NULL);
        CloseClipboard();
        return 0;
    }
    if (strcmp(mode, "quit")) SetTimer(top, 1, 20000, NULL);
    while (GetMessageA(&m, NULL, 0, 0) > 0) {
        if (m.message == WM_TIMER) break;
        DispatchMessageA(&m);
    }
    DestroyWindow(owner);
    printf("gone\n");
    return 0;
}
