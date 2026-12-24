/* SPDX-License-Identifier: MIT
 * 子进程从 GetStartupInfoW 拿到的（文档「STARTUPINFOW structure」「CreateProcessW」）：父进程填的每一格带不带过去、
 * 没填的是什么、C 运行库交文件描述符用的那一段（文档「_open_osfhandle」「_get_osfhandle」；lpReserved2 文档只说
 * Reserved for use by the C Run-time，格式照 msvcrt 自己建子进程时放的）。
 * 每行一个答案：Startup/<题>\t<答案>。库：无 */
#define _CRT_SECURE_NO_WARNINGS
#include <windows.h>
#include <fcntl.h>
#include <io.h>
#include <process.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static WCHAR self[MAX_PATH];

/* 不是自己的程序路径就照写，是的话写 <自己> */
static const char *text(const WCHAR *s)
{
    static char out[4][400];
    static int at;
    char *o = out[at++ % 4];
    if (!s) return "没有";
    if (!lstrcmpiW(s, self)) return "<自己>";
    WideCharToMultiByte(CP_UTF8, 0, s, -1, o, 400, NULL, NULL);
    return o;
}

static BYTE *parameters(void)
{
    BYTE *teb = (BYTE *)NtCurrentTeb();
    BYTE *peb = *(BYTE **)(teb + 0x60);
    return *(BYTE **)(peb + 0x20);
}

static int child(const char *what)
{
    STARTUPINFOW si;
    unsigned i, sum = 0;
    memset(&si, 0x55, sizeof(si));
    GetStartupInfoW(&si);
    if (!strcmp(what, "all")) {
        printf("cb=%lu flags=%lx x=%ld y=%ld w=%ld h=%ld cw=%ld ch=%ld fill=%lx show=%u title=%s desktop=%s reserved=%s", si.cb, si.dwFlags,
               si.dwX, si.dwY, si.dwXSize, si.dwYSize, si.dwXCountChars, si.dwYCountChars, si.dwFillAttribute, si.wShowWindow,
               text(si.lpTitle), text(si.lpDesktop), si.lpReserved ? text(si.lpReserved) : ""); /* 真的没填时是空串，借来的 kernelbase 答没有；程序都当一样用 */
        for (i = 0; i < si.cbReserved2; i++) sum = sum * 31 + si.lpReserved2[i];
        printf(" n=%u sum=%x null=%d", si.cbReserved2, sum, !si.lpReserved2);
    } else if (!strcmp(what, "std")) {
        HANDLE had = (HANDLE)0x5555555555555555;
        printf("flags=%lx in=%d out=%d err=%d", si.dwFlags, si.hStdInput == GetStdHandle(STD_INPUT_HANDLE),
               si.hStdOutput == GetStdHandle(STD_OUTPUT_HANDLE), si.hStdError == GetStdHandle(STD_ERROR_HANDLE));
        printf(" untouched=%d,%d,%d zero=%d,%d,%d", si.hStdInput == had, si.hStdOutput == had, si.hStdError == had, !si.hStdInput,
               !si.hStdOutput, !si.hStdError);
    } else if (!strcmp(what, "raw")) {
        /* 标题、桌面、外壳、C 运行库四个 UNICODE_STRING（位置照 Wine 的 include/winternl.h）：长度、最大长度、有没有地址 */
        BYTE *p = parameters();
        printf("自己=%d ", *(USHORT *)(p + 0xb0) == lstrlenW(self) * 2);
        for (i = *(USHORT *)(p + 0xb0) == lstrlenW(self) * 2; i < 4; i++)
            printf(" %u,%u,%d", *(USHORT *)(p + 0xb0 + i * 16), *(USHORT *)(p + 0xb2 + i * 16),
                   *(void **)(p + 0xb8 + i * 16) != 0);
    } else if (!strcmp(what, "fd")) {
        HANDLE h = (HANDLE)_get_osfhandle(3);
        char got[8] = "";
        DWORD n = 0;
        printf("%d", h != INVALID_HANDLE_VALUE);
        if (h != INVALID_HANDLE_VALUE) ReadFile(h, got, 4, &n, NULL);
        printf(" %lu %s", n, got);
        printf(" %d", _get_osfhandle(4) != -1);
        printf(" mode=%x", _setmode(3, _O_BINARY));
    } else if (!strcmp(what, "grand")) {
        char line[MAX_PATH + 40];
        fflush(stdout);
        sprintf(line, "\"%s\" child all", _pgmptr);
        STARTUPINFOA s = {sizeof(s)};
        PROCESS_INFORMATION pi;
        if (CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &s, &pi)) WaitForSingleObject(pi.hProcess, 20000);
    }
    fflush(stdout);
    return 0;
}

