// SPDX-License-Identifier: MIT
/* 编辑框往外叫的别的地方：剪贴板的主人、上色、焦点、装满的多行框、只读时撤回、WM_UNICHAR、换字以后滚到哪里；那一头
   随手改了字、焦点、窗口，回来以后接着怎么做。每行先说是哪一样
   库：-lgdi32 */
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
/* 换成第 6 版公共控件（写在清单里的那种） */
static BOOL six(void)
{
    static const char text[] = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/></dependentAssembly></dependency></assembly>";
    char path[MAX_PATH]; FILE *f; ACTCTXA c = { sizeof c }; HANDLE k; ULONG_PTR cookie; HMODULE m; BOOL (WINAPI *init)(void);
    GetTempPathA(MAX_PATH - 20, path); strcat(path, "editsix.manifest");
    if (!(f = fopen(path, "wb"))) return FALSE;
    fputs(text, f); fclose(f); c.lpSource = path; k = CreateActCtxA(&c); DeleteFileA(path);
    if (k == INVALID_HANDLE_VALUE || !ActivateActCtx(k, &cookie)) return FALSE;
    m = LoadLibraryW(L"comctl32.dll"); init = (void *)GetProcAddress(m, "InitCommonControls"); if (!init) return FALSE;
    init(); return TRUE;
}
static int focus_only, clipboard_only, full_only, color_only;
static char said[3000]; static HWND p, ed, other; static HFONT f; static int from, now, act, multi, busy, on, seen, at; static const char *v;
static const char *const acts[] = { "none", "text", "sel", "handle", "font", "size", "away", "clip", "destroy" };
static void put(const char *t) { if (strlen(said) + strlen(t) < sizeof said - 1) strcat(said, t); }
static void text(const WCHAR *t, char *o) { char *s = o; for (; *t && o - s < 200; t++) *t == '\r' ? (void)(*o++ = '\\', *o++ = 'r') : *t == '\n' ? (void)(*o++ = '\\', *o++ = 'n') : (void)(o += sprintf(o, *t < 127 ? "%c" : "<%x>", *t)); *o = 0; }
static void clip(const WCHAR *t) { HGLOBAL g; if (!OpenClipboard(p)) { put(" noopen"); return; } EmptyClipboard(); if (t) { g = GlobalAlloc(GMEM_MOVEABLE, 2 * lstrlenW(t) + 2); lstrcpyW(GlobalLock(g), t); GlobalUnlock(g); } else g = 0; SetClipboardData(CF_UNICODETEXT, g); CloseClipboard(); }
static void perform(void)
{
    HLOCAL h;
    if (busy) return;
    busy = 1;
    switch (act) {
    case 1: SetWindowTextW(ed, L"changed text"); break;
    case 2: SendMessageW(ed, EM_SETSEL, 1, 3); break;
    case 3: h = (HLOCAL)SendMessageW(ed, EM_GETHANDLE, 0, 0); if (h) { LocalLock(h); LocalUnlock(h); } break;
    case 4: SendMessageW(ed, WM_SETFONT, (WPARAM)GetStockObject(SYSTEM_FONT), 0); break;
    case 5: MoveWindow(ed, 10, 10, 60, 60, FALSE); break;
    case 6: SetFocus(other); break;
    case 7: { HWND w = GetOpenClipboardWindow(); put(w == ed ? " [open:edit]" : w ? " [open:other]" : " [shut]"); clip(L"NEWCLIP"); break; }
    case 8: DestroyWindow(ed); break;
    case 11: SendMessageW(ed, WM_CHAR, 8, 1); break;
    case 12: SendMessageW(ed, WM_CHAR, 8, 1); SendMessageW(ed, WM_CHAR, 'K', 1); break;
    case 13: SendMessageW(ed, EM_SETLIMITTEXT, 100, 0); SendMessageW(ed, WM_CHAR, 'K', 1); break;
    case 14: SendMessageW(ed, EM_SETSEL, 0, 3); SendMessageW(ed, WM_CLEAR, 0, 0); break;
    case 15: SendMessageW(ed, EM_UNDO, 0, 0); break;
    }
    busy = 0; put(" .");
}
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    char o[120];
    if (m == WM_COMMAND && l && (HWND)l == ed && on) {
        DWORD a = 0, b = 0; SendMessageW(ed, EM_GETSEL, (WPARAM)&a, (LPARAM)&b); sprintf(o, " %s%x/%x:%d,%lu,%lu,m%d", busy ? "(" : "", HIWORD(w), LOWORD(w), GetWindowTextLengthW(ed), a, b, (int)SendMessageW(ed, EM_GETMODIFY, 0, 0)); put(o);
        if (!busy && ++seen == at) perform();
        return 0;
    }
    if ((m == WM_CTLCOLOREDIT || m == WM_CTLCOLORSTATIC) && on == 2) { on = 1; put(" color"); perform(); return (LRESULT)GetStockObject(WHITE_BRUSH); }
    if (m == WM_DESTROYCLIPBOARD && on == 3) { on = 1; put(" emptied"); perform(); return 0; }
    if (m == WM_RENDERFORMAT && on == 3) { HGLOBAL g = GlobalAlloc(GMEM_MOVEABLE, 20); on = 1; put(" render"); if (act != 7) perform(); lstrcpyW(GlobalLock(g), L"LATE"); GlobalUnlock(g); SetClipboardData(CF_UNICODETEXT, g); return 0; }
    return DefWindowProcW(h, m, w, l);
}
static void show(void)
{
    WCHAR t[400]; char o[700]; DWORD a, b; if (!IsWindow(ed)) { printf(" gone"); return; }
    GetWindowTextW(ed, t, 400); text(t, o); SendMessageW(ed, EM_GETSEL, (WPARAM)&a, (LPARAM)&b);
    printf(" \"%s\" %lu,%lu m%d u%d n%d", o, a, b, (int)SendMessageW(ed, EM_GETMODIFY, 0, 0), (int)SendMessageW(ed, EM_CANUNDO, 0, 0), (int)SendMessageW(ed, EM_GETLINECOUNT, 0, 0));
}
static void pump(void) { MSG m; while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) if (m.message == WM_CHAR || m.message == WM_PAINT) DispatchMessageW(&m); }
static BOOL begin(const char *what, DWORD style, int w, int h, const WCHAR *t)
{
    HANDLE m; int *k;
    if (now < from) { now++; return FALSE; }
    now++; m = focus_only || clipboard_only || full_only || color_only ? NULL : OpenFileMappingA(FILE_MAP_ALL_ACCESS, FALSE, "Local\\aroundat"); k = m ? MapViewOfFile(m, FILE_MAP_ALL_ACCESS, 0, 0, 4) : 0; if (k) { *k = now; UnmapViewOfFile(k); } if (m) CloseHandle(m);
    printf("%s %s %s:", v, multi ? "multi" : "line", what); fflush(stdout); on = busy = seen = 0; at = 99; said[0] = 0;
    ed = CreateWindowW(L"EDIT", L"", WS_CHILD | WS_VISIBLE | style | (multi ? ES_MULTILINE : 0), 10, 10, w, h, p, (HMENU)7, 0, 0); SendMessageW(ed, WM_SETFONT, (WPARAM)f, 0); SetWindowTextW(ed, t); SetFocus(other); return TRUE;
}
static void end(LRESULT r) { on = 0; printf("%s =%d", said, (int)r); show(); printf("\n"); fflush(stdout); if (IsWindow(ed)) DestroyWindow(ed); pump(); }
static int dark(void)
{
    HDC s = GetDC(0), d = CreateCompatibleDC(s); HBITMAP b = CreateCompatibleBitmap(s, 300, 100); int x, y; RECT r = { 0, 0, 300, 100 }; SelectObject(d, b); FillRect(d, &r, GetStockObject(WHITE_BRUSH)); ReleaseDC(0, s);
    SendMessageW(ed, WM_PRINTCLIENT, (WPARAM)d, PRF_CLIENT); for (x = 299; x >= 0; x--) for (y = 0; y < 100; y++) if (GetPixel(d, x, y) == 0) { DeleteDC(d); DeleteObject(b); return x; }
    DeleteDC(d); DeleteObject(b); return -1;
}
/* 单独核对获焦时问颜色、插入符和通知的次序。沿用原卷的 96 行，
   参数 focus 不起子进程，也不操作剪贴板。 */
