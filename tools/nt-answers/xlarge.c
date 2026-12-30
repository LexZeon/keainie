/* SPDX-License-Identifier: MIT
 * 给别的进程的窗口发很大的内容（文档「WM_COPYDATA」「WM_SETTEXT」「WM_GETTEXT」）：多大还送得到、错误码是什么、带不带得回来。
 * 父进程开窗口收，子进程发，每行一个答案：XL/<题>\t<答案>。
 * 库：-luser32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#define SAY(name, ...) do { printf("XL/%s\t", name); printf(__VA_ARGS__); printf("\n"); fflush(stdout); } while (0)
#define E(x) (SetLastError(777), (x))
enum { TELL = WM_APP + 1 };
static unsigned char at(size_t i) { return (unsigned char)(1 + i * 37 % 250); }
static WCHAR letter(size_t i) { return (WCHAR)(L'a' + i % 26); }
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    static LRESULT got;
    if (m == TELL) return got;
    if (m == WM_COPYDATA) {
        const COPYDATASTRUCT *c = (const COPYDATASTRUCT *)l; const unsigned char *p = c->lpData; size_t n = 0;
        got = -1;
        if (p) while (n < c->cbData && p[n] == at(n)) n++;
        got = (LRESULT)n; return 1;
    }
    /* 设字：数对了几个；拿字：写满 w-1 个 */
    if (m == WM_SETTEXT) { const WCHAR *t = (const WCHAR *)l; size_t n = 0; while (t[n] && t[n] == letter(n)) n++; got = t[n] ? -1 : (LRESULT)n; return 1; }
    if (m == WM_GETTEXT) { WCHAR *t = (WCHAR *)l; got = (LRESULT)w; if (!w) return 0; for (size_t i = 0; i + 1 < w; i++) t[i] = letter(i); t[w - 1] = 0; return (LRESULT)w - 1; }
    return DefWindowProcW(h, m, w, l);
}
static int child(HWND h)
{
    static const size_t sizes[] = { 0, 1, 0x3ffff, 0x40000, 0x40001, 0x100000, 0x1000000, 0x4000000 };
    static const size_t lengths[] = { 0x7ffe, 0x7fff, 0x8000, 0x10000, 0x20000, 0x100000 };
    unsigned char *big = VirtualAlloc(NULL, 0x4000000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE); WCHAR *text = (WCHAR *)big; char name[60]; DWORD_PTR r;
    if (!big) { SAY("alloc", "e=%lu", GetLastError()); return 1; }
    for (size_t i = 0; i < 0x4000000; i++) big[i] = at(i);
    for (int i = 0; i < 8; i++) {
        COPYDATASTRUCT c = { 7, (DWORD)sizes[i], big }; LRESULT s = E(SendMessageW(h, WM_COPYDATA, 0, (LPARAM)&c)); DWORD e = GetLastError(); LRESULT got = SendMessageW(h, TELL, 0, 0);
        r = 9; LRESULT t = E(SendMessageTimeoutW(h, WM_COPYDATA, 0, (LPARAM)&c, SMTO_ABORTIFHUNG, 20000, &r));
        sprintf(name, "copy_%lx", (unsigned long)sizes[i]); SAY(name, "%d e=%lu got=%lx timeout=%d,%d e=%lu", (int)s, e, (unsigned long)got, (int)t, (int)r, GetLastError());
    }
    { COPYDATASTRUCT c = { 7, 100, NULL }; LRESULT s = E(SendMessageW(h, WM_COPYDATA, 0, (LPARAM)&c)); SAY("copy_null", "%d e=%lu", (int)s, GetLastError()); }
    { COPYDATASTRUCT c = { 7, 100, (void *)0x10000 }; LRESULT s = E(SendMessageW(h, WM_COPYDATA, 0, (LPARAM)&c)); SAY("copy_bad", "%d e=%lu", (int)s, GetLastError()); }
    for (int i = 0; i < 6; i++) {
        for (size_t k = 0; k < lengths[i]; k++) text[k] = letter(k);
        text[lengths[i]] = 0; LRESULT s = E(SendMessageW(h, WM_SETTEXT, 0, (LPARAM)text)); DWORD e = GetLastError(); LRESULT got = SendMessageW(h, TELL, 0, 0);
        sprintf(name, "set_%lx", (unsigned long)lengths[i]); SAY(name, "%d e=%lu got=%lx", (int)s, e, (unsigned long)got);
        for (size_t k = 0; k < lengths[i] + 9; k++) text[k] = L'#';
        s = E(SendMessageW(h, WM_GETTEXT, lengths[i], (LPARAM)text)); e = GetLastError(); got = SendMessageW(h, TELL, 0, 0); size_t good = 0; while (text[good] == letter(good)) good++;
        sprintf(name, "get_%lx", (unsigned long)lengths[i]); SAY(name, "%lx e=%lu got=%lx good=%lx end=%x next=%x", (unsigned long)s, e, (unsigned long)got, (unsigned long)good, text[good], text[good + 1]);
    }
    return 0;
}
int main(int argc, char **argv)
{
    if (argc > 1) return child((HWND)(ULONG_PTR)strtoull(argv[1], NULL, 16));
    HINSTANCE me = GetModuleHandleW(NULL); WNDCLASSW c = { 0 }; c.lpfnWndProc = proc; c.hInstance = me; c.lpszClassName = L"Xlarge"; RegisterClassW(&c);
    HWND h = CreateWindowExW(0, L"Xlarge", NULL, WS_POPUP, 0, 0, 10, 10, NULL, NULL, me, NULL);
    char line[600], path[300]; GetModuleFileNameA(NULL, path, sizeof(path)); snprintf(line, sizeof(line), "\"%s\" %llx", path, (ULONG64)(ULONG_PTR)h);
    STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi;
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { SAY("child", "e=%lu", GetLastError()); return 1; }
    DWORD until = GetTickCount() + 50000;
    for (;;) {
        DWORD w = MsgWaitForMultipleObjects(1, &pi.hProcess, FALSE, 1000, QS_ALLINPUT); MSG m; while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {}
        if (w == WAIT_OBJECT_0) break;
        if (GetTickCount() > until) { SAY("child", "timeout"); TerminateProcess(pi.hProcess, 9); break; }
    }
    DWORD code = 0; WaitForSingleObject(pi.hProcess, 5000); GetExitCodeProcess(pi.hProcess, &code); SAY("child_exit", "%lu", code);
    return 0;
}
