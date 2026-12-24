/* SPDX-License-Identifier: MIT
 * PAGE_TARGETS_INVALID / PAGE_TARGETS_NO_UPDATE（0x40000000，文档「Memory Protection Constants」）：JIT 要代码页时带着它。
 * 哪些保护能带、VirtualQuery 看到的是什么、改保护、共享内存。一行一个答案：Targets/<题>\t<答案>。 */
#include <windows.h>
#include <stdio.h>
#define T 0x40000000u
static const char *look(void *p)
{
    static char out[4][64];
    static int at;
    char *o = out[at = (at + 1) & 3];
    MEMORY_BASIC_INFORMATION m;
    VirtualQuery(p, &m, sizeof m);
    sprintf(o, "state=%lx protect=%lx first=%lx", m.State, m.Protect, m.AllocationProtect);
    return o;
}
int main(void)
{
    static const DWORD kinds[] = {0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x104, 0x120, 0x140, 0x220, 0x00};
    char *p;
    DWORD old;
    int i;
    for (i = 0; i < 13; i++) {
        SetLastError(0);
        p = VirtualAlloc(NULL, 0x3000, MEM_RESERVE | MEM_COMMIT, kinds[i] | T);
        printf("Targets/commit_%lx\t%d e%lu %s\n", kinds[i], p != NULL, GetLastError(), p ? look(p) : "");
        SetLastError(0);
        p = VirtualAlloc(NULL, 0x3000, MEM_RESERVE, kinds[i] | T);
        printf("Targets/reserve_%lx\t%d e%lu %s\n", kinds[i], p != NULL, GetLastError(), p ? look(p) : "");
        p = VirtualAlloc(NULL, 0x3000, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE);
        SetLastError(0);
        old = 0x55;
        {
            BOOL r = VirtualProtect(p, 0x1000, kinds[i] | T, &old);
            DWORD e = GetLastError();
            printf("Targets/protect_%lx\t%d e%lu old=%lx %s\n", kinds[i], r, e, old, look(p));
        }
    }
    /* 预留好的再提交 */
    p = VirtualAlloc(NULL, 0x3000, MEM_RESERVE, PAGE_NOACCESS);
    SetLastError(0);
    {
        void *q = VirtualAlloc(p, 0x1000, MEM_COMMIT, PAGE_EXECUTE_READWRITE | T);
        DWORD e = GetLastError();
        printf("Targets/commit_reserved\t%d e%lu %s\n", q == p, e, look(p));
        p[0] = (char)0xc3;
        ((void (*)(void))p)();
        printf("Targets/runs\t1\n");
        VirtualProtect(p, 0x1000, PAGE_EXECUTE_READ | T, &old);
        printf("Targets/then_protect\told=%lx %s\n", old, look(p));
        VirtualProtect(p, 0x1000, PAGE_READWRITE, &old);
        printf("Targets/then_plain\told=%lx %s\n", old, look(p));
    }
    /* 共享内存 */
    SetLastError(0);
    {
        HANDLE h = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_EXECUTE_READWRITE | T, 0, 0x1000, NULL);
        printf("Targets/section\t%d e%lu\n", h != NULL, GetLastError());
        h = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_EXECUTE_READWRITE, 0, 0x1000, NULL);
        SetLastError(0);
        p = MapViewOfFile(h, FILE_MAP_ALL_ACCESS | FILE_MAP_EXECUTE | T, 0, 0, 0);
        printf("Targets/map\t%d e%lu %s\n", p != NULL, GetLastError(), p ? look(p) : "");
        p = MapViewOfFile(h, FILE_MAP_ALL_ACCESS | FILE_MAP_EXECUTE, 0, 0, 0);
        old = 0x55;
        SetLastError(0);
        i = VirtualProtect(p, 0x1000, PAGE_EXECUTE_READ | T, &old);
        printf("Targets/map_protect\t%d e%lu old=%lx %s\n", i, GetLastError(), old, look(p));
    }
    return 0;
}
