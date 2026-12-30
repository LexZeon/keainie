/* SPDX-License-Identifier: MIT
 * 调试器（gdb、x64dbg、IDE 里的断点）靠什么找到程序装在哪、有哪些 dll：开进程那件事带的线程块（lpThreadLocalBase）→ 进程块 → 装载地址，
 * 每件装 dll 带的文件句柄和名字，停在头一个断点时进程块里的装载表。只打对不对得上，不打地址。
 * 文档：「CREATE_PROCESS_DEBUG_INFO」「LOAD_DLL_DEBUG_INFO」「Debugging a Running Process」；TEB、PEB 里用到的几格见 <winternl.h> 公开的部分 */
#include <windows.h>
#include <winternl.h>
#include <psapi.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

/* 文档「NtQueryInformationThread」没写这一格的样子；这里照公开可查的写，只为拿线程块 */
typedef struct { NTSTATUS ExitStatus; void *TebBaseAddress; CLIENT_ID ClientId; ULONG_PTR AffinityMask; LONG Priority, BasePriority; } THREAD_BASIC_INFORMATION;
typedef NTSTATUS (WINAPI *QueryThread)(HANDLE, ULONG, void *, ULONG, ULONG *);
typedef NTSTATUS (WINAPI *QueryProcess)(HANDLE, PROCESSINFOCLASS, void *, ULONG, ULONG *);

static int get(HANDLE p, const void *at, void *into, SIZE_T size) { SIZE_T got = 0; return at && ReadProcessMemory(p, at, into, size, &got) && got == size; }
static const WCHAR *leaf(const WCHAR *path) { const WCHAR *s = wcsrchr(path, '\\'); return s ? s + 1 : path; }
static void lower(WCHAR *s) { for (; *s; s++) if (*s >= 'A' && *s <= 'Z') *s += 32; }

/* 从线程块走到装载地址 */
static void chain(const char *when, HANDLE process, const void *teb, const void *base)
{
    void *peb = NULL, *image = NULL, *self = NULL; char mz[2] = {0};
    int a = teb != NULL, b = get(process, (const char *)teb + 0x30, &self, sizeof(self)), c = get(process, (const char *)teb + 0x60, &peb, sizeof(peb));
    int d = get(process, (const char *)peb + 0x10, &image, sizeof(image)), e = get(process, image, mz, sizeof(mz));
    printf("%s 有线程块 %d 自己指自己 %d 进程块读得到 %d 装载地址读得到 %d 和事件说的一样 %d 是映像 %d\n", when, a, b && self == teb, c && peb, d && image, image == base, e && mz[0] == 'M' && mz[1] == 'Z');
}

/* 照进程块的装载表列一遍：<winternl.h> 的 PEB_LDR_DATA、LDR_DATA_TABLE_ENTRY */
static void modules(HANDLE process, const void *teb)
{
    void *peb = NULL, *ldr = NULL; LIST_ENTRY head, *at, *first; int n = 0;
    if (!get(process, (const char *)teb + 0x60, &peb, sizeof(peb)) || !get(process, (const char *)peb + 0x18, &ldr, sizeof(ldr)) || !ldr) { puts("装载表 没有"); return; }
    first = (LIST_ENTRY *)((char *)ldr + offsetof(PEB_LDR_DATA, InMemoryOrderModuleList));
    if (!get(process, first, &head, sizeof(head))) { puts("装载表 读不到"); return; }
    for (at = head.Flink; at != first && n < 4; n++)
    {
        LDR_DATA_TABLE_ENTRY e; WCHAR name[MAX_PATH] = {0}, mine[MAX_PATH];
        if (!get(process, CONTAINING_RECORD(at, LDR_DATA_TABLE_ENTRY, InMemoryOrderLinks), &e, sizeof(e))) { puts("装载表 断了"); return; }
        if (e.FullDllName.Length < sizeof(name)) get(process, e.FullDllName.Buffer, name, e.FullDllName.Length);
        lower(name); GetModuleFileNameW(NULL, mine, MAX_PATH); printf("装载表 %d %ls\n", n, _wcsicmp(name, mine) ? leaf(name) : L"(self)"); at = e.InMemoryOrderLinks.Flink;
    }
}

