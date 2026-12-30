// SPDX-License-Identifier: MIT
/* 真机 edit/nestedrandom 第 2 段 479 步：EN_MAXTEXT 里还能撤销。
 * 原题在这里重建了窗口。这里保留原框，再问两次撤销。传 all 或单格号。
 * 前五格照原来的三次插入，另五格只插最后一串。后两组改为放回三个字。 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static HWND edit;
static int active, note, full_path, mode;
enum { cases = 20 };

static void state(void)
{
    WCHAR text[80] = {0};
    DWORD start = 0, end = 0;
    GetWindowTextW(edit, text, ARRAYSIZE(text));
    SendMessageW(edit, EM_GETSEL, (WPARAM)&start, (LPARAM)&end);
    printf(" [");
    for (int i = 0; text[i]; ++i) {
        if (text[i] == '\r') printf("\\r");
        else if (text[i] == '\n') printf("\\n");
        else putchar((char)text[i]);
    }
    printf("]/%lu,%lu/u%d", start, end, !!SendMessageW(edit, EM_CANUNDO, 0, 0));
}

static LRESULT CALLBACK parent(HWND h, UINT msg, WPARAM w, LPARAM l)
{
    if (active && msg == WM_COMMAND && (HWND)l == edit) {
        UINT code = HIWORD(w);
        if (code != EN_UPDATE && code != EN_CHANGE && code != EN_MAXTEXT) return 0;
        printf(" %x", code);
        state();
        /* 第 0 次更新里插一串，在这串的改变里再插一串。外层删字的
         * 改变是第 5 次，最后一串在自己的更新里把限长降下来。 */
        int n = note++;
        if (full_path && n == 0)
            SendMessageW(edit, EM_REPLACESEL, FALSE, (LPARAM)L"zz\r\n\r\nz");
        if (full_path && n == 2)
            SendMessageW(edit, EM_REPLACESEL, TRUE, (LPARAM)L"q r s t");
        if (n == (full_path ? 5 : 1))
            SendMessageW(edit, EM_REPLACESEL, TRUE, (LPARAM)L"zz\r\n\r\nz");
        if (n == (full_path ? 6 : 2)) {
            int len = GetWindowTextLengthW(edit);
            int limit = mode == 0 ? len - 6 : mode == 1 ? len : mode == 2 ? len + 1 : mode == 3 ? len + 3 : len - 1;
            SendMessageW(edit, EM_SETLIMITTEXT, limit, 0);
        }
        if (code == EN_MAXTEXT && mode == 4) SendMessageW(edit, EM_EMPTYUNDOBUFFER, 0, 0);
        return 0;
    }
    return DefWindowProcW(h, msg, w, l);
}

static int ask(HWND h, int i)
{
    int ansi = i / cases == 1, wide = i % cases >= 10;
    DWORD style = WS_CHILD | WS_VISIBLE | ES_MULTILINE | ES_AUTOHSCROLL | ES_AUTOVSCROLL;
    edit = ansi ? CreateWindowA("EDIT", "", style, 5, 5, 200, 90, h, (HMENU)7, NULL, NULL)
                : CreateWindowW(L"EDIT", L"", style, 5, 5, 200, 90, h, (HMENU)7, NULL, NULL);
    if (!edit || !SetWindowTextW(edit, wide ? L"q abc s t" : L"q r s t")) return 0;
    SendMessageW(edit, EM_SETLIMITTEXT, 55, 0);
    SendMessageW(edit, EM_SETSEL, wide ? 5 : 3, 2);
    SendMessageW(edit, WM_CHAR, '\r', 1);
    SendMessageW(edit, EM_SETSEL, 14, 0);
    printf("UndoLimit/%d", i);
    state();
    full_path = i % 10 < 5;
    mode = i % 5;
    note = 0;
    active = 1;
    LRESULT ret = SendMessageW(edit, EM_UNDO, 0, 0);
    active = 0;
    printf(" end%d", (int)ret);
    state();
    SendMessageW(edit, EM_SETLIMITTEXT, 55, 0);
    for (int j = 0; j < 2; ++j) {
        printf(" undo%d", (int)SendMessageW(edit, EM_UNDO, 0, 0));
        state();
    }
    puts("");
    fflush(stdout);
    return DestroyWindow(edit);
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

int main(int argc, char **argv)
{
    if (argc != 2) return 1;
    char *end;
    long which = strtol(argv[1], &end, 10);
    int all = !strcmp(argv[1], "all");
    if (!all && (*end || end == argv[1] || which < 0 || which >= 3 * cases)) return 1;
    SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS);
    WNDCLASSW c = { .lpfnWndProc = parent, .lpszClassName = L"UndoLimit", .hInstance = GetModuleHandleW(NULL) };
    if (!RegisterClassW(&c)) return 2;
    HWND h = CreateWindowW(c.lpszClassName, L"", WS_POPUP | WS_VISIBLE, 0, 0, 400, 200, NULL, NULL, c.hInstance, NULL);
    if (!h) return 3;
    for (int i = 0; i < 3 * cases; ++i) {
        if (i == 2 * cases && (all || which >= i) && !six()) return 4;
        if ((all || i == which) && !ask(h, i)) return 5;
    }
    DestroyWindow(h);
    return 0;
}
