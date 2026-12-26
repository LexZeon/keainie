/* SPDX-License-Identifier: MIT
 * gdi32 的 D3DKMT 那一族（文档「d3dkmthk.h」）里管优先级的几个：OBS 一开就调 D3DKMTSetProcessSchedulingPriorityClass，缺了起不来 */
#include <stdio.h>
#include <windows.h>
typedef LONG(WINAPI *Two)(void *, ULONG_PTR); typedef LONG(WINAPI *One)(void *);
int main(void) {
    setvbuf(stdout, 0, _IONBF, 0); HMODULE g = LoadLibraryA("gdi32");
    Two set = (Two)(void *)GetProcAddress(g, "D3DKMTSetProcessSchedulingPriorityClass"), get = (Two)(void *)GetProcAddress(g, "D3DKMTGetProcessSchedulingPriorityClass");
    HANDLE me = GetCurrentProcess(); int c = 77;
    if (set && get) {
        printf("一开始 %08lx", get(me, (ULONG_PTR)&c)); printf(" %d\n", c);
        for (int i = -1; i <= 6; i++) { printf("设 %d %08lx", i, set(me, i)); c = 77; printf(" 再问 %08lx", get(me, (ULONG_PTR)&c)); printf(" %d\n", c); }
        printf("没有的进程 设 %08lx", set(0, 2)); printf(" 问 %08lx\n", get(0, (ULONG_PTR)&c)); printf("不是进程 设 %08lx\n", set((HANDLE)(ULONG_PTR)0x1234, 2)); printf("没地方放 %08lx\n", get(me, 0));
        HANDLE weak = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentProcessId()); printf("只许问的句柄 设 %08lx", set(weak, 2)); printf(" 问 %08lx\n", get(weak, (ULONG_PTR)&c));
    } else printf("没有这两个函数\n");
    return 0;
}
