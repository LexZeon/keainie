/* SPDX-License-Identifier: MIT
 * 在 Mac 上顺手的几样，没有人也能问的那些（B162）：微软 PowerCreateRequest、PowerSetRequest、PowerClearRequest 的计数和错误码，
 * SetThreadExecutionState 的旧值，媒体键的消息次序（WM_KEYDOWN、WM_APPCOMMAND、WM_KEYUP），过去的绝对时刻的定时器和 Sleep。
 * 要人动手的（触控板、休眠、听写）在 macfeel3.c。库：-luser32 -lntdll */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>

static void done(const char *what, BOOL ok) { printf("%s %d %lu\n", what, !!ok, ok ? 0 : GetLastError()); SetLastError(0); }

static void requests(void)
{
    static const char *kinds[] = {"display", "system", "away", "execution", "k4", "k5"};
    REASON_CONTEXT why = {0};
    HANDLE one, two;
    char line[40];
    SetLastError(0);
    one = PowerCreateRequest(NULL);
    done("create-null", one != INVALID_HANDLE_VALUE && one);
    for (DWORD flags = 0; flags < 5; ++flags) for (ULONG version = 0; version < 2; ++version) {
        HANDLE h;
        memset(&why, 0, sizeof why);
        why.Version = version; why.Flags = flags;
        why.Reason.SimpleReasonString = (WCHAR *)L"Keainie";
        if (flags == 2 || flags == 3) why.Reason.Detailed.LocalizedReasonModule = NULL;
        if (flags > 1) continue;
        h = PowerCreateRequest(&why);
        sprintf(line, "create-v%lu-f%lu", version, flags);
        done(line, h != INVALID_HANDLE_VALUE);
        printf("%s value %s\n", line, h == INVALID_HANDLE_VALUE ? "-1" : h ? "ok" : "0");
        if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
    }
    why.Version = 0; why.Flags = 1; why.Reason.SimpleReasonString = (WCHAR *)L"Keainie";
    one = PowerCreateRequest(&why); two = PowerCreateRequest(&why);
    for (int kind = 0; kind < 6; ++kind) {
        sprintf(line, "%s clear-first", kinds[kind]); done(line, PowerClearRequest(one, kind));
        sprintf(line, "%s set", kinds[kind]); done(line, PowerSetRequest(one, kind));
        sprintf(line, "%s set-again", kinds[kind]); done(line, PowerSetRequest(one, kind));
        sprintf(line, "%s other-clear", kinds[kind]); done(line, PowerClearRequest(two, kind));
        for (int i = 1; i < 4; ++i) { sprintf(line, "%s clear%d", kinds[kind], i); done(line, PowerClearRequest(one, kind)); }
    }
    done("kind-minus", PowerSetRequest(one, (POWER_REQUEST_TYPE)-1));
    done("handle-0", PowerSetRequest(NULL, 0));
    done("handle-minus1", PowerSetRequest(INVALID_HANDLE_VALUE, 0));
    { HANDLE e = CreateEventW(NULL, FALSE, FALSE, NULL); done("handle-event", PowerSetRequest(e, 0)); CloseHandle(e); }
    { HANDLE copy = NULL; done("duplicate", DuplicateHandle(GetCurrentProcess(), one, GetCurrentProcess(), &copy, 0, FALSE, DUPLICATE_SAME_ACCESS));
      done("copy-set", PowerSetRequest(copy, 0)); done("original-clears-copy", PowerClearRequest(one, 0)); done("copy-clear", PowerClearRequest(copy, 0)); CloseHandle(copy); }
    printf("wait %lu\n", WaitForSingleObject(one, 0));
    done("set-held", PowerSetRequest(one, 0));
    done("close", CloseHandle(one)); done("close-other", CloseHandle(two));
    done("set-closed", PowerSetRequest(one, 0));
}

static void execution(void)
{
    static const DWORD states[] = {ES_CONTINUOUS, ES_CONTINUOUS | ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, ES_CONTINUOUS | ES_SYSTEM_REQUIRED,
        ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED | ES_AWAYMODE_REQUIRED, 0, ES_USER_PRESENT, ES_AWAYMODE_REQUIRED, 0x10, ES_CONTINUOUS};
    for (unsigned i = 0; i < sizeof states / sizeof *states; ++i) printf("execution %08lx -> %08lx\n", states[i], SetThreadExecutionState(states[i]));
}

