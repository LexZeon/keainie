/* SPDX-License-Identifier: MIT
 * ReadProcessMemory、WriteProcessMemory 跨到不能用的一页时给多少：自己、别的进程，几种大小。能用的那段有 0x20000 长，后面没提交 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
typedef LONG (NTAPI *rw_t)(HANDLE, void *, void *, SIZE_T, SIZE_T *);
int main(int argc, char **argv)
{
    if (argc > 1 && !strcmp(argv[1], "child")) { Sleep(20000); return 0; }
    HMODULE nt = GetModuleHandleA("ntdll");
    rw_t rd = (rw_t)(void *)GetProcAddress(nt, "NtReadVirtualMemory"), wr = (rw_t)(void *)GetProcAddress(nt, "NtWriteVirtualMemory");
    char me[MAX_PATH], line[MAX_PATH + 20]; GetModuleFileNameA(NULL, me, MAX_PATH); snprintf(line, sizeof(line), "\"%s\" child", me);
    STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi; CreateProcessA(NULL, line, NULL, NULL, FALSE, CREATE_SUSPENDED, NULL, NULL, &si, &pi);
    HANDLE who[2] = { (HANDLE)-1, pi.hProcess };
    /* 离边界多远起、一共多少 */
    static const unsigned cases[][2] = { { 0x10, 0x20 }, { 0x100, 0x1ff }, { 0x100, 0x200 }, { 0x100, 0x201 }, { 0x100, 0x400 }, { 0x800, 0x1000 }, { 0x1000, 0x1010 }, { 0x1000, 0x2000 }, { 0x1800, 0x2800 }, { 0x3000, 0x8000 }, { 0x10000, 0x18000 }, { 0x12345, 0x20000 }, { 0x20000, 0x20001 } };
    static char near_[0x40000];
    for (int w = 0; w < 2; w++) {
        char *p = VirtualAllocEx(who[w], NULL, 0x40000, MEM_RESERVE, PAGE_READWRITE); VirtualAllocEx(who[w], p, 0x20000, MEM_COMMIT, PAGE_READWRITE);
        for (unsigned i = 0; i < sizeof(cases) / sizeof(*cases); i++) {
            char *at = p + 0x20000 - cases[i][0]; SIZE_T n = 0xa5, m = 0xa5; SIZE_T given = 0;
            memset(near_, 7, sizeof(near_)); LONG s = rd(who[w], at, near_, cases[i][1], &n); while (given < sizeof(near_) && near_[given] == 0) given++;
            memset(near_, 0, sizeof(near_)); LONG t = wr(who[w], at, near_, cases[i][1], &m);
            printf("答 XP/%s_%x_of_%x read=%08lx n=%llx given=%llx write=%08lx n=%llx\n", w ? "child" : "self", cases[i][0], cases[i][1], (unsigned long)s, (unsigned long long)n, (unsigned long long)given, (unsigned long)t, (unsigned long long)m);
        }
        /* 自己这边的缓冲区只有前一半能用 */
        char *half = VirtualAlloc(NULL, 0x4000, MEM_RESERVE, PAGE_READWRITE); VirtualAlloc(half, 0x2000, MEM_COMMIT, PAGE_READWRITE); SIZE_T n = 0xa5, m = 0xa5;
        LONG s = rd(who[w], p, half + 0x1000, 0x2000, &n), t = wr(who[w], p, half + 0x1000, 0x2000, &m); printf("答 XP/%s_half_buffer read=%08lx n=%llx write=%08lx n=%llx\n", w ? "child" : "self", (unsigned long)s, (unsigned long long)n, (unsigned long)t, (unsigned long long)m);
        /* 中间有一页不许碰、只读的 */
        DWORD old; VirtualProtectEx(who[w], p + 0x2000, 0x1000, PAGE_NOACCESS, &old); n = m = 0xa5; s = rd(who[w], p, near_, 0x4000, &n); t = wr(who[w], p, near_, 0x4000, &m);
        printf("答 XP/%s_hole read=%08lx n=%llx write=%08lx n=%llx\n", w ? "child" : "self", (unsigned long)s, (unsigned long long)n, (unsigned long)t, (unsigned long long)m);
        /* 保护页：读了、写了以后还是不是保护页 */
        VirtualProtectEx(who[w], p + 0x5000, 0x1000, PAGE_READWRITE | PAGE_GUARD, &old); MEMORY_BASIC_INFORMATION b; n = 0xa5; s = rd(who[w], p + 0x5000, near_, 0x10, &n); VirtualQueryEx(who[w], p + 0x5000, &b, sizeof(b));
        printf("答 XP/%s_guard read=%08lx n=%llx protect=%lx\n", w ? "child" : "self", (unsigned long)s, (unsigned long long)n, b.Protect);
    }
    TerminateProcess(pi.hProcess, 0); return 0;
}
