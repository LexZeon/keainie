/* SPDX-License-Identifier: MIT
 * 子进程怎么知道是谁开的它：父进程号（文档「PROCESS_BASIC_INFORMATION」的 InheritedFromUniqueProcessId、「PROCESSENTRY32」的
 * th32ParentProcessID），打开父进程、问它的映像文件在哪（文档「QueryFullProcessImageName」，PROCESS_NAME_NATIVE 是设备路径），
 * 照设备路径打开那个文件，和自己的 exe 比文件号。浏览器的启动器靠这一串认「我是不是被自己开的」 */
#include <windows.h>
#include <winternl.h>
#include <tlhelp32.h>
#include <stdio.h>
#include <string.h>
#define say(id, ...) (printf("答 PA/%s ", id), printf(__VA_ARGS__), printf("\n"), fflush(stdout))
NTSTATUS NTAPI NtOpenFile(PHANDLE, ACCESS_MASK, POBJECT_ATTRIBUTES, PIO_STATUS_BLOCK, ULONG, ULONG);
static DWORD parent_of(HANDLE p) { ULONG_PTR i[6] = { 0 }; NTSTATUS s = NtQueryInformationProcess(p, 0, i, sizeof(i), NULL); return s ? 1 : (DWORD)i[5]; }
static DWORD listed_parent(DWORD id, char *name)
{
    HANDLE all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0); PROCESSENTRY32W e = { sizeof(e) }; DWORD r = 1;
    for (BOOL ok = Process32FirstW(all, &e); ok; ok = Process32NextW(all, &e)) if (e.th32ProcessID == id) { r = e.th32ParentProcessID; if (name) sprintf(name, "%ls", e.szExeFile); }
    CloseHandle(all); return r;
}
static HANDLE start(const char *what, DWORD flags, PROCESS_INFORMATION *pi, STARTUPINFOEXA *si)
{
    char me[MAX_PATH], line[MAX_PATH + 60]; GetModuleFileNameA(NULL, me, MAX_PATH); snprintf(line, sizeof(line), "\"%s\" %s", me, what);
    return CreateProcessA(NULL, line, NULL, NULL, TRUE, flags, NULL, NULL, &si->StartupInfo, pi) ? pi->hProcess : NULL;
}
static int same_file(HANDLE a, HANDLE b) { FILE_ID_INFO x = { 0 }, y = { 0 }; if (!GetFileInformationByHandleEx(a, FileIdInfo, &x, sizeof(x)) || !GetFileInformationByHandleEx(b, FileIdInfo, &y, sizeof(y))) return -1; return !memcmp(&x, &y, sizeof(x)); }
int main(int argc, char **argv)
{
    setvbuf(stdout, NULL, _IONBF, 0); PROCESS_INFORMATION pi; STARTUPINFOEXA si = { { sizeof(si) } }; si.StartupInfo.cb = sizeof(STARTUPINFOA);
    if (argc > 1 && !strcmp(argv[1], "kid")) {
        DWORD want = atoi(argv[2]), up = parent_of(GetCurrentProcess()); char name[MAX_PATH] = "";
        say("kid", "%d listed=%d", up == want, listed_parent(GetCurrentProcessId(), name) == want); { char own[MAX_PATH]; GetModuleFileNameA(NULL, own, MAX_PATH); say("kid_name", "%d", !lstrcmpiA(name, strrchr(own, 92) + 1)); }
        HANDLE p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, up); say("kid_opens", "%d %ld", p != NULL, p ? 0 : GetLastError());
        WCHAR native[MAX_PATH * 2] = L"", dos[MAX_PATH * 2] = L"", mine[MAX_PATH * 2] = L"", own[MAX_PATH * 2]; DWORD n = MAX_PATH * 2, m = n, k = n;
        BOOL a = QueryFullProcessImageNameW(p, PROCESS_NAME_NATIVE, native, &n); BOOL b = QueryFullProcessImageNameW(p, 0, dos, &m); BOOL c = QueryFullProcessImageNameW(GetCurrentProcess(), PROCESS_NAME_NATIVE, mine, &k); GetModuleFileNameW(NULL, own, MAX_PATH * 2);
        say("kid_names", "%d %d %d device=%d same_native=%d same_dos=%d len=%d", a, b, c, !wcsncmp(native, L"\\Device\\HarddiskVolume", 22), !wcscmp(native, mine), !lstrcmpiW(dos, own), n == wcslen(native));
        UNICODE_STRING u; RtlInitUnicodeString(&u, native); OBJECT_ATTRIBUTES o; InitializeObjectAttributes(&o, &u, OBJ_CASE_INSENSITIVE, NULL, NULL); IO_STATUS_BLOCK io; HANDLE f = NULL;
        NTSTATUS s = NtOpenFile(&f, SYNCHRONIZE | FILE_READ_ATTRIBUTES, &o, &io, 7, 0x4020); HANDLE g = CreateFileW(own, 0, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
        say("kid_file", "%08lx same=%d", s, same_file(f, g)); CloseHandle(p); return 0;
    }
    if (argc > 1 && !strcmp(argv[1], "middle")) { /* 开一个就走 */ char w[40]; sprintf(w, "orphan %lu", GetCurrentProcessId()); start(w, 0, &pi, &si); return 0; }
    if (argc > 1 && !strcmp(argv[1], "orphan")) {
        HANDLE done = OpenEventA(EVENT_ALL_ACCESS, FALSE, "PA-done"); DWORD want = atoi(argv[2]);
        HANDLE p; int i; for (i = 0; i < 200 && (p = OpenProcess(SYNCHRONIZE, FALSE, want)); i++) { WaitForSingleObject(p, 50); CloseHandle(p); Sleep(20); }
        say("orphan", "%d gone=%d", parent_of(GetCurrentProcess()) == want, i < 200); SetEvent(done); return 0;
    }
    if (argc > 1) { Sleep(20000); return 0; }
    char w[60]; DWORD me = GetCurrentProcessId(), n; sprintf(w, "kid %lu", me); start(w, CREATE_SUSPENDED, &pi, &si);
    say("suspended", "%d listed=%d", parent_of(pi.hProcess) == me, listed_parent(pi.dwProcessId, NULL) == me); ResumeThread(pi.hThread); WaitForSingleObject(pi.hProcess, 20000); say("ended", "%d", parent_of(pi.hProcess) == me);
    HANDLE done = CreateEventA(NULL, TRUE, FALSE, "PA-done"); start("middle", 0, &pi, &si); WaitForSingleObject(pi.hProcess, 20000); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); say("orphan_done", "%lx", WaitForSingleObject(done, 20000));
    /* 文档「UpdateProcThreadAttribute」的 PROC_THREAD_ATTRIBUTE_PARENT_PROCESS：算另一个进程的孩子 */
    PROCESS_INFORMATION other; start("sleep", 0, &other, &si); SIZE_T size = 0; InitializeProcThreadAttributeList(NULL, 1, 0, &size); si.lpAttributeList = calloc(1, size); InitializeProcThreadAttributeList(si.lpAttributeList, 1, 0, &size);
    UpdateProcThreadAttribute(si.lpAttributeList, 0, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS, &other.hProcess, sizeof(HANDLE), NULL, NULL); si.StartupInfo.cb = sizeof(si);
    char me_path[MAX_PATH], line[MAX_PATH + 60]; GetModuleFileNameA(NULL, me_path, MAX_PATH); snprintf(line, sizeof(line), "\"%s\" sleep", me_path); memset(&pi, 0, sizeof(pi));
    BOOL ok = CreateProcessA(NULL, line, NULL, NULL, FALSE, EXTENDED_STARTUPINFO_PRESENT, NULL, NULL, &si.StartupInfo, &pi); n = GetLastError();
    say("given_parent", "%d %ld other=%d", ok, ok ? 0 : n, ok && parent_of(pi.hProcess) == other.dwProcessId); if (ok) TerminateProcess(pi.hProcess, 0); TerminateProcess(other.hProcess, 0); say("end", "ok"); return 0;
}
