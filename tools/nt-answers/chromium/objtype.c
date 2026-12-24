/* SPDX-License-Identifier: MIT
 * 库：-lntdll -ladvapi32 -lws2_32
 * 句柄指着哪一种对象（文档「NtQueryObject」的 ObjectTypeInformation，PUBLIC_OBJECT_TYPE_INFORMATION：TypeName 和 22 个保留的
 * ULONG），以及那几步的次序。Chromium 拿它验父进程交来的句柄是不是共享内存、事件。
 * 也问进程、线程的系统信息：查支持哪些处理器（文档「IsWow64Process2」「GetMachineTypeAttributes」走的那个调用）。 */
#include <winsock2.h>
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
extern NTSTATUS NTAPI NtQueryObject(HANDLE, OBJECT_INFORMATION_CLASS, PVOID, ULONG, PULONG);
extern NTSTATUS NTAPI NtQuerySystemInformationEx(ULONG, PVOID, ULONG, PVOID, ULONG, PULONG);
typedef BOOL (WINAPI *Wow2)(HANDLE, USHORT *, USHORT *);
typedef HRESULT (WINAPI *Attributes)(USHORT, int *);
typedef HRESULT (WINAPI *Guest)(USHORT, BOOL *);
static union { BYTE b[1024]; ULONG_PTR align; } u;
static void type(const char *name, HANDLE h)
{
    ULONG need = 0x5555; UNICODE_STRING *s = (void *)u.b; NTSTATUS st; int inside, zero;
    memset(u.b, 0xcc, sizeof u.b); st = NtQueryObject(h, 2, u.b, sizeof u.b, &need);
    if (st) { printf("OT/%s %08lX need=%lX\n", name, st, need); return; }
    inside = (BYTE *)s->Buffer - u.b; zero = s->Buffer[s->Length / 2] == 0;
    printf("OT/%s %08lX %.*ls length=%u maximum=%u name_at=%d zero=%d need=%lu\n", name, st, s->Length / 2, s->Buffer, s->Length, s->MaximumLength, inside, zero, need);
}
static void sizes(const char *name, HANDLE h, ULONG size)
{
    ULONG need = 0x5555; NTSTATUS st; memset(u.b, 0xcc, sizeof u.b); st = NtQueryObject(h, 2, u.b, size, &need);
    printf("OT/size_%s_%lu %08lX need=%lX touched=%d\n", name, size, st, need, u.b[0] != 0xcc);
}
int main(void)
{
    HANDLE h, r, w, h2; WSADATA d; SOCKET s; HKEY k; int i; ULONG need; NTSTATUS st;
    h = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 4096, 0); type("section", h);
    for (i = 0; i < 9; i++) { static const ULONG n[] = { 0, 1, 15, 16, 0x60, 0x68, 0x70, 0x77, 0x78 }; sizes("section", h, n[i]); }
    st = NtQueryObject(h, 2, u.b, sizeof u.b, 0); printf("OT/no_need %08lX\n", st);
    st = NtQueryObject(h, 2, 0, 0, &need); printf("OT/null %08lX need=%lX\n", st, need);
    st = NtQueryObject(h, 2, (void *)0x10, 0x100, &need); printf("OT/bad_buffer %08lX\n", st);
    st = NtQueryObject(h, 2, u.b + 1, 0x100, &need); printf("OT/misaligned_1 %08lX\n", st);
    st = NtQueryObject(h, 2, u.b + 4, 0x100, &need); printf("OT/misaligned_4 %08lX\n", st);
    DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &h2, 0, 0, 0); type("section_no_access", h2); CloseHandle(h2); CloseHandle(h);
    h = CreateEventA(0, 0, 0, 0); type("event", h); CloseHandle(h);
    h = CreateMutexA(0, 0, 0); type("mutex", h); CloseHandle(h);
    h = CreateSemaphoreA(0, 0, 1, 0); type("semaphore", h); CloseHandle(h);
    h = CreateWaitableTimerA(0, 0, 0); type("timer", h); CloseHandle(h);
    h = CreateIoCompletionPort(INVALID_HANDLE_VALUE, 0, 0, 0); type("completion", h); CloseHandle(h);
    h = CreateFileA("C:\\windows\\win.ini", GENERIC_READ, 7, 0, OPEN_EXISTING, 0, 0); type("file", h); CloseHandle(h);
    h = CreateFileA("C:\\windows", GENERIC_READ, 7, 0, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, 0); type("folder", h); CloseHandle(h);
    h = CreateFileA("NUL", GENERIC_READ, 7, 0, OPEN_EXISTING, 0, 0); type("nul", h); CloseHandle(h);
    CreatePipe(&r, &w, 0, 0); type("pipe", r); type("pipe_write", w); CloseHandle(r); CloseHandle(w);
    WSAStartup(0x202, &d); s = socket(AF_INET, SOCK_STREAM, 0); type("socket", (HANDLE)s); closesocket(s);
    RegOpenKeyExA(HKEY_LOCAL_MACHINE, "Software", 0, KEY_READ, &k); type("key", k); RegCloseKey(k);
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &h); type("token", h); CloseHandle(h);
    h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, GetCurrentProcessId()); type("process", h); CloseHandle(h);
    h = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, GetCurrentThreadId()); type("thread", h); CloseHandle(h);
    h = CreateJobObjectA(0, 0); type("job", h); CloseHandle(h);
    type("desktop", GetThreadDesktop(GetCurrentThreadId())); type("winstation", GetProcessWindowStation());
    type("this_process", GetCurrentProcess()); type("this_thread", GetCurrentThread()); type("null", 0); type("bad", (HANDLE)(ULONG_PTR)0x7ff0); type("minus_4", (HANDLE)-4);
    /* 支持哪些处理器 */
    { ULONG m[16]; HANDLE p = GetCurrentProcess(); memset(m, 0xcc, sizeof m); need = 0x5555; st = NtQuerySystemInformationEx(0xb5, &p, 8, m, 0x20, &need); printf("OT/machines_20 %08lX need=%lX", st, need); if (!st) for (i = 0; i < 8; i++) printf(" %lX", m[i]); printf("\n");
      memset(m, 0xcc, sizeof m); need = 0x5555; st = NtQuerySystemInformationEx(0xb5, &p, 8, m, 0x40, &need); printf("OT/machines_40 %08lX need=%lX", st, need); if (!st) for (i = 0; i < 8; i++) printf(" %lX", m[i]); printf("\n");
      for (i = 0; i < 0x18; i += 4) { need = 0x5555; st = NtQuerySystemInformationEx(0xb5, &p, 8, m, i, &need); printf("OT/machines_%x %08lX need=%lX\n", i, st, need); }
      p = 0; need = 0x5555; memset(m, 0xcc, sizeof m); st = NtQuerySystemInformationEx(0xb5, &p, 8, m, 0x40, &need); printf("OT/machines_null_process %08lX need=%lX", st, need); if (!st) for (i = 0; i < 8; i++) printf(" %lX", m[i]); printf("\n");
      p = (HANDLE)(ULONG_PTR)0x7ff0; st = NtQuerySystemInformationEx(0xb5, &p, 8, m, 0x40, &need); printf("OT/machines_bad_process %08lX\n", st);
      p = GetCurrentProcess(); st = NtQuerySystemInformationEx(0xb5, &p, 4, m, 0x40, &need); printf("OT/machines_short_in %08lX\n", st); st = NtQuerySystemInformationEx(0xb5, 0, 0, m, 0x40, &need); printf("OT/machines_no_in %08lX\n", st);
      st = NtQuerySystemInformationEx(0xb5, &p, 8, m, 0x40, 0); printf("OT/machines_no_need %08lX\n", st); }
    { HMODULE k32 = GetModuleHandleA("kernel32"); Wow2 f = (Wow2)(void *)GetProcAddress(k32, "IsWow64Process2"); Attributes a = (Attributes)(void *)GetProcAddress(k32, "GetMachineTypeAttributes"); Guest g = (Guest)(void *)GetProcAddress(k32, "IsWow64GuestMachineSupported");
      USHORT x = 0x5555, y = 0x5555; static const USHORT machines[] = { 0x8664, 0x14c, 0xaa64, 0x1c4, 0x1234 };
      if (f) { BOOL ok = f(GetCurrentProcess(), &x, &y); printf("OT/wow2 %d %x %x\n", ok, x, y); }
      for (i = 0; i < 5; i++) { int v = 0x5555; BOOL b = 0x5555; if (a) { HRESULT hr = a(machines[i], &v); printf("OT/attributes_%x %08lX %x\n", machines[i], hr, v); } if (g) { HRESULT hr = g(machines[i], &b); printf("OT/guest_%x %08lX %x\n", machines[i], hr, b); } } }
    return 0;
}
