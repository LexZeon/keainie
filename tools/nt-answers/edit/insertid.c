// SPDX-License-Identifier: MIT
/* 据 edit/nested 的 multi sendlimit 和 edit/around 的 multi full，
 * 问插字通知里销毁、马上重建同号窗口，剩下的通知带谁的句柄和编号。
 * 真机有的格子会崩，逐个传 0～47；底座可传 all。
 * 另传 replace 加 0～191 或 all，问删选区和粘贴超限时销毁，粘贴组会改剪贴板。 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static HWND original, replacement;
static int recording, seen, when, recreate, change_limit;

static LRESULT CALLBACK parent(HWND h, UINT msg, WPARAM w, LPARAM l)
{
    if (recording && msg == WM_COMMAND && l &&
        (HIWORD(w) == EN_UPDATE || HIWORD(w) == EN_CHANGE || HIWORD(w) == EN_MAXTEXT)) {
        HWND from = (HWND)l;
        printf(" %x/%u/%c%d", HIWORD(w), (unsigned)LOWORD(w),
               from == original ? 'A' : from == replacement ? 'B' : '?', !!IsWindow(from));
        if (from == original && ++seen == when) {
            if (change_limit)
                SendMessageW(original, EM_SETLIMITTEXT, change_limit, 0);
            if (recreate == 3)
                SetWindowLongPtrW(original, GWLP_ID, 91);
            BOOL gone = DestroyWindow(original);
            printf(" del%d", !!gone);
            if (gone && recreate) {
                replacement = CreateWindowW(L"EDIT", L"fresh", WS_CHILD | ES_MULTILINE,
                                             0, 0, 200, 60, h, (HMENU)73, NULL, NULL);
                printf(" new%d", !!replacement);
            }
        }
    }
    return DefWindowProcW(h, msg, w, l);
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

static int finish(void)
{
    WCHAR text[32] = {0};
    if (replacement) GetWindowTextW(replacement, text, ARRAYSIZE(text));
    printf(" alive%d fresh%d\n", !!IsWindow(original), !lstrcmpW(text, L"fresh"));
    if (replacement) DestroyWindow(replacement);
    if (IsWindow(original)) DestroyWindow(original);
    return 1;
}

static int ask(HWND h, int i)
{
    int op = i / 6 % 4;
    DWORD style = WS_CHILD | ES_MULTILINE | ES_AUTOHSCROLL;
    if (op != 3) style |= ES_AUTOVSCROLL;
    original = CreateWindowW(L"EDIT", op == 3 ? L"a\r\nb" : L"abcd", style,
                             0, 0, 200, op == 3 ? 36 : 90, h, (HMENU)73, NULL, NULL);
    if (!original) return 0;
    SendMessageW(original, WM_SETFONT, (WPARAM)GetStockObject(SYSTEM_FIXED_FONT), 0);
    SendMessageW(original, EM_SETSEL, 1, 1);
    if (op == 1 || op == 2) SendMessageW(original, EM_SETLIMITTEXT, 6, 0);
    replacement = NULL;
    seen = 0;
    when = i / 2 % 3 + 1;
    recreate = i % 2;
    printf("Insert/%d v%d op%d at%d new%d", i, i < 24 ? 5 : 6, op, when, recreate);
    fflush(stdout);
    recording = 1;
    if (op == 3) SendMessageW(original, WM_CHAR, '\r', 1);
    else SendMessageW(original, EM_REPLACESEL, op != 2, (LPARAM)L"XYZ");
    recording = 0;
    return finish();
}

/* 据 nested 的 send、sendlimit、sendfull、paste、undo、enter 和 line pastelimit。
 * 选中 abcd 中间两字，删完剩 ad，限长 2 就放不下，限长 4 能放两个字。 */
