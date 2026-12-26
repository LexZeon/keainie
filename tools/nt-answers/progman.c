/* 桌面那扇窗口（GetShellWindow）从别的程序看是什么样：样式、大小、名字、在枚举里排第几、它的进程、给它发消息
   （文档「GetShellWindow」、「EnumWindows」、「GetWindowThreadProcessId」、「OpenProcess」、「SendMessageTimeoutW」）。
   截屏、摆窗口、换壁纸、找「是不是全屏」的程序都要问它 */
#include <windows.h>
#include <tlhelp32.h>
#include <dwmapi.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>
static HWND shell, last, mine; static int seen, after, count;
static BOOL CALLBACK top(HWND w, LPARAM p) { (void)p; count++; if (seen && IsWindowVisible(w)) after++; if (w == shell) seen = 1; last = w; return TRUE; }
static BOOL CALLBACK one(HWND w, LPARAM p) { (void)p; if (w == shell) seen = 1; return TRUE; }
static void pump(int ms) { MSG m; DWORD t = GetTickCount(); while (GetTickCount() - t < (DWORD)ms) { while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m); Sleep(5); } }
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_ACTIVATE || m == WM_KILLFOCUS || m == WM_SETFOCUS) printf("  got %04x %d %d\n", m, (int)LOWORD(a), b != 0);
    if (m == WM_ACTIVATEAPP) printf("  got %04x %d\n", m, (int)a);
    return DefWindowProcA(w, m, a, b);
}
int main(void)
{
    static const DWORD rights[] = {PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_QUERY_INFORMATION, SYNCHRONIZE, PROCESS_VM_READ, PROCESS_DUP_HANDLE, PROCESS_CREATE_PROCESS, PROCESS_TERMINATE};
    RECT r, s; DWORD id = 0, tid, k, size; char a[260]; WCHAR w[260]; HANDLE h, t; DWORD_PTR got; WINDOWPLACEMENT p = {sizeof p}; GUITHREADINFO g = {sizeof g}; WNDCLASSA c = {0}; int i, cloaked = -1;
    setvbuf(stdout, NULL, _IONBF, 0);
    shell = GetShellWindow(); tid = GetWindowThreadProcessId(shell, &id);
    printf("window %d thread %d process %d\n", IsWindow(shell), tid != 0, id != 0);
    printf("style %08lx ex %08lx\n", (long)GetWindowLongA(shell, GWL_STYLE), (long)GetWindowLongA(shell, GWL_EXSTYLE));
    printf("user %d id %d wndproc %d\n", GetWindowLongPtrA(shell, GWLP_USERDATA) != 0, GetWindowLongPtrA(shell, GWLP_ID) != 0, GetWindowLongPtrA(shell, GWLP_WNDPROC) != 0);
    SetRect(&s, GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN) + GetSystemMetrics(SM_CYVIRTUALSCREEN));
    printf("rect %d", GetWindowRect(shell, &r)); printf(" whole %d", EqualRect(&r, &s)); printf(" client %d", GetClientRect(shell, &r)); printf(" size %d\n", r.right == s.right - s.left && r.bottom == s.bottom - s.top);
    printf("visible %d enabled %d iconic %d zoomed %d unicode %d hung %d\n", IsWindowVisible(shell), IsWindowEnabled(shell), IsIconic(shell), IsZoomed(shell), IsWindowUnicode(shell), IsHungAppWindow(shell));
    printf("parent %d owner %d desktop above %d root %d rootowner %d\n", GetParent(shell) != 0, GetWindow(shell, GW_OWNER) != 0, GetAncestor(shell, GA_PARENT) == GetDesktopWindow(), GetAncestor(shell, GA_ROOT) == shell, GetAncestor(shell, GA_ROOTOWNER) == shell);
    i = GetClassNameA(shell, a, 260); printf("class %d %s\n", i, a); i = GetClassNameW(shell, w, 260); printf("class w %d %ls\n", i, w); i = GetClassNameA(shell, a, 4); printf("class short %d %s\n", i, a);
    i = GetWindowTextA(shell, a, 260); printf("title %d %s length %d\n", i, a, GetWindowTextLengthA(shell)); i = GetWindowTextW(shell, w, 8); printf("title short %d %ls\n", i, w);
    memset(a, 0, sizeof a); i = (int)SendMessageA(shell, WM_GETTEXT, 260, (LPARAM)a); printf("asked for title %d %s\n", i, a); printf("asked for length %d\n", (int)SendMessageA(shell, WM_GETTEXTLENGTH, 0, 0));
    SetLastError(0); printf("send null %d", (int)SendMessageA(shell, WM_NULL, 0, 0)); printf(" error %lu\n", GetLastError());
    SetLastError(0); got = 77; printf("timeout %d", SendMessageTimeoutA(shell, WM_NULL, 0, 0, SMTO_ABORTIFHUNG, 2000, &got) != 0); printf(" answer %d error %lu\n", (int)got, GetLastError());
    SetLastError(0); printf("post %d", PostMessageA(shell, WM_NULL, 0, 0)); printf(" error %lu\n", GetLastError()); SetLastError(0); printf("notify %d", SendNotifyMessageA(shell, WM_NULL, 0, 0)); printf(" error %lu\n", GetLastError());
    printf("placement %d", GetWindowPlacement(shell, &p)); printf(" show %u flags %u\n", p.showCmd, p.flags);
    printf("monitor %d\n", MonitorFromWindow(shell, MONITOR_DEFAULTTONULL) != 0);
    i = (int)DwmGetWindowAttribute(shell, DWMWA_EXTENDED_FRAME_BOUNDS, &r, sizeof r); printf("frame %08x", i); printf(" whole %d\n", EqualRect(&r, &s)); i = (int)DwmGetWindowAttribute(shell, DWMWA_CLOAKED, &cloaked, 4); printf("cloaked %08x %d\n", i, cloaked);
    printf("find class %d both %d title %d wrong %d w %d ex %d under desktop %d\n", FindWindowA("Progman", NULL) == shell, FindWindowA("progman", "program manager") == shell, FindWindowA(NULL, "Program Manager") == shell, FindWindowA("Progman", "x") != 0, FindWindowW(L"Progman", NULL) == shell, FindWindowExA(NULL, NULL, "Progman", NULL) == shell, FindWindowExA(GetDesktopWindow(), NULL, "Progman", NULL) == shell);
    EnumWindows(top, 0); printf("listed %d last %d visible after it %d\n", seen, last == shell, after); seen = 0; EnumThreadWindows(tid, one, 0); printf("listed by thread %d\n", seen);
    seen = 0; EnumChildWindows(GetDesktopWindow(), one, 0); printf("listed under desktop %d\n", seen);
    seen = 0; EnumDesktopWindows(GetThreadDesktop(GetCurrentThreadId()), one, 0); printf("listed on desktop %d\n", seen);
    for (h = GetTopWindow(NULL), i = 0; h && h != shell && i < 5000; i++) h = GetWindow(h, GW_HWNDNEXT); printf("walked to %d\n", (HWND)h == shell);
    printf("last in order %d\n", GetWindow(shell, GW_HWNDLAST) == shell || !IsWindowVisible(GetWindow(shell, GW_HWNDLAST)));
    printf("child of desktop %d\n", IsChild(GetDesktopWindow(), shell));
    for (k = 0; k < sizeof rights / sizeof *rights; k++) { SetLastError(0); h = OpenProcess(rights[k], FALSE, id); printf("open %05lx %d error %lu\n", rights[k], h != 0, GetLastError()); if (h) CloseHandle(h); }
    h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, FALSE, id); size = 260; a[0] = 0;
    i = QueryFullProcessImageNameA(h, 0, a, &size); printf("image %d %s\n", i, _strlwr(a)); printf("there %d\n", GetFileAttributesA(a) != INVALID_FILE_ATTRIBUTES);
    printf("wait %lu exit %d", WaitForSingleObject(h, 50), GetExitCodeProcess(h, &k)); printf(" %lu id %d\n", k, GetProcessId(h) == id);
    { FILETIME f[4], now; ULARGE_INTEGER x, y; GetSystemTimeAsFileTime(&now); i = GetProcessTimes(h, &f[0], &f[1], &f[2], &f[3]); x.LowPart = f[0].dwLowDateTime; x.HighPart = f[0].dwHighDateTime; y.LowPart = now.dwLowDateTime; y.HighPart = now.dwHighDateTime; printf("times %d started before %d\n", i, x.QuadPart && x.QuadPart < y.QuadPart); }
    { BOOL wow = 7; DWORD session = 99, ours = 98; i = IsWow64Process(h, &wow); printf("wow %d %d", i, wow); i = ProcessIdToSessionId(id, &session); ProcessIdToSessionId(GetCurrentProcessId(), &ours); printf(" session %d same %d priority %lx\n", i, session == ours, GetPriorityClass(h)); }
    i = OpenProcessToken(h, TOKEN_QUERY, &t); printf("token %d\n", i); if (i) CloseHandle(t);
    h = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, FALSE, tid); printf("thread %d", h != 0); printf(" of it %d\n", h && GetProcessIdOfThread(h) == id);
    { PROCESSENTRY32 e = {sizeof e}; int found = 0; h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0); for (i = Process32First(h, &e); i; i = Process32Next(h, &e)) if (e.th32ProcessID == id) { found++; printf("snapshot %s threads %d parent %d\n", _strlwr(e.szExeFile), e.cntThreads > 0, e.th32ParentProcessID != 0); } printf("times found %d\n", found); }
    { THREADENTRY32 e = {sizeof e}; int found = 0; h = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0); for (i = Thread32First(h, &e); i; i = Thread32Next(h, &e)) if (e.th32ThreadID == tid) found += e.th32OwnerProcessID == id; printf("its thread %d\n", found); }
    printf("gui %d", GetGUIThreadInfo(tid, &g)); printf(" flags %lx\n", g.flags);
    c.lpfnWndProc = proc; c.lpszClassName = "mine"; RegisterClassA(&c); mine = CreateWindowA("mine", "mine", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 50, 50, 300, 200, 0, 0, 0, 0); pump(300);
    printf("front mine %d\n", GetForegroundWindow() == mine);
    SetLastError(0); i = SetForegroundWindow(shell); printf("give to shell %d error %lu\n", i, GetLastError()); pump(300); printf("front shell %d active %d focus %d\n", GetForegroundWindow() == shell, GetActiveWindow() == mine, GetFocus() == mine);
    i = SetForegroundWindow(mine); pump(300); printf("back %d front mine %d\n", i, GetForegroundWindow() == mine);
    ShowWindow(mine, SW_HIDE); pump(300); printf("hidden front %d\n", GetForegroundWindow() != 0); DestroyWindow(mine); pump(100); printf("destroyed front %d\n", GetForegroundWindow() != 0);
    return 0;
}
