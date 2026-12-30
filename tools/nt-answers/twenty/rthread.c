// SPDX-License-Identifier: MIT
/* 往自己开的子进程里建一条线程（CreateRemoteThread），再读写它的内存。装输入法、覆盖层、调试器、自动化工具都靠它。
   x86_64-w64-mingw32-gcc -O1 rthread.c */
#include <windows.h>
#include <stdio.h>
#include <string.h>
int main(int c, char **v) {
    if (c > 1 && !strcmp(v[1], "child")) { Sleep(20000); return 9; }
    char me[MAX_PATH], line[MAX_PATH + 20]; GetModuleFileNameA(0, me, MAX_PATH); snprintf(line, sizeof line, "\"%s\" child", me); STARTUPINFOA s = { sizeof s }; PROCESS_INFORMATION p; CreateProcessA(me, line, 0, 0, 0, 0, 0, 0, &s, &p); Sleep(1500);
    void *m = VirtualAllocEx(p.hProcess, 0, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE); printf("VirtualAllocEx %s error %lu\n", m ? "ok" : "failed", m ? 0 : GetLastError()); unsigned char code[] = { 0x8d, 0x41, 0x07, 0xc3 }; SIZE_T n = 0; BOOL b = WriteProcessMemory(p.hProcess, m, code, 4, &n); printf("WriteProcessMemory %d %d\n", b, (int)n); /* lea eax,[rcx+7]; ret */
    DWORD id = 0, e = 0; HANDLE t = CreateRemoteThread(p.hProcess, 0, 0, (LPTHREAD_START_ROUTINE)m, (void *)35, 0, &id); printf("CreateRemoteThread %s error %lu\n", t ? "ok" : "failed", t ? 0 : GetLastError()); if (t) { DWORD w = WaitForSingleObject(t, 5000); GetExitCodeThread(t, &e); printf("  wait %lu exit %lu owner %s\n", w, e, GetProcessIdOfThread(t) == p.dwProcessId ? "child" : "other"); }
    char path[] = "version.dll"; WriteProcessMemory(p.hProcess, (char *)m + 64, path, sizeof path, &n); t = CreateRemoteThread(p.hProcess, 0, 0, (LPTHREAD_START_ROUTINE)GetProcAddress(GetModuleHandleA("kernel32"), "LoadLibraryA"), (char *)m + 64, 0, 0); printf("LoadLibrary by remote thread %s error %lu\n", t ? "ok" : "failed", t ? 0 : GetLastError()); if (t) { WaitForSingleObject(t, 5000); GetExitCodeThread(t, &e); printf("  module %s\n", e ? "loaded" : "not loaded"); }
    TerminateProcess(p.hProcess, 0); return 0;
}
