/* SPDX-License-Identifier: MIT
 * 库：-lntdll -ladvapi32
 * 复制句柄时通用权限（GENERIC_READ 这四个，文档「Generic Access Rights」）换成各种对象自己的哪些；坏的安全描述符
 * （文档「SECURITY_DESCRIPTOR」「ACL」「SID」）怎么答；带空 DACL 的对象交给别的进程以后，那边多要权限要不要得到。 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
extern NTSTATUS NTAPI NtQueryObject(HANDLE, OBJECT_INFORMATION_CLASS, PVOID, ULONG, PULONG);
extern NTSTATUS NTAPI NtDuplicateObject(HANDLE, HANDLE, HANDLE, PHANDLE, ACCESS_MASK, ULONG, ULONG);
extern NTSTATUS NTAPI NtCreateEvent(PHANDLE, ACCESS_MASK, OBJECT_ATTRIBUTES *, ULONG, BOOLEAN);
extern NTSTATUS NTAPI NtSetSecurityObject(HANDLE, SECURITY_INFORMATION, PSECURITY_DESCRIPTOR);
typedef struct { ULONG attributes, access, handles, pointers, reserved[10]; } Basic;
static ULONG access_of(HANDLE h) { Basic b = { 0 }; NtQueryObject(h, 0, &b, 56, 0); return b.access; }
static void map(const char *name, HANDLE h)
{
    static const ULONG ask[] = { 0x80000000, 0x40000000, 0x20000000, 0x10000000, 0x90000001, 0x00ffffff };
    int i;
    for (i = 0; i < 6; i++) {
        HANDLE t = 0; NTSTATUS s = NtDuplicateObject(GetCurrentProcess(), h, GetCurrentProcess(), &t, ask[i], 0, 0);
        printf("SM/%s_%08lX %08lX %lX\n", name, ask[i], s, t ? access_of(t) : 0); if (t) CloseHandle(t);
    }
}
static void bad(const char *name, void *sd)
{
    HANDLE h = (HANDLE)(ULONG_PTR)0x5555; OBJECT_ATTRIBUTES oa; NTSTATUS s, t = 0; HANDLE e;
    InitializeObjectAttributes(&oa, 0, 0, 0, sd);
    s = NtCreateEvent(&h, 0x1f0003, &oa, 0, 0);
    e = CreateEventA(0, 0, 0, 0); if (sd) t = NtSetSecurityObject(e, DACL_SECURITY_INFORMATION, sd);
    printf("SM/bad_%s %08lX set=%08lX\n", name, s, t); if (!s) CloseHandle(h); CloseHandle(e);
}
int main(int argc, char **argv)
{
    HANDLE h, r, w; HKEY k; BYTE b[256]; ACL *acl = (ACL *)(b + 64); SECURITY_DESCRIPTOR *sd = (void *)b; ACE_HEADER *ace = (void *)(acl + 1);
    if (argc > 1 && argv[1][0] == '-') {
        /* 子进程：继承来的带空 DACL 的共享内存、事件 */
        unsigned long long s, e; int i; static const ULONG ask[] = { 4, 2, 6, 0x20000, 0xf001f };
        sscanf(argv[1] + 1, "%llu,%llu", &s, &e);
        for (i = 0; i < 5; i++) { HANDLE t = 0; NTSTATUS st = NtDuplicateObject(GetCurrentProcess(), (HANDLE)(ULONG_PTR)s, GetCurrentProcess(), &t, ask[i], 0, 0); printf("SM/child_section_%lX %08lX %lX\n", ask[i], st, t ? access_of(t) : 0); }
        { HANDLE t = 0; NTSTATUS st = NtDuplicateObject(GetCurrentProcess(), (HANDLE)(ULONG_PTR)e, GetCurrentProcess(), &t, 2, 0, 0); printf("SM/child_event_2 %08lX\n", st); }
        fflush(stdout); return 0;
    }
    h = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 4096, 0); map("section", h); CloseHandle(h);
    h = CreateEventA(0, 0, 0, 0); map("event", h); CloseHandle(h);
    h = CreateMutexA(0, 0, 0); map("mutex", h); CloseHandle(h);
    h = CreateSemaphoreA(0, 0, 1, 0); map("semaphore", h); CloseHandle(h);
    h = CreateWaitableTimerA(0, 0, 0); map("timer", h); CloseHandle(h);
    h = CreateIoCompletionPort(INVALID_HANDLE_VALUE, 0, 0, 0); map("completion", h); CloseHandle(h);
    h = CreateJobObjectA(0, 0); map("job", h); CloseHandle(h);
    map("process", GetCurrentProcess()); map("thread", GetCurrentThread());
    OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &h); map("token", h); CloseHandle(h);
    h = CreateFileA("C:\\windows\\win.ini", GENERIC_READ, 7, 0, OPEN_EXISTING, 0, 0); map("file", h); CloseHandle(h);
    CreatePipe(&r, &w, 0, 0); map("pipe_read", r); map("pipe_write", w); CloseHandle(r); CloseHandle(w);
    RegOpenKeyExA(HKEY_CURRENT_USER, "Software", 0, KEY_READ, &k); map("key", k); RegCloseKey(k);
    /* 坏的描述符 */
