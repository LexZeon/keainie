/* SPDX-License-Identifier: MIT
 * 先预留的共享内存（SEC_RESERVE，文档「CreateFileMappingW」）几个进程一起看：在一个进程的视图里提交（VirtualAlloc），别的进程的视图里也就提交了。
 * 钩子的跳板就这么放：共享内存在两边各映射一份，在自己这边提交、写好，那边直接执行。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
#define say(id, ...) (printf("答 XC/%s ", id), printf(__VA_ARGS__), printf("\n"), fflush(stdout))
typedef LONG (NTAPI *map_t)(HANDLE, HANDLE, void **, ULONG_PTR, SIZE_T, LARGE_INTEGER *, SIZE_T *, DWORD, ULONG, ULONG);
static const char *look(HANDLE p, void *at)
{
    static char out[8][80]; static int i; char *o = out[i++ & 7]; MEMORY_BASIC_INFORMATION m = { 0 };
    if (!VirtualQueryEx(p, at, &m, sizeof(m))) { sprintf(o, "error%lu", GetLastError()); return o; }
    sprintf(o, "%lx:%lx:%llx", m.State, m.Protect, (unsigned long long)m.RegionSize); return o;
}
static int child(void)
{
    HANDLE m = OpenFileMappingA(FILE_MAP_ALL_ACCESS, FALSE, "KeainieXc"), ready = OpenEventA(EVENT_ALL_ACCESS, FALSE, "KeainieXcReady"), go = OpenEventA(EVENT_ALL_ACCESS, FALSE, "KeainieXcGo");
    volatile BYTE *v = MapViewOfFile(m, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, 0); if (!v) return 90;
    say("named_before", "%s", look(GetCurrentProcess(), (void *)v)); SetEvent(ready); WaitForSingleObject(go, 20000);
    int a = v[0x10], b; v[0x3000] = 7; b = v[0x3000];          /* 直接碰，不先问 */
    say("named_after", "%s %s", look(GetCurrentProcess(), (void *)v), look(GetCurrentProcess(), (void *)(v + 0x3000)));
    BOOL ok = VirtualAlloc((void *)(v + 0x5000), 0x1000, MEM_COMMIT, PAGE_READWRITE) != NULL; if (ok) v[0x5000] = 9;
    return a + b * 0x100 + ok * 0x10000;
}
int main(int argc, char **argv)
{
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    if (argc > 1 && !strcmp(argv[1], "child")) return child();
    if (argc > 1) { Sleep(20000); return 0; }
    char me[MAX_PATH], line[MAX_PATH + 20]; GetModuleFileNameA(NULL, me, MAX_PATH); snprintf(line, sizeof(line), "\"%s\" idle", me);
    STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi; CreateProcessA(NULL, line, NULL, NULL, FALSE, CREATE_SUSPENDED, NULL, NULL, &si, &pi);
    HANDLE m = CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_EXECUTE_READWRITE | SEC_RESERVE, 0, 0x10000, NULL);
    map_t map = (map_t)(void *)GetProcAddress(GetModuleHandleA("ntdll"), "NtMapViewOfSection");
    BYTE *a = MapViewOfFile(m, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, 0); void *r = NULL; SIZE_T size = 0, n = 0; DWORD old = 0; BYTE got[8] = { 0 };
    say("map", "%lx", map(m, pi.hProcess, &r, 0, 0, NULL, &size, 2, 0, PAGE_EXECUTE_READ)); say("before", "%s %s", look(GetCurrentProcess(), a), look(pi.hProcess, r));
    say("read_before", "%d", ReadProcessMemory(pi.hProcess, r, got, 1, &n));
    static const BYTE code[] = { 0xb8, 42, 0, 0, 0, 0xc3 };
    say("commit", "%d", VirtualAlloc(a, 0x1000, MEM_COMMIT, PAGE_READWRITE) == a); memcpy(a, code, sizeof(code));
    say("after", "%s %s", look(GetCurrentProcess(), a), look(pi.hProcess, r)); BOOL ok = ReadProcessMemory(pi.hProcess, r, got, 6, &n); say("read_after", "%d %d", ok, !memcmp(got, code, 6));
    HANDLE t = CreateRemoteThread(pi.hProcess, NULL, 0, (LPTHREAD_START_ROUTINE)r, NULL, 0, NULL); DWORD exit = 0; WaitForSingleObject(t, 10000); GetExitCodeThread(t, &exit); say("run_there", "%d %ld", t != NULL, exit);
    void *far_ = VirtualAllocEx(pi.hProcess, (BYTE *)r + 0x4000, 0x2000, MEM_COMMIT, PAGE_EXECUTE_READ); say("commit_there", "%d %s", far_ != NULL, look(pi.hProcess, (BYTE *)r + 0x4000));
    a[0x4000] = 5; say("commit_there_seen", "%d %s %s", a[0x4000], look(GetCurrentProcess(), a + 0x4000), look(GetCurrentProcess(), a + 0x1000)); /* 直接写，不先问 */
    ok = VirtualProtectEx(pi.hProcess, r, 0x1000, PAGE_READONLY, &old); say("protect_there", "%d %lx %s", ok, old, look(GetCurrentProcess(), a));
    TerminateProcess(pi.hProcess, 0); CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
    /* 有名字的，另一个进程自己映射 */
    HANDLE nm = CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE | SEC_RESERVE, 0, 0x10000, "KeainieXc"), ready = CreateEventA(0, 0, 0, "KeainieXcReady"), go = CreateEventA(0, 0, 0, "KeainieXcGo"); BYTE *v = MapViewOfFile(nm, FILE_MAP_ALL_ACCESS, 0, 0, 0);
    snprintf(line, sizeof(line), "\"%s\" child", me); CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi); WaitForSingleObject(ready, 20000);
    VirtualAlloc(v, 0x4000, MEM_COMMIT, PAGE_READWRITE); v[0x10] = 3; SetEvent(go); WaitForSingleObject(pi.hProcess, 20000); GetExitCodeProcess(pi.hProcess, &exit); say("named", "%lx", exit);
    say("named_back", "%d %s", exit == 0x10703 ? v[0x5000] : -1, look(GetCurrentProcess(), v + 0x5000));
    say("end", "ok"); return 0;
}