static int logging, eat;
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    char id = (char)GetWindowLongPtrW(w, GWLP_USERDATA);
    if (logging && (m == WM_KEYDOWN || m == WM_KEYUP || m == WM_SYSKEYDOWN || m == WM_SYSKEYUP)) printf("  %c key %x vk %x lp %08lx\n", id, m, (UINT)wp, (DWORD)lp);
    if (logging && m == WM_APPCOMMAND) { printf("  %c command %d device %x keys %x from-%s\n", id, GET_APPCOMMAND_LPARAM(lp), GET_DEVICE_LPARAM(lp), GET_KEYSTATE_LPARAM(lp), (HWND)wp == w ? "self" : "other"); if (eat) return TRUE; }
    return DefWindowProcW(w, m, wp, lp);
}
static void pump(void) { MSG msg; for (int i = 0; i < 12; ++i) { while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) { TranslateMessage(&msg); DispatchMessageW(&msg); } Sleep(10); } }

static void media(void)
{
    static const BYTE keys[] = {VK_MEDIA_PLAY_PAUSE, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PREV_TRACK, VK_MEDIA_STOP, VK_BROWSER_BACK, VK_BROWSER_FORWARD,
        /* 没人接会真去做（静音、开浏览器）的，只在有人接的那一轮问 */
        VK_BROWSER_REFRESH, VK_BROWSER_STOP, VK_BROWSER_SEARCH, VK_BROWSER_FAVORITES, VK_BROWSER_HOME, VK_VOLUME_MUTE, VK_VOLUME_DOWN, VK_VOLUME_UP,
        VK_LAUNCH_MAIL, VK_LAUNCH_MEDIA_SELECT, VK_LAUNCH_APP1, VK_LAUNCH_APP2};
    WNDCLASSW cls = {0};
    HWND top, child;
    cls.lpfnWndProc = proc; cls.hInstance = GetModuleHandleW(NULL); cls.lpszClassName = L"Feel";
    RegisterClassW(&cls);
    top = CreateWindowW(L"Feel", L"Feel", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 50, 50, 300, 200, NULL, NULL, cls.hInstance, NULL);
    child = CreateWindowW(L"Feel", L"", WS_CHILD | WS_VISIBLE, 0, 0, 100, 100, top, NULL, cls.hInstance, NULL);
    SetWindowLongPtrW(top, GWLP_USERDATA, 'T'); SetWindowLongPtrW(child, GWLP_USERDATA, 'C');
    SetForegroundWindow(top); SetFocus(child); pump();
    printf("front %d focus %d\n", GetForegroundWindow() == top, GetFocus() == child);
    logging = 1;
    for (eat = 0; eat < 2; ++eat) for (unsigned i = 0; i < sizeof keys; ++i) {
        if (i > 5 && !eat) continue;
        printf("press %02x eat %d\n", keys[i], eat);
        keybd_event(keys[i], 0, KEYEVENTF_EXTENDEDKEY, 0); pump();
        keybd_event(keys[i], 0, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP, 0); pump();
    }
    logging = 0;
    DestroyWindow(top);
}

NTSTATUS NTAPI NtDelayExecution(BOOLEAN, const LARGE_INTEGER *);
static LONGLONG from_now(LONGLONG hundred_ns) { FILETIME f; LARGE_INTEGER t; GetSystemTimeAsFileTime(&f); t.LowPart = f.dwLowDateTime; t.HighPart = f.dwHighDateTime; return t.QuadPart + hundred_ns; }
static void clocks(void)
{
    static const LONGLONG when[] = {-600000000LL, 0, 1000000LL};
    for (int i = 0; i < 3; ++i) for (int period = 0; period < 101; period += 100) {
        HANDLE t = CreateWaitableTimerW(NULL, FALSE, NULL);
        LARGE_INTEGER due; due.QuadPart = from_now(when[i]);
        ULONGLONG begin = GetTickCount64();
        SetWaitableTimer(t, &due, period, NULL, NULL, FALSE);
        DWORD first = WaitForSingleObject(t, 1000), took = (DWORD)(GetTickCount64() - begin);
        DWORD second = WaitForSingleObject(t, 400);
        printf("timer due %s period %d first %lx %s second %lx\n", i == 0 ? "a minute ago" : i == 1 ? "now" : "soon", period, first, took < 60 ? "at once" : took < 250 ? "on time" : "late", second);
        CloseHandle(t);
    }
    for (int i = 0; i < 3; ++i) {
        LARGE_INTEGER due; due.QuadPart = from_now(when[i]);
        ULONGLONG begin = GetTickCount64();
        LONG status = NtDelayExecution(FALSE, &due);
        DWORD took = (DWORD)(GetTickCount64() - begin);
        printf("delay %d status %lx %s\n", i, (DWORD)status, took < 60 ? "at once" : took < 250 ? "on time" : "late");
    }
}

int main(void)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    requests(); execution(); media(); clocks();
    return 0;
}