#define FRESH() (memset(b, 0, sizeof b), InitializeSecurityDescriptor(sd, 1), InitializeAcl(acl, 100, 2), SetSecurityDescriptorDacl(sd, 1, acl, 0))
    FRESH(); bad("none", b); bad("pointer", (void *)0x10); bad("misaligned", b + 1);
    FRESH(); b[0] = 2; bad("revision", b); FRESH(); b[0] = 0; bad("revision_0", b);
    FRESH(); sd->Dacl = (ACL *)0x10; bad("acl_pointer", b);
    FRESH(); acl->AclRevision = 1; bad("acl_revision_1", b); FRESH(); acl->AclRevision = 5; bad("acl_revision_5", b);
    FRESH(); acl->AclSize = 4; bad("acl_size_4", b); FRESH(); acl->AclSize = 10; bad("acl_size_10", b);
    FRESH(); acl->AceCount = 1; bad("ace_size_0", b);
    FRESH(); acl->AceCount = 1; ace->AceSize = 200; bad("ace_too_long", b);
    FRESH(); acl->AceCount = 1; ace->AceSize = 20; ((BYTE *)ace)[8] = 1; ((BYTE *)ace)[9] = 1; bad("ace_good", b);
    FRESH(); acl->AceCount = 1; ace->AceSize = 20; ((BYTE *)ace)[8] = 1; ((BYTE *)ace)[9] = 9; bad("ace_sid_too_long", b);
    FRESH(); acl->AceCount = 1; ace->AceSize = 20; ((BYTE *)ace)[8] = 3; ((BYTE *)ace)[9] = 1; bad("ace_sid_revision", b);
    FRESH(); acl->AceCount = 1; ace->AceType = 0x77; ace->AceSize = 20; ((BYTE *)ace)[8] = 1; ((BYTE *)ace)[9] = 1; bad("ace_type", b);
    FRESH(); sd->Owner = b + 200; b[200] = 3; b[201] = 1; bad("owner_revision", b);
    FRESH(); sd->Owner = b + 200; b[200] = 1; b[201] = 1; b[207] = 1; bad("owner_everyone", b);
    FRESH(); sd->Owner = (void *)0x10; bad("owner_pointer", b);
    {   SECURITY_DESCRIPTOR empty; ACL none; SECURITY_ATTRIBUTES sa = { sizeof sa, &empty, TRUE }; HANDLE s, e, full; char line[400]; STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi;
        InitializeAcl(&none, sizeof none, 2); InitializeSecurityDescriptor(&empty, 1); SetSecurityDescriptorDacl(&empty, 1, &none, 0);
        full = CreateFileMappingA(INVALID_HANDLE_VALUE, &sa, PAGE_READWRITE, 0, 4096, 0); NtDuplicateObject(GetCurrentProcess(), full, GetCurrentProcess(), &s, 4, 2, 0);
        full = CreateEventA(&sa, 0, 0, 0); NtDuplicateObject(GetCurrentProcess(), full, GetCurrentProcess(), &e, 0x100000, 2, 0);
        fflush(stdout); snprintf(line, sizeof line, "\"%s\" -%llu,%llu", argv[0], (unsigned long long)(ULONG_PTR)s, (unsigned long long)(ULONG_PTR)e);
        if (!CreateProcessA(0, line, 0, 0, TRUE, 0, 0, 0, &si, &pi)) printf("SM/no_child %lu\n", GetLastError()); else WaitForSingleObject(pi.hProcess, 20000); }
    return 0;
}
