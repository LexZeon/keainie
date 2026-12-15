/* SPDX-License-Identifier: MIT
 * 真 Windows 上一个程序被要求结束时收到什么（ADR 0279）：用公开的重启管理器（Restart Manager，rstrtmgr.dll，文档「RmShutdown」
 * 「Using Restart Manager with a Primary Installer」「WM_QUERYENDSESSION」「WM_ENDSESSION」）关掉一个子进程，子进程记它两个顶层窗口
 * （看得见的 p、看不见的 q）按次序收到的结束会话、关窗口、销毁的消息；父进程记 RmShutdown 答的、子进程的退出码。
 * 底座在 Mac 上点「退出」时照这个次序问程序。只在 GitHub 的真 Windows 上跑（answers.yml），不算分。
 * 用法：endsession.exe（父进程，跑所有的情形）；endsession.exe child <yes|no|stay>（子进程）。 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <restartmanager.h>
#include <stdio.h>
#include <string.h>

static HWND child_p, child_q;
static const char *child_mode = "yes";

static const char *child_name(HWND h)
{
    return h == child_p ? "p" : h == child_q ? "q" : "x";
}

static LRESULT CALLBACK child_proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    switch (m) {
    case WM_QUERYENDSESSION:
        printf("%s:query(%llx)\n", child_name(h), (unsigned long long)l);
        fflush(stdout);
        if (!strcmp(child_mode, "no") && h == child_p)
            return FALSE;
        break;
    case WM_ENDSESSION:
        printf("%s:end(%llu,%llx)\n", child_name(h), (unsigned long long)w, (unsigned long long)l);
        fflush(stdout);
        break;
    case WM_CLOSE:
        printf("%s:%02x\n", child_name(h), m);
        fflush(stdout);
        /* stay：答应结束，可是不关窗口（看重启管理器等多久、强制时退出码是什么） */
        if (!strcmp(child_mode, "stay"))
            return 0;
        break;
    case WM_DESTROY:
    case WM_NCDESTROY:
    case WM_QUIT:
        printf("%s:%02x\n", child_name(h), m);
        fflush(stdout);
        if (m == WM_DESTROY && h == child_p)
            PostQuitMessage(3);
        break;
    case WM_SYSCOMMAND:
        printf("%s:112(%llx)\n", child_name(h), (unsigned long long)(w & 0xfff0));
        fflush(stdout);
        break;
    }
    return DefWindowProcW(h, m, w, l);
}

static int child(const char *mode)
{
    WNDCLASSW wc = {0};
    MSG msg;
    int got;
    child_mode = mode;
    wc.lpfnWndProc = child_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainieEndSessionChild";
    RegisterClassW(&wc);
    child_p = CreateWindowExW(0, wc.lpszClassName, L"p", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 60, 60, 240, 160, NULL, NULL,
                              wc.hInstance, NULL);
    child_q = CreateWindowExW(0, wc.lpszClassName, L"q", WS_OVERLAPPEDWINDOW, 80, 80, 240, 160, NULL, NULL,
                              wc.hInstance, NULL);
    printf("ready\n");
    fflush(stdout);
    while ((got = GetMessageW(&msg, NULL, 0, 0)) > 0) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    printf("loop(%d,%llu)\n", got, (unsigned long long)msg.wParam);
    fflush(stdout);
    return 5;
}

/* 子进程的输出：一条线程一直读到管道关了，子进程写的时候不会卡住（RmShutdown 等它时父进程不读） */
struct reader {
    HANDLE pipe;
    char buf[4096];
};

static DWORD WINAPI read_all(void *arg)
{
    struct reader *r = arg;
    size_t have = 0;
    DWORD got;
    while (have + 1 < sizeof(r->buf)) {
        if (!ReadFile(r->pipe, r->buf + have, (DWORD)(sizeof(r->buf) - have - 1), &got, NULL) || !got)
            break;
        have += got;
        r->buf[have] = 0;
    }
    return 0;
}

/* RmShutdown 40 秒不回来就 RmCancelCurrentTask（文档：要在另一条线程上叫） */
struct watchdog {
    HANDLE done;
    DWORD session;
    LONG cancelled;
};

static DWORD WINAPI watch(void *arg)
{
    struct watchdog *w = arg;
    if (WaitForSingleObject(w->done, 40000) == WAIT_TIMEOUT) {
        InterlockedExchange(&w->cancelled, 1);
        RmCancelCurrentTask(w->session);
    }
    return 0;
}