int main(int argc, char **argv)
{
    static char line[MAX_PATH + 16]; char self[MAX_PATH]; STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi; DEBUG_EVENT e;
    void *base = NULL, *teb = NULL; int breaks = 0, named = 0, handled = 0, headers = 0, dlls = 0, threads = 0, teb_ok = 0;
    QueryProcess query = (QueryProcess)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtQueryInformationProcess");
    if (argc > 1 && !strcmp(argv[1], "child")) { HANDLE t = CreateThread(NULL, 0, (LPTHREAD_START_ROUTINE)GetTickCount, NULL, 0, NULL); WaitForSingleObject(t, INFINITE); DebugBreak(); return 7; }
    GetModuleFileNameA(NULL, self, MAX_PATH);
    { /* 不调试、只开着的：父进程拿着主线程的句柄，问得到线程块和起点 */
        THREAD_BASIC_INFORMATION info; void *start = NULL, *own = NULL; NTSTATUS a, b; QueryThread thread = (QueryThread)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtQueryInformationThread");
        snprintf(line, sizeof(line), "\"%s\" idle", self); if (!CreateProcessA(self, line, NULL, NULL, FALSE, CREATE_SUSPENDED, NULL, NULL, &si, &pi)) return 1;
        memset(&info, 0, sizeof(info)); a = thread(pi.hThread, 0, &info, sizeof(info), NULL); b = thread(pi.hThread, 9, &start, sizeof(start), NULL);
        printf("主线程 %lx 进程对 %d 线程对 %d 线程块 %d 起点 %lx 有 %d\n", (long)a, info.ClientId.UniqueProcess == (HANDLE)(ULONG_PTR)pi.dwProcessId, info.ClientId.UniqueThread == (HANDLE)(ULONG_PTR)pi.dwThreadId, get(pi.hProcess, (char *)info.TebBaseAddress + 0x30, &own, sizeof(own)) && own == info.TebBaseAddress, (long)b, start != NULL);
        chain("挂着开的", pi.hProcess, info.TebBaseAddress, NULL); TerminateProcess(pi.hProcess, 3); WaitForSingleObject(pi.hProcess, 5000); CloseHandle(pi.hThread); CloseHandle(pi.hProcess);
    }
    snprintf(line, sizeof(line), "\"%s\" child", self);
    if (!CreateProcessA(self, line, NULL, NULL, FALSE, DEBUG_ONLY_THIS_PROCESS, NULL, NULL, &si, &pi)) { printf("开不起来 %lu\n", GetLastError()); return 1; }
    while (WaitForDebugEvent(&e, 15000))
    {
        DWORD answer = DBG_CONTINUE;
        switch (e.dwDebugEventCode)
        {
        case CREATE_PROCESS_DEBUG_EVENT:
            base = e.u.CreateProcessInfo.lpBaseOfImage; teb = e.u.CreateProcessInfo.lpThreadLocalBase;
            printf("开进程 文件 %d 入口在映像里 %d\n", GetFileType(e.u.CreateProcessInfo.hFile) == FILE_TYPE_DISK, (char *)e.u.CreateProcessInfo.lpStartAddress > (char *)base);
            chain("开进程时", pi.hProcess, teb, base); CloseHandle(e.u.CreateProcessInfo.hFile); break;
        case CREATE_THREAD_DEBUG_EVENT:
        {
            void *own = NULL; threads++; teb_ok += get(pi.hProcess, (char *)e.u.CreateThread.lpThreadLocalBase + 0x30, &own, sizeof(own)) && own == e.u.CreateThread.lpThreadLocalBase; break;
        }
        case LOAD_DLL_DEBUG_EVENT:
        {
            WCHAR path[MAX_PATH] = {0}; void *name = NULL; IMAGE_DOS_HEADER dos; dlls++;
            if (e.u.LoadDll.hFile && GetFinalPathNameByHandleW(e.u.LoadDll.hFile, path, MAX_PATH, 0)) { handled++; lower(path); }
            {
                WCHAR told[MAX_PATH] = {0}; int cell = get(pi.hProcess, e.u.LoadDll.lpImageName, &name, sizeof(name)), i; /* 停着时才读得准 */
                for (i = 0; cell && name && i < MAX_PATH - 1 && get(pi.hProcess, (WCHAR *)name + i, told + i, sizeof(WCHAR)) && told[i]; i++) ;
                lower(told); named += told[0] != 0;
                if (dlls <= 4) printf("dll %d %ls 有那一格 %d 宽字 %d 名字 %ls 带盘符 %d\n", dlls, leaf(path), cell, e.u.LoadDll.fUnicode, told[0] ? leaf(told) : L"-", told[1] == ':');
            }
            headers += get(pi.hProcess, e.u.LoadDll.lpBaseOfDll, &dos, sizeof(dos)) && dos.e_magic == IMAGE_DOS_SIGNATURE;
            if (e.u.LoadDll.hFile) CloseHandle(e.u.LoadDll.hFile);
            break;
        }
        case EXCEPTION_DEBUG_EVENT:
            if (e.u.Exception.ExceptionRecord.ExceptionCode != EXCEPTION_BREAKPOINT) { answer = DBG_EXCEPTION_NOT_HANDLED; break; }
            if (++breaks == 1)
            {
                PROCESS_BASIC_INFORMATION info; HMODULE list[64]; DWORD need = 0; WCHAR path[MAX_PATH] = {0}; DWORD size = MAX_PATH;
                chain("头一个断点", pi.hProcess, teb, base); modules(pi.hProcess, teb);
                memset(&info, 0, sizeof(info)); printf("问进程块 %lx", (long)query(pi.hProcess, ProcessBasicInformation, &info, sizeof(info), NULL));
                { void *peb = NULL; get(pi.hProcess, (char *)teb + 0x60, &peb, sizeof(peb)); printf(" 一样 %d\n", peb == (void *)info.PebBaseAddress); }
                { int ok = EnumProcessModules(pi.hProcess, list, sizeof(list), &need); printf("列模块 %d 头一个是程序 %d\n", ok, list[0] == base); }
                printf("问名字 %d", QueryFullProcessImageNameW(pi.hProcess, 0, path, &size)); { WCHAR mine[MAX_PATH]; GetModuleFileNameW(NULL, mine, MAX_PATH); printf(" 一样 %d\n", !_wcsicmp(mine, path)); }
                { char byte = 0, cc = (char)0xcc, back = 0; SIZE_T n; char *at = (char *)base + 0x1000; int r = get(pi.hProcess, at, &byte, 1), w = WriteProcessMemory(pi.hProcess, at, &cc, 1, &n), s = get(pi.hProcess, at, &back, 1); FlushInstructionCache(pi.hProcess, at, 1);
                  int u = WriteProcessMemory(pi.hProcess, at, &byte, 1, &n); printf("下断点 读 %d 写 %d 写上了 %d 还原 %d\n", r, w, s && back == cc, u); }
            }
            else printf("自己的断点 第 %d 个 头一回 %lu\n", breaks, e.u.Exception.dwFirstChance);
            break;
        case EXIT_PROCESS_DEBUG_EVENT:
            printf("线程 %d 线程块对 %d\ndll 都有句柄 %d 都读得到头 %d 有名字的比装的少一 %d\n结束 %lu\n", threads > 0, threads == teb_ok, dlls == handled, dlls == headers, named == dlls - 1, e.u.ExitProcess.dwExitCode);
            ContinueDebugEvent(e.dwProcessId, e.dwThreadId, answer); return 0;
        }
        ContinueDebugEvent(e.dwProcessId, e.dwThreadId, answer);
    }
    printf("等不到 %lu\n", GetLastError()); return 1;
}
