/* SPDX-License-Identifier: MIT
 * 同一个映像在每个进程里放在同一个地址（文档「/DYNAMICBASE」只说会重定位；浏览器的沙箱拿自己的 ntdll 函数地址去读、去改刚开的子进程）。
 * 开几个子进程，各先占一些内存，比 ntdll、kernel32、kernelbase、user32、gdi32、exe、晚加载的 dll 的地址。exe 要带 --dynamicbase 链 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>
#define say(id, ...) (printf("答 IB/%s ", id), printf(__VA_ARGS__), printf("\n"), fflush(stdout))
static const char *names[] = { "ntdll", "kernel32", "kernelbase", "user32", "gdi32", NULL, "winhttp", "version" };
#define N 8
struct told { ULONG64 at[N]; };
static void fill(struct told *t) { for (int i = 0; i < N; i++) t->at[i] = (ULONG64)(names[i] ? LoadLibraryA(names[i]) : GetModuleHandleA(NULL)); }
int main(int argc, char **argv)
{
    if (argc > 1) {
        int which = atoi(argv[1]); HANDLE m = (HANDLE)(ULONG_PTR)strtoull(argv[2], NULL, 10); struct told *t = MapViewOfFile(m, FILE_MAP_WRITE, 0, 0, 0);
        for (int i = 0; i < which * 40; i++) VirtualAlloc(NULL, 0x10000 + (i % 7) * 0x31000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
        if (which == 2) { LoadLibraryA("version"); LoadLibraryA("winhttp"); }
        fill(&t[which]); return 0;
    }
    SECURITY_ATTRIBUTES sa = { sizeof(sa), NULL, TRUE }; HANDLE m = CreateFileMappingA(INVALID_HANDLE_VALUE, &sa, PAGE_READWRITE, 0, 0x1000, NULL); struct told *t = MapViewOfFile(m, FILE_MAP_WRITE, 0, 0, 0);
    fill(&t[0]); char me[MAX_PATH], line[MAX_PATH + 60]; GetModuleFileNameA(NULL, me, MAX_PATH); int same_peb = 1, same_read = 1; BYTE *stub = (BYTE *)GetProcAddress(GetModuleHandleA("ntdll"), "NtClose");
    for (int i = 1; i < 4; i++) {
        snprintf(line, sizeof(line), "\"%s\" %d %llu", me, i, (ULONG64)(ULONG_PTR)m); STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi; if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, CREATE_SUSPENDED, NULL, NULL, &si, &pi)) return 1;
        PROCESS_BASIC_INFORMATION info; ULONG64 exe = 0; SIZE_T n = 0; BYTE code[16] = { 0 }; NtQueryInformationProcess(pi.hProcess, 0, &info, sizeof(info), NULL); ReadProcessMemory(pi.hProcess, (BYTE *)info.PebBaseAddress + 0x10, &exe, 8, &n); same_peb &= exe == t[0].at[5];
        same_read &= ReadProcessMemory(pi.hProcess, stub, code, 16, &n) && !memcmp(code, stub, 16); /* 还没跑，已经在那儿了 */
        ResumeThread(pi.hThread); WaitForSingleObject(pi.hProcess, 20000); CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
    }
    for (int k = 0; k < N; k++) { char id[20]; sprintf(id, "%s", names[k] ? names[k] : "exe"); say(id, "%d %d %d", t[1].at[k] == t[0].at[k], t[2].at[k] == t[0].at[k], t[3].at[k] == t[0].at[k]); }
    say("suspended_exe", "%d", same_peb); say("suspended_ntdll", "%d", same_read); say("high", "ntdll=%d user32=%d", t[0].at[0] >= 0x7ff000000000ull, t[0].at[3] >= 0x7ff000000000ull); return 0;
}