static void run_case(const char *name, const char *mode, ULONG flags)
{
    WCHAR self[MAX_PATH], line[MAX_PATH + 32], key[CCH_RM_SESSION_KEY + 1] = {0};
    SECURITY_ATTRIBUTES sa = {sizeof(sa), NULL, TRUE};
    STARTUPINFOW si = {0};
    PROCESS_INFORMATION pi = {0};
    HANDLE wr, reading, watching = NULL;
    static struct reader r;
    struct watchdog w = {0};
    char seen[4096] = "";
    DWORD rm_start, rm_register = 0, rm_shutdown = 0, code = 0, wait;
    ULONGLONG began, took = 0;
    RM_UNIQUE_PROCESS up;
    RM_PROCESS_INFO info[4];
    UINT need = 0, count = 4;
    DWORD reasons = 0;
    FILETIME created, exited, kernel, user;
    int app = -1, killed = 0, tries;
    char *at, *next;

    memset(&r, 0, sizeof(r));
    GetModuleFileNameW(NULL, self, MAX_PATH);
    swprintf(line, MAX_PATH + 32, L"\"%ls\" child %hs", self, mode);
    if (!CreatePipe(&r.pipe, &wr, &sa, 0)) {
        printf("EndSession/%s\tpipe=0\n", name);
        fflush(stdout);
        return;
    }
    SetHandleInformation(r.pipe, HANDLE_FLAG_INHERIT, 0);
    si.cb = sizeof(si);
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = wr;
    si.hStdError = wr;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    if (!CreateProcessW(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        printf("EndSession/%s\tspawn=0\n", name);
        fflush(stdout);
        return;
    }
    CloseHandle(wr);
    reading = CreateThread(NULL, 0, read_all, &r, 0, NULL);
    for (tries = 0; tries < 100 && !strstr(r.buf, "ready\n"); tries++)
        Sleep(50);
    GetProcessTimes(pi.hProcess, &created, &exited, &kernel, &user);
    up.dwProcessId = pi.dwProcessId;
    up.ProcessStartTime = created;
    rm_start = RmStartSession(&w.session, 0, key);
    if (rm_start == ERROR_SUCCESS) {
        rm_register = RmRegisterResources(w.session, 0, NULL, 1, &up, 0, NULL);
        if (RmGetList(w.session, &need, &count, info, &reasons) == ERROR_SUCCESS && count > 0)
            app = (int)info[0].ApplicationType;
        w.done = CreateEventW(NULL, TRUE, FALSE, NULL);
        watching = CreateThread(NULL, 0, watch, &w, 0, NULL);
        began = GetTickCount64();
        rm_shutdown = RmShutdown(w.session, flags, NULL);
        took = GetTickCount64() - began;
        SetEvent(w.done);
        WaitForSingleObject(watching, 5000);
    }
    wait = WaitForSingleObject(pi.hProcess, 10000);
    if (wait != WAIT_OBJECT_0) {
        TerminateProcess(pi.hProcess, 99);
        WaitForSingleObject(pi.hProcess, 5000);
        killed = 1;
    }
    GetExitCodeProcess(pi.hProcess, &code);
    WaitForSingleObject(reading, 3000);
    if (rm_start == ERROR_SUCCESS)
        RmEndSession(w.session);
    /* 子进程的行，去掉 ready，用空格连起来 */
    for (at = r.buf; at && *at; at = next) {
        next = strchr(at, '\n');
        if (next)
            *next++ = 0;
        if (*at && strcmp(at, "ready")) {
            if (*seen)
                strncat(seen, " ", sizeof(seen) - strlen(seen) - 1);
            strncat(seen, at, sizeof(seen) - strlen(seen) - 1);
        }
    }
    /* 时间按秒取整（几百毫秒的抖动不算两遍不一样） */
    printf("EndSession/%s\tstart=%lu register=%lu app=%d shutdown=%lu cancelled=%ld seconds=%llu exit=%lu killed=%d %s\n",
           name, rm_start, rm_register, app, rm_shutdown, w.cancelled, (took + 500) / 1000, code, killed, seen);
    fflush(stdout);
    CloseHandle(r.pipe);
    CloseHandle(reading);
    if (watching)
        CloseHandle(watching);
    if (w.done)
        CloseHandle(w.done);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
}

int main(int argc, char **argv)
{
    if (argc >= 3 && !strcmp(argv[1], "child"))
        return child(argv[2]);
    /* 都答可以；p 不让结束；p 不让结束、强制关 */
    run_case("agree", "yes", 0);
    run_case("refuse", "no", 0);
    run_case("refuse_force", "no", RmForceShutdown);
    /* 答应了、可是 WM_CLOSE 不关：重启管理器等多久、不强制时答什么、强制时子进程的退出码 */
    run_case("stay", "stay", 0);
    run_case("stay_force", "stay", RmForceShutdown);
    return 0;
}
