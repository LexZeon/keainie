// SPDX-License-Identifier: MIT
/* WriteProcessMemory 往不能写的页里写：调试器下断点、装钩子的都靠它。它先把保护改开再写，改的时候带着 PAGE_TARGETS_NO_UPDATE、
   PAGE_ENCLAVE_NO_CHANGE 两位，这两位各种保护、各种内存里行不行也问。自己的、别的进程的都问。
   x86_64-w64-mingw32-gcc -O1 wpm.c */
#include <windows.h>
#include <stdio.h>
#include <string.h>
__attribute__((section(".patch"), noinline, aligned(4096))) int target(void) { return 3; }
__attribute__((section(".patch"), aligned(4096))) int after(void) { return 4; }
static const DWORD bare[] = {0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80};

static void look(HANDLE p, const char *who, const char *what, void *at) {
    MEMORY_BASIC_INFORMATION m = {0};
    BYTE b = 0x55, now = 0;
    for (int i = 0; i < 8; i++) {
        SIZE_T got = 7, read = 0;
        DWORD old = 0;
        BOOL set = VirtualProtectEx(p, at, 4096, bare[i], &old);
        if (!set) {
            printf("%s %s %02lx: protect error %lu\n", who, what, bare[i], GetLastError());
            continue;
        }
        b++;
        SetLastError(0);
        BOOL ok = WriteProcessMemory(p, at, &b, 1, &got);
        printf("%s %s %02lx: write %d error %lu got %d", who, what, bare[i], ok, ok ? 0 : GetLastError(), (int)got);
        VirtualQueryEx(p, at, &m, sizeof m);
        printf(" now %lx", m.Protect);
        VirtualProtectEx(p, at, 4096, 0x20, &old);
        ReadProcessMemory(p, at, &now, 1, &read);
        printf(" there %d\n", now == b);
    }
}
static void bits(const char *what, void *at) {
    MEMORY_BASIC_INFORMATION m = {0};
    for (int k = 1; k < 4; k++)
        for (int i = 0; i < 8; i++) {
            DWORD want = bare[i] | (k & 1 ? 0x40000000 : 0) | (k & 2 ? 0x20000000 : 0), old = 0;
            BOOL ok = VirtualProtect(at, 4096, want, &old);
            printf("%s %08lx: %d error %lu", what, want, ok, ok ? 0 : GetLastError());
            VirtualQuery(at, &m, sizeof m);
            printf(" now %lx\n", ok ? m.Protect : 0);
            VirtualProtect(at, 4096, 0x20, &old);
        }
}
int main(int c, char **v) {
    if (c > 2) { Sleep(20000); return after(); }
    char me[MAX_PATH], cl[MAX_PATH + 20];
    void *own = VirtualAlloc(0, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READ);
    HANDLE map = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_EXECUTE_READWRITE, 0, 4096, 0);
    void *view = MapViewOfFile(map, FILE_MAP_ALL_ACCESS | FILE_MAP_EXECUTE, 0, 0, 0);
    printf("own %d view %d\n", !!own, !!view);
    look(GetCurrentProcess(), "own", "image", (void *)target);
    look(GetCurrentProcess(), "own", "private", own);
    look(GetCurrentProcess(), "own", "view", view);
    bits("image", (void *)target), bits("private", own), bits("view", view);
    void *p = VirtualAlloc(0, 4096, MEM_COMMIT | MEM_RESERVE, 0x20000040);
    printf("alloc with enclave bit %d error %lu\n", !!p, p ? 0 : GetLastError());
    GetModuleFileNameA(0, me, MAX_PATH), snprintf(cl, sizeof cl, "\"%s\" child child", me);
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi = {0};
    CreateProcessA(me, cl, 0, 0, FALSE, CREATE_SUSPENDED, 0, 0, &si, &pi);
    look(pi.hProcess, "other", "image", (void *)target);
    look(pi.hProcess, "other", "private", VirtualAllocEx(pi.hProcess, 0, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READ));
    TerminateProcess(pi.hProcess, 0);
    return 0;
}
