// SPDX-License-Identifier: MIT
/* 编辑框往外叫的每一处，那一头都随机做一件事：通知、断词函数、上色、擦底、焦点、鼠标捕获、改样式、剪贴板要东西；
   一半的趟里还会把窗口销毁掉。只看活不活得下来，和字、行表、选区自己对不对得上。真 Windows 在这些地方自己常崩，所以
   没有它的答案，对的是「一处不错」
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
static HWND p, ed, other; static HFONT f, big; static int multi, ansi, kills, depth, on, wrongs, did; static unsigned R; static WNDPROC before;
static unsigned rnd(void) { R = R * 1103515245 + 12345; return R >> 16 & 0x7fff; }
static void word(WCHAR *t) { static const WCHAR *const w[] = { L"", L"a", L"bc", L"def ", L"one two", L"x\r\ny", L"\r\n", L"LONGERTEXT", L"q r s t", L"\x4e2d\x6587\xff0c", L"one two three four five six seven eight nine ten eleven twelve" }; lstrcpyW(t, w[rnd() % 11]); if (!multi && wcschr(t, '\r')) lstrcpyW(t, L"nm"); }
static void nested(int one_in) { extern void act(int); if (!on || depth > 1 || rnd() % one_in) return; depth++; did++; act(kills && !(rnd() % 40) ? 99 : rnd() % 40); depth--; }
static int CALLBACK breaks(LPWSTR t, int at, int n, int code)
{
    int i; for (i = 0; i < n; i++) if (ansi) { volatile char c = ((char *)t)[i]; (void)c; } else { volatile WCHAR c = t[i]; (void)c; }
    nested(12); if (code == WB_ISDELIMITER) return rnd() % 4 == 0; return code == WB_LEFT ? (int)(rnd() % (at + 1)) : at + (int)(rnd() % (n - at + 1 > 0 ? n - at + 1 : 1));
}
static LRESULT CALLBACK sub(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_SETFOCUS || m == WM_KILLFOCUS || m == WM_CAPTURECHANGED || m == WM_STYLECHANGING || m == WM_STYLECHANGED || m == WM_ERASEBKGND || m == WM_NCPAINT || m == WM_SIZE) { nested(4); if (!IsWindow(h)) return 0; }
    return CallWindowProcW(before, h, m, w, l);
}
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if ((m == WM_COMMAND || m == WM_CTLCOLOREDIT || m == WM_CTLCOLORSTATIC) && l && (HWND)l == ed) { nested(m == WM_COMMAND ? 3 : 5); return m == WM_COMMAND ? 0 : (LRESULT)GetStockObject(WHITE_BRUSH); }
    if (m == WM_DESTROYCLIPBOARD) { nested(3); return 0; }
    if (m == WM_RENDERFORMAT) { HGLOBAL g = GlobalAlloc(GMEM_MOVEABLE, 40); nested(2); lstrcpyW(GlobalLock(g), L"late words"); GlobalUnlock(g); SetClipboardData(CF_UNICODETEXT, g); return 0; }
    return DefWindowProcW(h, m, w, l);
}
void act(int what)
{
    WCHAR t[300]; char a[600]; HLOCAL h; DWORD s, e; LPARAM at = MAKELPARAM(rnd() % 160, rnd() % 80);
    switch (what) {
    case 0: case 1: case 2: if ((h = (HLOCAL)SendMessageW(ed, EM_GETHANDLE, 0, 0))) { LocalLock(h); LocalUnlock(h); } break;
    case 3: GetWindowTextW(ed, t, 300); SendMessageW(ed, EM_GETSEL, (WPARAM)&s, (LPARAM)&e); SetWindowTextW(ed, t); SendMessageW(ed, EM_SETSEL, s, e); break;
    case 4: word(t); SetWindowTextW(ed, t); break;
    case 5: case 6: SendMessageW(ed, EM_SETSEL, rnd() % 40, rnd() % 40); break;
    case 7: SendMessageW(ed, WM_SETFONT, (WPARAM)(rnd() & 1 ? big : f), rnd() & 1); break;
    case 8: MoveWindow(ed, 5, 5, 30 + rnd() % 200, 20 + rnd() % 90, TRUE); break;
    case 9: case 10: word(t); SendMessageW(ed, EM_REPLACESEL, rnd() & 1, (LPARAM)t); break;
    case 11: case 12: case 13: SendMessageW(ed, WM_CHAR, 'A' + rnd() % 26, 1); break;
    case 14: SendMessageW(ed, WM_CHAR, rnd() & 1 ? 8 : ' ', 1); break;
    case 15: SendMessageW(ed, WM_KEYDOWN, rnd() & 1 ? VK_DELETE : VK_LEFT + rnd() % 4, 1); break;
    case 16: case 17: SendMessageW(ed, EM_UNDO, 0, 0); break;
    case 18: SendMessageW(ed, EM_EMPTYUNDOBUFFER, 0, 0); break;
    case 19: SendMessageW(ed, EM_SETLIMITTEXT, 5 + rnd() % 200, 0); break;
    case 20: SendMessageW(ed, EM_SETREADONLY, !(rnd() % 4), 0); break;
    case 21: word(t); if (!multi) break; h = LocalAlloc(LMEM_MOVEABLE | LMEM_ZEROINIT, 2 * (lstrlenW(t) + 1 + rnd() % 40)); if (ansi) { WideCharToMultiByte(CP_ACP, 0, t, -1, a, 600, 0, 0); lstrcpynA(LocalLock(h), a, 2 * lstrlenW(t) + 2); } else lstrcpyW(LocalLock(h), t); LocalUnlock(h); SendMessageW(ed, EM_SETHANDLE, (WPARAM)h, 0); break;
    case 22: SendMessageW(ed, WM_CLEAR, 0, 0); break;
    case 23: SendMessageW(ed, WM_PASTE, 0, 0); break;
    case 24: SendMessageW(ed, WM_CUT, 0, 0); break;
    case 25: SendMessageW(ed, WM_COPY, 0, 0); break;
    case 26: SendMessageW(ed, WM_CHAR, '\r', 1); break;
    case 27: SendMessageW(ed, EM_SETSEL, 0, -1); break;
    case 28: SetFocus(ed); break;
    case 29: SetFocus(other); break;
    case 30: case 31: RedrawWindow(ed, 0, 0, RDW_INVALIDATE | RDW_UPDATENOW | RDW_ERASE | RDW_FRAME); break;
    case 32: SendMessageW(ed, WM_LBUTTONDOWN, 1, at); SendMessageW(ed, WM_MOUSEMOVE, 1, MAKELPARAM(rnd() % 160, rnd() % 80)); SendMessageW(ed, WM_LBUTTONUP, 0, at); break;
    case 33: SendMessageW(ed, WM_LBUTTONDBLCLK, 1, at); SendMessageW(ed, WM_LBUTTONUP, 0, at); break;
    case 34: SendMessageW(ed, multi ? WM_VSCROLL : WM_HSCROLL, rnd() % 4, 0); SendMessageW(ed, EM_LINESCROLL, rnd() % 9, rnd() % 5 - 2); SendMessageW(ed, EM_SCROLLCARET, 0, 0); break;
    case 35: SendMessageW(ed, EM_SETPASSWORDCHAR, rnd() & 1 ? '*' : 0, 0); break;
    case 36: SendMessageW(ed, EM_SETTABSTOPS, 0, 0); SendMessageW(ed, EM_FMTLINES, rnd() & 1, 0); break;
    case 37: if (OpenClipboard(p)) { EmptyClipboard(); SetClipboardData(CF_UNICODETEXT, 0); CloseClipboard(); } break;
    case 38: SendMessageW(ed, WM_KEYDOWN, VK_END, 1); SendMessageW(ed, WM_KEYDOWN, rnd() & 1 ? VK_NEXT : VK_HOME, 1); break;
    case 39: { RECT r = { 3, 3, 30 + rnd() % 100, 30 + rnd() % 40 }; SendMessageW(ed, rnd() & 1 ? EM_SETRECT : EM_SETRECTNP, 0, (LPARAM)&r); SendMessageW(ed, EM_CHARFROMPOS, 0, at); break; }
    case 99: DestroyWindow(ed); break;
    }
}
static void make(void)
{
    DWORD st = WS_CHILD | WS_VISIBLE | WS_BORDER | (rnd() & 1 ? ES_AUTOHSCROLL : 0) | (multi ? ES_MULTILINE | (rnd() & 3 ? ES_AUTOVSCROLL : 0) | (rnd() & 1 ? WS_VSCROLL : 0) : 0);
    ed = ansi ? CreateWindowExA(0, "EDIT", "", st, 5, 5, 100, 60, p, (HMENU)7, 0, 0) : CreateWindowExW(0, L"EDIT", L"", st, 5, 5, 100, 60, p, (HMENU)7, 0, 0);
    if (!ansi) before = (WNDPROC)SetWindowLongPtrW(ed, GWLP_WNDPROC, (LONG_PTR)sub);
    SendMessageW(ed, WM_SETFONT, (WPARAM)f, 0); SetWindowTextW(ed, L"hello big world, and a good deal more of it"); if (rnd() & 1) SendMessageW(ed, EM_SETWORDBREAKPROC, 0, (LPARAM)breaks);
}
/* 字、句柄里的字、行表、选区自己对不对得上 */
static const char *amiss(void)
{
    WCHAR t[3000]; int n = GetWindowTextW(ed, t, 3000), i, lines; DWORD a, b; HLOCAL h; SendMessageW(ed, EM_GETSEL, (WPARAM)&a, (LPARAM)&b);
    if (n != lstrlenW(t) || n != GetWindowTextLengthW(ed)) return "length"; if (a > b || b > (DWORD)n) return "selection"; if (!multi) return 0;
    lines = (int)SendMessageW(ed, EM_GETLINECOUNT, 0, 0); if (lines < 1 || SendMessageW(ed, EM_LINEINDEX, 0, 0)) return "lines";
    for (i = 1; i < lines; i++) { int from = (int)SendMessageW(ed, EM_LINEINDEX, i, 0), was = (int)SendMessageW(ed, EM_LINEINDEX, i - 1, 0), len = (int)SendMessageW(ed, EM_LINELENGTH, was, 0); if (from < was || from > n || was + len > from || from - was - len > 3) return "line"; }
    i = (int)SendMessageW(ed, EM_LINEINDEX, lines - 1, 0); if (i + SendMessageW(ed, EM_LINELENGTH, i, 0) != n) return "last line";
    /* 真机 breakclass、breakansi：句柄按建窗版本交字。微软 WideCharToMultiByte：
       转到当前代码页会丢不能表示的字，不能再转回去和宽串比。连末尾的零一起核。 */
    if ((h = (HLOCAL)SendMessageW(ed, EM_GETHANDLE, 0, 0))) {
        char bytes[sizeof(t) * 2];
        const void *want = t;
        SIZE_T size = (n + 1) * sizeof(*t);
        if (ansi) {
            int count = WideCharToMultiByte(CP_ACP, 0, t, -1, bytes, sizeof(bytes), NULL, NULL);
            if (!count) return "convert";
            want = bytes;
            size = count;
        }
        if (LocalSize(h) < size) return "handle size";
        void *q = LocalLock(h);
        if (!q) return "handle lock";
        int different = memcmp(q, want, size);
        LocalUnlock(h);
        if (different) return "handle";
    }
    return 0;
}
/* 窗口过程里崩了，系统会把那一层吞掉接着跑：要在头一个看到的时候抓 */
static LONG WINAPI fell(EXCEPTION_POINTERS *x) { if (x->ExceptionRecord->ExceptionCode < 0xc0000000) return EXCEPTION_CONTINUE_SEARCH; TerminateProcess(GetCurrentProcess(), x->ExceptionRecord->ExceptionCode); return 0; }
int main(int argc, char **argv)
{
    WNDCLASSW c = { 0 }; int i, j; SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS);
    if (argc < 2) { for (i = 0; i < 16; i++) if ((i & 6) != 6 && (i & 12) != 12) for (j = 1; j <= 4; j++) {
        STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; char cmd[600], me[500]; DWORD code; GetModuleFileNameA(0, me, 500); sprintf(cmd, "\"%s\" %d %d", me, i, j); fflush(stdout);
        if (!CreateProcessA(0, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi)) return 1; if (WaitForSingleObject(pi.hProcess, 120000)) TerminateProcess(pi.hProcess, 0xdead); WaitForSingleObject(pi.hProcess, 5000); GetExitCodeProcess(pi.hProcess, &code); if (code) printf("%d %d: exit %lx\n", i, j, code); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); }
        return 0; }
    i = atoi(argv[1]); j = atoi(argv[2]); kills = i & 1; if (i & 8) six(); multi = (i & 6) != 0; ansi = (i & 6) == 4; R = 1234567 * j + i;
    AddVectoredExceptionHandler(1, fell); c.lpfnWndProc = proc; c.lpszClassName = L"nesta"; RegisterClassW(&c); p = CreateWindowW(L"nesta", L"r", WS_POPUP | WS_VISIBLE, 0, 0, 500, 400, 0, 0, 0, 0); other = CreateWindowW(L"BUTTON", L"o", WS_CHILD | WS_VISIBLE, 300, 300, 40, 20, p, 0, 0, 0);
    f = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Arial"); big = CreateFontW(-24, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New"); make();
    for (j = 0; j < 1500; j++) {
        const char *why; MSG m; on = 1; act(rnd() % 40); on = 0; while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) if (m.message != WM_TIMER) DispatchMessageW(&m);
        if (!IsWindow(ed)) { make(); continue; }
        if ((why = amiss())) { if (wrongs++ < 3) printf("step %d: %s\n", j, why); DestroyWindow(ed); make(); }
        if (GetWindowTextLengthW(ed) > 900) { SendMessageW(ed, EM_SETLIMITTEXT, 200, 0); SetWindowTextW(ed, L"short"); }
        if (!(j % 50) && !HeapValidate(GetProcessHeap(), 0, 0)) { printf("step %d: heap spoilt\n", j); break; }
    }
    printf("%s %s%s%s %s: %d wrong%s\n", i & 8 ? "v6" : "v5", multi ? "multi" : "line", ansi ? " ansi" : "", kills ? " destroy" : "", argv[2], wrongs, did > 100 ? "" : ", too little done"); return 0;
}