/* 子进程的标准输出接一条管道，读回来 */
static void ask(const char *name, STARTUPINFOW *si, const char *what, DWORD flags)
{
    SECURITY_ATTRIBUTES sa = {sizeof(sa), NULL, TRUE};
    HANDLE r, w;
    WCHAR line[MAX_PATH + 40];
    PROCESS_INFORMATION pi;
    static char got[4096];
    DWORD n, have = 0;
    CreatePipe(&r, &w, &sa, 0);
    SetHandleInformation(r, HANDLE_FLAG_INHERIT, 0);
    if (si->dwFlags & STARTF_USESTDHANDLES) {
        si->hStdOutput = w;
        si->hStdError = w;
    } else {
        SetStdHandle(STD_OUTPUT_HANDLE, w);
    }
    wsprintfW(line, L"\"%s\" child %S", self, what);
    if (!CreateProcessW(NULL, line, NULL, NULL, TRUE, flags, NULL, NULL, si, &pi)) {
        fprintf(stderr, "\n");
        have = sprintf(got, "开不了 e%lu", GetLastError());
        CloseHandle(w);
    } else {
        CloseHandle(w);
        while (ReadFile(r, got + have, sizeof(got) - 1 - have, &n, NULL) && n) have += n;
        WaitForSingleObject(pi.hProcess, 20000);
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
    }
    got[have] = 0;
    CloseHandle(r);
    extern FILE *answers;
    fprintf(answers, "Startup/%s\t%s\n", name, got);
    fflush(answers);
}

FILE *answers;

