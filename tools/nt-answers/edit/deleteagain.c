// SPDX-License-Identifier: MIT
/* 真机 edit/nested 的 line delscroll：按 Delete 后，父窗口在更新或改变时
 * 重选。问滚动位置、原先有选区、连续重选、只读、换字和再次通知中销毁。
 * 传 all 或单格编号。另传 vertical 问多行框撤销删字时的竖滚。 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static HWND edit;
static int action, when, seen, active, busy, vertical;

static void state(void)
{
    WCHAR t[64] = {0};
    DWORD start = 0, end = 0;
    if (!IsWindow(edit)) { printf(" gone"); return; }
    GetWindowTextW(edit, t, ARRAYSIZE(t));
    SendMessageW(edit, EM_GETSEL, (WPARAM)&start, (LPARAM)&end);
    if (vertical) {
        for (int i = 0; t[i]; ++i) if (t[i] == '\r' || t[i] == '\n') t[i] = '.';
        printf(" y%d", (int)SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0));
    }
    printf(" %ls/%lu,%lu/u%d", t, start, end, !!SendMessageW(edit, EM_CANUNDO, 0, 0));
}

static LRESULT CALLBACK parent(HWND h, UINT msg, WPARAM w, LPARAM l)
{
    if (active && msg == WM_COMMAND && (HWND)l == edit) {
        UINT code = HIWORD(w);
        int scroll = code == EN_HSCROLL || code == EN_VSCROLL;
        if (code != EN_UPDATE && code != EN_CHANGE && !(vertical && scroll))
            return DefWindowProcW(h, msg, w, l);
        printf(" %s%x", busy ? "+" : "", code);
        state();
        if (busy || scroll) return 0;
        ++seen;
        busy = 1;
        if (vertical) {
            if (seen == when) SendMessageW(edit, EM_UNDO, 0, 0);
        } else if (seen == when) {
            if (action == 4) SetWindowTextW(edit, L"replacement");
            SendMessageW(edit, EM_SETSEL, action == 1 ? 3 : 4, action == 1 ? 5 : 1);
            if (action == 3) SendMessageW(edit, EM_SETREADONLY, TRUE, 0);
        } else if (seen == when + 2) {
            if (action == 2) SendMessageW(edit, EM_SETSEL, 1, 3);
            if (action == 5) printf(" destroy%d", !!DestroyWindow(edit));
        }
        busy = 0;
        return 0;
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

enum { PER_VERSION = 4 * 2 * 2 * 6 };

static int ask(HWND h, int i, int version)
{
    int view = i / 24 % 4, selected = i / 12 % 2;
    DWORD style = WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL;
    const WCHAR *text = L"abcdefghijklmno";
    if (vertical) {
        style |= ES_MULTILINE | ES_AUTOVSCROLL;
        text = L"abcdefghijklmno\r\nb\r\nc\r\nd\r\nabcdefghijklmno";
        view = i / 4 % 2;
        selected = i / 2 % 2;
    }
    int pos = view == 3 ? 12 : 3;
    when = (vertical ? i : i / 6) % 2 + 1;
    action = vertical ? 6 : i % 6;
    edit = CreateWindowW(L"EDIT", text, style, 0, 0, view ? 60 : 300, vertical ? 40 : 24,
                         h, (HMENU)7, NULL, NULL);
    if (!edit) return 0;
    SendMessageW(edit, WM_SETFONT, (WPARAM)GetStockObject(SYSTEM_FIXED_FONT), 0);
    SendMessageW(edit, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN, 0);
    if (vertical || view >= 2) {
        int target = vertical ? lstrlenW(text) - 1 : 14;
        SendMessageW(edit, EM_SETSEL, target, target);
        SendMessageW(edit, EM_SCROLLCARET, 0, 0);
    }
    SendMessageW(edit, EM_SETSEL, pos, pos + selected * 2);
    printf("%s/%d v%d view%d sel%d at%d act%d x%d,%d", vertical ? "Vert" : "Del", i, version,
           view, selected, when, action, (short)SendMessageW(edit, EM_POSFROMCHAR, 0, 0),
           (short)SendMessageW(edit, EM_POSFROMCHAR, pos, 0));
    fflush(stdout);
    seen = 0;
    active = 1;
    LRESULT result = SendMessageW(edit, WM_KEYDOWN, VK_DELETE, 1);
    active = 0;
    printf(" =%d", (int)result);
    state();
    for (int j = 0; j < 2 && IsWindow(edit); ++j) {
        printf(" undo%d", (int)SendMessageW(edit, EM_UNDO, 0, 0));
        state();
    }
    puts("");
    if (IsWindow(edit)) DestroyWindow(edit);
    return 1;
}

int main(int argc, char **argv)
{
    if (argc != 2) return 1;
    char *end;
    long n = strtol(argv[1], &end, 10);
    int all = !strcmp(argv[1], "all");
    vertical = !strcmp(argv[1], "vertical");
    if (!all && !vertical && (*end || end == argv[1] || n < 0 || n >= 2 * PER_VERSION)) return 1;
    SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS);
    WNDCLASSW wc = { .lpfnWndProc = parent, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"DeleteAgain" };
    if (!RegisterClassW(&wc)) return 2;
    HWND h = CreateWindowW(wc.lpszClassName, L"", WS_POPUP | WS_VISIBLE, 0, 0, 400, 200, NULL, NULL, wc.hInstance, NULL);
    if (!h) return 3;
    int count = vertical ? 8 : PER_VERSION;
    for (int i = 0; i < 2 * count; ++i) {
        if (i == count && (vertical || all || n >= count) && !six()) return 4;
        if ((vertical || all || i == n) && !ask(h, i, 5 + i / count)) return 5;
    }
    DestroyWindow(h);
    return 0;
}
