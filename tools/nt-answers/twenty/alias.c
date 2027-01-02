/* SPDX-License-Identifier: MIT
 * code written through one view of a section and run through another */
#include <stdio.h>
#include <string.h>
#include <intrin.h>
#include <windows.h>
static unsigned char *write_view, *run_view;
static void put(unsigned at, unsigned value) { unsigned char code[6] = { 0xb8, 0, 0, 0, 0, 0xc3 }; memcpy(code + 1, &value, 4); memcpy(write_view + at, code, 6); }
static unsigned call(unsigned at) { return ((unsigned (*)(void))(run_view + at))(); }
static volatile LONG stop, turn, seen_old, seen_new; static unsigned spot;
static DWORD WINAPI runner(void *arg) { while (!stop) { LONG t = turn; unsigned v = call(spot); if (t & 1) { int regs[4]; __cpuid(regs, 0); v = call(spot); if (v == 2) seen_new++; else seen_old++; InterlockedIncrement(&turn); while (!stop && turn == t + 1) YieldProcessor(); } } return 0; }
int main(void)
{
    HANDLE section = CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_EXECUTE_READWRITE, 0, 0x20000, 0), thread; int i, n, bad; int regs[4]; DWORD old; void *again;
    write_view = MapViewOfFile(section, FILE_MAP_WRITE, 0, 0, 0); run_view = MapViewOfFile(section, FILE_MAP_READ | FILE_MAP_EXECUTE, 0, 0, 0);
    printf("views %d %d\n", !!write_view, !!run_view); if (!write_view || !run_view) return 0;

    put(0, 1); for (i = 0; i < 1000; i++) n = call(0);
    printf("first %d\n", n);
    put(0, 2); printf("flushed: whole process %d", FlushInstructionCache(GetCurrentProcess(), 0, 0)); printf(" gives %u\n", call(0));
    put(64, 1); for (i = 0; i < 1000; i++) n = call(64);
    put(64, 2); printf("flushed: the run view %d", FlushInstructionCache(GetCurrentProcess(), run_view + 64, 6)); printf(" gives %u\n", call(64));
    put(0x1000, 1); for (i = 0; i < 1000; i++) n = call(0x1000);
    put(0x1000, 2); printf("flushed: the write view %d", FlushInstructionCache(GetCurrentProcess(), write_view + 0x1000, 6)); printf(" gives %u\n", call(0x1000));
    put(0x2000, 1); for (i = 0; i < 1000; i++) n = call(0x2000);
    put(0x2000, 2); __cpuid(regs, 0); printf("a serializing instruction gives %u\n", call(0x2000));
    for (bad = i = 0; i < 2000; i++) { put(0x3000, i); FlushInstructionCache(GetCurrentProcess(), run_view + 0x3000, 6); bad += call(0x3000) != i; }
    printf("2000 times over: wrong %d\n", bad);
    for (bad = i = 0; i < 500; i++) { put(0x4ffd, i); FlushInstructionCache(GetCurrentProcess(), run_view + 0x4ffd, 6); bad += call(0x4ffd) != i; }
    printf("across two pages: wrong %d\n", bad);

    /* another thread is running it while it changes */
    spot = 0x8000; put(spot, 1); thread = CreateThread(0, 0, runner, 0, 0, 0);
    for (i = 0; i < 200; i++) { Sleep(0); put(spot, 2); FlushInstructionCache(GetCurrentProcess(), run_view + spot, 6); InterlockedIncrement(&turn); while (turn & 1) YieldProcessor(); put(spot, 1); FlushInstructionCache(GetCurrentProcess(), run_view + spot, 6); }
    stop = 1; WaitForSingleObject(thread, 5000); printf("another thread: old %ld new %ld\n", seen_old, seen_new);

    again = VirtualAlloc(0, 0x1000, MEM_COMMIT, PAGE_EXECUTE_READWRITE); write_view = run_view = again;
    for (bad = i = 0; i < 500; i++) { put(0, i); bad += call(0) != i; }
    printf("one view, no flush: wrong %d\n", bad);
    VirtualProtect(again, 0x1000, PAGE_READONLY, &old);
    printf("flush what may not run %d", FlushInstructionCache(GetCurrentProcess(), again, 16)); SetLastError(0); printf(", nothing there %d", FlushInstructionCache(GetCurrentProcess(), (void *)0x10000, 16)); printf(", error %lu\n", GetLastError());
    { MEMORY_BASIC_INFORMATION mbi; VirtualQuery(again, &mbi, sizeof(mbi)); printf("still %lx\n", mbi.Protect); }
    return 0;
}
