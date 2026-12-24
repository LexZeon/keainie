/* SPDX-License-Identifier: MIT
 * NtQueryInformationProcess 第 58 类（一个进程里有哪些句柄）和第 51 类：Chromium 的沙箱靠 58 找出要关掉的句柄。没有公开文档。
 * 每行一个答案：HT/<题>\t<答案>。
 * 库：-lntdll */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>
static HANDLE me = (HANDLE)-1;
static char big[0x40000];
static void bits(const char *what, int cls)
{
    ULONG got, n, i; NTSTATUS s; HANDLE ev = CreateEventA(0, 0, 0, 0), mu = CreateMutexA(0, 0, 0), sem = CreateSemaphoreA(0, 1, 2, 0); DWORD count = 0;
    memset(big, 0xAA, sizeof big); got = 0x5555;
    s = NtQueryInformationProcess(me, cls, big, sizeof big, &got);
    GetProcessHandleCount(me, &count);
    printf("HT/%s_all\t%08lx\n", what, s);
    if (cls == 58 && !s) {
        ULONG *h = (ULONG *)big; int up = 1, zero = 0, evs = 0, others = 0;
        n = got / 4;
        for (i = 0; i < n; i++) { if (i && h[i] <= h[i - 1]) up = 0; if (!h[i]) zero++; if (h[i] == (ULONG)(ULONG_PTR)ev) evs++; if (h[i] == (ULONG)(ULONG_PTR)mu || h[i] == (ULONG)(ULONG_PTR)sem) others++; }
        printf("HT/%s_shape\tn_is_count=%d ascending=%d zeros=%d event=%d others=%d rem=%lu after=%08lx\n", what, n == count, up, zero, evs, others, got % 4, h[n]);
        CloseHandle(ev);
        s = NtQueryInformationProcess(me, cls, big, sizeof big, &got);
        for (evs = 0, i = 0; i < got / 4; i++) evs += h[i] == (ULONG)(ULONG_PTR)ev;
        printf("HT/%s_closed\t%08lx less=%d event=%d\n", what, s, (int)(n - got / 4), evs);
        n = got;
    } else {
        ULONG64 *q = (ULONG64 *)big; ULONG k; int found = 0;
        printf("HT/%s_head\tcount_is_count=%d reserved=%llx size_is=%d\n", what, q[0] == count, q[1], got == 16 + q[0] * 40);
        for (k = 0; k < q[0] && k < 1000; k++) { ULONG64 *e = q + 2 + k * 5; if (e[0] == (ULONG64)ev) { found = 1; printf("HT/%s_event\thandles=%llu pointers_high=%d access=%08x type=%s attributes=%x reserved=%x\n", what, e[1], e[2] > 1000, (unsigned)e[3], (unsigned)(e[3] >> 32) ? "some" : "0", (unsigned)e[4], (unsigned)(e[4] >> 32)); } }
        printf("HT/%s_found\t%d\n", what, found);
        CloseHandle(ev); n = got;
    }
    { ULONG sizes[] = {0, 1, 3, 4, 7, 8, 15, 16, 17, 40, 56, 0}, j;
      for (j = 0; j < 11; j++) { memset(big, 0xAA, 256); got = 0x5555; s = NtQueryInformationProcess(me, cls, big, sizes[j], &got);
        printf("HT/%s_size_%lu\t%08lx got=%s first_written=%d last_written=%d\n", what, sizes[j], s, got == n ? "all" : got == sizes[j] ? "size" : got == 0x5555 ? "untouched" : got == 0 ? "0" : "other", *(ULONG *)big != 0xAAAAAAAA, sizes[j] >= 4 && *(ULONG *)(big + sizes[j] / 4 * 4 - 4) != 0xAAAAAAAA); } }
    got = 0x5555; s = NtQueryInformationProcess(me, cls, big, n, &got); printf("HT/%s_exact\t%08lx %d\n", what, s, got == n);
    got = 0x5555; s = NtQueryInformationProcess(me, cls, big, n - 4, &got); printf("HT/%s_exact_less_4\t%08lx got=%s\n", what, s, got == n ? "all" : got == n - 4 ? "size" : got == 0x5555 ? "untouched" : "other");
    s = NtQueryInformationProcess(me, cls, big + 1, sizeof big - 1, &got); printf("HT/%s_odd\t%08lx\n", what, s);
    s = NtQueryInformationProcess(me, cls, big, sizeof big, NULL); printf("HT/%s_no_length\t%08lx\n", what, s);
    s = NtQueryInformationProcess(me, cls, NULL, 0x1000, &got); printf("HT/%s_null\t%08lx\n", what, s);
    s = NtQueryInformationProcess((HANDLE)0xbad0, cls, big, sizeof big, &got); printf("HT/%s_bad_handle\t%08lx\n", what, s);
    { DWORD a[] = {0x400, 0x1000, 0x40, 0x440, 0x410, 0x1010}, j;
      for (j = 0; j < 6; j++) { HANDLE p = OpenProcess(a[j], 0, GetCurrentProcessId()); s = NtQueryInformationProcess(p, cls, big, sizeof big, &got); printf("HT/%s_access_%lx\t%08lx\n", what, a[j], s); CloseHandle(p); } }
    CloseHandle(mu); CloseHandle(sem);
}
int main(int argc, char **argv)
{
    if (argc > 1 && !strcmp(argv[1], "child")) { Sleep(20000); return 0; }
    bits("table", 58); bits("snapshot", 51);
    { STARTUPINFOA si = {sizeof si}; PROCESS_INFORMATION pi; char self[MAX_PATH], line[400]; ULONG got; NTSTATUS s; ULONG *h = (ULONG *)big; DWORD count; HANDLE copy; int f = 0; ULONG i;
      GetModuleFileNameA(0, self, MAX_PATH); sprintf(line, "\"%s\" child", self);
      CreateProcessA(0, line, 0, 0, 0, CREATE_SUSPENDED, 0, 0, &si, &pi);
      DuplicateHandle(me, pi.hThread, pi.hProcess, &copy, 0, 0, 2);
      s = NtQueryInformationProcess(pi.hProcess, 58, big, sizeof big, &got); GetProcessHandleCount(pi.hProcess, &count);
      for (i = 0; !s && i < got / 4; i++) f += h[i] == (ULONG)(ULONG_PTR)copy;
      printf("HT/child_table\t%08lx is_count=%d copy=%d\n", s, got / 4 == count, f);
      TerminateProcess(pi.hProcess, 0); WaitForSingleObject(pi.hProcess, 5000);
      got = 0x5555; s = NtQueryInformationProcess(pi.hProcess, 58, big, sizeof big, &got); printf("HT/dead_table\t%08lx got=%lx\n", s, got);
    }
    return 0;
}