static void focus_cases(void)
{
    static const char *const names[] = { "focus", "unfocus", "focuscolor" };
    char name[100];
    for (int i = 0; i < 9; i++) if (i != 7) for (int j = 0; j < 3; j++) {
        GUITHREADINFO g = { sizeof g };
        sprintf(name, "%s %s", names[j], acts[i]);
        if (!begin(name, ES_AUTOHSCROLL, 200, 60, L"hello big world")) continue;
        if (j == 1) SetFocus(ed);
        act = i;
        at = j == 2 ? 99 : 1;
        on = j == 2 ? 2 : 1;
        SetFocus(j == 1 ? other : ed);
        GetGUIThreadInfo(GetCurrentThreadId(), &g);
        sprintf(name, " focus %s caret %s", !g.hwndFocus ? "none" : g.hwndFocus == other ? "other" : "edit",
                !g.hwndCaret ? "none" : g.hwndCaret == other ? "other" : "edit");
        put(name);
        on = 0;
        SetFocus(other);
        end(0);
    }
}

/* 真机原卷 cut、paste、pasteclip。参数 clipboard 只在隔离的桌面用，
   不起子进程，仍会清空剪贴板。 */
static void clipboard_cases(const WCHAR *base)
{
    char n[100];
    int i;
    LRESULT r;
    for (i = 0; i < 9; i++) {
        if (i == 6 || i == 7) continue;
        sprintf(n, "cut %s", acts[i]);
        if (!begin(n, ES_AUTOHSCROLL, 200, 60, base)) continue;
        clip(L"OLD");
        SendMessageW(ed, EM_SETSEL, 6, 9);
        act = i; on = 3;
        r = SendMessageW(ed, WM_CUT, 0, 0);
        on = 0;
        if (OpenClipboard(p)) {
            HANDLE h = GetClipboardData(CF_UNICODETEXT);
            const WCHAR *t = h ? GlobalLock(h) : NULL;
            if (t) {
                char o[300];
                text(t, o);
                GlobalUnlock(h);
                put(" clip="); put(o);
            } else if (h) put(" lock failed");
            CloseClipboard();
        }
        end(r);
    }
    for (i = 0; i < 9; i++) {
        if (i == 6 || i == 7) continue;
        sprintf(n, "paste %s", acts[i]);
        if (!begin(n, ES_AUTOHSCROLL, 200, 60, base)) continue;
        clip(0);
        SendMessageW(ed, EM_SETSEL, 6, 9);
        act = i; on = 3;
        r = SendMessageW(ed, WM_PASTE, 0, 0);
        end(r);
    }
    for (i = 1; i < 5; i++) {
        sprintf(n, "pasteclip %d", i);
        if (!begin(n, ES_AUTOHSCROLL, 200, 60, base)) continue;
        clip(L"OLD");
        SendMessageW(ed, EM_SETSEL, 6, 9);
        act = 7; at = i; on = 1;
        r = SendMessageW(ed, WM_PASTE, 0, 0);
        end(r);
    }
}

