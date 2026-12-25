/* SPDX-License-Identifier: MIT
 * 32 位程序里 dll、exe 放在哪（文档「/DYNAMICBASE」「/LARGEADDRESSAWARE」；/DYNAMICBASE 只说会随机放、没说每个进程一样）。
 * 现做几个小 dll，几个 32 位进程照不同的次序装，比地址：一样不一样，常放的那处有人占着、整段都占满了还装不装得上，
 * 固定地址的 dll、exe 在不在自己的地址上。跟着机器走的地址放在 info_ 开头的行里。编成 32 位程序，要带 --dynamicbase（mingw 默认就带） */
#include <windows.h>
#include <stdlib.h>
#include "dll32.h"
#define say(id, ...) (printf("答 H32/%s ", id), printf(__VA_ARGS__), printf("\n"), fflush(stdout))
static const char *names[] = { "ntdll", "kernel32", "kernelbase", "user32", "gdi32", "version", "winhttp", NULL, "ha.dll", "hb.dll", "hc.dll" };
#define N 11
#define FIXED 11
struct told { DWORD at[N + 5]; DWORD ok; };
static int right(HMODULE m) { return m && ((DWORD (__cdecl *)(void))((BYTE *)m + 0x1000))() == (DWORD)(ULONG_PTR)m + 0x1010; }
static DWORD where(int i) { return (DWORD)(ULONG_PTR)(names[i] ? LoadLibraryA(names[i]) : GetModuleHandleA(NULL)); }
static int child(const char *what, struct told *t)
{
    int i;
    if (!strcmp(what, "back")) { for (i = N - 1; i >= 0; i--) t->at[i] = where(i); t->ok = right((HMODULE)(ULONG_PTR)t->at[8]); }
    else if (!strcmp(what, "crowd")) {
        for (i = 0; i < 300; i++) VirtualAlloc(NULL, 0x10000 + (i % 7) * 0x31000, MEM_RESERVE, PAGE_READWRITE);
        for (i = 0; i < N; i++) t->at[i] = where(i);
        t->ok = right((HMODULE)(ULONG_PTR)t->at[8]);
    } else if (!strcmp(what, "taken")) { /* at[0] 是父进程里 ha.dll 在哪 */
        DWORD home = t->at[0]; void *got = VirtualAlloc((void *)(ULONG_PTR)home, 0x1000, MEM_RESERVE, PAGE_NOACCESS); HMODULE m = LoadLibraryA("ha.dll");
        t->at[1] = got != NULL; t->at[2] = (DWORD)(ULONG_PTR)m; t->ok = right(m); t->at[3] = (DWORD)(ULONG_PTR)LoadLibraryA("hb.dll");
        FreeLibrary(m); VirtualFree(got, 0, MEM_RELEASE); m = LoadLibraryA("ha.dll"); t->at[4] = (DWORD)(ULONG_PTR)m; t->at[5] = right(m);
    } else if (!strcmp(what, "full")) { /* 0x50000000 起空着的全占上 */
        MEMORY_BASIC_INFORMATION b; DWORD at = 0x50000000; int n = 0;
        while (at < 0x7ffe0000 && VirtualQuery((void *)(ULONG_PTR)at, &b, sizeof b)) {
            DWORD end = (DWORD)(ULONG_PTR)b.BaseAddress + (DWORD)b.RegionSize, from = (at + 0xffff) & ~0xffffu;
            if (b.State == MEM_FREE && from < end && VirtualAlloc((void *)(ULONG_PTR)from, end - from, MEM_RESERVE, PAGE_NOACCESS)) n++;
            at = end;
        }
        HMODULE m = LoadLibraryA("ha.dll"), d = LoadLibraryA("hd.dll");
        t->at[0] = n; t->at[1] = (DWORD)(ULONG_PTR)m; t->at[2] = (DWORD)(ULONG_PTR)d; t->ok = right(m) && right(d);
    } else if (!strcmp(what, "fixed")) { /* 写着固定地址、没说能挪的：头一个在自己的地址上，第二个写着同一处 */
        HMODULE a = LoadLibraryA("hf1.dll"), b = LoadLibraryA("hf2.dll"), c = LoadLibraryA("hf3.dll");
        t->at[0] = (DWORD)(ULONG_PTR)a; t->at[1] = (DWORD)(ULONG_PTR)b; t->at[2] = (DWORD)(ULONG_PTR)c; t->ok = right(a) && right(b); t->at[3] = right(c);
        t->at[4] = where(7);
    }
    return 0;
}
static char me[MAX_PATH]; static HANDLE map; static struct told *all;
static int run(const char *exe, const char *what, int slot)
{
    char line[MAX_PATH + 80]; STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; DWORD code = 99;
    snprintf(line, sizeof line, "\"%s\" %s %d %lu", exe, what, slot, (DWORD)(ULONG_PTR)map);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return 0;
    WaitForSingleObject(pi.hProcess, 30000); GetExitCodeProcess(pi.hProcess, &code); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); return code == 0;
}
/* 自己的 exe 抄一份，改文件头的一格 */
static void altered(const char *to, int laa, int fixed)
{
    HANDLE f; DWORD pe, n; WORD v; CopyFileA(me, to, FALSE); f = CreateFileA(to, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    SetFilePointer(f, 0x3c, NULL, FILE_BEGIN); ReadFile(f, &pe, 4, &n, NULL);
    if (laa) { SetFilePointer(f, pe + 22, NULL, FILE_BEGIN); ReadFile(f, &v, 2, &n, NULL); v |= 0x20; SetFilePointer(f, pe + 22, NULL, FILE_BEGIN); WriteFile(f, &v, 2, &n, NULL); }
    if (fixed) { SetFilePointer(f, pe + 24 + 70, NULL, FILE_BEGIN); ReadFile(f, &v, 2, &n, NULL); v &= ~0x40; SetFilePointer(f, pe + 24 + 70, NULL, FILE_BEGIN); WriteFile(f, &v, 2, &n, NULL); }
    CloseHandle(f);
}
static int in_room(DWORD at) { return at >= 0x50000000 && at < 0x78000000; }
int main(int argc, char **argv)
{
    int i, same; char line[400]; struct told *t; SECURITY_ATTRIBUTES sa = { sizeof sa, NULL, TRUE };
    if (argc > 3) { all = MapViewOfFile((HANDLE)(ULONG_PTR)strtoul(argv[3], NULL, 10), FILE_MAP_WRITE, 0, 0, 0); return child(argv[1], &all[atoi(argv[2])]); }
    GetModuleFileNameA(NULL, me, MAX_PATH);
    map = CreateFileMappingA(INVALID_HANDLE_VALUE, &sa, PAGE_READWRITE, 0, 0x4000, NULL); all = MapViewOfFile(map, FILE_MAP_WRITE, 0, 0, 0);
    make_dll("ha.dll", 0x10000000, 0x5000, 0x140, 1); make_dll("hb.dll", 0x10000000, 0x123000, 0x140, 1); make_dll("hc.dll", 0x10000000, 0x21000, 0x140, 1);
    make_dll("hd.dll", 0x10000000, 0x45000, 0x140, 1);
    make_dll("hf1.dll", 0x10000000, 0x5000, 0x100, 1); make_dll("hf2.dll", 0x10000000, 0x7000, 0x100, 1); make_dll("hf3.dll", 0x12340000, 0x5000, 0x100, 0);
    altered("laa.exe", 1, 0); altered("still.exe", 0, 1);
    t = &all[0]; for (i = 0; i < N; i++) t->at[i] = where(i);
    for (i = 0; i < N; i++) { sprintf(line, "info_at_%s", names[i] ? names[i] : "exe"); say(line, "%08lx", t->at[i]); }
    for (same = 1, i = 0; i < N; i++) if (names[i]) same &= in_room(t->at[i]);
    say("dlls_in_room", "%d", same); say("own_right", "%d", right((HMODULE)(ULONG_PTR)t->at[8]));
    say("own_order", "%s", t->at[8] > t->at[9] && t->at[9] > t->at[10] ? "down" : t->at[8] < t->at[9] && t->at[9] < t->at[10] ? "up" : "mixed");
    say("exe_below_16m", "%d", t->at[7] < 0x1000000); say("exe_not_as_written", "%d", t->at[7] != 0x400000);
    { static const char *kinds[] = { "back", "crowd", "laa", "still" }; int k;
      for (k = 0; k < 4; k++) {
        struct told *c = &all[k + 1]; int ran = run(k == 2 ? "laa.exe" : k == 3 ? "still.exe" : me, k < 2 ? kinds[k] : "back", k + 1);
        for (line[0] = 0, i = 0; i < N; i++) if (k < 2 || names[i]) /* 改过文件头的 exe 是另一个文件 */ sprintf(line + strlen(line), " %s=%d", names[i] ? names[i] : "exe", c->at[i] == t->at[i]);
        char id[30]; sprintf(id, "same_%s", kinds[k]); say(id, "ran=%d right=%lu%s", ran, c->ok, line); sprintf(id, "info_exe_%s", kinds[k]); say(id, "%08lx", c->at[7]);
        if (k == 3) say("still_exe", "%08lx", c->at[7]);
      } }
    for (i = 0; i < 2; i++) {
        struct told *c = &all[5 + i]; char id[30]; c->at[0] = t->at[8]; int ran = run(me, "taken", 5 + i);
        sprintf(id, "taken_%d", i); say(id, "ran=%d took=%lu right=%lu moved=%d below_2g=%d hb_same=%d", ran, c->at[1], c->ok, c->at[2] != t->at[8], c->at[2] < 0x80000000u, c->at[3] == t->at[9]);
        sprintf(id, "taken_%d_back_home", i); say(id, "%d right=%lu", c->at[4] == t->at[8], c->at[5]);
        sprintf(id, "info_taken_%d", i); say(id, "%08lx then %08lx", c->at[2], c->at[4]);
    }
    t = &all[7]; i = run(me, "full", 7); say("full", "ran=%d right=%lu ha_below_room=%d hd_below_room=%d", i, t->ok, t->at[1] < 0x50000000, t->at[2] < 0x50000000); say("info_full", "blocks=%lu %08lx %08lx", t->at[0], t->at[1], t->at[2]);
    t = &all[8]; i = run(me, "fixed", 8); say("fixed", "ran=%d right=%lu first=%08lx none_to_change=%08lx,%lu second_moved=%d below_2g=%d", i, t->ok, t->at[0], t->at[2], t->at[3], t->at[1] != t->at[0], t->at[1] < 0x80000000u); say("info_fixed", "%08lx", t->at[1]);
    /* 都放掉以后先装别的再装回来 */
    { HMODULE d; DWORD was = all[0].at[8]; FreeLibrary((HMODULE)(ULONG_PTR)was); d = LoadLibraryA("hd.dll"); say("info_reload", "hd=%08lx ha was %08lx now %08lx", (DWORD)(ULONG_PTR)d, was, where(8)); }
    return 0;
}
