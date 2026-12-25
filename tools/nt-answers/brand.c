// SPDX-License-Identifier: MIT
// 处理器的品牌字串：NtQuerySystemInformation 第 105 类和 CPUID 80000002～80000004 那 48 个字节是不是同一串、长度怎么算。
// 登记项 ProcessorNameString 在真 Windows 上也是这一串，底座答的是 Mac 告诉人的名字，所以只当说明打出来（info_）
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <cpuid.h>
typedef LONG (WINAPI *Q)(int, void *, ULONG, ULONG *);
int main(void)
{
    Q ask = (Q)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtQuerySystemInformation");
    char cpu[64] = { 0 }, name[128];
    unsigned r[12];
    for (int i = 0; i < 3; i++) __cpuid(0x80000002 + i, r[4 * i], r[4 * i + 1], r[4 * i + 2], r[4 * i + 3]);
    memcpy(cpu, r, 48);
    ULONG need = 0xeeee;
    memset(name, 0xcc, sizeof name);
    LONG status = ask(105, name, sizeof name, &need);
    printf("info_ntsi=%.64s\ninfo_cpuid=%s\ninfo_length=%lu,%u\n", name, cpu, need, (unsigned)strlen(cpu));
    printf("whole status=%lx same=%d need_is_text_and_zero=%d need49=%d tail=%02x\n", status, !strcmp(name, cpu),
           need == strlen(cpu) + 1, need == 49, (unsigned char)name[need < sizeof name ? need : 0]);
    static const unsigned sizes[] = { 0, 1, 48, 49, 64 };
    for (int i = 0; i < 5; i++) {
        need = 0xeeee;
        memset(name, 0xcc, sizeof name);
        status = ask(105, name, sizes[i], &need);
        printf("given%u status=%lx need_is_text_and_zero=%d first=%d\n", sizes[i], status, need == strlen(cpu) + 1,
               name[0] == cpu[0]);
    }
    HKEY key;
    char registry[128] = { 0 };
    DWORD size = sizeof registry;
    RegOpenKeyExA(HKEY_LOCAL_MACHINE, "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0", 0, KEY_READ, &key);
    RegQueryValueExA(key, "ProcessorNameString", 0, 0, (BYTE *)registry, &size);
    printf("info_registry=%s same=%d\n", registry, !strcmp(registry, cpu));
}
