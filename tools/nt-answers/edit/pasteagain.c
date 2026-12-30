// SPDX-License-Identifier: MIT
/* 据 edit/nested 的 multi paste 1 copy、pastelimit 2 copy，问删字通知里
 * 复制较长的字、反选、再改选或再次复制时，哪一份进了正文和撤销记录。
 * 只在剪贴板为空、断开共享的一次性 Windows 桌面运行，参数 --isolated。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HWND edit;
static int action, when, seen;

static void show(const WCHAR *s)
{
    putchar('"');
    for (; *s; ++s) putchar(*s < 128 ? (int)*s : '?');
    putchar('"');
}

static void state(void)
{
    WCHAR text[80] = {0};
    DWORD a = 0, b = 0;
    GetWindowTextW(edit, text, ARRAYSIZE(text));
    SendMessageW(edit, EM_GETSEL, (WPARAM)&a, (LPARAM)&b);
    putchar(' ');
    show(text);
    printf("/%lu,%lu/%d", a, b, !!SendMessageW(edit, EM_CANUNDO, 0, 0));
}

static void copy(int start, int end)
{
    SendMessageW(edit, EM_SETSEL, start, end);
    SendMessageW(edit, WM_COPY, 0, 0);
    printf(" copy%d", GetOpenClipboardWindow() == edit);
}

static LRESULT CALLBACK parent(HWND h, UINT msg, WPARAM w, LPARAM l)
{
    if (when && msg == WM_COMMAND && (HWND)l == edit &&
        (HIWORD(w) == EN_UPDATE || HIWORD(w) == EN_CHANGE || HIWORD(w) == EN_MAXTEXT)) {
        printf(" %x/%d", HIWORD(w), GetOpenClipboardWindow() == edit);
        if (++seen == when) {
            switch (action) {
            case 0: copy(0, 2); break;
            case 1: copy(2, 0); break;
            case 2: copy(0, 5); break;
            case 3: copy(0, 5); SendMessageW(edit, EM_SETSEL, 7, 7); break;
            case 4: copy(0, 2); copy(7, 12); break;
            case 5: copy(1, 1); break;
            case 6: copy(0, 5); SendMessageW(edit, EM_SETLIMITTEXT, 14, 0); break;
            case 7: copy(0, 2); SetWindowTextW(edit, L"new"); break;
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

static int prepare(HWND h)
{
    HGLOBAL mem = GlobalAlloc(GMEM_MOVEABLE, sizeof(L"PST"));
    void *buf = mem ? GlobalLock(mem) : NULL;
    if (buf) {
        memcpy(buf, L"PST", sizeof(L"PST"));
        GlobalUnlock(mem);
        if (OpenClipboard(h)) {
            int ok = !CountClipboardFormats() && EmptyClipboard() && SetClipboardData(CF_UNICODETEXT, mem);
            CloseClipboard();
            if (ok) return 1;
        }
    }
    if (mem) GlobalFree(mem);
    return 0;
}

static int ask(HWND h, int version)
{
    for (int step = 1; step <= 4; ++step)
    for (action = 0; action < 8; ++action) {
        DWORD style = WS_CHILD | ES_MULTILINE | ES_AUTOHSCROLL | ES_AUTOVSCROLL;
        edit = CreateWindowW(L"Edit", L"hello big world", style, 0, 0, 300, 90, h, (HMENU)7, NULL, NULL);
        if (!edit || !prepare(h)) return 0;
        SendMessageW(edit, EM_SETSEL, 6, 9);
        printf("Again/v%d_%d_%d", version, step, action);
        seen = 0;
        when = step;
        SendMessageW(edit, WM_PASTE, 0, 0);
        when = 0;
        state();
        for (int i = 0; i < 2; ++i) {
            SendMessageW(edit, EM_UNDO, 0, 0);
            state();
        }
        if (!OpenClipboard(h)) return 0;
        HWND owner = GetClipboardOwner();
        if (owner != edit && owner != h) { CloseClipboard(); return 0; }
        HANDLE data = GetClipboardData(CF_UNICODETEXT);
        const WCHAR *s = data ? GlobalLock(data) : NULL;
        printf(" clip=");
        if (s) { show(s); GlobalUnlock(data); }
        puts("");
        int cleared = EmptyClipboard();
        CloseClipboard();
        DestroyWindow(edit);
        edit = NULL;
        if (!cleared || !s) return 0;
    }
    return 1;
}

int main(int argc, char **argv)
{
    if (argc != 2 || strcmp(argv[1], "--isolated") || CountClipboardFormats()) return 1;
    WNDCLASSW wc = { .lpfnWndProc = parent, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"PasteAgain" };
    if (!RegisterClassW(&wc)) return 2;
    HWND h = CreateWindowW(wc.lpszClassName, L"", WS_POPUP, 0, 0, 400, 200, NULL, NULL, wc.hInstance, NULL);
    if (!h) return 3;
    int ok = ask(h, 5) && six() && ask(h, 6);
    DestroyWindow(h);
    return ok ? 0 : 4;
}