/* 真机 around 32 位卷的 full。多行框正好装满，回车放不下。
   full 参数单跑两版的 70 格，含通知里销毁时的控件号。 */
static void full_cases(void)
{
    char n[100];
    int i, j;
    for (i = 0; i < 9; i++) {
        if (i == 6 || i == 7) continue;
        for (j = 1; j < 6; j++) {
            sprintf(n, "full %d %s", j, acts[i]);
            if (!begin(n, ES_AUTOHSCROLL, 200, 44, L"one\r\ntwo")) continue;
            SendMessageW(ed, EM_SETSEL, 1, j > 2 ? 2 : 1);
            act = i; at = j; on = 1;
            end(SendMessageW(ed, WM_CHAR, '\r', 1));
        }
    }
}

/* 真机原卷的 color 组。单跑时也保留换字、改大小和销毁作对照。 */
static void color_cases(const WCHAR *base)
{
    char name[64];
    for (int i = 0; i < 9; ++i) {
        if (i == 6 || i == 7) continue;
        sprintf(name, "color %s", acts[i]);
        if (!begin(name, ES_AUTOHSCROLL, 200, 60, base)) continue;
        act = i;
        on = 2;
        sprintf(name, " right %d", dark());
        put(name);
        end(0);
    }
}

static void body(void)
{
    static const WCHAR base[] = L"hello big world", lines[] = L"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix"; char n[100]; int i, j; LRESULT r; WCHAR t[400];
    for (multi = 0; multi < 2; multi++) {
        if (color_only) { color_cases(base); continue; }
        if (full_only) { if (multi) full_cases(); continue; }
        if (focus_only) { focus_cases(); continue; }
        if (clipboard_only) { clipboard_cases(base); continue; }
        /* 送来的一个字 */
        for (i = 0; i < 4; i++) { static const int c[] = { 'q', 0x20ac, 0x1f600, UNICODE_NOCHAR }; sprintf(n, "unichar %x", c[i]); if (begin(n, ES_AUTOHSCROLL, 200, 60, base)) { on = 1; r = SendMessageW(ed, WM_UNICHAR, c[i], 1); put(" /"); pump(); end(r); } }
        /* 改过的标记哪时候设 */
        for (i = 0; i < 4; i++) { static const char *const o[] = { "type", "back", "send", "undo" }; sprintf(n, "modified %s", o[i]); if (begin(n, ES_AUTOHSCROLL | ES_AUTOVSCROLL, 200, 60, base)) {
            SendMessageW(ed, EM_SETSEL, 2, 4); if (i == 3) { SendMessageW(ed, WM_CHAR, 'x', 1); SendMessageW(ed, EM_SETMODIFY, 0, 0); } on = 1; r = i == 0 ? SendMessageW(ed, WM_CHAR, 'x', 1) : i == 1 ? SendMessageW(ed, WM_CHAR, 8, 1) : i == 2 ? SendMessageW(ed, EM_REPLACESEL, 1, (LPARAM)L"new") : SendMessageW(ed, EM_UNDO, 0, 0); end(r); } }
        clipboard_cases(base);
        color_cases(base);
        focus_cases();
        /* 换字以后滚到哪里 */
        for (i = 0; i < 6; i++) { sprintf(n, "settext %d", i); if (begin(n, ES_AUTOHSCROLL | (i & 1 ? 0 : ES_AUTOVSCROLL) | (multi && i > 3 ? WS_VSCROLL | WS_HSCROLL : 0), 60, 44, multi ? lines : base)) {
            for (j = 0; j < 390; j++) t[j] = i < 2 ? 'a' + j % 26 : j % 9 == 7 ? '\r' : j % 9 == 8 ? '\n' : 'a'; t[387] = 0; SendMessageW(ed, EM_SETSEL, 900, 900); SendMessageW(ed, EM_SCROLLCARET, 0, 0); if (multi) SendMessageW(ed, EM_LINESCROLL, 3, 0); sprintf(n, " pos %x first %d", (int)SendMessageW(ed, EM_POSFROMCHAR, 0, 0), (int)SendMessageW(ed, EM_GETFIRSTVISIBLELINE, 0, 0)); put(n);
            on = 1; r = SendMessageW(ed, WM_SETTEXT, 0, (LPARAM)(i & 1 ? L"short" : t)); on = 0; sprintf(n, " pos %x first %d", (int)SendMessageW(ed, EM_POSFROMCHAR, 0, 0), (int)SendMessageW(ed, EM_GETFIRSTVISIBLELINE, 0, 0)); put(n); on = 1; SendMessageW(ed, EM_SCROLLCARET, 0, 0); on = 0; sprintf(n, " pos %x first %d =%d\n", (int)SendMessageW(ed, EM_POSFROMCHAR, 0, 0), (int)SendMessageW(ed, EM_GETFIRSTVISIBLELINE, 0, 0), (int)r); put(n); printf("%s", said); fflush(stdout); DestroyWindow(ed); } }
        /* 横着滚多远 */
        if (multi) for (i = 0; i < 5; i++) for (j = -2; j < 40; j += 6) { static const int wide[] = { 40, 60, 100, 118, 200 }; sprintf(n, "linescroll %d %d", wide[i], j); if (begin(n, ES_AUTOHSCROLL | ES_AUTOVSCROLL, wide[i], 44, L"0123456789abcd\r\nx\r\nx\r\nx")) { if (j < 0) SendMessageW(ed, EM_LINESCROLL, 4, 0); on = 1; r = SendMessageW(ed, EM_LINESCROLL, j, 0); on = 0; sprintf(n, " pos %x =%d\n", (int)SendMessageW(ed, EM_POSFROMCHAR, 0, 0), (int)r); put(n); printf("%s", said); fflush(stdout); DestroyWindow(ed); } }
        /* 只读 */
        for (i = 0; i < 8; i++) { static const char *const o[] = { "undo typed", "undo deleted", "undo replaced", "wm_undo", "ctrlz", "send", "sendempty", "settext" }; sprintf(n, "readonly %s", o[i]); if (begin(n, ES_AUTOHSCROLL | ES_AUTOVSCROLL, 200, 60, base)) {
            SendMessageW(ed, EM_SETSEL, 6, i == 0 ? 6 : 9); if (i == 0 || i >= 2) SendMessageW(ed, WM_CHAR, 'X', 1); else SendMessageW(ed, WM_CLEAR, 0, 0); if (i >= 5) SendMessageW(ed, EM_SETSEL, 0, 5); SendMessageW(ed, EM_SETREADONLY, 1, 0); on = 1;
            for (j = 0; j < 2; j++) { r = i < 3 ? SendMessageW(ed, EM_UNDO, 0, 0) : i == 3 ? SendMessageW(ed, WM_UNDO, 0, 0) : i == 4 ? SendMessageW(ed, WM_CHAR, 26, 1) : i == 5 ? SendMessageW(ed, EM_REPLACESEL, 1, (LPARAM)L"new") : i == 6 ? SendMessageW(ed, EM_REPLACESEL, 1, (LPARAM)L"") : SendMessageW(ed, WM_SETTEXT, 0, (LPARAM)L"set"); if (!j) { on = 0; printf("%s =%d", said, (int)r); show(); printf(" |"); said[0] = 0; on = 1; } } end(r); } }
        /* 只读、剪贴板空着、剪贴板给别人占着 */
        for (i = 0; i < 10; i++) { static const char *const o[] = { "readonly altback", "readonly paste", "readonly cut", "readonly clear", "empty paste", "held paste", "held cut", "held copy", "nothing cut", "altback" }; if (begin(o[i], ES_AUTOHSCROLL | ES_AUTOVSCROLL, 200, 60, base)) {
            clip(L"OLD"); if (i == 4) { OpenClipboard(p); EmptyClipboard(); CloseClipboard(); } SendMessageW(ed, EM_SETSEL, 6, i == 8 ? 6 : 9); if (!i || i == 9) SendMessageW(ed, WM_CHAR, 'X', 1); if (i < 4) SendMessageW(ed, EM_SETREADONLY, 1, 0); on = 1; if (i > 4 && i < 8) OpenClipboard(p);
            r = !i || i == 9 ? SendMessageW(ed, WM_SYSKEYDOWN, VK_BACK, 0x20000001) : i == 1 || i == 4 || i == 5 ? SendMessageW(ed, WM_PASTE, 0, 0) : i == 2 || i == 6 || i == 8 ? SendMessageW(ed, WM_CUT, 0, 0) : i == 3 ? SendMessageW(ed, WM_CLEAR, 0, 0) : SendMessageW(ed, WM_COPY, 0, 0);
            CloseClipboard(); on = 0; if (OpenClipboard(p)) { HANDLE h = GetClipboardData(CF_UNICODETEXT); char c[300]; if (h) { text(GlobalLock(h), c); GlobalUnlock(h); put(" clip="); put(c); } CloseClipboard(); } end(r); } }
        /* 光标在看不见的地方，没有东西可删 */
        for (i = 0; i < 6; i++) { static const char *const o[] = { "unseen back at start", "unseen delete at end", "unseen back", "unseen delete", "unseen type", "unseen settext none" }; if (begin(o[i], ES_AUTOHSCROLL | ES_AUTOVSCROLL, 60, 44, multi ? lines : base)) {
            BOOL end_ = i == 1; if (!end_) { SendMessageW(ed, EM_SETSEL, 900, 900); SendMessageW(ed, EM_SCROLLCARET, 0, 0); } SendMessageW(ed, EM_SETSEL, end_ ? 900 : i == 2 ? 2 : 0, end_ ? 900 : i == 2 ? 2 : 0); on = 1;
            r = i == 0 || i == 2 ? SendMessageW(ed, WM_CHAR, 8, 1) : i == 1 || i == 3 ? SendMessageW(ed, WM_KEYDOWN, VK_DELETE, 1) : i == 4 ? SendMessageW(ed, WM_CHAR, 'x', 1) : SendMessageW(ed, WM_SETTEXT, 0, (LPARAM)L""); on = 0; sprintf(n, " pos %x first %d", (int)SendMessageW(ed, EM_POSFROMCHAR, 0, 0), (int)SendMessageW(ed, EM_GETFIRSTVISIBLELINE, 0, 0)); put(n); end(r); } }
        if (begin("undo after settext empty", ES_AUTOHSCROLL, 200, 60, base)) { SendMessageW(ed, EM_SETSEL, 0, -1); SendMessageW(ed, WM_CLEAR, 0, 0); on = 1; r = SendMessageW(ed, WM_SETTEXT, 0, (LPARAM)L""); end(r); }
        if (multi) full_cases();
        /* 一个字都放不下，又没选中 */
        for (i = 0; i < 5; i++) for (j = 10; j < 17; j++) { static const char *const o[] = { "type", "paste", "send", "send no undo", "send some" }; sprintf(n, "nofit %s %d", o[i], j); if (begin(n, ES_AUTOHSCROLL | ES_AUTOVSCROLL, 200, 60, L"hello")) {
            clip(L"PST"); SendMessageW(ed, EM_SETSEL, 5, 5); SendMessageW(ed, WM_CHAR, 'X', 1); SendMessageW(ed, EM_SETLIMITTEXT, i == 4 ? 7 : 6, 0); SendMessageW(ed, EM_SETMODIFY, 0, 0); act = j == 16 ? 1 : j; at = i != 4 ? 1 : multi ? 3 : 1; on = 1;
            r = !i ? SendMessageW(ed, WM_CHAR, 'Z', 1) : i == 1 ? SendMessageW(ed, WM_PASTE, 0, 0) : SendMessageW(ed, EM_REPLACESEL, i != 3, (LPARAM)L"RR"); on = 0; printf("%s =%d", said, (int)r); show(); printf(" |"); said[0] = 0; on = 1; at = 99; r = SendMessageW(ed, EM_UNDO, 0, 0); end(r); } }
        /* 按回车 */
        for (i = 0; i < 16; i++) { sprintf(n, "enter%s%s%s %d", i & 1 ? " want" : "", i & 2 ? " readonly" : "", i & 4 ? " lf" : "", i >> 3); if (begin(n, ES_AUTOHSCROLL | ES_AUTOVSCROLL | (i & 1 ? ES_WANTRETURN : 0) | (i & 2 ? ES_READONLY : 0), 200, 60, multi ? lines : base)) { SendMessageW(ed, EM_SETSEL, 6, i & 8 ? 9 : 6); on = 1; r = SendMessageW(ed, WM_CHAR, i & 4 ? '\n' : '\r', 1); end(r); } }
    }
}
int main(int argc, char **argv)
{
    color_only = argc == 2 && !strcmp(argv[1], "color");
    full_only = argc == 2 && !strcmp(argv[1], "full");
    clipboard_only = argc == 2 && !strcmp(argv[1], "clipboard");
    focus_only = argc == 2 && !strcmp(argv[1], "focus");
    WNDCLASSW c = { 0 }; c.lpfnWndProc = proc; c.lpszClassName = L"around"; RegisterClassW(&c);
    if (argc < 2) { HANDLE m = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 4, "Local\\aroundat"); int *k = MapViewOfFile(m, FILE_MAP_ALL_ACCESS, 0, 0, 4), i;
        for (i = 0; i < 600; i++) { STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; char cmd[600], me[500]; DWORD code; GetModuleFileNameA(0, me, 500); sprintf(cmd, "\"%s\" %d", me, *k); fflush(stdout); if (!CreateProcessA(0, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi)) return 1; if (WaitForSingleObject(pi.hProcess, 600000)) TerminateProcess(pi.hProcess, 0xdead); WaitForSingleObject(pi.hProcess, 5000); GetExitCodeProcess(pi.hProcess, &code); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); if (!code) return 0; printf(" crash %lx\n", code); }
        return 0; }
    SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS); from = focus_only || clipboard_only || full_only || color_only ? 0 : atoi(argv[1]); p = CreateWindowW(L"around", L"r", WS_POPUP | WS_VISIBLE, 0, 0, 500, 400, 0, 0, 0, 0); other = CreateWindowW(L"BUTTON", L"o", WS_CHILD | WS_VISIBLE, 300, 300, 40, 20, p, 0, 0, 0);
    f = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New"); v = "v5"; body(); if (six()) { v = "v6"; body(); } return 0;
}
