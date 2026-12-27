/* SPDX-License-Identifier: MIT
 * 文档「DrawThemeParentBackgroundEx」：带边框的孩子，问整窗、客户区的原点和画的范围。
 * E 是擦，P 是画，C 是问刷子。画了但答 0、没画却答 1 分开问。库：-lgdi32 -luser32 */
#include <windows.h>
#include <uxtheme.h>
#include <stdio.h>

typedef HRESULT (WINAPI *draw_fn)(HWND, HDC, DWORD, const RECT *);
static char order[16];
static int mode, count;
static POINT origin;
static HWND child;

static LRESULT CALLBACK parent(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    HDC dc = (HDC)wp;
    if (count < 15 && (msg == WM_ERASEBKGND || msg == WM_PRINTCLIENT || msg == WM_CTLCOLORSTATIC)) {
        if (msg == WM_CTLCOLORSTATIC) {
            order[count++] = (HWND)lp == child ? 'C' : '?';
            return mode == 4 ? 0 : (LRESULT)GetStockObject(BLACK_BRUSH);
        }
        order[count++] = msg == WM_ERASEBKGND ? 'E' : 'P';
        GetViewportOrgEx(dc, &origin);
        if (mode == (msg == WM_ERASEBKGND ? 1 : 2)) PatBlt(dc, 0, 0, 200, 200, BLACKNESS);
        return mode == 3;
    }
    return DefWindowProcW(w, msg, wp, lp);
}

static BOOL six(void)
{
    static const char text[] = "<?xml version='1.0' encoding='UTF-8' standalone='yes'?><assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'><dependency><dependentAssembly><assemblyIdentity type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'/></dependentAssembly></dependency></assembly>";
    char dir[MAX_PATH], path[MAX_PATH];
    DWORD n = GetTempPathA(MAX_PATH, dir), written;
    ACTCTXA ctx = {.cbSize = sizeof(ctx)};
    ULONG_PTR cookie;
    if (!n || n >= MAX_PATH || !GetTempFileNameA(dir, "btn", 0, path)) return FALSE;
    HANDLE f = CreateFileA(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) { DeleteFileA(path); return FALSE; }
    WriteFile(f, text, sizeof(text) - 1, &written, NULL);
    CloseHandle(f);
    ctx.lpSource = path;
    HANDLE act = CreateActCtxA(&ctx);
    DeleteFileA(path);
    return act != INVALID_HANDLE_VALUE && ActivateActCtx(act, &cookie);
}

static int ask(int v)
{
    if (v) {
        if (!six()) return 1;
        BOOL (WINAPI *start)(void) = (BOOL (WINAPI *)(void))(void *)GetProcAddress(LoadLibraryW(L"comctl32.dll"), "InitCommonControls");
        if (start) start();
    }
    WNDCLASSW cls = {.lpfnWndProc = parent, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"ParentBG"};
    draw_fn draw = (draw_fn)(void *)GetProcAddress(LoadLibraryW(L"uxtheme.dll"), "DrawThemeParentBackgroundEx");
    printf("答 Parent/export\t%d\n", draw != NULL);
    if (!draw) return 0;
    RegisterClassW(&cls);
    HWND w = CreateWindowW(cls.lpszClassName, L"", WS_POPUP, 0, 0, 200, 200, NULL, NULL, cls.hInstance, NULL);
    child = CreateWindowW(L"Static", L"", WS_CHILD | WS_BORDER, 12, 15, 50, 50, w, NULL, NULL, NULL);
    HDC dc = CreateCompatibleDC(NULL);
    HBITMAP image = CreateBitmap(64, 64, 1, 32, NULL);
    HGDIOBJ before = SelectObject(dc, image);
    RECT r = {4, 5, 20, 22};
    for (mode = 0; mode < 5; ++mode) {
        for (DWORD flags = 0; flags < 8; flags++) {
            POINT after, offset = {12, 15};
            if (!(flags & DTPB_WINDOWDC)) {
                offset.x = offset.y = 0;
                MapWindowPoints(child, w, &offset, 1);
            }
            PatBlt(dc, 0, 0, 64, 64, WHITENESS);
            count = 0;
            HRESULT hr = draw(child, dc, flags, &r);
            order[count] = 0;
            GetViewportOrgEx(dc, &after);
            printf("答 Parent%s/%d/%lu\t%lx %s origin=%d restore=%d inside=%lx outside=%lx\n",
                   v ? "6" : "", mode, flags, (long)hr, order, origin.x == -offset.x && origin.y == -offset.y,
                   !after.x && !after.y && PtVisible(dc, 2, 2), GetPixel(dc, 6, 6), GetPixel(dc, 2, 2));
        }
    }
    /* 老的那个没有标志；不给范围的又怎样；没有父窗口的呢 */
    HRESULT (WINAPI *plain)(HWND, HDC, const RECT *) = (HRESULT (WINAPI *)(HWND, HDC, const RECT *))(void *)GetProcAddress(GetModuleHandleW(L"uxtheme.dll"), "DrawThemeParentBackground");
    for (int how = 0; how < 6; ++how) {
        POINT offset = {0, 0};
        MapWindowPoints(child, w, &offset, 1);
        if (how == 3) { offset.x = 12; offset.y = 15; }
        PatBlt(dc, 0, 0, 64, 64, WHITENESS);
        count = 0;
        mode = 1;
        origin.x = origin.y = 0;
        HRESULT hr = how == 0 ? plain(child, dc, &r) : how == 1 ? plain(child, dc, NULL) : how == 2 ? draw(child, dc, 0, NULL)
                   : how == 3 ? draw(child, dc, DTPB_WINDOWDC, NULL) : how == 4 ? plain(w, dc, &r) : draw(w, dc, 0, &r);
        order[count] = 0;
        printf("答 Parent%s/more/%d\t%lx %s %ld,%ld inside=%lx outside=%lx far=%lx\n", v ? "6" : "", how, (long)hr, order,
               count ? origin.x + offset.x : 0, count ? origin.y + offset.y : 0, GetPixel(dc, 6, 6), GetPixel(dc, 2, 2), GetPixel(dc, 60, 60));
    }
    SelectObject(dc, before);
    DeleteObject(image);
    DeleteDC(dc);
    DestroyWindow(w);
    return 0;
}

int main(void)
{
    /* 平常的程序问一遍，带第 6 版公共控件（有外观的程序都这样）的再问一遍 */
    if (ask(0) || ask(1)) return 1;
    puts("END");
    return 0;
}
