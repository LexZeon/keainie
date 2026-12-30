// SPDX-License-Identifier: MIT
// 据微软 SendMessageTimeoutW、WM_GETTEXT：窗口所在的线程正忙，别的进程隔一会儿来问一次标题、问不到就走（任务栏、监视工具都这样）。
// 问了两千回以后，忙的那个程序的地址空间有没有被占掉；它忙完以后还答不答。父进程开窗口，忙的时候不取消息，子进程问。
// 只登记 32 位：64 位程序查得到 Mac 自己的内存，忽多忽少。库：-luser32
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>

static ULONG64 taken(void)
{
    MEMORY_BASIC_INFORMATION m;
    SYSTEM_INFO s;
    ULONG64 sum = 0;
    GetSystemInfo(&s);
    for (char *p = s.lpMinimumApplicationAddress; p < (char *)s.lpMaximumApplicationAddress && VirtualQuery(p, &m, sizeof(m));
         p = (char *)m.BaseAddress + m.RegionSize)
        if (m.State != MEM_FREE && m.Type == MEM_PRIVATE) sum += m.RegionSize;
    return sum;
}

int main(int argc, char **argv)
{
    WCHAR text[300];
    if (argc > 1) {
        HWND h = (HWND)(ULONG_PTR)strtoull(argv[1], NULL, 16);
        DWORD_PTR r;
        int answered = 0;
        for (int i = 0; i < 2000; i++) answered += SendMessageTimeoutW(h, WM_GETTEXT, 300, (LPARAM)text, SMTO_NORMAL, 1, &r) != 0;
        printf("BA/answered %d\n", answered);
        return 0;
    }
    HWND h = CreateWindowExW(0, L"STATIC", L"busy", WS_POPUP, 0, 0, 10, 10, NULL, NULL, NULL, NULL);
    MSG m;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {}
    char line[600], path[300];
    GetModuleFileNameA(NULL, path, sizeof(path));
    snprintf(line, sizeof(line), "\"%s\" %llx", path, (ULONG64)(ULONG_PTR)h);
    STARTUPINFOA si = { sizeof(si) };
    PROCESS_INFORMATION pi;
    ULONG64 before = taken();
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return 1;
    printf("BA/done %d\n", WaitForSingleObject(pi.hProcess, 60000) == WAIT_OBJECT_0);
    printf("BA/busy %s\n", taken() < before + (4 << 20) ? "same" : "more");
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {}
    printf("BA/after %s %d\n", taken() < before + (4 << 20) ? "same" : "more", GetWindowTextW(h, text, 300));
    return 0;
}
