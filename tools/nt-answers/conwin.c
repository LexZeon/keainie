/* SPDX-License-Identifier: MIT
 * 文档「Creation of a Console」「HandlerRoutine」「GetConsoleWindow」。父进程只管改回委派、收答案。
 * 子进程另开控制台，不用标准句柄传答案。请在没有别人改控制台设置时运行，不要中途强退父进程。 */
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>
#include <stdint.h>
#include <stdarg.h>

static WCHAR me[MAX_PATH], path[MAX_PATH], gui[MAX_PATH];
static int second;
static DWORD peer_pid, peer_tid;
static HANDLE stop, restored, done;

/* 文档「SetConsoleCtrlHandler」。外面的窗口收到中断时唤醒控制线程，先还原两项再退出。 */
static BOOL WINAPI interrupted(DWORD event) {
    (void)event;
    SetEvent(stop);
    WaitForSingleObject(restored, 4000);
    return TRUE;
}
static void say(const char *fmt, ...) {
    char buf[2048];
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(buf, sizeof buf, fmt, ap);
    va_end(ap);
    if (n < 0 || n >= (int)sizeof buf - 1) return;
    buf[n++] = '\n';
    HANDLE f = CreateFileW(path, FILE_APPEND_DATA, 7, NULL, OPEN_EXISTING, 0, NULL);
    DWORD wrote;
    if (f != INVALID_HANDLE_VALUE) {
        WriteFile(f, buf, n, &wrote, NULL);
        CloseHandle(f);
    }
}
static BOOL WINAPI closing(DWORD event) {
    if (event != CTRL_CLOSE_EVENT) return FALSE;
    say("%s关闭事件\t%lu", second ? "同伴" : "主", event);
    if (!second) Sleep(15000);
    else SetEvent(done);
    ExitProcess(42);
}
/* 文档「PE Format」和 stdgui.c。只改本题副本的 Subsystem，让它作为窗口程序叫 AllocConsole。 */
static BOOL make_gui(void) {
    if (wcslen(path) + 4 >= MAX_PATH) return FALSE;
    swprintf(gui, MAX_PATH, L"%ls.exe", path);
    if (!CopyFileW(me, gui, TRUE)) return FALSE;
    HANDLE f = CreateFileW(gui, GENERIC_READ|GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    DWORD at, n;
    WORD value = IMAGE_SUBSYSTEM_WINDOWS_GUI;
    BOOL ok = f != INVALID_HANDLE_VALUE && SetFilePointer(f, 60, NULL, FILE_BEGIN) == 60 &&
              ReadFile(f, &at, 4, &n, NULL) && n == 4 &&
              SetFilePointer(f, at+24+68, NULL, FILE_BEGIN) == at+24+68 &&
              WriteFile(f, &value, 2, &n, NULL) && n == 2;
    if (f != INVALID_HANDLE_VALUE) CloseHandle(f);
    if (!ok) DeleteFileW(gui);
    return ok;
}
static HANDLE start(WCHAR role, DWORD flags, HWND win, HANDLE ready) {
    WCHAR cmd[1024];
    STARTUPINFOW si = { .cb = sizeof si };
    PROCESS_INFORMATION pi;
    const WCHAR *exe = role == L'a' ? gui : me;
    swprintf(cmd, 1024, L"\"%ls\" %lc \"%ls\" %llu %llu %lu %lu %llu", exe, role, path,
             (unsigned long long)(uintptr_t)win, (unsigned long long)(uintptr_t)ready,
             GetCurrentProcessId(), GetCurrentThreadId(), (unsigned long long)(uintptr_t)done);
    if (!CreateProcessW(exe, cmd, NULL, NULL, ready != NULL, flags, NULL, NULL, &si, &pi)) {
        say("创建失败\t%lu", GetLastError());
        return NULL;
    }
    peer_pid = pi.dwProcessId;
    peer_tid = pi.dwThreadId;
    CloseHandle(pi.hThread);
    return pi.hProcess;
}
/* 文档「GetWindowThreadProcessId」「AttachConsole」。--owner 单独问，比较实际的进程、
 * 主线程和查询线程。等待进程句柄变成有信号，避免把 FreeConsole 当成进程退出。 */
static DWORD first_pid, first_tid;
static HWND shared;
static void whose(const char *when) {
    DWORD pid = 0, tid = GetWindowThreadProcessId(shared, &pid);
    /* --owner 的原卷没有列表。--list 另问接回前后，按返回的次序写。 */
    WCHAR flag[2];
    if (GetEnvironmentVariableW(L"CONWIN_QUERY_LIST", flag, 2) == 1) {
        DWORD ids[8] = {0};
        SetLastError(0);
        DWORD n = GetConsoleProcessList(ids, 8), err = GetLastError();
        say("%s列表\t%lu 错%lu 第一%s 第二%s", when, n, err,
            !ids[0] ? "无" : ids[0] == first_pid ? "首" : "伴",
            !ids[1] ? "无" : ids[1] == first_pid ? "首" : "伴");
    }
    say("%s\t同窗%d 进程%s 线程%s 空指针同答%d", when, shared && GetConsoleWindow() == shared,
        !pid ? "无" : pid == first_pid ? "首" : (pid == peer_pid || pid == GetCurrentProcessId()) ? "伴" : "别",
        !tid ? "无" : tid == first_tid ? "首" : tid == GetCurrentThreadId() ? "当前" : tid == peer_tid ? "伴" : "别",
        GetWindowThreadProcessId(shared, NULL) == tid);
}
static DWORD WINAPI worker(void *unused) {
    (void)unused;
    whose("首进程副线程");
    return 0;
}
static int owners(WCHAR role, HANDLE signal) {
    if (role == L'c' || role == L'i') {
        HANDLE parent = OpenProcess(SYNCHRONIZE, FALSE, first_pid);
        whose("继承时同伴问");
        if (role == L'c') {
            if (!FreeConsole() || !AttachConsole(first_pid)) return 1;
            whose("同伴再接");
        }
        SetEvent(signal);
        if (!parent || WaitForSingleObject(parent, 15000)) return 1;
        CloseHandle(parent);
        whose("首进程退出后");
        SetEvent(done);
        return 0;
    }
    first_pid = GetCurrentProcessId();
    first_tid = GetCurrentThreadId();
    shared = GetConsoleWindow();
    whose(role == L'o' ? "直接退出组" : "再接组");
    HANDLE thread = CreateThread(NULL, 0, worker, NULL, 0, NULL);
    if (!thread || WaitForSingleObject(thread, 5000)) return 1;
    CloseHandle(thread);
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE ready = CreateEventW(&sa, TRUE, FALSE, NULL);
    done = signal;
    HANDLE other = ready ? start(role == L'o' ? L'i' : L'c', 0, shared, ready) : NULL;
    if (!other || WaitForSingleObject(ready, 15000)) return 1;
    whose("共用时首问");
    if (role == L'r') {
        if (!FreeConsole()) return 1;
        whose("首离开后问旧窗");
        if (!AttachConsole(GetProcessId(other))) return 1;
        whose("首再接");
    }
    CloseHandle(ready);
    CloseHandle(other);
    return 0;
}
static void size_of(HANDLE out, const char *what) {
    CONSOLE_SCREEN_BUFFER_INFO b = {0};
    int ok = GetConsoleScreenBufferInfo(out, &b);
    /* 文档「GetSystemMetrics」「CONSOLE_SCREEN_BUFFER_INFO」及 window/windows-2025。
     * metric_16、17 是最大化客户区，边框已在工作区外。按本题核对的 8×16 取整格。 */
    int width = GetSystemMetrics(SM_CXFULLSCREEN) - GetSystemMetrics(SM_CXVSCROLL);
    int height = GetSystemMetrics(SM_CYFULLSCREEN);
    int cols = min(b.dwSize.X, max(1, width/8)), rows = min(b.dwSize.Y, max(1, height/16));
    char limit[96] = "最大符合1";
    if (!ok || b.dwMaximumWindowSize.X != cols || b.dwMaximumWindowSize.Y != rows)
        snprintf(limit, sizeof limit, "最大%d×%d 应为%d×%d", b.dwMaximumWindowSize.X, b.dwMaximumWindowSize.Y, cols, rows);
    say("%s\t%d %dx%d 窗口%d,%d-%d,%d %s 光标%d,%d 色%x", what, ok, b.dwSize.X, b.dwSize.Y,
        b.srWindow.Left, b.srWindow.Top, b.srWindow.Right, b.srWindow.Bottom, limit,
        b.dwCursorPosition.X, b.dwCursorPosition.Y, b.wAttributes);
}
static void records(HANDLE in, const char *what) {
    INPUT_RECORD r[64];
    DWORD n = 0;
    Sleep(200);
    int ok = PeekConsoleInputW(in, r, 64, &n);
    int sizes = 0, buttons = 0;
    for (DWORD i = 0; i < n; ++i) {
        if (r[i].EventType == WINDOW_BUFFER_SIZE_EVENT) {
            COORD c = r[i].Event.WindowBufferSizeEvent.dwSize;
            say("%s大小记录%d\t%dx%d", what, ++sizes, c.X, c.Y);
        } else if (r[i].EventType == MOUSE_EVENT) {
            MOUSE_EVENT_RECORD m = r[i].Event.MouseEvent;
            if (m.dwEventFlags == MOUSE_MOVED) continue;
            say("%s鼠标记录%d\t%d,%d %lx %lx %lx", what, ++buttons, m.dwMousePosition.X, m.dwMousePosition.Y,
                m.dwButtonState, m.dwControlKeyState, m.dwEventFlags);
        }
    }
    say("%s读记录\t%d 大小%d 鼠标%d", what, ok, sizes, buttons);
    FlushConsoleInputBuffer(in);
}
static void probe(HANDLE timer) {
    HWND w = GetConsoleWindow();
    HANDLE in = GetStdHandle(STD_INPUT_HANDLE), out = GetStdHandle(STD_OUTPUT_HANDLE);
    DWORD pid = 0, tid = GetWindowThreadProcessId(w, &pid), mode = 0, om = 0;
    WCHAR text[256] = {0};
    GetClassNameW(w, text, 256);
    char name[512] = {0};
    WideCharToMultiByte(CP_UTF8, 0, text, -1, name, sizeof name, NULL, NULL);
    say("窗口\t%d 是窗口%d 可见%d 类%s", !!w, IsWindow(w), IsWindowVisible(w), name);
    say("归属\t有线程%d 本线程%d 有进程%d 本进程%d", !!tid, tid == GetCurrentThreadId(), !!pid, pid == GetCurrentProcessId());
    say("码页\t%u %u OEM%u", GetConsoleCP(), GetConsoleOutputCP(), GetOEMCP());
    int a = GetConsoleMode(in, &mode), b = GetConsoleMode(out, &om);
    say("模式\t%d %lx %d %lx", a, mode, b, om);
    size_of(out, "初始");
    CONSOLE_FONT_INFOEX f = { .cbSize = sizeof f };
    a = GetCurrentConsoleFontEx(out, FALSE, &f);
    name[0] = 0;
    WideCharToMultiByte(CP_UTF8, 0, f.FaceName, -1, name, sizeof name, NULL, NULL);
    say("字体\t%d %s %dx%d %x %u", a, name, f.dwFontSize.X, f.dwFontSize.Y, f.FontFamily, f.FontWeight);
    CONSOLE_SCREEN_BUFFER_INFOEX e = { .cbSize = sizeof e };
    a = GetConsoleScreenBufferInfoEx(out, &e);
    char colors[256] = {0};
    for (int i = 0; i < 16; ++i) sprintf(colors + strlen(colors), " %06lx", e.ColorTable[i]);
    say("颜色表\t%d 弹出%x%s", a, e.wPopupAttributes, colors);
    a = SetConsoleTitleW(L"标题-123");
    b = GetConsoleTitleW(text, 256) && !wcscmp(text, L"标题-123");
    text[0] = 0;
    int immediate = GetWindowTextW(w, text, 256) && !wcscmp(text, L"标题-123");
    Sleep(100);
    text[0] = 0;
    int later = GetWindowTextW(w, text, 256) && !wcscmp(text, L"标题-123");
    say("标题\t%d 控制台%d 窗口立即%d 稍后%d", a, b, immediate, later);
    if (w) {
        a = ShowWindow(w, SW_HIDE);
        say("藏\t原可见%d 现可见%d", a, IsWindowVisible(w));
        a = ShowWindow(w, SW_SHOW);
        say("显\t原可见%d 现可见%d", a, IsWindowVisible(w));
        SetConsoleMode(in, (mode | ENABLE_WINDOW_INPUT | ENABLE_MOUSE_INPUT | ENABLE_EXTENDED_FLAGS) & ~ENABLE_QUICK_EDIT_MODE);
        FlushConsoleInputBuffer(in);
        a = SetWindowPos(w, NULL, 40, 50, 650, 420, SWP_NOZORDER);
        RECT r = {0};
        GetWindowRect(w, &r);
        say("位置\t%d 原点相符%d 大小相符%d", a, r.left == 40 && r.top == 50, r.right-r.left == 650 && r.bottom-r.top == 420);
        size_of(out, "移动后");
        records(in, "移动后");
        PostMessageW(w, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(20, 40));
        PostMessageW(w, WM_LBUTTONUP, 0, MAKELPARAM(20, 40));
        records(in, "点击后");
    }
    SMALL_RECT rect = {0, 0, 59, 17};
    say("改窗口\t%d", SetConsoleWindowInfo(out, TRUE, &rect));
    size_of(out, "改窗口后");
    say("改缓冲区\t%d", SetConsoleScreenBufferSize(out, (COORD){90, 50}));
    size_of(out, "改缓冲区后");
    records(in, "改缓冲区后");
    rect = (SMALL_RECT){1, 2, 60, 19};
    say("挪窗口\t%d", SetConsoleWindowInfo(out, TRUE, &rect));
    size_of(out, "挪窗口后");
    a = SetConsoleScreenBufferSize(out, (COORD){30, 10});
    say("过小\t%d %lu", a, a ? 0 : GetLastError());
    HANDLE alt = CreateConsoleScreenBuffer(GENERIC_READ|GENERIC_WRITE, 3, NULL, CONSOLE_TEXTMODE_BUFFER, NULL);
    say("备用\t%d", alt != INVALID_HANDLE_VALUE);
    if (alt != INVALID_HANDLE_VALUE) {
        size_of(alt, "备用初始");
        a = SetConsoleActiveScreenBuffer(alt);
        say("切换\t%d 同窗口%d", a, GetConsoleWindow() == w);
        say("切回\t%d", SetConsoleActiveScreenBuffer(out));
        CloseHandle(alt);
    }
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE ready = CreateEventW(&sa, TRUE, FALSE, NULL);
    HANDLE other = start(L's', 0, w, ready);
    if (!other || WaitForSingleObject(ready, 5000) != WAIT_OBJECT_0) {
        say("等同伴\t失败");
        return;
    }
    DWORD ids[16];
    say("程序数\t%lu", GetConsoleProcessList(ids, 16));
    a = FreeConsole();
    say("离开\t%d 无窗口%d 旧窗口还在%d 码页%u", a, !GetConsoleWindow(), IsWindow(w), GetConsoleCP());
    a = AttachConsole(GetProcessId(other));
    say("再接\t%d 错%lu", a, a ? 0 : GetLastError());
    say("再接窗口\t%d", w && GetConsoleWindow() == w);
    CloseHandle(ready);
    CloseHandle(other);
    if (!a || !w) return;
    say("主登记关闭\t%d", SetConsoleCtrlHandler(closing, TRUE));
    SetEvent(timer);
    say("发关闭\t%d", PostMessageW(w, WM_CLOSE, 0, 0));
    Sleep(18000);
}
/* 文档「HandlerRoutine」「GetLargestConsoleWindowSize」。--details 另问未覆盖的情形。 */
static BOOL WINAPI returns_true(DWORD event) {
    return event == CTRL_CLOSE_EVENT;
}
static BOOL WINAPI exits_zero(DWORD event) {
    if (event != CTRL_CLOSE_EVENT) return FALSE;
    ExitProcess(0);
}
static int details(WCHAR role) {
    HWND w = GetConsoleWindow();
    HANDLE out = GetStdHandle(STD_OUTPUT_HANDLE);
    if (!w) return 1;
    if (role == L'd') {
        COORD largest = GetLargestConsoleWindowSize(out);
        say("最大化客户区\t%dx%d 竖条%d 最大格%d×%d", GetSystemMetrics(SM_CXFULLSCREEN),
            GetSystemMetrics(SM_CYFULLSCREEN), GetSystemMetrics(SM_CXVSCROLL), largest.X, largest.Y);
        if (SetConsoleScreenBufferSize(out, (COORD){300, 100})) size_of(out, "大缓冲区");
    }
    if (role == L't' && !SetConsoleCtrlHandler(returns_true, TRUE)) return 1;
    if (role == L'z' && !SetConsoleCtrlHandler(exits_zero, TRUE)) return 1;
    if (!PostMessageW(w, WM_CLOSE, 0, 0)) return 1;
    Sleep(9000);
    return 2;
}
static const WCHAR key[] = L"Console\\%%Startup";
static const WCHAR *names[] = {L"DelegationConsole", L"DelegationTerminal"};
static const WCHAR legacy[] = L"{B23D10C0-E52E-411E-9D5B-C09FDF709C7D}";
static struct { DWORD type, len; BYTE data[4096]; LONG status; } old[2];

int wmain(int argc, WCHAR **argv) {
    if (!GetModuleFileNameW(NULL, me, MAX_PATH)) return 1;
    if (argc == 8 && wcslen(argv[2]) < MAX_PATH) {
        wcscpy(path, argv[2]);
        done = (HANDLE)(uintptr_t)_wcstoui64(argv[7], NULL, 10);
        if (wcschr(L"dtz", *argv[1])) return details(*argv[1]);
        if (wcschr(L"orci", *argv[1])) {
            shared = (HWND)(uintptr_t)_wcstoui64(argv[3], NULL, 10);
            first_pid = wcstoul(argv[5], NULL, 10);
            first_tid = wcstoul(argv[6], NULL, 10);
            return owners(*argv[1], (HANDLE)(uintptr_t)_wcstoui64(argv[4], NULL, 10));
        }
        if (*argv[1] == L's') {
            HWND w = (HWND)(uintptr_t)_wcstoui64(argv[3], NULL, 10);
            HANDLE ready = (HANDLE)(uintptr_t)_wcstoui64(argv[4], NULL, 10);
            second = 1;
            say("继承\t同窗口%d", w && GetConsoleWindow() == w);
            FreeConsole();
            BOOL ok = AttachConsole(ATTACH_PARENT_PROCESS);
            say("接父进程\t%d 同窗口%d", ok, w && GetConsoleWindow() == w);
            say("同伴登记关闭\t%d", SetConsoleCtrlHandler(closing, TRUE));
            SetEvent(ready);
            Sleep(17000);
        } else if (*argv[1] == L'a') {
            say("分配前\t无窗口%d 码页%u", !GetConsoleWindow(), GetConsoleCP());
            BOOL ok = AllocConsole();
            say("分配\t%d 有窗口%d", ok, !!GetConsoleWindow());
            ok = AllocConsole();
            say("重复分配\t%d %lu", ok, ok ? 0 : GetLastError());
            HWND oldwin = GetConsoleWindow();
            FreeConsole();
            for (int i = 0; i < 100 && IsWindow(oldwin); ++i) Sleep(20);
            say("最后离开\t窗口消失%d", oldwin && !IsWindow(oldwin));
        } else probe((HANDLE)(uintptr_t)_wcstoui64(argv[4], NULL, 10));
        return 0;
    }
    BOOL list = argc == 2 && !wcscmp(argv[1], L"--list");
    if (list && !SetEnvironmentVariableW(L"CONWIN_QUERY_LIST", L"1")) return 1;
    BOOL extra = list || (argc == 2 && !wcscmp(argv[1], L"--owner"));
    BOOL more = argc == 2 && !wcscmp(argv[1], L"--details");
    if ((!extra && !more && argc != 1) || !GetTempFileNameW(L".", L"cnw", 0, path)) return 1;
    if (!make_gui()) { DeleteFileW(path); return 1; }
    HKEY h;
    DWORD made;
    int result = 1, changed = 0;
    stop = CreateEventW(NULL, TRUE, FALSE, NULL);
    restored = CreateEventW(NULL, TRUE, FALSE, NULL);
    if (!stop || !restored || !SetConsoleCtrlHandler(interrupted, TRUE)) goto finish;
    if (RegCreateKeyExW(HKEY_CURRENT_USER, key, 0, NULL, 0, KEY_QUERY_VALUE|KEY_SET_VALUE,
                        NULL, &h, &made)) goto finish;
    /* 文档「RegQueryValueExW」。先留两份原始类型和字节，任一读不全就不写。 */
    for (int i = 0; i < 2; ++i) {
        old[i].len = sizeof old[i].data;
        LONG s = old[i].status = RegQueryValueExW(h, names[i], NULL, &old[i].type, old[i].data, &old[i].len);
        if (s && s != ERROR_FILE_NOT_FOUND) goto restore;
    }
    for (; changed < 2; ++changed)
        if (RegSetValueExW(h, names[changed], 0, REG_SZ, (const BYTE *)legacy, sizeof legacy)) goto restore;
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE timer = CreateEventW(&sa, TRUE, FALSE, NULL);
    done = CreateEventW(&sa, TRUE, FALSE, NULL);
    if (!timer || !done) goto restore;
    result = 0;
    for (int i = 0; i < (more ? 3 : 2); ++i) {
        if (more) {
            HANDLE child = start(L"dtz"[i], CREATE_NEW_CONSOLE, NULL, timer);
            DWORD code;
            HANDLE waiting[] = {child, stop};
            if (!child || WaitForMultipleObjects(2, waiting, FALSE, 30000) || !GetExitCodeProcess(child, &code)) {
                result = 1;
                break;
            }
            say("%s\t%lx", i == 0 ? "默认关闭" : i == 1 ? "返回真" : "主动退出零", code);
            CloseHandle(child);
            continue;
        }
        if (extra) {
            ResetEvent(timer);
            HANDLE owner = start(i ? L'r' : L'o', CREATE_NEW_CONSOLE, NULL, timer);
            DWORD code;
            HANDLE waiting[] = {owner, stop};
            if (!owner || WaitForMultipleObjects(2, waiting, FALSE, 30000) ||
                !GetExitCodeProcess(owner, &code) || code || WaitForSingleObject(timer, 15000)) {
                result = 1;
                break;
            }
            CloseHandle(owner);
            continue;
        }
        HANDLE child = start(i ? L'w' : L'a', i ? CREATE_NEW_CONSOLE : 0, NULL, i ? timer : NULL);
        if (!child) { result = 1; break; }
        HANDLE events[] = {timer, child, stop};
        BOOL sent = i && WaitForMultipleObjects(3, events, FALSE, 30000) == WAIT_OBJECT_0;
        ULONGLONG t = GetTickCount64();
        DWORD wait = WaitForMultipleObjects(2, events+1, FALSE, 30000), code = 0;
        GetExitCodeProcess(child, &code);
        if (i) {
            ULONGLONG ms = GetTickCount64() - t;
            say("主退出\t等待%lu 码%lx 关后%s", wait, code, !sent ? "没发" :
                ms < 1000 ? "不到1秒" : ms < 4000 ? "1至4秒" : ms < 7000 ? "4至7秒" :
                ms < 14000 ? "7至14秒" : "至少14秒");
            /* conwin 的同伴可能在「主退出」之后才收到通知，等它写完再读文件。 */
            if (sent && !wait && WaitForSingleObject(done, 7000)) result = 1;
        } else say("分配退出\t等待%lu 码%lx", wait, code);
        CloseHandle(child);
        if (wait) { result = 1; break; }
    }
    CloseHandle(timer);
    CloseHandle(done);
restore:
    while (changed) {
        int i = --changed;
        LONG s = old[i].status ? RegDeleteValueW(h, names[i]) :
            RegSetValueExW(h, names[i], 0, old[i].type, old[i].data, old[i].len);
        if (s) { fprintf(stderr, "还原失败 %d %ld\n", i, s); result = 2; }
    }
    RegCloseKey(h);
    if (made == REG_CREATED_NEW_KEY && result != 2) {
        DWORD count;
        if (RegOpenKeyExW(HKEY_CURRENT_USER, key, 0, KEY_QUERY_VALUE, &h)) result = 2;
        else {
            LONG s = RegQueryInfoKeyW(h, NULL, NULL, NULL, NULL, NULL, NULL, &count, NULL, NULL, NULL, NULL);
            RegCloseKey(h);
            if (s || (!count && RegDeleteKeyW(HKEY_CURRENT_USER, key))) result = 2;
        }
    }
finish:
    if (restored) SetEvent(restored);
    {
        FILE *f = _wfopen(path, L"rb");
        if (f) { int ch; while ((ch = fgetc(f)) != EOF) putchar(ch); fclose(f); }
    }
    DeleteFileW(gui);
    DeleteFileW(path);
    if (!result) puts("END");
    return result;
}
