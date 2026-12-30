// SPDX-License-Identifier: MIT
// 照微软 Edit Controls、UpdateWindow。两份程序分别编，空的那份不引入 user32。
#include <windows.h>
#include <stdio.h>

int main(void)
{
#ifdef EDITOR
    HWND frame = CreateWindowW(L"STATIC", L"", WS_OVERLAPPEDWINDOW, 40, 40, 800, 600,
                               NULL, NULL, GetModuleHandleW(NULL), NULL);
    RECT r;
    if (!frame || !GetClientRect(frame, &r)) return 1;
    HWND edit = CreateWindowW(L"EDIT", L"abc\r\n123", WS_CHILD | WS_VISIBLE | ES_MULTILINE | WS_VSCROLL,
                              0, 0, r.right, r.bottom, frame, NULL, GetModuleHandleW(NULL), NULL);
    if (!edit || GetWindowTextLengthW(edit) != 8) return 2;
    ShowWindow(frame, SW_SHOW);
    UpdateWindow(frame);
    UpdateWindow(edit);
#endif
    puts("ready");
    fflush(stdout);
    for (int i = 0; i < 400; i++) {
#ifdef EDITOR
        MSG msg;
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
#endif
        if (GetFileAttributesW(L"done") != INVALID_FILE_ATTRIBUTES) return 0;
        Sleep(100);
    }
    return 3;
}
