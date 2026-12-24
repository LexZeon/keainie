/* SPDX-License-Identifier: MIT
 * 复制句柄（文档「DuplicateHandle」）时要的权限里有这类对象没有的位：一位一位问，再几位一起问。
 * 源句柄只有 SYNCHRONIZE（登记项、令牌是查），要的都比它多。每行一个答案：DB/<题>\t<答案>。
 * 库：-lntdll -ladvapi32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <sddl.h>
#include <stdio.h>
typedef NTSTATUS N;
static N (NTAPI *Dup)(HANDLE, HANDLE, HANDLE, HANDLE *, ACCESS_MASK, ULONG, ULONG);
static N (NTAPI *Obj)(HANDLE, int, void *, ULONG, ULONG *);
static DWORD rights(HANDLE h) { char b[200]; ULONG n; return Obj(h, 0, b, 56, &n) < 0 ? 0xffffffff : *(DWORD *)(b + 4); }
static void ask(const char *name, HANDLE full, DWORD few)
{
    HANDLE h = 0, o; N s; DWORD ok = 0, same = 0, i, d; HANDLE me = GetCurrentProcess();
    static const DWORD more[] = {0x100002, 0x10ffff, 0x1f0000, 0x1fffff, 0x3f0001, 0x200001, 0x1000001, 0x1800000, 0x2000001, 0x80000002, 0x4000001};
    s = Dup(me, full, me, &h, few, 0, 0); printf("DB/%s_few\t%08lx rights=%lx full=%lx\n", name, s, s < 0 ? 0 : rights(h), rights(full));
    if (s < 0) return;
    for (i = 0; i < 28; i++) { o = 0; s = Dup(me, h, me, &o, 1u << i, 0, 0); if (s >= 0) { ok |= 1u << i; if (rights(o) == 1u << i) same |= 1u << i; CloseHandle(o); } }
    printf("DB/%s_bits\tok=%07lx exact=%07lx\n", name, ok, same);
    for (i = 0; i < sizeof more / 4; i++) { o = 0; s = Dup(me, h, me, &o, more[i], 0, 0); d = s < 0 ? 0 : rights(o); printf("DB/%s_%08lx\t%08lx rights=%lx\n", name, more[i], s, d); if (o) CloseHandle(o); }
    ok = 0; for (i = 0; i < 28; i++) { o = 0; s = Dup(me, full, me, &o, 1u << i, 0, 0); if (s >= 0) { ok |= 1u << i; CloseHandle(o); } }
    printf("DB/%s_bits_from_full\tok=%07lx\n", name, ok);
}
static DWORD WINAPI idle(void *p) { (void)p; Sleep(10000); return 0; }
int main(void)
{
    HMODULE n = GetModuleHandleA("ntdll"); SECURITY_ATTRIBUTES sa = {sizeof sa, 0, FALSE}, all = sa; HANDLE t, d; HKEY k; char path[MAX_PATH], pipe[] = "\\\\.\\pipe\\dupbits";
    Dup = (void *)GetProcAddress(n, "NtDuplicateObject"); Obj = (void *)GetProcAddress(n, "NtQueryObject"); setvbuf(stdout, NULL, _IONBF, 0);
    ConvertStringSecurityDescriptorToSecurityDescriptorA("D:(A;;GA;;;WD)", 1, &sa.lpSecurityDescriptor, NULL);
    ConvertStringSecurityDescriptorToSecurityDescriptorA("D:(A;;0xffff;;;WD)", 1, &all.lpSecurityDescriptor, NULL);
    ask("mutex", CreateMutexA(NULL, FALSE, NULL), SYNCHRONIZE);
    ask("mutex_all", CreateMutexA(&sa, FALSE, NULL), SYNCHRONIZE);
    ask("mutex_ffff", CreateMutexA(&all, FALSE, NULL), SYNCHRONIZE);
    ask("mutex_named", CreateMutexA(NULL, FALSE, "dupbits-m"), SYNCHRONIZE);
    ask("event", CreateEventA(NULL, TRUE, FALSE, NULL), SYNCHRONIZE);
    ask("event_all", CreateEventA(&sa, TRUE, FALSE, NULL), SYNCHRONIZE);
    ask("event_ffff", CreateEventA(&all, TRUE, FALSE, NULL), SYNCHRONIZE);
    ask("semaphore", CreateSemaphoreA(NULL, 1, 1, NULL), SYNCHRONIZE);
    ask("section", CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, NULL), 4);
    ask("section_ffff", CreateFileMappingA(INVALID_HANDLE_VALUE, &all, PAGE_READWRITE, 0, 4096, NULL), 4);
    ask("job", CreateJobObjectA(NULL, NULL), 4);
    ask("timer", CreateWaitableTimerA(NULL, TRUE, NULL), SYNCHRONIZE);
    ask("completion", CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 0), SYNCHRONIZE);
    { HANDLE p = 0; Dup(GetCurrentProcess(), GetCurrentProcess(), GetCurrentProcess(), &p, 0, 0, 2); ask("process", p, SYNCHRONIZE); }
    ask("thread", CreateThread(0, 0, idle, 0, 0, 0), SYNCHRONIZE);
    OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &t); DuplicateTokenEx(t, 0, NULL, SecurityImpersonation, TokenPrimary, &d); ask("token", d, TOKEN_QUERY);
    GetTempPathA(sizeof path, path); lstrcatA(path, "dupbits.tmp"); ask("file", CreateFileA(path, GENERIC_ALL, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL), SYNCHRONIZE);
    ask("pipe", CreateNamedPipeA(pipe, PIPE_ACCESS_DUPLEX, 0, 1, 0, 0, 0, NULL), SYNCHRONIZE);
    RegCreateKeyExA(HKEY_CURRENT_USER, "Software\\dupbits", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &k, NULL); ask("key", k, KEY_QUERY_VALUE); RegDeleteKeyA(HKEY_CURRENT_USER, "Software\\dupbits");
    return 0;
}
