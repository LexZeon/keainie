/* SPDX-License-Identifier: MIT
 * 问、设进程的减灾（文档「GetProcessMitigationPolicy」「SetProcessMitigationPolicy」「PROCESS_MITIGATION_POLICY」）。
 * 程序拿它看自己能不能用窗口（ProcessSystemCallDisablePolicy）：答成功又没写答案，读到的是栈上剩下的字节。
 * 不链 user32，这样「不许用窗口」那一项设得上；每次问以前把缓冲填满 A5，看写了哪几个字节 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define say(id, ...) (printf("答 MG/%s ", id), printf(__VA_ARGS__), printf("\n"), fflush(stdout))
typedef BOOL (WINAPI *get_t)(HANDLE, int, void *, SIZE_T);
typedef BOOL (WINAPI *set_t)(int, void *, SIZE_T);
typedef LONG (NTAPI *nq_t)(HANDLE, ULONG, void *, ULONG, ULONG *);
typedef LONG (NTAPI *ns_t)(HANDLE, ULONG, void *, ULONG);
static nq_t nq;
static ns_t ns;
static get_t get;
static set_t set;
static const char *ask(HANDLE p, int policy, SIZE_T length)
{
    static char line[300]; unsigned char b[64]; memset(b, 0xa5, sizeof(b)); SetLastError(0xbeef);
    BOOL ok = get(p, policy, b, length); DWORD e = GetLastError(); size_t last = sizeof(b); while (last && b[last - 1] == 0xa5) last--;
    int n = sprintf(line, "%d err=%lu wrote=%u", ok, e, (unsigned)last); for (size_t i = 0; i < last; i++) n += sprintf(line + n, "%s%02x", i % 4 ? "" : " ", b[i]); return line;
}
static const char *put(int policy, ULONG flags, SIZE_T length)
{
    static char line[80]; ULONG b[8] = { flags }; SetLastError(0xbeef); BOOL ok = set(policy, b, length); sprintf(line, "%d err=%lu", ok, GetLastError()); return line;
}
/* 内核那一层：第 52 类，前 4 个字节是哪一项、后 4 个是标志 */
static LONG last_raw;
static const char *raw(HANDLE p, ULONG policy, ULONG flags, ULONG length) { static char line[40]; ULONG b[4] = { policy, flags }; last_raw = ns(p, 52, b, length); sprintf(line, "%08lx", last_raw); return line; }
static const char *see(HANDLE p, ULONG policy, ULONG length) { static char line[80]; ULONG b[4] = { policy, 0xa5a5a5a5 }, got = 0xa5a5a5a5; LONG s = nq(p, 52, b, length, &got); sprintf(line, "%08lx %lx,%lx length=%lx", s, b[0], b[1], got); return line; }
int main(int argc, char **argv)
{
    HMODULE k = GetModuleHandleW(L"kernel32.dll"); get = (get_t)(void *)GetProcAddress(k, "GetProcessMitigationPolicy"); set = (set_t)(void *)GetProcAddress(k, "SetProcessMitigationPolicy"); HMODULE n = GetModuleHandleW(L"ntdll.dll"); nq = (nq_t)(void *)GetProcAddress(n, "NtQueryInformationProcess"); ns = (ns_t)(void *)GetProcAddress(n, "NtSetInformationProcess"); HANDLE me = GetCurrentProcess(); char id[60];
    if (argc > 3) return raw(me, strtoul(argv[2], NULL, 16), strtoul(argv[3], NULL, 16), 8), last_raw;
    if (argc > 1) { Sleep(20000); return 0; }
    for (int i = 0; i < 17; i++) { sprintf(id, "get%d", i); say(id, "%s", ask(me, i, i ? 4 : 8)); }
    say("get_none", "%s", ask(me, 1000, 4)); say("get_minus", "%s", ask(me, -1, 4));
    /* 长度给错 */
    static const int some[] = { 0, 4, 5, 7 }; static const SIZE_T sizes[] = { 0, 1, 3, 4, 5, 8, 9, 12, 16, 24, 32, 40, 64 };
    for (int i = 0; i < 4; i++) for (int j = 0; j < 13; j++) { sprintf(id, "size%d_%u", some[i], (unsigned)sizes[j]); say(id, "%s", ask(me, some[i], sizes[j])); }
    /* 别的进程：给全了权限的、只给一点的、坏的 */
    char self[MAX_PATH], command[MAX_PATH + 20]; GetModuleFileNameA(NULL, self, MAX_PATH); sprintf(command, "\"%s\" x", self); STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi;
    if (CreateProcessA(NULL, command, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
        Sleep(500); say("other4", "%s", ask(pi.hProcess, 4, 4)); say("other1", "%s", ask(pi.hProcess, 1, 4)); say("other3", "%s", ask(pi.hProcess, 3, 4));
        HANDLE q = OpenProcess(PROCESS_QUERY_INFORMATION, FALSE, pi.dwProcessId); say("query", "%s", ask(q, 3, 4)); CloseHandle(q);
        q = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pi.dwProcessId); say("limited", "%s", ask(q, 3, 4)); CloseHandle(q);
        say("nt_other", "%s", see(pi.hProcess, 3, 8)); say("nt_other_set", "%s", raw(pi.hProcess, 3, 1, 8)); say("nt_other_after", "%s", see(pi.hProcess, 3, 8));
        q = OpenProcess(SYNCHRONIZE, FALSE, pi.dwProcessId); say("no_right", "%s", ask(q, 3, 4)); CloseHandle(q);
        TerminateProcess(pi.hProcess, 0); WaitForSingleObject(pi.hProcess, 5000); say("ended", "%s", ask(pi.hProcess, 3, 4)); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); say("closed", "%s", ask(pi.hProcess, 3, 4));
    }
    /* 刚开的进程里头一回就设成这样 */
    static const ULONG fresh[][2] = { { 1, 0 }, { 1, 1 }, { 2, 2 }, { 2, 3 }, { 2, 4 }, { 2, 5 }, { 2, 7 }, { 2, 15 }, { 7, 0 }, { 7, 1 }, { 7, 8 }, { 7, 0x10 }, { 7, 0x80000000 }, { 8, 2 }, { 8, 3 }, { 8, 6 }, { 8, 0x12 }, { 13, 4 }, { 13, 5 }, { 15, 0 }, { 15, 1 }, { 15, 0x101 }, { 15, 0x120 } };
    for (unsigned i = 0; i < sizeof(fresh) / sizeof(fresh[0]); i++) {
        sprintf(command, "\"%s\" y %lx %lx", self, fresh[i][0], fresh[i][1]); DWORD code = 0xbeef;
        if (CreateProcessA(NULL, command, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) { WaitForSingleObject(pi.hProcess, 10000); GetExitCodeProcess(pi.hProcess, &code); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); }
        sprintf(id, "fresh%lu_%lx", fresh[i][0], fresh[i][1]); say(id, "%08lx", code);
    }
    say("null_handle", "%s", ask(NULL, 3, 4));
    /* 设：长度给错的、不认识的、设上再问、去掉 */
    say("set_short", "%s", put(6, 1, 3)); say("set_long", "%s", put(6, 1, 8)); say("set_none", "%s", put(1000, 1, 4)); say("set_mask", "%s", put(5, 1, 8)); say("set_unknown_bit", "%s", put(6, 0x80000000, 4)); say("set_unknown_after", "%s", ask(me, 6, 4));
    say("set6", "%s", put(6, 1, 4)); say("after6", "%s", ask(me, 6, 4)); say("clear6", "%s", put(6, 0, 4)); say("cleared6", "%s", ask(me, 6, 4));
    say("set10", "%s", put(10, 3, 4)); say("after10", "%s", ask(me, 10, 4)); say("set9", "%s", put(9, 1, 4)); say("after9", "%s", ask(me, 9, 4));
    say("nt_unknown_bit", "%s", raw(me, 6, 0x80000001, 8)); say("nt_short", "%s", raw(me, 6, 1, 4)); say("nt_long", "%s", raw(me, 6, 1, 12)); say("nt_no_policy", "%s", raw(me, 1000, 1, 8)); say("nt_policy0", "%s", raw(me, 0, 1, 8)); say("nt_policy5", "%s", raw(me, 5, 1, 8));
    say("nt_see", "%s", see(me, 10, 8)); say("nt_see_short", "%s", see(me, 10, 4)); say("nt_see_long", "%s", see(me, 10, 12)); say("nt_see0", "%s", see(me, 0, 8)); say("nt_clear", "%s", raw(me, 10, 0, 8)); say("nt_less", "%s", raw(me, 10, 1, 8)); say("nt_same", "%s", raw(me, 10, 3, 8)); say("nt_more", "%s", raw(me, 10, 7, 8)); say("nt_see_after", "%s", see(me, 10, 8));
    say("set3", "%s", put(3, 3, 4)); say("after3", "%s", ask(me, 3, 4));
    say("set4", "%s", put(4, 1, 4)); say("after4", "%s", ask(me, 4, 4)); say("clear4", "%s", put(4, 0, 4)); say("cleared4", "%s", ask(me, 4, 4));
    say("aslr_less", "%s", raw(me, 1, 1, 8)); say("aslr_after", "%s", see(me, 1, 8)); say("aslr_four", "%s", raw(me, 1, 4, 8));
    /* 每一项认哪几位：在已经有的上头一位一位加，加得上的记下来 */
    for (int i = 0; i < 17; i++) {
        ULONG b[2] = { i, 0 }, mask = 0, denied = 0, wrong = 0; LONG none = nq(me, 52, b, 8, NULL); ULONG had = none ? 0 : b[1], now = had; none = ns(me, 52, b, 8);
        for (int bit = 0; bit < 32; bit++) { if (had >> bit & 1) continue; b[1] = now | 1u << bit; LONG s = ns(me, 52, b, 8); if (!s) { mask |= 1u << bit; now |= 1u << bit; } else if (s == (LONG)0xc0000022) denied |= 1u << bit; else if (s == (LONG)0xc000000d) wrong |= 1u << bit; }
        sprintf(id, "bits%d", i); say(id, "had=%lx same=%08lx can=%lx denied=%lx wrong=%lx", had, none, mask, denied, wrong);
    }
    return 0;
}
