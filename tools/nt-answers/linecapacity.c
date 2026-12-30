// SPDX-License-Identifier: MIT
/* 据 EM_GETLINE、CallWindowProcA。ansimap 的 7fff 和 8000 之间换了规则。
 * W 调 A 时问各代码页的自定义过程能用几个字节，临界值以上是否回绕。
 * 只写一个 ASCII 字符。库 -luser32。 */
#include <windows.h>
#include <stdio.h>

static WORD room;
static unsigned calls;
static WORD data[65536];

static LRESULT CALLBACK narrow(HWND hwnd, UINT msg, WPARAM w, LPARAM l)
{
    if (msg != EM_GETLINE) return DefWindowProcA(hwnd, msg, w, l);
    ++calls;
    room = *(WORD *)l;
    if (!room) return 0;
    *(char *)l = 'a';
    return 1;
}

int main(void)
{
    static const WORD sizes[] = {0, 1, 2, 3, 31, 100, 0x3fff, 0x4000, 0x7ffe, 0x7fff, 0x8000, 0x8001, 0xfffe, 0xffff};
    WNDCLASSA c = {0};
    c.lpszClassName = "LineCapacity";
    c.lpfnWndProc = narrow;
    c.hInstance = GetModuleHandleW(NULL);
    if (!RegisterClassA(&c)) return 1;
    HWND h = CreateWindowA(c.lpszClassName, "", WS_POPUP, 0, 0, 100, 60, NULL, NULL, c.hInstance, NULL);
    if (!h) return 2;
    for (unsigned i = 0; i < sizeof(sizes) / sizeof(sizes[0]); ++i) {
        calls = room = 0;
        data[0] = sizes[i];
        data[1] = 0x2323;
        LRESULT n = SendMessageW(h, EM_GETLINE, 0, (LPARAM)data);
        printf("Room/%u_%x calls %u room %x result %ld first %x %x\n",
               GetACP(), sizes[i], calls, room, (long)n, data[0], data[1]);
    }
    DestroyWindow(h);
    return 0;
}
