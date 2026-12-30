// SPDX-License-Identifier: MIT
/* 接 edit/caret.c 的 single_auto。文档 EM_SETSEL、EM_SCROLLCARET、GetCaretPos。
 * 第 5 版隐藏单行框，分开问两条消息，取位置前不再发别的消息。库 -lgdi32。 */
#include <windows.h>
#include <stdio.h>

static void where(HWND e)
{
    POINT p = {-1, -1};
    BOOL got = GetCaretPos(&p);
    int left = (short)LOWORD(SendMessageW(e, EM_POSFROMCHAR, 0, 0));
    printf(" %d:%ld,%ld left%d", got, p.x, p.y, left);
}

int main(void)
{
    static const int positions[] = {5, 6, 7, 8, 12, 24, 8, 1};
    HWND p = CreateWindowW(L"Static", L"", WS_POPUP | WS_VISIBLE, 0, 0, 300, 180, NULL, NULL, NULL, NULL);
    HFONT f = CreateFontW(-13, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0,
                          NONANTIALIASED_QUALITY, 0, L"Courier New");
    if (!p || !f) return 1;
    for (int shown = 0; shown <= 1; ++shown)
    for (int width = 44; width <= 52; width += 2) {
        DWORD style = WS_CHILD | ES_AUTOHSCROLL | (shown ? WS_VISIBLE : 0);
        HWND e = CreateWindowW(L"Edit", L"", style, 10, 10, width, 40, p, NULL, NULL, NULL);
        if (!e) return 2;
        SendMessageW(e, WM_SETFONT, (WPARAM)f, 0);
        SendMessageW(e, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN, 0);
        SetWindowTextW(e, L"abcdefghij klmn opqr stuv");
        SetFocus(e);
        if (GetFocus() != e) return 3;
        for (unsigned i = 0; i < sizeof(positions) / sizeof(positions[0]); ++i) {
            int k = positions[i];
            printf("StepCaret/%d_%d_%u k%d before", shown, width, i, k);
            where(e);
            SendMessageW(e, EM_SETSEL, k, k);
            printf(" sel");
            where(e);
            SendMessageW(e, EM_SCROLLCARET, 0, 0);
            printf(" scroll");
            where(e);
            puts("");
        }
        DestroyWindow(e);
    }
    DeleteObject(f);
    DestroyWindow(p);
    return 0;
}
