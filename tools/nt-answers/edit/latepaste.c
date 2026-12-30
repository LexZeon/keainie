// SPDX-License-Identifier: MIT
/* 接 around.c 的 paste sel。按 WM_PASTE、WM_RENDERFORMAT、EM_GETSEL、
 * EM_CANUNDO 和 EM_UNDO，问延迟交字时原选区删了没有，渲染时重选的又怎么算。
 * 只在断开共享剪贴板的一次性 Windows 桌面运行，参数 --isolated。
 * 再加 --more 问两版控件中途重选、换字和满额时的通知及重做。库 -luser32。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HWND edit;
static int action, rendered, more, watching;

static const struct {
    int start, end;
    const WCHAR *replace;
    int limit;
} changes[] = {
    {-1, -1, NULL, 0}, {1, 3, NULL, 0}, {3, 3, NULL, 0},
    {3, 1, NULL, 0}, {4, 8, NULL, 0}, {10, 15, NULL, 0},
    {1, 3, L"other NEW words", 0}, {0, 1, L"x", 0},
    {1, 3, NULL, 12}, {1, 3, NULL, 14}
};

static void state(const char *at)
{
    WCHAR text[80] = {0};
    DWORD a = 0, b = 0;
    GetWindowTextW(edit, text, 80);
    SendMessageW(edit, EM_GETSEL, (WPARAM)&a, (LPARAM)&b);
    printf(" %s %lu,%lu m%d u%d '", at, a, b, !!SendMessageW(edit, EM_GETMODIFY, 0, 0),
           !!SendMessageW(edit, EM_CANUNDO, 0, 0));
    for (int i = 0; text[i]; ++i) putchar(text[i] < 128 ? (int)text[i] : '?');
    putchar('\'');
}

static LRESULT CALLBACK owner(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (watching && m == WM_COMMAND && (HWND)l == edit &&
        (HIWORD(w) == EN_UPDATE || HIWORD(w) == EN_CHANGE || HIWORD(w) == EN_MAXTEXT))
        printf(" %x/%d", HIWORD(w), GetOpenClipboardWindow() == edit);
    if (m == WM_RENDERFORMAT && w == CF_UNICODETEXT && edit) {
        HGLOBAL mem;
        void *s;
        state("render");
        if (changes[action].replace) SetWindowTextW(edit, changes[action].replace);
        if (changes[action].start >= 0)
            SendMessageW(edit, EM_SETSEL, changes[action].start, changes[action].end);
        state("return");
        mem = GlobalAlloc(GMEM_MOVEABLE, sizeof(L"LATE"));
        if (!mem) return 0;
        s = GlobalLock(mem);
        if (s) {
            memcpy(s, L"LATE", sizeof(L"LATE"));
            GlobalUnlock(mem);
        }
        if (s && SetClipboardData(CF_UNICODETEXT, mem)) rendered = 1;
        else GlobalFree(mem);
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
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

static int ask(HWND h, int version)
{
    int count = more ? (int)ARRAYSIZE(changes) : 3;
    for (int multi = 0; multi < 2; ++multi)
    for (action = 0; action < count; ++action) {
        DWORD style = WS_CHILD | ES_AUTOHSCROLL | (multi ? ES_MULTILINE | ES_AUTOVSCROLL : 0);
        edit = CreateWindowW(L"Edit", L"hello big world", style, 0, 0, 200, 60, h, (HMENU)7, GetModuleHandleW(NULL), NULL);
        if (!edit || !OpenClipboard(h)) return 4;
        if (CountClipboardFormats() || !EmptyClipboard()) { CloseClipboard(); return 5; }
        SetClipboardData(CF_UNICODETEXT, NULL);
        CloseClipboard();
        SendMessageW(edit, EM_SETSEL, 6, 9);
        if (changes[action].limit) SendMessageW(edit, EM_SETLIMITTEXT, changes[action].limit, 0);
        if (more) printf("v%d ", version);
        printf("Late/%d_%d", multi, action);
        rendered = 0;
        watching = more;
        state("before");
        SendMessageW(edit, WM_PASTE, 0, 0);
        state("after");
        SendMessageW(edit, EM_UNDO, 0, 0);
        state("undo");
        if (more) {
            SendMessageW(edit, EM_UNDO, 0, 0);
            state("redo");
        }
        watching = 0;
        printf(" rendered%d\n", rendered);
        if (!OpenClipboard(h)) return 6;
        if (GetClipboardOwner() == h) EmptyClipboard();
        CloseClipboard();
        if (!rendered) return 7;
        DestroyWindow(edit);
        edit = NULL;
    }
    return 0;
}

int main(int argc, char **argv)
{
    WNDCLASSW wc = {0};
    HWND h;
    more = argc == 3 && !strcmp(argv[2], "--more");
    if ((!more && argc != 2) || strcmp(argv[1], "--isolated") || CountClipboardFormats()) return 1;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpfnWndProc = owner;
    wc.lpszClassName = L"LateAnswer";
    if (!RegisterClassW(&wc)) return 2;
    h = CreateWindowW(wc.lpszClassName, L"", WS_POPUP, 0, 0, 300, 200, NULL, NULL, wc.hInstance, NULL);
    if (!h) return 3;
    int result = ask(h, 5);
    if (!result && more) result = six() ? ask(h, 6) : 8;
    DestroyWindow(h);
    return result;
}
