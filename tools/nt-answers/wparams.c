// SPDX-License-Identifier: LGPL-2.1-or-later
// 发给别的线程、别的进程的窗口的系统消息，wParam 到了那边还是不是原来的数，两种位数各问一遍：0 到 3FF 每条发两回，wParam 是 -16 和
// 0x12345678，lParam 指着一块清零的内存，窗口过程把收到的 wParam 答回来。发不过去的不算，只打和发的不一样的
// （文档「SendMessageW」）；wParam 是指针的那几条换成了那边的地址，打 p、只给人看。0x49 不发：64 位的真 Windows 收到这样的参数，进程就没了（c0000374）。
// 编：gcc -O1 wparams.c -luser32（32 位的 i686-w64-mingw32-gcc）
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <string.h>

static BYTE room[0x4000] __attribute__((aligned(16)));

// 这个进程自己要了几块内存（一次要的算一块）
static LRESULT held(void)
{
    LRESULT all = 0;
    void *last = NULL;
    MEMORY_BASIC_INFORMATION m;
    for (char *at = NULL; VirtualQuery(at, &m, sizeof m) == sizeof m && (char *)m.BaseAddress + m.RegionSize > at; at = (char *)m.BaseAddress + m.RegionSize)
        if (m.State != MEM_FREE && m.Type == MEM_PRIVATE && m.AllocationBase != last) all++, last = m.AllocationBase;
    return all;
}

static WPARAM came[0x400];
static int arrived[0x400];

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    (void)l;
    if (m == WM_APP) PostQuitMessage(0);
    // 建窗口时的几条照常
    if (!GetPropW(h, L"up")) return DefWindowProcW(h, m, w, l);
    if (m == WM_APP + 1) SetEvent((HANDLE)l);
    if (m == WM_APP + 2) return held();
    if (m < 0x400) came[m] = w, arrived[m]++;
    return (LRESULT)w;
}
static HWND make(const WCHAR *title)
{
    WNDCLASSW c = {.lpfnWndProc = proc, .lpszClassName = L"KeainieWparams", .hInstance = GetModuleHandleW(NULL)};
    RegisterClassW(&c);
    HWND h = CreateWindowW(c.lpszClassName, title, WS_OVERLAPPEDWINDOW, 10, 10, 200, 100, NULL, NULL, c.hInstance, NULL);
    SetPropW(h, L"up", (HANDLE)1);
    return h;
}
static HWND other;
static DWORD WINAPI pump(void *ready)
{
    MSG m;
    other = make(L"KeainieWparamsThread");
    SetEvent(ready);
    while (GetMessageW(&m, NULL, 0, 0) > 0) DispatchMessageW(&m);
    return 0;
}

static void sweep(const char *who, HWND to)
{
    static const LONG_PTR values[] = {-16, 0x12345678};
    for (int v = 0; v < 2; v++) {
        int sent = 0;
        for (UINT m = 0; m < 0x400; m++) {
            DWORD_PTR got = 0;
            // 取一项的字的，底座先问那边多长：这个窗口过程答的是 wParam，问不成
            if (m == 0x49 || (*who == 'p' && (m == CB_GETLBTEXT || m == LB_GETTEXT))) continue;
            memset(room, 0, sizeof room);
            if (!SendMessageTimeoutW(to, m, (WPARAM)values[v], (LPARAM)room, SMTO_ABORTIFHUNG, 5000, &got)) continue;
            sent++;
            if (got == (DWORD_PTR)values[v]) continue;
            if (got > 0xffff && (got ^ values[v]) > 0xffff) printf("Wparams/info_%s_%lx_%x\tp\n", who, (DWORD)values[v], m);
            else printf("Wparams/%s_%lx_%x\t%llx\n", who, (DWORD)values[v], m, (ULONGLONG)got);
        }
        printf("Wparams/info_%s_%lx_sent\t%d\n", who, (DWORD)values[v], sent);
        fflush(stdout);
    }
}

// 投递的（lParam 是 0）：WM_QUIT 收了就停，0x3E0 以上的是 DDE 的，有自己的规矩，不投；WM_GETICON 系统自己也在发，0x60 没有文档，不看
static void posted(void)
{
    static const LONG_PTR values[] = {-16, 0x12345678};
    HANDLE done = CreateEventW(NULL, FALSE, FALSE, NULL);
    for (int v = 0; v < 2; v++) {
        int sent = 0;
        BOOL went[0x3E0] = {0};
        memset(arrived, 0, sizeof arrived);
        for (UINT m = 0; m < 0x3E0; m++)
            if (m != 0x49 && m != 0x60 && m != WM_GETICON && m != WM_QUIT) sent += went[m] = PostMessageW(other, m, (WPARAM)values[v], 0) != 0;
        PostMessageW(other, WM_APP + 1, 0, (LPARAM)done);
        WaitForSingleObject(done, 20000);
        for (UINT m = 0; m < 0x3E0; m++)
            if (went[m] && arrived[m] && came[m] != (WPARAM)values[v]) printf("Wparams/posted_%lx_%x\t%llx\n", (DWORD)values[v], m, (ULONGLONG)came[m]);
        printf("Wparams/info_posted_%lx_sent\t%d\n", (DWORD)values[v], sent);
        fflush(stdout);
    }
}

