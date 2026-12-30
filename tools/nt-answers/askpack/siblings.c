// SPDX-License-Identifier: MIT
// 据 Window Styles、SetWindowPos 和 repaint 的 Order/*_only。三位从上到下，
// 旧卷已有父窗不裁时的 0、7 和父窗裁时的 7，补余下的组合。只量自建窗口。
#define main all_paints
#include "../repaint.c"
#undef main

int main(void)
{
    WNDCLASSW c = {0};
    c.lpfnWndProc = proc;
    c.hInstance = GetModuleHandleW(NULL);
    c.lpszClassName = L"Plain";
    if (!RegisterClassW(&c)) return 1;
    BITMAPINFO info = {0};
    info.bmiHeader.biSize = sizeof info.bmiHeader;
    info.bmiHeader.biWidth = wide;
    info.bmiHeader.biHeight = -tall;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    memory = CreateCompatibleDC(NULL);
    map = CreateDIBSection(memory, &info, DIB_RGB_COLORS, (void **)&bits, NULL, 0);
    if (!memory || !map || !bits) return 2;
    HGDIOBJ old = SelectObject(memory, map);
    if (!old || old == HGDI_ERROR) return 2;
    for (unsigned mask = 0; mask < 7; ++mask) {
        for (int clip = !mask; clip <= 1; ++clip) {
            DWORD parent = clip ? WS_CLIPCHILDREN : 0;
            UINT keep = SWP_NOMOVE | SWP_NOSIZE;
            char name[32];
            snprintf(name, sizeof name, "mixed_%u_bottom", mask);
            order(name, parent, mask, 0, -2, 0, 0, 0, 0, keep);
            snprintf(name, sizeof name, "mixed_%u_top", mask);
            order(name, parent, mask, 2, -1, 0, 0, 0, 0, keep);
        }
    }
    SelectObject(memory, old);
    DeleteObject(map);
    DeleteDC(memory);
    return 0;
}
