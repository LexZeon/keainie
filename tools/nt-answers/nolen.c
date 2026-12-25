/* SPDX-License-Identifier: MIT
 * 查令牌、进程、线程、对象、作业、区段、系统的每一类：不给「实际多长」的指针时答什么；作业的每一类设的时候答什么；
 * 问别的进程的调试信息（ntdll 的 RtlQueryProcessDebugInformation）答什么。两种位数各问一遍。
 * 每行一个答案：NL/<题>\t<答案>。库：-lntdll -ladvapi32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
typedef NTSTATUS (NTAPI *Q)(HANDLE, ULONG, void *, ULONG, ULONG *);
typedef NTSTATUS (NTAPI *S)(HANDLE, ULONG, void *, ULONG);
static union { BYTE b[1 << 16]; ULONG64 align; } u;
static NTSTATUS (NTAPI *system_)(ULONG, void *, ULONG, ULONG *);
static NTSTATUS NTAPI ask_system(HANDLE h, ULONG c, void *b, ULONG n, ULONG *need) { (void)h; return system_(c, b, n, need); }
static NTSTATUS (NTAPI *section_)(HANDLE, ULONG, void *, SIZE_T, SIZE_T *);
static NTSTATUS NTAPI ask_section(HANDLE h, ULONG c, void *b, ULONG n, ULONG *need) { SIZE_T got = 0; NTSTATUS s = section_(h, c, b, n, need ? &got : NULL); if (need) *need = (ULONG)got; return s; }
/* 先带着指针问出正好多长，再不带指针照样问：正好那么长、很长、没有地方 */
static void each(const char *what, Q q, HANDLE h, ULONG last, ULONG skip)
{
    for (ULONG c = 0; c <= last; c++) {
        ULONG need = 0, exact = 0; NTSTATUS a, b, d, e;
        if (c == skip) continue;
        memset(u.b, 0, 8192); a = q(h, c, u.b, 8192, &need); if (!a && need <= 8192) exact = need;
        memset(u.b, 0, 8192); if (exact) { b = q(h, c, u.b, exact, &need); d = q(h, c, u.b, exact, NULL); } else b = d = 0x5555;
        memset(u.b, 0, 8192); e = q(h, c, u.b, 8192, NULL);
        printf("NL/%s_%lu\twith=%08lx/%08lx without=%08lx/%08lx none=%08lx\n", what, c, (ULONG)a, (ULONG)b, (ULONG)e, (ULONG)d, (ULONG)q(h, c, NULL, 0, NULL));
    }
    fflush(stdout);
}
static void set_job(S set)
{
    for (ULONG c = 0; c <= 52; c++) {
        NTSTATUS was = 0; ULONG from = 0, len; printf("NL/set_job_%lu\t", c);
        for (len = 0; len <= 261; len++) {
            HANDLE job = CreateJobObjectA(0, 0); NTSTATUS r; memset(u.b, 0, 1024); r = len <= 260 ? set(job, c, u.b, len) : 0; CloseHandle(job);
            if (!len) { was = r; continue; }
            if (len <= 260 && r == was) continue;
            if (from == len - 1) printf("%lu", from); else printf("%lu-%lu", from, len - 1);
            printf(":%08lx ", (ULONG)was); was = r; from = len;
        }
        printf("\n"); fflush(stdout);
    }
}
static void debug_info(void)
{
    HMODULE n = GetModuleHandleA("ntdll"); static const ULONG masks[] = {1, 4, 5, 0x20, 0x10}; char line[] = "ping.exe -n 6 127.0.0.1"; STARTUPINFOA si; PROCESS_INFORMATION p; HANDLE h = 0; CLIENT_ID id;
    void *(NTAPI *create)(ULONG, BOOLEAN) = (void *)GetProcAddress(n, "RtlCreateQueryDebugBuffer"); NTSTATUS (NTAPI *query)(SIZE_T, ULONG, void *) = (void *)GetProcAddress(n, "RtlQueryProcessDebugInformation"); NTSTATUS (NTAPI *destroy)(void *) = (void *)GetProcAddress(n, "RtlDestroyQueryDebugBuffer");
    NTSTATUS (NTAPI *open)(HANDLE *, ACCESS_MASK, void *, CLIENT_ID *) = (void *)GetProcAddress(n, "NtOpenProcess"); OBJECT_ATTRIBUTES a; BOOL made;
    memset(&si, 0, sizeof si); si.cb = sizeof si; made = CreateProcessA(0, line, 0, 0, FALSE, CREATE_NO_WINDOW, 0, 0, &si, &p); if (made) Sleep(1000);
    for (int i = 0; i < 5; i++) {
        void *b = create(0, FALSE); NTSTATUS own = query(GetCurrentProcessId(), masks[i], b), other, gone; destroy(b);
        b = create(0, FALSE); other = made ? query(p.dwProcessId, masks[i], b) : 0x5555; destroy(b); b = create(0, FALSE); gone = query(0x7ffffff0, masks[i], b); destroy(b);
        printf("NL/debug_info_%lx\town=%08lx other=%08lx gone=%08lx\n", masks[i], (ULONG)own, (ULONG)other, (ULONG)gone); fflush(stdout);
    }
    id.UniqueProcess = (HANDLE)(ULONG_PTR)GetCurrentProcessId(); id.UniqueThread = 0; memset(&a, 0, sizeof a); a.Length = sizeof a;
    printf("NL/open_no_attributes\t%08lx\n", (ULONG)open(&h, 0x1000, NULL, &id)); printf("NL/open_empty_attributes\t%08lx\n", (ULONG)open(&h, 0x1000, &a, &id));
    if (made) { TerminateProcess(p.hProcess, 0); CloseHandle(p.hThread); CloseHandle(p.hProcess); }
}
static DWORD WINAPI idle(void *x) { (void)x; Sleep(INFINITE); return 0; }
int main(void)
{
    HMODULE n = GetModuleHandleA("ntdll"); HANDLE token, imp, event = CreateEventA(0, 0, 0, 0), job = CreateJobObjectA(0, 0), section = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 65536, 0), thread = CreateThread(0, 0, idle, 0, 0, 0);
    setvbuf(stdout, NULL, _IONBF, 0);
    system_ = (void *)GetProcAddress(n, "NtQuerySystemInformation"); section_ = (void *)GetProcAddress(n, "NtQuerySection");
    OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &token); DuplicateTokenEx(token, TOKEN_ALL_ACCESS, 0, SecurityImpersonation, TokenImpersonation, &imp);
    each("token", (Q)(void *)GetProcAddress(n, "NtQueryInformationToken"), token, 52, 99); each("imp", (Q)(void *)GetProcAddress(n, "NtQueryInformationToken"), imp, 13, 99);
    each("process", (Q)(void *)GetProcAddress(n, "NtQueryInformationProcess"), GetCurrentProcess(), 118, 999); each("thread", (Q)(void *)GetProcAddress(n, "NtQueryInformationThread"), thread, 60, 999);
    each("object", (Q)(void *)GetProcAddress(n, "NtQueryObject"), event, 8, 3); each("job", (Q)(void *)GetProcAddress(n, "NtQueryInformationJobObject"), job, 52, 999);
    each("section", ask_section, section, 4, 999); each("system", ask_system, 0, 250, 999);
    set_job((S)(void *)GetProcAddress(n, "NtSetInformationJobObject")); debug_info();
    printf("done\n"); return 0;
}
