// SPDX-License-Identifier: MIT
/* 不经接口、直接用 gs 读线程块的程序（mono、Go、Delphi、各家保护壳都有这么干的）：读到的和 NtCurrentTeb 指着的一样吗。
   只读公开头文件和公开文档里写明的格子。x86_64-w64-mingw32-gcc -O1 gsteb.c */
#include <windows.h>
#include <winternl.h>
#include <intrin.h>
#include <stdio.h>
int main(void) {
    char *t = (char *)NtCurrentTeb(); static __thread int x; x = 5; TlsSetValue(TlsAlloc(), (void *)0x1234); DWORD slot = TlsAlloc(); TlsSetValue(slot, (void *)0x5678);
    struct { const char *n; int o; } k[] = { { "StackBase", 8 }, { "StackLimit", 0x10 }, { "SubSystemTib", 0x18 }, { "FiberData", 0x20 }, { "ArbitraryUserPointer", 0x28 }, { "Self", 0x30 }, { "EnvironmentPointer", 0x38 }, { "ProcessId", 0x40 }, { "ThreadId", 0x48 }, { "ThreadLocalStoragePointer", 0x58 }, { "Peb", 0x60 } };
    for (int i = 0; i < sizeof k / sizeof *k; i++) { ULONG64 a = 0; switch (k[i].o) {
#define R(o) case o: a = __readgsqword(o); break;
        R(8) R(0x10) R(0x18) R(0x20) R(0x28) R(0x30) R(0x38) R(0x40) R(0x48) R(0x58) R(0x60) }
        ULONG64 b = *(ULONG64 *)(t + k[i].o); printf("gs:[%03x] %-26s %s%s\n", k[i].o, k[i].n, a == b ? "same" : "DIFFERENT", a ? "" : " (zero)"); }
    SetLastError(1234); DWORD e = __readgsdword(0x68); printf("gs:[068] %-26s %s\n", "LastErrorValue", e == 1234 ? "same" : "DIFFERENT"); __writegsdword(0x68, 4321); printf("write gs:[068], then GetLastError %s\n", GetLastError() == 4321 ? "sees it" : "DOES NOT SEE IT");
    ULONG64 s; __asm__ volatile("movq %%gs:0x1480(,%1,8), %0" : "=r"(s) : "r"((ULONG64)slot)); printf("gs:[1480+8n] TLS slot read       %s\n", s == 0x5678 ? "same" : "DIFFERENT"); TlsSetValue(slot, 0); ULONG64 nv = 0x9999; __asm__ volatile("movq %0, %%gs:0x1480(,%1,8)" : : "r"(nv), "r"((ULONG64)slot)); printf("gs:[1480+8n] TLS slot write      %s\n", TlsGetValue(slot) == (void *)0x9999 ? "sees it" : "DOES NOT SEE IT");
    ULONG64 old = __readgsqword(0x28); __writegsqword(0x28, 0x77); printf("write gs:[028], then Teb->ArbitraryUserPointer %s\n", *(ULONG64 *)(t + 0x28) == 0x77 ? "sees it" : "DOES NOT SEE IT"); __writegsqword(0x28, old);
    return 0;
}
