// SPDX-License-Identifier: MIT
// 验收安装包用的小程序：安装包把它装下去，再看它开不开得了。
//   demo.exe                     开一个窗口，标题「捏捏演示 1.2.3」，按 Esc 或者点叉退出
//   demo.exe <文件>              窗口里写着文件里的头一行（文件关联、快捷方式带的参数走这里）
//   demo.exe /report <写到哪>    不开窗口：自己在哪、当前文件夹、命令行、几位，写进那个文件，退出码 7
//   demo.exe /say                往标准输出写一行，退出码 0
// 编：<x86_64|i686>-w64-mingw32-gcc -Os -s -municode -mwindows -o demo.exe app.c -lgdi32
#include <windows.h>
#include <shellapi.h>
#include <stdio.h>
#include <wchar.h>

static wchar_t line[400] = L"没有给文件";

static LRESULT CALLBACK window(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_PAINT) {
        PAINTSTRUCT p;
        HDC dc = BeginPaint(w, &p);
        RECT r;
        GetClientRect(w, &r);
        SetBkMode(dc, TRANSPARENT);
        SelectObject(dc, GetStockObject(DEFAULT_GUI_FONT));
        TextOutW(dc, 20, 20, L"installed and running", 21);
        TextOutW(dc, 20, 60, line, (int)wcslen(line));
        EndPaint(w, &p);
        return 0;
    }
    if (m == WM_KEYDOWN && a == VK_ESCAPE) DestroyWindow(w);
    if (m == WM_DESTROY) PostQuitMessage(0);
    return DefWindowProcW(w, m, a, b);
}

static void put(HANDLE f, const wchar_t *name, const wchar_t *text)
{
    char out[2400];
    int n = WideCharToMultiByte(CP_UTF8, 0, name, -1, out, 200, NULL, NULL) - 1;
    out[n++] = '\t';
    n += WideCharToMultiByte(CP_UTF8, 0, text, -1, out + n, 2000, NULL, NULL) - 1;
    out[n++] = '\n';
    DWORD wrote;
    WriteFile(f, out, n, &wrote, NULL);
}

int WINAPI wWinMain(HINSTANCE self, HINSTANCE none, PWSTR text, int show)
{
    int count;
    wchar_t **words = CommandLineToArgvW(GetCommandLineW(), &count), where[600];
    (void)none;
    if (count >= 2 && !wcscmp(words[1], L"/say")) {
        DWORD wrote;
        return !WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), "demo says hello\r\n", 17, &wrote, NULL);
    }
    if (count >= 3 && !wcscmp(words[1], L"/report")) {
        HANDLE f = CreateFileW(words[2], GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
        if (f == INVALID_HANDLE_VALUE) return 1;
        GetModuleFileNameW(NULL, where, 600);
        put(f, L"程序", where);
        GetCurrentDirectoryW(600, where);
        put(f, L"当前文件夹", where);
        put(f, L"参数", text);
        put(f, L"几位", sizeof(void *) == 8 ? L"64" : L"32");
        CloseHandle(f);
        return 7;
    }
    if (count >= 2) {
        HANDLE f = CreateFileW(words[1], GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
        char bytes[300];
        DWORD got = 0;
        if (f == INVALID_HANDLE_VALUE) wcscpy(line, L"文件打不开");
        else {
            ReadFile(f, bytes, sizeof bytes, &got, NULL);
            CloseHandle(f);
            for (DWORD i = 0; i < got; i++) if (bytes[i] == '\r' || bytes[i] == '\n') got = i;
            line[MultiByteToWideChar(CP_UTF8, 0, bytes, got, line, 399)] = 0;
        }
    }
    WNDCLASSW c = {0};
    c.lpfnWndProc = window;
    c.hInstance = self;
    c.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    c.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    c.lpszClassName = L"NieNieDemo";
    RegisterClassW(&c);
    HWND w = CreateWindowW(L"NieNieDemo", L"捏捏演示 1.2.3", WS_OVERLAPPEDWINDOW, 300, 200, 640, 300, NULL, NULL, self, NULL);
    ShowWindow(w, show);
    MSG m;
    while (GetMessageW(&m, NULL, 0, 0) > 0) {
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    return 0;
}
