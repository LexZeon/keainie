// SPDX-License-Identifier: MIT
/* 接真 Windows edit/around 的 cut destroy 和 Window/clip_left_open。
 * 按微软 EmptyClipboard、WM_DESTROYCLIPBOARD、GetOpenClipboardWindow、
 * GetClipboardOwner 和 WM_RENDERFORMAT，问原主人销毁打开窗口，随即重开会怎样。
 * 只在断开共享、剪贴板为空的一次性桌面给参数 --isolated。库 -luser32。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HWND parent, edit, other;
static DWORD start;
static UINT watching;
static int action;
enum { KEEP, DROP, REOPEN, ANOTHER };

static char who(HWND w)
{
    return !w ? '-' : w == edit ? 'e' : w == parent ? 'p' : w == other ? 'o' : '?';
}

static void state(const char *where)
{
    printf(" %s=%c%c/%d/+%lu", where, who(GetOpenClipboardWindow()), who(GetClipboardOwner()),
           CountClipboardFormats(), GetClipboardSequenceNumber() - start);
    fflush(stdout);
}

static int put(const WCHAR *s)
{
    SIZE_T size = (lstrlenW(s) + 1) * sizeof(WCHAR);
    HGLOBAL data = GlobalAlloc(GMEM_MOVEABLE, size);
    WCHAR *buf = data ? GlobalLock(data) : NULL;
    if (buf) {
        memcpy(buf, s, size);
        GlobalUnlock(data);
        if (SetClipboardData(CF_UNICODETEXT, data)) return 1;
    }
    if (data) GlobalFree(data);
    return 0;
}

static LRESULT CALLBACK owner(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_COMMAND && l && (HWND)l == edit && (HIWORD(w) == EN_UPDATE || HIWORD(w) == EN_CHANGE))
        printf(" %x/%u", HIWORD(w), LOWORD(w));
    if (watching && m == watching && (m != WM_RENDERFORMAT || w == CF_UNICODETEXT)) {
        watching = 0;
        state("in");
        if (action != KEEP) {
            printf(" destroy=%d", DestroyWindow(action == ANOTHER ? other : edit));
            state("gone");
        }
        if (m == WM_RENDERFORMAT) printf(" late=%d", put(L"LATE"));
        if (action == REOPEN) {
            BOOL opened = OpenClipboard(other);
            printf(" reopen=%d", opened);
            if (opened) printf(" new=%d", EmptyClipboard() && put(L"NEW"));
            /* 故意留到外层返回，看看会不会被旧操作关上。 */
            state("again");
        }
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

/* 只认题里放的几种字，不打印别的内容。 */
static const char *tag(void)
{
    HANDLE h = GetClipboardData(CF_UNICODETEXT);
    const WCHAR *p = h ? GlobalLock(h) : NULL;
    const char *result = "-";
    if (p) {
        SIZE_T size = GlobalSize(h);
        result = size >= sizeof(L"NEW") && !memcmp(p, L"NEW", sizeof(L"NEW")) ? "new" :
                 size >= sizeof(L"OLD") && !memcmp(p, L"OLD", sizeof(L"OLD")) ? "old" :
                 size >= sizeof(L"big") && !memcmp(p, L"big", sizeof(L"big")) ? "cut" :
                 size >= sizeof(L"LATE") && !memcmp(p, L"LATE", sizeof(L"LATE")) ? "late" : "?";
        GlobalUnlock(h);
    }
    return result;
}

static int one(UINT msg, const char *name)
{
    LRESULT result;
    DWORD err;
    edit = CreateWindowW(L"EDIT", L"hello big world", WS_CHILD | ES_AUTOHSCROLL,
                         0, 0, 200, 30, parent, (HMENU)23, NULL, NULL);
    other = CreateWindowW(L"STATIC", L"", WS_CHILD, 0, 0, 10, 10, parent, NULL, NULL, NULL);
    if (!edit || !other || !OpenClipboard(parent)) return 4;
    if (CountClipboardFormats() || !EmptyClipboard()) { CloseClipboard(); return 5; }
    if (msg == WM_PASTE) SetClipboardData(CF_UNICODETEXT, NULL);
    else if (!put(L"OLD")) { CloseClipboard(); return 6; }
    if (!CloseClipboard()) return 7;
    SendMessageW(edit, EM_SETSEL, 6, 9);
    if (!msg && !OpenClipboard(edit)) return 8;
    start = GetClipboardSequenceNumber();
    printf("Gone/%s_%d", name, action);
    watching = msg == WM_PASTE ? WM_RENDERFORMAT : WM_DESTROYCLIPBOARD;
    SetLastError(0xdead);
    result = msg ? SendMessageW(edit, msg, 0, 0) : EmptyClipboard();
    err = GetLastError();
    watching = 0;
    printf(" ret=%d/%lu", (int)result, err);
    state("out");
    if (GetOpenClipboardWindow() == other || GetOpenClipboardWindow() == edit) CloseClipboard();
    if (!OpenClipboard(parent)) return 9;
    printf(" text=%s\n", tag());
    if (!EmptyClipboard() || !CloseClipboard()) return 10;
    if (IsWindow(edit)) DestroyWindow(edit);
    if (IsWindow(other)) DestroyWindow(other);
    return 0;
}

int main(int argc, char **argv)
{
    WNDCLASSW wc = { .lpfnWndProc = owner, .lpszClassName = L"EmptyAnswer" };
    static const UINT messages[] = { 0, WM_COPY, WM_CUT, WM_PASTE };
    static const char *const names[] = { "empty", "copy", "cut", "paste" };
    if (argc != 2 || strcmp(argv[1], "--isolated") || CountClipboardFormats()) return 1;
    wc.hInstance = GetModuleHandleW(NULL);
    if (!RegisterClassW(&wc)) return 2;
    parent = CreateWindowW(wc.lpszClassName, L"", WS_POPUP, 0, 0, 300, 100, NULL, NULL, wc.hInstance, NULL);
    if (!parent) return 3;
    for (int i = 0; i < 4; i++)
        for (action = KEEP; action <= ANOTHER; action++) {
            int code = one(messages[i], names[i]);
            if (code) return code;
        }
    DestroyWindow(parent);
    return 0;
}
