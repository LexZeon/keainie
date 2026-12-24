/* SPDX-License-Identifier: MIT
 * 用户复制以后点程序坞的「退出」：内容说好要了才给，主人是一个最后才销毁的、只收消息的窗口。程序收到 WM_CLOSE 先出消息循环，再收尾、
 * 销毁主人；主人这时收 WM_RENDERALLFORMATS（真 Windows 的 Window/clip_message_window_messages），把欠着的补上。别的程序接着粘得出来。
 * clipquit.sh 用。用法：clipquit.exe copy；clipquit.exe paste。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static void give(void)
{
    static const WCHAR words[] = {0x9000, 0x51fa, 0x4ee5, 0x540e, 0};
    HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE, sizeof(words));
    memcpy(GlobalLock(h), words, sizeof(words));
    GlobalUnlock(h);
    SetClipboardData(CF_UNICODETEXT, h);
}

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    switch (m) {
    case WM_RENDERFORMAT:
        give();
        return 0;
    case WM_RENDERALLFORMATS:
        printf("render_all\n");
        if (OpenClipboard(w)) {
            give();
            CloseClipboard();
        }
        return 0;
    case WM_CLOSE:
        printf("close\n");
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(w, m, wp, lp);
}

int main(int argc, char **argv)
{
    WNDCLASSW wc = {0};
    HWND owner;
    MSG msg;
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1 && !strcmp(argv[1], "paste")) {
        const WCHAR *p;
        HANDLE h;
        if (!OpenClipboard(NULL)) return 1;
        h = GetClipboardData(CF_UNICODETEXT);
        p = h ? GlobalLock(h) : NULL;
        printf("paste");
        for (; p && *p; p++) printf(" %04x", *p);
        printf("\n");
        CloseClipboard();
        return 0;
    }
    wc.lpfnWndProc = proc;
    wc.lpszClassName = L"clipquit";
    RegisterClassW(&wc);
    CreateWindowW(L"clipquit", L"main", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 200, 100, NULL, NULL, NULL, NULL);
    owner = CreateWindowW(L"clipquit", L"owner", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL);
    if (!OpenClipboard(owner)) return 1;
    EmptyClipboard();
    SetClipboardData(CF_UNICODETEXT, NULL);
    CloseClipboard();
    printf("ready\n");
    while (GetMessageW(&msg, NULL, 0, 0) > 0) DispatchMessageW(&msg);
    Sleep(300); /* 存配置这些收尾 */
    DestroyWindow(owner);
    return 0;
}
