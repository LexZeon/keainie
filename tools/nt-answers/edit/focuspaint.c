// SPDX-License-Identifier: MIT
/* 接真 Windows edit/around.c 的 focuscolor。按微软 WM_CTLCOLOREDIT、WM_CTLCOLORSTATIC、
 * EN_SETFOCUS 和 GetGUIThreadInfo，问颜色回调和通知各在何时，回调里换焦点、销毁又怎样。
 * 只看本线程和本题的窗口。库 -luser32 -lgdi32。 */
#include <windows.h>
#include <stdio.h>

static HWND parent, edit, other;
static HBRUSH brush;
static WNDPROC original;
static int watching, action, colors, paints, failures;
static const COLORREF marker = RGB(73, 127, 173);

static char who(HWND w)
{
    return !w ? '-' : w == edit ? 'e' : w == other ? 'o' : w == parent ? 'p' : '?';
}

static void state(const char *name)
{
    GUITHREADINFO info = { .cbSize = sizeof(info) };
    DWORD a = 0, b = 0;
    int painted = -1;
    if (!GetGUIThreadInfo(GetCurrentThreadId(), &info)) failures++;
    if (IsWindow(edit))
    {
        HDC dc = GetDC(edit);
        if (dc)
        {
            COLORREF pixel = GetPixel(dc, 135, 12);
            if (pixel != CLR_INVALID) painted = pixel == marker;
            ReleaseDC(edit, dc);
        }
        SendMessageW(edit, EM_GETSEL, (WPARAM)&a, (LPARAM)&b);
    }
    printf(" %s=%c%c,%d,%lu-%lu,%d", name, who(info.hwndFocus), who(info.hwndCaret),
           IsWindow(edit), a, b, painted);
}

static LRESULT CALLBACK child(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (watching && m == WM_PAINT) { paints++; printf(" paint"); }
    return CallWindowProcW(original, w, m, wp, lp);
}

static LRESULT CALLBACK window(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (watching && (HWND)lp == edit)
    {
        if (m == WM_COMMAND)
        {
            if (HIWORD(wp) == EN_SETFOCUS) state("set");
            else if (HIWORD(wp) == EN_KILLFOCUS) state("kill");
            else printf(" cmd%x", HIWORD(wp));
        }
        if (m == WM_CTLCOLOREDIT || m == WM_CTLCOLORSTATIC)
        {
            state(m == WM_CTLCOLOREDIT ? "edit" : "static");
            if (!colors++)
            {
                switch (action)
                {
                case 1: SetFocus(other); break;
                case 2: SetFocus(other); SetFocus(edit); break;
                case 3:
                    SetWindowTextW(edit, L"replaced");
                    SendMessageW(edit, EM_SETSEL, 5, 1);
                    SendMessageW(edit, WM_SETFONT, (WPARAM)GetStockObject(SYSTEM_FONT), FALSE);
                    break;
                case 4: DestroyWindow(edit); break;
                }
            }
            return (LRESULT)brush;
        }
    }
    return DefWindowProcW(w, m, wp, lp);
}

static int run(const char *version)
{
    static const char *const names[] = { "plain", "other", "back", "change", "destroy",
                                         "readonly", "hidden", "multi", "border", "empty" };
    for (action = 0; action < (int)(sizeof(names) / sizeof(names[0])); action++)
    {
        DWORD style = WS_CHILD | ES_AUTOHSCROLL;
        if (action != 6) style |= WS_VISIBLE;
        if (action == 5) style |= ES_READONLY;
        if (action == 7) style |= ES_MULTILINE;
        if (action == 8) style |= WS_BORDER;
        SetFocus(parent);
        edit = CreateWindowW(L"EDIT", action == 9 ? L"" : L"abc", style, 8, 8, 160, 40,
                             parent, (HMENU)7, NULL, NULL);
        if (!edit) return 1;
        original = (WNDPROC)SetWindowLongPtrW(edit, GWLP_WNDPROC, (LONG_PTR)child);
        if (!original) return 1;
        UpdateWindow(edit);
        printf("%s %s", version, names[action]);
        state("start");
        colors = paints = 0;
        watching = 1;
        SetFocus(edit);
        watching = 0;
        state("end");
        printf(" colors=%d paints=%d\n", colors, paints);
        if (IsWindow(edit)) DestroyWindow(edit);
    }
    return failures != 0;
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
    if (!len || len >= MAX_PATH || !GetTempFileNameW(dir, L"efp", 0, path)) return 0;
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
    WNDCLASSW cls = { .lpfnWndProc = window, .lpszClassName = L"FocusPaint" };
    setvbuf(stdout, NULL, _IONBF, 0);
    if (!RegisterClassW(&cls)) return 1;
    parent = CreateWindowW(cls.lpszClassName, L"", WS_POPUP | WS_VISIBLE, 0, 0, 360, 90, NULL, NULL, NULL, NULL);
    if (!parent) return 1;
    other = CreateWindowW(L"EDIT", L"other", WS_CHILD | WS_VISIBLE, 180, 8, 160, 40, parent, NULL, NULL, NULL);
    brush = CreateSolidBrush(marker);
    if (!other || !brush || run("v5") || !six() || run("v6")) return 1;
    DestroyWindow(parent);
    DeleteObject(brush);
    return 0;
}
