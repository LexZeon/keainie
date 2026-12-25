/* SPDX-License-Identifier: MIT
 * 64 位程序把 32 位的映像映射来看（文档「CreateFileMapping」的 SEC_IMAGE、「LoadLibraryEx」的 LOAD_LIBRARY_AS_IMAGE_RESOURCE）：
 * 放在哪，和正跑着的 32 位程序里是不是同一处。编成 64 位程序。库：-lpsapi */
#include <windows.h>
#include <psapi.h>
#include <stdlib.h>
#include "dll32.h"
#define say(id, ...) (printf("答 L32/%s ", id), printf(__VA_ARGS__), printf("\n"), fflush(stdout))
static ULONG64 look(const char *path, HANDLE *keep) { HANDLE f = CreateFileA(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL), m = CreateFileMappingA(f, NULL, PAGE_READONLY | SEC_IMAGE, 0, 0, NULL); ULONG64 at = (ULONG64)MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0); CloseHandle(f); if (keep) *keep = m; else if (m) CloseHandle(m); return at; }
/* 里面写着的地址是不是照放在哪改过 */
static int says(ULONG64 at) { return at && *(DWORD *)(at + 0x1001) == (DWORD)at + 0x1010 && *(DWORD *)(at + 0x98 + 28) == (DWORD)at; }
int main(void)
{
    HANDLE keep, r, w; char windows[MAX_PATH], path[MAX_PATH], line[MAX_PATH + 40]; ULONG64 a, b; int i, tries;
    static const char *names[] = { "ntdll.dll", "kernel32.dll", "kernelbase.dll", "user32.dll" };
    make_dll("la.dll", 0x10000000, 0x5000, 0x140, 1); make_dll("lf.dll", 0x10000000, 0x5000, 0x100, 1);
    a = look("la.dll", &keep); b = look("la.dll", NULL);
    say("movable", "below_2g=%d in_room=%d says=%d as_written=%d", a < 0x80000000u, a >= 0x50000000 && a < 0x78000000, says(a), a == 0x10000000);
    say("movable_again", "elsewhere=%d says_first=%d", b && b != a, b && *(DWORD *)(b + 0x1001) == (DWORD)a + 0x1010); say("info_movable", "%llx %llx", a, b);
    a = look("lf.dll", NULL); say("fixed", "%llx says=%d", a, says(a));
    a = (ULONG64)LoadLibraryExA("la.dll", NULL, LOAD_LIBRARY_AS_IMAGE_RESOURCE); say("as_resource", "low=%llx below_4g=%d", a & 3, a < 0x100000000ull);
    /* 开着一个 32 位程序：等着读管道的 cmd */
    SECURITY_ATTRIBUTES sa = { sizeof sa, NULL, TRUE }; CreatePipe(&r, &w, &sa, 0); SetHandleInformation(w, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; GetWindowsDirectoryA(windows, MAX_PATH);
    si.dwFlags = STARTF_USESTDHANDLES; si.hStdInput = r; si.hStdOutput = si.hStdError = CreateFileA("NUL", GENERIC_WRITE, 3, &sa, OPEN_EXISTING, 0, NULL);
    snprintf(line, sizeof line, "%s\\syswow64\\cmd.exe /q", windows);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, CREATE_NO_WINDOW, NULL, NULL, &si, &pi)) { say("cmd", "e%lu", GetLastError()); return 0; }
    HMODULE all[200]; DWORD n = 0; ULONG64 at[4] = { 0 };
    for (tries = 0; tries < 50 && !at[2]; tries++) {
        Sleep(200); if (!EnumProcessModulesEx(pi.hProcess, all, sizeof all, &n, LIST_MODULES_32BIT)) continue;
        for (DWORD k = 0; k < n / sizeof *all && k < 200; k++) if (GetModuleBaseNameA(pi.hProcess, all[k], path, MAX_PATH)) for (i = 0; i < 4; i++) if (!lstrcmpiA(path, names[i])) at[i] = (ULONG64)all[k];
    }
    for (i = 0; i < 3; i++) { snprintf(path, MAX_PATH, "%s\\syswow64\\%s", windows, names[i]); a = look(path, NULL); snprintf(line, sizeof line, "same_%s", names[i]); say(line, "%d", a && a == at[i]); snprintf(line, sizeof line, "info_%s", names[i]); say(line, "%llx there %llx", a, at[i]); }
    TerminateProcess(pi.hProcess, 0); CloseHandle(w); return 0;
}
