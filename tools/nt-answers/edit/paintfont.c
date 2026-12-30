// SPDX-License-Identifier: MIT
/* 真机 edit/around 的 color font。按微软 WM_PRINTCLIENT、WM_CTLCOLOREDIT、
 * WM_SETFONT、EM_POSFROMCHAR 和 EM_CHARFROMPOS，比较头一遍和下一遍。
 * 只画进内存位图。库：-lgdi32 -luser32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum { width = 440, height = 100 };
static HWND edit;
static HFONT first, next;
static int change, nested, seen, inside, calls, failed;

/* 每遍另用一份 DC，问最右的黑点和调用者原先选的字体。 */
static int draw(void)
{
    BITMAPINFO info = { .bmiHeader = { .biSize = sizeof(BITMAPINFOHEADER), .biWidth = width,
        .biHeight = -height, .biPlanes = 1, .biBitCount = 32, .biCompression = BI_RGB } };
    void *bits = NULL;
    HDC dc = CreateCompatibleDC(NULL);
    HBITMAP bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &bits, NULL, 0);
    HGDIOBJ old = SelectObject(dc, bmp), font = GetCurrentObject(dc, OBJ_FONT);
    int right = -1;
    if (!dc || !bmp || !old || !bits || !font) failed = 1;
    else {
        memset(bits, 255, width * height * sizeof(DWORD));
        SendMessageW(edit, WM_PRINTCLIENT, (WPARAM)dc, PRF_CLIENT);
        GdiFlush();
        for (int y = 0; y < height; ++y)
            for (int x = right + 1; x < width; ++x)
                if (!(((DWORD *)bits)[y * width + x] & 0xffffff)) right = x;
        if (GetCurrentObject(dc, OBJ_FONT) != font || right < 0) failed = 1;
    }
    if (old) SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    return right;
}

static LRESULT CALLBACK parent(HWND hwnd, UINT msg, WPARAM w, LPARAM l)
{
    if (msg == WM_CTLCOLOREDIT && edit && (HWND)l == edit) {
        if (change) {
            change = 0;
            ++calls;
            seen = GetCurrentObject((HDC)w, OBJ_FONT) == first;
            SendMessageW(edit, WM_SETFONT, (WPARAM)next, FALSE);
            if (nested) inside = draw();
        }
        return (LRESULT)GetStockObject(WHITE_BRUSH);
    }
    return DefWindowProcW(hwnd, msg, w, l);
}

static int position(void)
{
    return (short)LOWORD(SendMessageW(edit, EM_POSFROMCHAR, 10, 0));
}

static int ask(HWND hwnd, int version, int multi, int mode)
{
    DWORD style = WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL | (multi ? ES_MULTILINE : 0);
    edit = CreateWindowW(L"EDIT", L"", style, 5, 5, width, height, hwnd, (HMENU)7, NULL, NULL);
    if (!edit) return 0;
    SendMessageW(edit, WM_SETFONT, (WPARAM)first, FALSE);
    SetWindowTextW(edit, mode == 2 ? L"hello big world\r\nhello again" : L"hello big world");
    int left = LOWORD(SendMessageW(edit, EM_GETMARGINS, 0, 0));
    int before = draw();
    calls = 0;
    inside = -1;
    nested = mode == 1;
    change = 1;
    int outer = draw();
    int margin = LOWORD(SendMessageW(edit, EM_GETMARGINS, 0, 0));
    int x = position();
    int hit = LOWORD(SendMessageW(edit, EM_CHARFROMPOS, 0, MAKELPARAM(x, 4)));
    int current = (HFONT)SendMessageW(edit, WM_GETFONT, 0, 0) == next;
    int after = draw();
    int again = position();
    printf("PaintFont/v%d_%d_%d old%d outer%d inner%d new%d x%d,%d hit%d left%d,%d seen%d current%d calls%d\n",
           version, multi, mode, before, outer, inside, after, x, again, hit, left, margin, seen, current, calls);
    return DestroyWindow(edit) && !failed && calls == 1;
}

static int six(void)
{
    static const char xml[] =
        "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">"
        "<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" "
        "version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/>"
        "</dependentAssembly></dependency></assembly>";
    WCHAR dir[MAX_PATH], path[MAX_PATH];
    ACTCTXW ctx = { .cbSize = sizeof(ctx), .lpSource = path };
    ULONG_PTR cookie;
    DWORD len = GetTempPathW(MAX_PATH, dir);
    if (!len || len >= MAX_PATH || !GetTempFileNameW(dir, L"efc", 0, path)) return 0;
    FILE *file = _wfopen(path, L"wb");
    if (!file) { DeleteFileW(path); return 0; }
    fputs(xml, file);
    fclose(file);
    HANDLE handle = CreateActCtxW(&ctx);
    DeleteFileW(path);
    if (handle == INVALID_HANDLE_VALUE) return 0;
    BOOL ok = ActivateActCtx(handle, &cookie);
    ReleaseActCtx(handle);
    return ok && LoadLibraryW(L"comctl32.dll") != NULL;
}

int main(void)
{
    WNDCLASSW c = { .lpfnWndProc = parent, .lpszClassName = L"PaintFont", .hInstance = GetModuleHandleW(NULL) };
    if (!RegisterClassW(&c)) return 1;
    HWND hwnd = CreateWindowW(c.lpszClassName, L"", WS_POPUP | WS_VISIBLE, 0, 0, 480, 160, NULL, NULL, c.hInstance, NULL);
    first = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New");
    next = CreateFontW(-24, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New");
    if (!hwnd || !first || !next) return 2;
    for (int v = 5; v <= 6; ++v) {
        if (v == 6 && !six()) return 3;
        for (int multi = 0; multi <= 1; ++multi)
            for (int mode = 0; mode <= 1 + multi; ++mode)
                if (!ask(hwnd, v, multi, mode)) return 4;
    }
    DestroyWindow(hwnd);
    DeleteObject(next);
    DeleteObject(first);
    return 0;
}
