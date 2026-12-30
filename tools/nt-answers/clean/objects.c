// SPDX-License-Identifier: MIT
// 据微软 CreateFileMappingW、CreateWaitableTimerExW 和总卷的 named_again_openif。
// 同名重开、跨类型撞名、只关一个引用、最后一个也关掉，四种情况分别看返回值和错误。
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>

static HANDLE create(const WCHAR *name, int timer, DWORD size)
{
    SetLastError(777);
    if (timer) return CreateWaitableTimerExW(NULL, name, 0, TIMER_ALL_ACCESS);
    return CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, size, name);
}

static int collision(const WCHAR *name, int timer)
{
    HANDLE h = create(name, timer, 4096);
    DWORD e = GetLastError();
    printf("clash %d handle=%d error=%lu\n", timer, !!h, e);
    if (h) CloseHandle(h);
    return h || e != ERROR_INVALID_HANDLE;
}

static int exercise(int timer)
{
    WCHAR name[80];
    swprintf(name, 80, L"Local\\B126-%lu-%d", GetCurrentProcessId(), timer);
    HANDLE a = create(name, timer, 4096);
    DWORD e = GetLastError();
    printf("first %d handle=%d error=%lu\n", timer, !!a, e);
    if (!a || e == ERROR_ALREADY_EXISTS) {
        if (a) CloseHandle(a);
        return 2;
    }
    HANDLE b = create(name, timer, 8192);
    e = GetLastError();
    printf("again %d handle=%d error=%lu\n", timer, !!b, e);
    int failed = !b || e != ERROR_ALREADY_EXISTS;
    failed |= collision(name, !timer);
    CloseHandle(a);
    if (b) {
        failed |= collision(name, !timer);
        if (!timer) {
            void *view = MapViewOfFile(b, FILE_MAP_READ, 0, 0, 8192);
            e = view ? 0 : GetLastError();
            printf("larger %d error=%lu\n", !!view, e);
            if (view) UnmapViewOfFile(view);
        }
        CloseHandle(b);
    }
    HANDLE replacement = create(name, !timer, 4096);
    e = GetLastError();
    printf("replace %d handle=%d error=%lu\n", !timer, !!replacement, e);
    if (replacement) CloseHandle(replacement);
    return failed;
}

int main(void)
{
    int a = exercise(0);
    int b = exercise(1);
    return a > b ? a : b;
}
