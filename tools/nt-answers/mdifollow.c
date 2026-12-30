// SPDX-License-Identifier: MIT
/* 接 ansiold.c 的 Mdi。文档 WM_MDICREATE、WM_NOTIFYFORMAT、SetWindowLongPtr、
 * IsWindowUnicode。每轮重建客户窗口，分清前一次还原、这一次安装、这一次转交的影响。
 * 库 -luser32。 */
#include <windows.h>
#include <stdio.h>

static WNDPROC saved;
static BOOL via_w;

static LRESULT CALLBACK pass(HWND h, UINT m, WPARAM w, LPARAM l)
{
    return via_w ? CallWindowProcW(saved, h, m, w, l) : CallWindowProcA(saved, h, m, w, l);
}

static LONG_PTR put(HWND h, BOOL wide, WNDPROC proc)
{
    return wide ? SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)proc)
                : SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)proc);
}

static LRESULT CALLBACK child(HWND h, UINT m, WPARAM w, LPARAM l)
{
    return DefMDIChildProcA(h, m, w, l);
}

int main(void)
{
    WNDCLASSA c = {0};
    c.lpszClassName = "MdiFollow";
    c.lpfnWndProc = child;
    c.hInstance = GetModuleHandleW(NULL);
    if (!RegisterClassA(&c)) return 1;
    HWND frame = CreateWindowA("Static", "", WS_OVERLAPPEDWINDOW, 0, 0, 600, 500, NULL, NULL, c.hInstance, NULL);
    if (!frame) return 2;
    for (int wide = 0; wide < 2; ++wide)
    for (int before = -1; before < 2; ++before)
    for (int sub = 0; sub < 2; ++sub)
    for (int via = 0; via < 2; ++via) {
        CLIENTCREATESTRUCT cc = {NULL, 100};
        HWND client = wide
            ? CreateWindowW(L"MDICLIENT", L"", WS_CHILD | WS_VISIBLE, 0, 0, 500, 400, frame, (HMENU)1, c.hInstance, &cc)
            : CreateWindowA("MDICLIENT", "", WS_CHILD | WS_VISIBLE, 0, 0, 500, 400, frame, (HMENU)1, c.hInstance, &cc);
        if (!client) return 3;
        if (before >= 0) {
            via_w = before;
            saved = (WNDPROC)put(client, before, pass);
            if (!saved || !put(client, before, saved)) return 4;
        }
        int initial = IsWindowUnicode(client);
        via_w = via;
        saved = (WNDPROC)put(client, sub, pass);
        if (!saved) return 5;
        MDICREATESTRUCTA cs = {c.lpszClassName, "title", c.hInstance, 0, 0, 300, 350, 0, 7};
        HWND h = (HWND)SendMessageA(client, WM_MDICREATE, 0, (LPARAM)&cs);
        printf("MdiFollow/%d_%d_%d_%d initial %d now %d made %d format %ld\n", wide, before, sub, via,
               initial, IsWindowUnicode(client), !!h, h ? (long)SendMessageA(h, WM_NOTIFYFORMAT, (WPARAM)h, NF_QUERY) : -1);
        if (h) SendMessageA(client, WM_MDIDESTROY, (WPARAM)h, 0);
        if (!put(client, sub, saved)) return 6;
        DestroyWindow(client);
    }
    DestroyWindow(frame);
    return 0;
}