static int clipboard(HWND owner)
{
    static const WCHAR value[] = L"XYZ";
    HGLOBAL mem = GlobalAlloc(GMEM_MOVEABLE, sizeof value);
    void *data = mem ? GlobalLock(mem) : NULL;
    if (!data) {
        if (mem) GlobalFree(mem);
        return 0;
    }
    memcpy(data, value, sizeof value);
    GlobalUnlock(mem);
    if (OpenClipboard(owner)) {
        int ok = EmptyClipboard() && SetClipboardData(CF_UNICODETEXT, mem);
        CloseClipboard();
        if (ok) return 1;
    }
    GlobalFree(mem);
    return 0;
}

static int replace(HWND h, int i)
{
    enum { SEND, SHORT_SEND, FULL_SEND, PASTE, UNDO, ENTER, LINE_PASTE, LINE_FULL,
           LINE_SEND, CLEAR, FULL_PASTE, TYPE };
    static const char *const names[] = {
        "send", "sendlimit", "sendfull", "paste", "undo", "enter", "linepaste",
        "linefull", "linesend", "clear", "pastefull", "type"
    };
    int op = i / 8 % ARRAYSIZE(names);
    DWORD style = WS_CHILD | ES_AUTOHSCROLL;
    if (op < LINE_PASTE || op > LINE_SEND) style |= ES_MULTILINE | ES_AUTOVSCROLL;
    int full = op == FULL_SEND || op == LINE_FULL || op == FULL_PASTE;
    int paste = op == PASTE || op == LINE_PASTE || op == LINE_FULL || op == FULL_PASTE;
    if (paste && !clipboard(h)) return 0;
    original = CreateWindowW(L"EDIT", L"abcd", style, 0, 0, 200, 80, h, (HMENU)73, NULL, NULL);
    if (!original) return 0;
    SendMessageW(original, EM_SETSEL, 1, 3);
    if (op == UNDO) SendMessageW(original, WM_CHAR, 'Q', 1);
    if (full || op == SHORT_SEND || op == LINE_PASTE || op == LINE_SEND)
        SendMessageW(original, EM_SETLIMITTEXT, full ? 2 : 4, 0);
    replacement = NULL;
    seen = 0;
    when = i / 4 % 2 + 1;
    recreate = i % 4;
    change_limit = recreate == 2 ? (full ? 8 : 2) : 0;
    printf("Replace/%d v%d %s at%d mode%d", i, i < 96 ? 5 : 6, names[op], when, recreate);
    fflush(stdout);
    recording = 1;
    LRESULT r;
    if (paste) r = SendMessageW(original, WM_PASTE, 0, 0);
    else if (op == UNDO) r = SendMessageW(original, EM_UNDO, 0, 0);
    else if (op == ENTER || op == TYPE) r = SendMessageW(original, WM_CHAR, op == ENTER ? '\r' : 'Q', 1);
    else if (op == CLEAR) r = SendMessageW(original, WM_CLEAR, 0, 0);
    else r = SendMessageW(original, EM_REPLACESEL, TRUE, (LPARAM)L"XYZ");
    recording = 0;
    printf(" =%d", (int)r);
    return finish();
}

int main(int argc, char **argv)
{
    int replacing = argc == 3 && !strcmp(argv[1], "replace");
    if (!replacing && argc != 2) return 1;
    int count = replacing ? 192 : 48;
    const char *arg = argv[argc - 1];
    char *end;
    long n = strtol(arg, &end, 10);
    int all = !strcmp(arg, "all");
    if (!all && (*end || end == arg || n < 0 || n >= count)) return 1;
    SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS);
    WNDCLASSW wc = { .lpfnWndProc = parent, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"InsertID" };
    if (!RegisterClassW(&wc)) return 2;
    HWND h = CreateWindowW(wc.lpszClassName, L"", WS_POPUP, 0, 0, 400, 200, NULL, NULL, wc.hInstance, NULL);
    if (!h) return 3;
    for (int i = 0; i < count; ++i) {
        if (i == count / 2 && (all || n >= count / 2) && !six()) return 4;
        if ((all || i == n) && !(replacing ? replace(h, i) : ask(h, i))) return 5;
    }
    DestroyWindow(h);
    return 0;
}
