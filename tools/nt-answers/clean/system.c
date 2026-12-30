// SPDX-License-Identifier: MIT
// 据 q_info.h 的 interrupt、time_adjustment 和 q_spawn.h 的 env_self。
// 只看缓冲区长度、尾部和结果是否相等，不交出系统数据或环境变量内容。
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef LONG (NTAPI *Query)(ULONG, void *, ULONG, ULONG *);

static int changed(const BYTE *p, ULONG n)
{
    for (ULONG i = 0; i < n; ++i) if (p[i] != 0xa5) return 1;
    return 0;
}

static int lengths(Query query, ULONG type)
{
    ULONG need = 0;
    LONG st = query(type, NULL, 0, &need);
    printf("need %lu %08lx %lu\n", type, (ULONG)st, need);
    if (!need || need > 1024 * 1024) return 2;
    BYTE *a = malloc(need + 16), *b = malloc(need + 16);
    if (!a || !b) { free(a); free(b); return 2; }
    for (int extra = -1; extra <= 1; ++extra) {
        BYTE *out = extra == 1 ? b : a;
        memset(out, 0xa5, need + 16);
        ULONG actual = 0x777;
        st = query(type, out, need + extra, &actual);
        printf("size %lu %+d %08lx need=%lu written=%d tail=%d\n", type, extra,
               (ULONG)st, actual, changed(out, need), changed(out + need, 16));
    }
    memset(b, 0xa5, need + 16);
    st = query(type, b, need, NULL);
    printf("repeat %lu %08lx same=%d tail=%d\n", type, (ULONG)st,
           !memcmp(a, b, need), changed(b + need, 16));
    free(b);
    free(a);
    return 0;
}

int main(void)
{
    union { FARPROC p; Query call; } q;
    q.p = GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQuerySystemInformation");
    if (!q.p) return 2;
    WCHAR arch[64] = {0}, wow[64] = {0};
    DWORD a = GetEnvironmentVariableW(L"PROCESSOR_ARCHITECTURE", arch, 64);
    DWORD w = GetEnvironmentVariableW(L"PROCESSOR_ARCHITEW6432", wow, 64);
    printf("arch %d x86=%d amd64=%d wow=%d\n", (int)(sizeof(void *) * 8),
           a < 64 && !wcscmp(arch, L"x86"), a < 64 && !wcscmp(arch, L"AMD64"),
           w < 64 && !wcscmp(wow, L"AMD64"));
    int ret = lengths(q.call, 23);
    return ret | lengths(q.call, 28);
}
