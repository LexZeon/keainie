// SPDX-License-Identifier: MIT
// 据 threads.c 的 quietly。只在本进程开立刻返回的线程，问 ZeroBits 边界，状态不预设。
#include <windows.h>
#include <stdio.h>

typedef LONG (NTAPI *Create)(HANDLE *, DWORD, void *, HANDLE, void *, void *, ULONG,
                             SIZE_T, SIZE_T, SIZE_T, void *);
static DWORD WINAPI done(void *value)
{
    return (DWORD)(ULONG_PTR)value;
}

int main(void)
{
    static const unsigned bits[] = {0, 1, 20, 21, 22, 23, 30, 31, 32, 33};
    union { FARPROC p; Create create; } f;
    f.p = GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtCreateThreadEx");
    if (!f.p) return 2;
    for (unsigned i = 0; i < sizeof bits / sizeof *bits; ++i) {
        HANDLE h = INVALID_HANDLE_VALUE;
        DWORD wait = ~0u, code = ~0u;
        LONG st = f.create(&h, THREAD_ALL_ACCESS, NULL, GetCurrentProcess(), (void *)done,
                           (void *)(ULONG_PTR)37, 0, bits[i], 0, 0, NULL);
        int valid = h && h != INVALID_HANDLE_VALUE;
        if (st >= 0 && valid) {
            wait = WaitForSingleObject(h, 5000);
            if (wait == WAIT_OBJECT_0) GetExitCodeThread(h, &code);
            CloseHandle(h);
        }
        printf("bits %u %08lx handle=%s wait=%lx exit=%lx\n", bits[i], (ULONG)st,
               valid ? "set" : h ? "kept" : "null", wait, code);
        if (st >= 0 && (!valid || wait != WAIT_OBJECT_0)) return 2;
    }
    return 0;
}
