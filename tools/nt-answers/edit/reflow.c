// SPDX-License-Identifier: MIT
/* 接真机 edit/sequence、ends、breakproc。按 EM_LINEINDEX、EM_GETLINE、
 * EM_LINEFROMCHAR 和 EditWordBreakProcW，问逐步插字和整串重设的折行差别。
 * 库 -lgdi32。 */
#include <windows.h>
#include <stdio.h>

static void snapshot(HWND e, const char *stage)
{
    WCHAR text[96];
    DWORD a, b;
    int n = (int)SendMessageW(e, EM_GETLINECOUNT, 0, 0);
    SendMessageW(e, EM_GETSEL, (WPARAM)&a, (LPARAM)&b);
    printf(" %s=%lu,%lu/%d", stage, a, b, n);
    for (int i = 0; i < n && i < 32; i++) {
        int at = (int)SendMessageW(e, EM_LINEINDEX, i, 0);
        int line = (int)SendMessageW(e, EM_LINEFROMCHAR, at, 0);
        text[0] = 96;
        int count = (int)SendMessageW(e, EM_GETLINE, i, (LPARAM)text);
        printf(" [%d:%d:", line, at);
        for (int j = 0; j < count && j < 96; j++)
            putchar(text[j] == '\r' ? 'R' : text[j] == '\n' ? 'N' : (int)text[j]);
        putchar(']');
    }
}

static HWND make(HWND p, HFONT font, DWORD flags, int width)
{
    RECT r = {0, 0, width, 300};
    HWND e = CreateWindowW(L"EDIT", L"", WS_CHILD | ES_MULTILINE | ES_AUTOVSCROLL | flags,
                           0, 0, 700, 500, p, NULL, NULL, NULL);
    if (!e) return NULL;
    SendMessageW(e, WM_SETFONT, (WPARAM)font, 0);
    SendMessageW(e, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN, 0);
    SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r);
    return e;
}

static int trace, change, calls;
static HWND replace;
static int replaced;
static int CALLBACK words(WCHAR *s, int at, int n, int action)
{
    int r = at;
    if (replace && action == WB_ISDELIMITER && !replaced) {
        replaced = 1;
        printf(" switch=%d/%d", at, n);
        SetWindowTextW(replace, L"ok");
        return 0;
    }
    if (replaced) printf(" later=%d/%d/%d", at, n, action);
    if (action == WB_ISDELIMITER) r = at >= 0 && at < n && s[at] == ' ';
    else if (action == WB_LEFT) {
        while (r > 0 && r <= n && s[r - 1] != ' ') --r;
        /* 让后半段的折点也取决于前半段插进去的字，另问一次整串重设。 */
        if (change && n > 5 && s[5] == 'x' && at > 14) r = at - 1;
    } else if (action == WB_RIGHT) {
        while (r >= 0 && r < n && s[r] != ' ') ++r;
        while (r >= 0 && r < n && s[r] == ' ') ++r;
    }
    if (trace && calls++ < 64) printf(" %d/%d=%d", at, action, r);
    return r;
}

static int ask(HWND p, HFONT f, int v)
{
    const WCHAR *prefix[] = {L"", L"abc", L"abc\r\n", L"abc\r\r\n", L"aa bb cccc"};
    for (int h = 0; h < 2; h++)
    for (int k = 0; k < 5; k++)
    for (int split = 0; split < 2; split++) {
        WCHAR whole[96];
        HWND e = make(p, f, h ? ES_AUTOHSCROLL : 0, 48);
        if (!e || !SetWindowTextW(e, prefix[k])) return 1;
        printf("End/%d_%d_%d_%d", v, h, k, split);
        SendMessageW(e, EM_SETSEL, lstrlenW(prefix[k]), -1);
        SendMessageW(e, EM_REPLACESEL, TRUE, (LPARAM)(split ? L"\n" : L"\nxy"));
        snapshot(e, "put");
        if (split) {
            SendMessageW(e, WM_CHAR, 'x', 1);
            SendMessageW(e, WM_CHAR, 'y', 1);
        }
        snapshot(e, "end");
        GetWindowTextW(e, whole, 96);
        SendMessageW(e, EM_UNDO, 0, 0);
        snapshot(e, "undo");
        SendMessageW(e, EM_UNDO, 0, 0);
        snapshot(e, "redo");
        SetWindowTextW(e, whole);
        snapshot(e, "set");
        puts("");
        DestroyWindow(e);
    }
    for (change = 0; change <= 1; change++)
    for (int width = 40; width <= 88; width += 24)
    for (int extra = 0; extra < 2; extra++) {
        WCHAR whole[96];
        HWND e = make(p, f, 0, width);
        if (!e) return 2;
        SendMessageW(e, EM_SETWORDBREAKPROC, 0, (LPARAM)words);
        SetWindowTextW(e, extra ? L"aaaa bbb cccccccccccccc dd ee\r\nfff ggg hhhhhhhhhhh"
                                : L"aaaa bbb cccccccccccccc dd ee");
        SendMessageW(e, EM_SETSEL, 5, 5);
        printf("Word/%d_%d_%d_%d", v, change, width, extra);
        calls = 0;
        trace = 1;
        SendMessageW(e, EM_REPLACESEL, FALSE, (LPARAM)L"x");
        trace = 0;
        snapshot(e, "insert");
        GetWindowTextW(e, whole, 96);
        SetWindowTextW(e, whole);
        snapshot(e, "set");
        puts("");
        DestroyWindow(e);
    }
    /* 在问分隔符时换成短文本。旧折点后续还会问几次？ */
    HWND e = make(p, f, 0, 40);
    if (!e) return 3;
    SendMessageW(e, EM_SETWORDBREAKPROC, 0, (LPARAM)words);
    SetWindowTextW(e, L"aaaa bbb cccccccccccccc dd ee");
    SendMessageW(e, EM_SETSEL, 5, 5);
    printf("Reset/%d", v);
    replace = e;
    SendMessageW(e, EM_REPLACESEL, FALSE, (LPARAM)L"x");
    replace = NULL;
    replaced = 0;
    snapshot(e, "after");
    puts("");
    DestroyWindow(e);
    return 0;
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
    HWND p = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 800, 600, NULL, NULL, NULL, NULL);
    HFONT f = CreateFontW(-13, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0,
                          NONANTIALIASED_QUALITY, 0, L"Courier New");
    if (!p || !f || ask(p, f, 5) || !six() || ask(p, f, 6)) return 1;
    DeleteObject(f);
    return !DestroyWindow(p);
}