// 自己线程的窗口的别的几种发法，给线程投递的
static void ways(HWND mine)
{
    static const UINT some[] = {WM_SETHOTKEY, EM_SETPASSWORDCHAR, WM_CHAR, WM_SYSCHAR, CB_DIR};
    MSG m;
    for (int i = 0; i < 5; i++) {
        const WPARAM value = 0x12345678;
        memset(room, 0, sizeof room);
        came[some[i]] = 0;
        LRESULT got = SendMessageW(mine, some[i], value, (LPARAM)room);
        printf("Wparams/own_send_%x\t%llx %llx\n", some[i], (ULONGLONG)(ULONG_PTR)got, (ULONGLONG)came[some[i]]);
        LPARAM with = some[i] == CB_DIR ? 0 : (LPARAM)room;
        came[some[i]] = 0;
        BOOL sent = SendNotifyMessageW(mine, some[i], value, with);
        printf("Wparams/own_notify_%x\t%d %llx\n", some[i], sent, (ULONGLONG)came[some[i]]);
        came[some[i]] = 0;
        sent = SendMessageCallbackW(mine, some[i], value, with, NULL, 0);
        printf("Wparams/own_callback_%x\t%d %llx\n", some[i], sent, (ULONGLONG)came[some[i]]);
        sent = PostThreadMessageW(GetCurrentThreadId(), some[i], value, 0);
        BOOL there = PeekMessageW(&m, (HWND)-1, some[i], some[i], PM_REMOVE);
        printf("Wparams/thread_post_%x\t%d %d %llx\n", some[i], sent, there, there ? (ULONGLONG)m.wParam : 0);
    }
    // 不等的带指针的不收，自己线程的窗口也这样（文档「SendNotifyMessageW」）：不收的一条一行，后面是错误码。给所有顶层窗口发的见 broadcast
    for (int null = 0; null < 2; null++) {
        for (UINT m = 0; m < 0x3E0; m++) {
            if (m == 0x49) continue;
            SetLastError(0);
            memset(room, 0, sizeof room);
            if (SendNotifyMessageW(mine, m, 0, null ? 0 : (LPARAM)room)) continue;
            printf("Wparams/own_notify_%s_%x\t%lu\n", null ? "null" : "pointer", m, GetLastError());
        }
    }
    fflush(stdout);
}
// 群发带指针的（文档「WM_SETTINGCHANGE」就是这样发的）：收不收，自己的窗口收到没有
static void broadcast(void)
{
    static const UINT some[] = {WM_SETTINGCHANGE, WM_DEVMODECHANGE};
    for (int i = 0; i < 2; i++) {
        came[some[i]] = 0, arrived[some[i]] = 0;
        SetLastError(0);
        BOOL sent = SendNotifyMessageW(HWND_BROADCAST, some[i], 7, (LPARAM)L"KeainieProbe");
        DWORD error = GetLastError();
        Sleep(200);
        // 这个进程两个顶层窗口：别的线程的先收到，自己线程的等它取消息时才收到
        int before = arrived[some[i]];
        MSG m;
        PeekMessageW(&m, NULL, WM_APP + 9, WM_APP + 9, PM_NOREMOVE);
        printf("Wparams/broadcast_notify_%x\t%d e=%lu came=%d then=%d %llx\n", some[i], sent, sent ? 0 : error, before, arrived[some[i]], (ULONGLONG)came[some[i]]);
        arrived[some[i]] = 0;
        SetLastError(0);
        sent = SendMessageCallbackW(HWND_BROADCAST, some[i], 7, (LPARAM)L"KeainieProbe", NULL, 0);
        error = GetLastError();
        Sleep(200);
        printf("Wparams/broadcast_callback_%x\t%d e=%lu came=%d\n", some[i], sent, sent ? 0 : error, arrived[some[i]]);
    }
    fflush(stdout);
}

int main(int argc, char **argv)
{
    HANDLE ready = CreateEventW(NULL, FALSE, FALSE, L"KeainieWparamsReady");
    if (argc > 1) {
        make(L"KeainieWparamsProcess");
        SetEvent(ready);
        MSG m;
        while (GetMessageW(&m, NULL, 0, 0) > 0) DispatchMessageW(&m);
        return 0;
    }
    CreateThread(NULL, 0, pump, ready, 0, NULL);
    WaitForSingleObject(ready, 20000);
    sweep("thread", other);
    posted();
    HWND mine = make(L"KeainieWparamsOwn");
    sweep("own", mine);
    ways(mine);
    broadcast();
    DestroyWindow(mine);
    PostMessageW(other, WM_APP, 0, 0);
    char line[600];
    STARTUPINFOA s = {.cb = sizeof s};
    PROCESS_INFORMATION child;
    snprintf(line, sizeof line, "\"%s\" child", argv[0]);
    if (CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &s, &child)) {
        WaitForSingleObject(ready, 30000);
        HWND h = FindWindowW(L"KeainieWparams", L"KeainieWparamsProcess");
        sweep("process", h);
        // 别的进程发来的带着东西，收的那头用完要还：发三千条，那边要的内存不跟着多（漏了就多三千块；底座上 Mac 自己的
        // 分配器会多占一两块，不算）
        WCHAR text[2000];
        for (int i = 0; i < 1999; i++) text[i] = L'x';
        text[1999] = 0;
        for (int i = 0; i < 20; i++) SendMessageW(h, WM_SETTEXT, 0, (LPARAM)text);
        LRESULT before = SendMessageW(h, WM_APP + 2, 0, 0);
        for (int i = 0; i < 3000; i++) SendMessageW(h, WM_SETTEXT, 0, (LPARAM)text);
        LRESULT after = SendMessageW(h, WM_APP + 2, 0, 0);
        printf("Wparams/process_room_kept\t%d\nWparams/info_process_room\t%ld %ld\n", after - before > 2500, (long)before, (long)after);
        PostMessageW(h, WM_APP, 0, 0);
        if (WaitForSingleObject(child.hProcess, 5000)) TerminateProcess(child.hProcess, 0);
    }
    printf("Wparams/end\tok\n");
    return 0;
}
