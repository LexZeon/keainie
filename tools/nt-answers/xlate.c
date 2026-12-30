/* SPDX-License-Identifier: MIT
 * 别的进程发来的消息，发的人已经走了（文档「ReplyMessage」先答了、「SendMessageTimeoutW」等过了时间），窗口过程还没返回：
 * lParam 指着的那块还在不在。父进程开窗口收，子进程发，每行一个答案：XT/<题>\t<答案>。
 * 库：-luser32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#define SAY(name, ...) do { printf("XT/%s\t", name); printf(__VA_ARGS__); printf("\n"); fflush(stdout); } while (0)
#define E(x) (SetLastError(777), (x))
enum { BULK = 0x100000, ROOM = 0x80000 };
static unsigned char at(size_t i) { return (unsigned char)(1 + i * 37 % 250); }
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    static int turn;
    if (m == WM_COPYDATA) {
        const COPYDATASTRUCT *c = (const COPYDATASTRUCT *)l; char name[40]; DWORD size = c->cbData; int readable; size_t n = 0;
        if (w) ReplyMessage(5);
        Sleep(500); /* 发的人这时已经回去了，还发了别的 */
        readable = !IsBadReadPtr(c, sizeof(*c)) && c->cbData == size && !IsBadReadPtr(c->lpData, size);
        if (readable) while (n < size && ((unsigned char *)c->lpData)[n] == at(n)) n++;
        sprintf(name, w ? "reply_%d" : "late_copy_%d", turn++); SAY(name, "readable=%d good=%lx", readable, (unsigned long)n);
        return 6;
    }
    if (m == WM_GETTEXT && w == ROOM) {
        WCHAR *t = (WCHAR *)l; char name[40]; Sleep(500);
        int writable = !IsBadWritePtr(t, ROOM * 2); if (writable) for (int i = 0; i < ROOM; i++) t[i] = L'x';
        sprintf(name, "late_text_%d", turn++); SAY(name, "writable=%d", writable); return ROOM - 1;
    }
    return DefWindowProcW(h, m, w, l);
}
static int child(HWND h)
{
    unsigned char *big = malloc(BULK); WCHAR *text = malloc(ROOM * 2); DWORD_PTR r; char name[40]; if (!big || !text) return 1;
    for (size_t i = 0; i < BULK; i++) big[i] = at(i);
    COPYDATASTRUCT c = { 7, BULK, big };
    for (int i = 0; i < 2; i++) {
        LRESULT s = E(SendMessageW(h, WM_COPYDATA, 1, (LPARAM)&c)); DWORD e = GetLastError(); SendMessageW(h, WM_NULL, 0, 0); sprintf(name, "sent_reply_%d", i); SAY(name, "%d e=%lu", (int)s, e);
        r = 9; s = E(SendMessageTimeoutW(h, WM_COPYDATA, 0, (LPARAM)&c, SMTO_NORMAL, 100, &r)); e = GetLastError(); SendMessageW(h, WM_NULL, 0, 0); sprintf(name, "sent_late_%d", i); SAY(name, "%d %d e=%lu", (int)s, (int)r, e);
        text[0] = 7; r = 9; s = E(SendMessageTimeoutW(h, WM_GETTEXT, ROOM, (LPARAM)text, SMTO_NORMAL, 100, &r)); e = GetLastError(); SendMessageW(h, WM_NULL, 0, 0); sprintf(name, "sent_text_%d", i); SAY(name, "%d %d e=%lu text=%x", (int)s, (int)r, e, text[0]);
    }
    return 0;
}
int main(int argc, char **argv)
{
    if (argc > 1) return child((HWND)(ULONG_PTR)strtoull(argv[1], NULL, 16));
    HINSTANCE me = GetModuleHandleW(NULL); WNDCLASSW c = { 0 }; c.lpfnWndProc = proc; c.hInstance = me; c.lpszClassName = L"Xlate"; RegisterClassW(&c);
    HWND h = CreateWindowExW(0, L"Xlate", NULL, WS_POPUP, 0, 0, 10, 10, NULL, NULL, me, NULL);
    char line[600], path[300]; GetModuleFileNameA(NULL, path, sizeof(path)); snprintf(line, sizeof(line), "\"%s\" %llx", path, (ULONG64)(ULONG_PTR)h);
    STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi;
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { SAY("child", "e=%lu", GetLastError()); return 1; }
    DWORD until = GetTickCount() + 30000;
    for (;;) {
        DWORD w = MsgWaitForMultipleObjects(1, &pi.hProcess, FALSE, 1000, QS_ALLINPUT); MSG m; while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {}
        if (w == WAIT_OBJECT_0) break;
        if (GetTickCount() > until) { SAY("child", "timeout"); TerminateProcess(pi.hProcess, 9); break; }
    }
    DWORD code = 0; WaitForSingleObject(pi.hProcess, 5000); GetExitCodeProcess(pi.hProcess, &code); SAY("child_exit", "%lu", code);
    return 0;
}
