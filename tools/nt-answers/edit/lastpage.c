// SPDX-License-Identifier: MIT
/* 真机 edit/nested 的 multi scrollcaret、linescroll 1 clear5 只记通知和选区。
 * 问删行前后 EM_GETFIRSTVISIBLELINE，回调再改字、重选或销毁。
 * keys 接 edit/scroll 的 multi_none，分开记每步的选区、文字和插入符。 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static HWND edit, fresh;
static HFONT font;
static int active, pending, mode;
enum { per_version = 4 * 5 * 6 };

static void state(HWND e)
{
    DWORD a = 0, b = 0;
    if (!IsWindow(e)) { printf(" gone"); return; }
    SendMessageW(e, EM_GETSEL, (WPARAM)&a, (LPARAM)&b);
    printf(" y%d,n%d,l%d,%lu-%lu", (int)SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0),
           (int)SendMessageW(e, EM_GETLINECOUNT, 0, 0), GetWindowTextLengthW(e), a, b);
}

static void text(HWND e)
{
    WCHAR t[96] = {0};
    GetWindowTextW(e, t, ARRAYSIZE(t));
    for (int i = 0; t[i]; ++i) if (t[i] == '\r' || t[i] == '\n') t[i] = '.';
    printf(" [%ls]", t);
}

static HWND make(HWND h, int width, int height, DWORD flags)
{
    HWND e = CreateWindowW(L"EDIT", L"", WS_CHILD | WS_VISIBLE | ES_MULTILINE | ES_AUTOHSCROLL | flags,
                           10, 10, width, height, h, (HMENU)7, NULL, NULL);
    if (e) {
        SendMessageW(e, WM_SETFONT, (WPARAM)font, 0);
        SendMessageW(e, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN, 0);
    }
    return e;
}

static LRESULT CALLBACK parent(HWND h, UINT msg, WPARAM w, LPARAM l)
{
    UINT code = HIWORD(w);
    if (active && msg == WM_COMMAND && (HWND)l == edit &&
        (code == EN_UPDATE || code == EN_CHANGE || code == EN_VSCROLL || code == EN_HSCROLL)) {
        printf(" %x", code);
        state(edit);
        if (code != EN_VSCROLL || !pending) return 0;
        pending = 0;
        fflush(stdout);
        switch (mode) {
        case 1: SendMessageW(edit, EM_SETSEL, 900, 900); break;
        case 2: SetWindowTextW(edit, L"new"); break;
        case 3:
            SendMessageW(edit, EM_SETSEL, 0, 5);
            SendMessageW(edit, WM_CLEAR, 0, 0);
            break;
        case 4: SendMessageW(edit, EM_UNDO, 0, 0); break;
        case 5:
            if (DestroyWindow(edit)) {
                fresh = make(h, 300, 44, ES_AUTOVSCROLL);
                if (fresh) SetWindowTextW(fresh, L"fresh");
            }
            break;
        }
        printf(" .");
        return 0;
    }
    return DefWindowProcW(h, msg, w, l);
}

static int ask(HWND h, int i)
{
    static const int ends[] = {3, 5, 17, 32, 32};
    int view = i / 30 % 4, cut = i / 6 % 5;
    mode = i % 6;
    edit = make(h, 300, 44, ES_AUTOVSCROLL | (view == 3 ? WS_VSCROLL : 0));
    if (!edit || !SetWindowTextW(edit, L"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix")) return 0;
    if (view < 2) SendMessageW(edit, EM_LINESCROLL, 0, view + 2);
    else {
        SendMessageW(edit, EM_SETSEL, 900, 900);
        SendMessageW(edit, EM_SCROLLCARET, 0, 0);
    }
    SendMessageW(edit, EM_SETSEL, cut == 4 ? 27 : 0, ends[cut]);
    printf("Page/%d v%d view%d cut%d mode%d", i, 5 + i / per_version, view, cut, mode);
    state(edit);
    fflush(stdout);
    active = pending = 1;
    SendMessageW(edit, WM_CLEAR, 0, 0);
    active = 0;
    printf(" =");
    state(edit);
    if (IsWindow(edit)) {
        text(edit);
        SendMessageW(edit, EM_UNDO, 0, 0);
        printf(" undo");
        state(edit);
        text(edit);
        DestroyWindow(edit);
    } else if (fresh) {
        printf(" new");
        state(fresh);
        text(fresh);
        DestroyWindow(fresh);
        fresh = NULL;
    } else return 0;
    puts("");
    return 1;
}

static int keys(HWND h, int version)
{
    for (int scroll = 0; scroll < 2; ++scroll)
    for (int down = 2; down <= 5; ++down) {
        HWND e = make(h, 46, 50, scroll ? ES_AUTOVSCROLL : 0);
        if (!e || !SetWindowTextW(e, L"abcdefghij klmn opqr stuv\r\n1\r\n2\r\n3\r\n4\r\n5 and a long line at the end")) return 0;
        SetFocus(e);
        if (GetFocus() != e) return 0;
        SendMessageW(e, WM_KEYDOWN, VK_END, 1);
        SendMessageW(e, WM_KEYDOWN, VK_HOME, 1);
        for (int j = 0; j < down + 4; ++j) {
            POINT c;
            if (j <= down) SendMessageW(e, WM_KEYDOWN, j == down ? VK_END : VK_DOWN, 1);
            else SendMessageW(e, WM_CHAR, VK_BACK, 1);
            if (!GetCaretPos(&c)) return 0;
            printf("Keys/v%d_%d_%d_%d %ld,%ld", version, scroll, down, j, c.x, c.y);
            state(e);
            text(e);
            puts("");
        }
        DestroyWindow(e);
    }
    return 1;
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
    int key = !strcmp(argv[1], "keys"), all = !strcmp(argv[1], "all");
    char *end;
    long which = strtol(argv[1], &end, 10);
    if (!key && !all && (*end || end == argv[1] || which < 0 || which >= 2 * per_version)) return 1;
    SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS);
    WNDCLASSW wc = { .lpfnWndProc = parent, .lpszClassName = L"PageTest", .hInstance = GetModuleHandleW(NULL) };
    if (!RegisterClassW(&wc)) return 2;
    HWND h = CreateWindowW(wc.lpszClassName, L"", WS_POPUP | WS_VISIBLE, 0, 0, 500, 400, NULL, NULL, wc.hInstance, NULL);
    font = CreateFontW(-13, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New");
    if (!h || !font) return 3;
    for (int v = 0; v < 2; ++v) {
        if (!all && !key && which / per_version != v) continue;
        if (v && !six()) return 4;
        if (key) {
            if (!keys(h, v + 5)) return 5;
        } else {
            for (int i = v * per_version; i < (v + 1) * per_version; ++i)
                if ((all || i == which) && !ask(h, i)) return 6;
        }
    }
    DestroyWindow(h);
    DeleteObject(font);
    return 0;
}
