/* SPDX-License-Identifier: MIT
 * 库：-lntdll -ladvapi32。补问：建 section、计时器失败时句柄那一格动没动；复制句柄带 DUPLICATE_CLOSE_SOURCE、
 * 放新句柄的地方写不了、伪句柄、保护着的；结束了的进程设类别、掩码。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <sddl.h>
#include <stdio.h>
#include <string.h>
extern NTSTATUS NTAPI NtCreateSection(PHANDLE, ACCESS_MASK, POBJECT_ATTRIBUTES, PLARGE_INTEGER, ULONG, ULONG, HANDLE);
extern NTSTATUS NTAPI NtCreateTimer(PHANDLE, ACCESS_MASK, POBJECT_ATTRIBUTES, ULONG);
extern NTSTATUS NTAPI NtDuplicateObject(HANDLE, HANDLE, HANDLE, PHANDLE, ACCESS_MASK, ULONG, ULONG);
#define MARK ((HANDLE)(ULONG_PTR)0x1234567812345678ull)
static const char *was(HANDLE h) { return h == MARK ? "untouched" : h ? "other" : "zero"; }
static SECURITY_ATTRIBUTES *from(const char *sddl)
{
    static SECURITY_ATTRIBUTES sa = { sizeof sa, 0, FALSE }; PSECURITY_DESCRIPTOR sd = 0;
    ConvertStringSecurityDescriptorToSecurityDescriptorA(sddl, 1, &sd, 0); sa.lpSecurityDescriptor = sd; return &sa;
}
static int alive(HANDLE h) { DWORD f; return GetHandleInformation(h, &f) != 0; }
int main(int argc, char **argv)
{
    HANDLE h, r, w, me = GetCurrentProcess(); NTSTATUS s; UNICODE_STRING n; OBJECT_ATTRIBUTES o; WCHAR full[200]; DWORD session = 0; LARGE_INTEGER size = { .QuadPart = 4096 };
    setvbuf(stdout, 0, _IONBF, 0); char self[600]; GetModuleFileNameA(0, self, 600); if (argc > 1 && !strcmp(argv[1], "kid")) return 5;
    ProcessIdToSessionId(GetCurrentProcessId(), &session);
#define NAME(t) (swprintf(full, 200, L"\\Sessions\\%lu\\BaseNamedObjects\\%ls", session, t), RtlInitUnicodeString(&n, full))
    CreateFileMappingA(INVALID_HANDLE_VALUE, from("D:P"), PAGE_READWRITE, 0, 4096, "q4-section"); CreateWaitableTimerA(from("D:P"), 1, "q4-timer"); CreateEventA(0, 1, 0, "q4-event");
    static const struct { const WCHAR *name; ULONG flags; } way[] = { { L"q4-section", 0x40 }, { L"q4-section", 0xC0 }, { L"q4-event", 0xC0 }, { L"q4-timer", 0x40 }, { L"q4-timer", 0xC0 } };
    for (int i = 0; i < 5; i++) {
        NAME(way[i].name); InitializeObjectAttributes(&o, &n, way[i].flags, 0, 0);
        h = MARK; s = NtCreateSection(&h, SECTION_ALL_ACCESS, &o, &size, PAGE_READWRITE, SEC_COMMIT, 0); printf("section %ls %lx %08lX handle=%s\n", way[i].name, way[i].flags, s, was(h));
        h = MARK; s = NtCreateTimer(&h, TIMER_ALL_ACCESS, &o, 0); printf("timer %ls %lx %08lX handle=%s\n", way[i].name, way[i].flags, s, was(h));
        if (i != 1) { SetLastError(0); }
    }
    h = MARK; s = NtCreateSection(&h, SECTION_ALL_ACCESS, 0, &size, 0x999, SEC_COMMIT, 0); printf("section bad_protect %08lX handle=%s\n", s, was(h));
    h = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 4096, "q4-section"); printf("mapping %d err=%lu\n", h != 0, GetLastError());
    h = CreateWaitableTimerA(0, 1, "q4-timer"); printf("waitable %d err=%lu\n", h != 0, GetLastError());
    /* 复制 */
#define LOW() (CreatePipe(&r, &w, 0, 0), r)
    h = LOW(); s = NtDuplicateObject(me, h, me, (PHANDLE)8, 0, 0, 3); printf("dup bad_pointer %08lX alive=%d\n", s, alive(h));
    h = LOW(); s = NtDuplicateObject(me, h, me, 0, 0, 0, 3); printf("dup no_pointer %08lX alive=%d\n", s, alive(h));
    h = LOW(); r = MARK; s = NtDuplicateObject(me, h, 0, &r, 0, 0, 1); printf("dup only_close %08lX alive=%d handle=%s\n", s, alive(h), was(r));
    h = LOW(); s = NtDuplicateObject(me, h, 0, 0, GENERIC_WRITE, 0, 1); printf("dup only_close_access %08lX alive=%d\n", s, alive(h));
    h = LOW(); s = NtDuplicateObject(me, h, me, &r, 0, 0, 0xF0 | 3); printf("dup strange_options %08lX alive=%d\n", s, alive(h));
    h = LOW(); s = NtDuplicateObject(me, h, me, &r, 0, 0xFFF, 3); printf("dup strange_attributes %08lX alive=%d\n", s, alive(h));
    h = LOW(); SetHandleInformation(h, 2, 2); s = NtDuplicateObject(me, h, me, &r, 0, 0, 3); printf("dup protected %08lX alive=%d handle=%s\n", s, alive(h), was(r));
    s = NtDuplicateObject(me, me, me, &r, 0x400000, 0, 1); printf("dup pseudo_strange %08lX\n", s);
    s = NtDuplicateObject(me, (HANDLE)-2, (HANDLE)0x7ffc, &r, 0, 0, 3); printf("dup pseudo_bad_target %08lX thread=%d\n", s, GetCurrentThreadId() != 0);
    HANDLE nodup = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, GetCurrentProcessId()); h = LOW(); s = NtDuplicateObject(nodup, h, me, &r, 0, 0, 3); printf("dup source_no_right %08lX alive=%d\n", s, alive(h));
    /* 结束了的进程 */
    STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; char line[700]; sprintf(line, "\"%s\" kid", self);
    if (CreateProcessA(self, line, 0, 0, 0, 0, 0, 0, &si, &pi)) {
        WaitForSingleObject(pi.hProcess, 20000); BYTE k[2] = { 0, 3 }; ULONG_PTR a[2] = { 1, 0 };
        s = NtSetInformationProcess(pi.hProcess, 18, k, 2); printf("over set18 %08lX", s); s = NtSetInformationProcess(pi.hProcess, 21, a, 8); printf(" set21 %08lX", s); s = NtSetInformationProcess(pi.hProcess, 21, a, 16); printf(" set21_16 %08lX\n", s);
        k[1] = 9; s = NtQueryInformationProcess(pi.hProcess, 18, k, 2, 0); a[0] = 9; printf("over query18 %08lX %d", s, k[1]); s = NtQueryInformationProcess(pi.hProcess, 21, a, 16, 0); printf(" query21 %08lX %s\n", s, a[0] == 1 ? "1" : "other");
    }
    return 0;
}