int main(int argc, char **argv)
{
    STARTUPINFOW si;
    static BYTE blob[70000];
    unsigned i;
    GetModuleFileNameW(NULL, self, MAX_PATH);
    if (argc > 2 && !strcmp(argv[1], "child")) return child(argv[2]);
    answers = _fdopen(_dup(1), "w");
    HANDLE out = GetStdHandle(STD_OUTPUT_HANDLE);
    for (i = 0; i < sizeof(blob); i++) blob[i] = i < 4 ? 0 : (BYTE)(i * 7 + 1); /* 头四个字节是描述符个数，不是 0 的话子进程的 msvcrt 会照着读 */

#define FRESH memset(&si, 0, sizeof(si)); si.cb = sizeof(si)
    FRESH;
    ask("none", &si, "all", 0);
    FRESH;
    ask("none_raw", &si, "raw", 0);
    FRESH;
    ask("none_std", &si, "std", 0);
    FRESH;
    si.dwX = 11; si.dwY = 22; si.dwXSize = 333; si.dwYSize = 444; si.dwXCountChars = 55; si.dwYCountChars = 66;
    si.dwFillAttribute = 0x1e; si.wShowWindow = 3; si.lpTitle = L"标题 abc"; si.cbReserved2 = 300; si.lpReserved2 = blob;
    si.dwFlags = STARTF_USESHOWWINDOW | STARTF_USEPOSITION | STARTF_USESIZE | STARTF_USECOUNTCHARS | STARTF_USEFILLATTRIBUTE
                 | STARTF_FORCEOFFFEEDBACK;
    ask("full", &si, "all", 0);
    ask("full_raw", &si, "raw", 0);
    ask("full_grand", &si, "grand", 0);
    /* 数填了，标志没说用 */
    si.dwFlags = 0;
    ask("no_flags", &si, "all", 0);
    si.dwFlags = 0xffff8000;
    ask("odd_flags", &si, "all", 0);
    FRESH;
    si.lpTitle = L"";
    ask("empty_title", &si, "all", 0);
    ask("empty_title_raw", &si, "raw", 0);
    FRESH;
    si.lpDesktop = L"";
    ask("empty_desktop", &si, "all", 0);
    ask("empty_desktop_raw", &si, "raw", 0);
    FRESH;
    si.lpDesktop = L"WinSta0\\Default";
    ask("desktop", &si, "all", 0);
    ask("desktop_raw", &si, "raw", 0);
    /* 保留的那一格不该填 */
    FRESH;
    si.lpReserved = L"shell";
    ask("reserved", &si, "all", 0);
    ask("reserved_raw", &si, "raw", 0);
    for (i = 0; i < 5; i++) {
        static const WORD sizes[] = {1, 3, 4, 5000, 65534};
        char name[40];
        FRESH;
        si.cbReserved2 = sizes[i];
        si.lpReserved2 = blob;
        sprintf(name, "blob_%u", sizes[i]);
        ask(name, &si, "all", 0);
        strcat(name, "_raw");
        ask(name, &si, "raw", 0);
    }
    /* 有地址没长度；有长度没地址的放在最后（借来的 kernelbase 会照着空地址读，自己先崩） */
    FRESH;
    si.lpReserved2 = blob;
    ask("blob_no_size", &si, "all", 0);
    /* 三个标准句柄 */
    FRESH;
    si.dwFlags = STARTF_USESTDHANDLES;
    ask("std", &si, "std", 0);
    ask("std_all", &si, "all", 0);
    FRESH;
    si.dwFlags = STARTF_USESTDHANDLES;
    ask("no_window", &si, "all", CREATE_NO_WINDOW);
    ask("detached", &si, "all", DETACHED_PROCESS);

    /* C 运行库的文件描述符：个数（4 字节）、每个一个字节的标志、每个一个句柄。1 开着，8 管道 */
    {
        SECURITY_ATTRIBUTES sa = {sizeof(sa), NULL, TRUE};
        HANDLE r, w;
        DWORD n;
        BYTE table[4 + 5 + 5 * sizeof(HANDLE)];
        HANDLE all[5];
        int k;
        for (k = 0; k < 3; k++) {
            CreatePipe(&r, &w, &sa, 0);
            WriteFile(w, "wxyz", 4, &n, NULL);
            for (i = 0; i < 5; i++) all[i] = INVALID_HANDLE_VALUE;
            all[3] = r;
            *(int *)table = k == 2 ? 3 : 5;
            memset(table + 4, 0, 5);
            table[4 + 3] = k == 0 ? 0x09 : 0x81;
            memcpy(table + 4 + *(int *)table, all, *(int *)table * sizeof(HANDLE));
            FRESH;
            si.cbReserved2 = (WORD)(4 + *(int *)table * 9);
            si.lpReserved2 = table;
            ask(k == 0 ? "fd_pipe" : k == 1 ? "fd_text" : "fd_short", &si, "fd", 0);
            CloseHandle(r);
            CloseHandle(w);
        }
    }
    /* msvcrt 自己建的子进程：开着的描述符带过去 */
    {
        int p[2];
        char fd3[300];
        SetStdHandle(STD_OUTPUT_HANDLE, out);
        _pipe(p, 256, _O_BINARY);
        _write(p[1], "msvc", 4);
        if (p[0] != 3) { _dup2(p[0], 3); }
        sprintf(fd3, "\"%s\"", argv[0]);
        printf("Startup/spawn\t%d ", p[0] <= 4);
        fflush(stdout);
        i = (unsigned)_spawnl(_P_WAIT, _pgmptr, fd3, "child", "fd", NULL);
        printf(" exit=%d\n", (int)i);
        fflush(stdout);
    }
    FRESH;
    si.cbReserved2 = 8;
    ask("blob_no_pointer", &si, "all", 0);
    return 0;
}
