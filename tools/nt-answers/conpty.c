/* SPDX-License-Identifier: MIT
 * 文档「Creating a Pseudoconsole session」「ClosePseudoConsole」。另起线程一直读到断开，
 * 子进程的答案另记在临时文件里，免得把回显、重画、标题里的字当答案。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <stdarg.h>

static WCHAR path[MAX_PATH];
static HANDLE report, reader, child;
static volatile LONG phase, ended, error, step;
static char raw[262144], plain[sizeof raw];
static void note(const char *format, ...) {
    char line[512]; DWORD n;
    va_list ap;
    va_start(ap, format);
    int len = vsnprintf(line, sizeof line, format, ap);
    va_end(ap);
    if (len > 0 && len < (int)sizeof line) WriteFile(report, line, len, &n, NULL);
}
static BOOL WINAPI control(DWORD type) {
    if (type == CTRL_C_EVENT) { note("答 Ctrl-C\t%lu\n", type); return TRUE; }
    if (type == CTRL_CLOSE_EVENT) { note("答 关闭事件\t%lu\n", type); ExitProcess(42); }
    return FALSE;
}
/* 连同步写、ReadConsoleW、ClosePseudoConsole 卡住也有上限。 */
static DWORD WINAPI watchdog(void *parent) {
    for (;;) {
        LONG before = step;
        Sleep(12000);
        if (before != step) continue;
        if (parent) {
            if (child) TerminateProcess(child, 98);
            printf("答 超时步骤\t%ld\nEND\n", before); fflush(stdout);
        }
        TerminateProcess(GetCurrentProcess(), 99);
        return 99;
    }
}
static void size_of_screen(HANDLE out, const char *when) {
    CONSOLE_SCREEN_BUFFER_INFO b;
    if (GetConsoleScreenBufferInfo(out, &b))
        note("答 %s\t%dx%d 窗口%dx%d\n", when, b.dwSize.X, b.dwSize.Y,
             b.srWindow.Right-b.srWindow.Left+1, b.srWindow.Bottom-b.srWindow.Top+1);
    else note("答 %s\t错误%lu\n", when, GetLastError());
}
static int inside(WCHAR *file) {
    report = CreateFileW(file, FILE_APPEND_DATA, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (report == INVALID_HANDLE_VALUE || !CreateThread(NULL, 0, watchdog, NULL, 0, NULL)) return 1;
    DWORD which[] = {STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE}, n, mode;
    HANDLE out = GetStdHandle(STD_OUTPUT_HANDLE);
    WCHAR text[64];
    for (int i=0; i<3; i++) {
        if (GetConsoleMode(GetStdHandle(which[i]), &mode)) note("答 标准%d\t控制台 0x%lx\n", i, mode);
        else note("答 标准%d\t错误%lu\n", i, GetLastError());
    }
    note("答 代码页\t%u %u\n", GetConsoleCP(), GetConsoleOutputCP());
    size_of_screen(out, "起初");
    BOOL ok = SetConsoleTitleW(L"pty-title");
    note("答 标题\t%d %d\n", ok, GetConsoleTitleW(text, 64) && !wcscmp(text, L"pty-title"));
    SetConsoleCtrlHandler(control, TRUE);
    CONSOLE_SCREEN_BUFFER_INFO b;
    ok = SetConsoleTextAttribute(out, FOREGROUND_GREEN | FOREGROUND_INTENSITY);
    note("答 颜色\t%d %d\n", ok, GetConsoleScreenBufferInfo(out, &b) ? b.wAttributes : -1);
    const WCHAR msg[] = L"hello console\r\n你好，终端\r\n";
    ok = WriteConsoleW(out, msg, ARRAYSIZE(msg)-1, &n, NULL);
    note("答 写字\t%d %lu\n", ok, ok ? n : 0);
    note("答 就绪\t1\n");
    InterlockedIncrement(&step);
    ok = ReadConsoleW(GetStdHandle(STD_INPUT_HANDLE), text, 64, &n, NULL);
    if (!ok) note("答 读行\t错误%lu\n", GetLastError());
    else {
        char hex[321] = "";
        for (DWORD i=0; i<n && i<64; i++) sprintf(hex+5*i, "%04x ", text[i]);
        if (n && n <= 64) hex[5*n-1] = 0;
        note("答 读行\t%s\n", hex);
    }
    size_of_screen(out, "改后");
    InterlockedIncrement(&step);
    Sleep(15000);
    return 97;
}
static DWORD WINAPI drain(void *pipe) {
    DWORD used=0, n;
    char extra[4096];
    for (;;) {
        DWORD left = sizeof raw-1-used;
        if (!ReadFile(pipe, left ? raw+used : extra, left ? left : sizeof extra, &n, NULL)) {
            error = GetLastError(); ended = phase; return 0;
        }
        if (left) used += n;
    }
}
/* 文档「Console Virtual Terminal Sequences」：略过 CSI、OSC 和短转义，整段收齐再看，允许拆包。 */
static void strip(void) {
    char *p = raw, *to = plain;
    while (*p) {
        if (*p != 27) { *to++ = *p++; continue; }
        p++;
        if (*p == '[') {
            p++;
            while (*p && (*p < 0x40 || *p > 0x7e)) p++;
        } else if (*p == ']') {
            p++;
            while (*p && *p != 7 && !(p[0] == 27 && p[1] == '\\')) p++;
            if (*p == 27) p++;
        }
        if (*p) p++;
    }
    *to = 0;
}
static char answers[8192];
static int until(const char *key, DWORD ms) {
    DWORD start = GetTickCount(), n;
    do {
        SetFilePointer(report, 0, NULL, FILE_BEGIN);
        if (ReadFile(report, answers, sizeof answers-1, &n, NULL)) {
            answers[n] = 0;
            if (strstr(answers, key)) return 1;
        }
        Sleep(15);
    } while (GetTickCount()-start < ms);
    return 0;
}
int wmain(int argc, WCHAR **argv) {
    if (argc == 2) return inside(argv[1]);
    HANDLE in=NULL, send=NULL, recv=NULL, out=NULL;
    HPCON pc=NULL;
    PROCESS_INFORMATION pi={0};
    STARTUPINFOEXW si={0};
    SIZE_T len=0;
    DWORD n, exitcode;
    WCHAR dir[MAX_PATH], exe[MAX_PATH], cmd[2*MAX_PATH+16];
    setbuf(stdout, NULL);
    /* 开这道题的可能让孩子不理 Ctrl-C，这个会传下去（文档「SetConsoleCtrlHandler」） */
    SetConsoleCtrlHandler(NULL, FALSE);
    /* 终端软件是窗口程序，自己没有标准句柄；有的话（比如重定向着）孩子拿到的就不是伪控制台，见 conptystd.c */
    for (DWORD i = 0; i < 3; i++) SetStdHandle(STD_INPUT_HANDLE - i, NULL);
    if (!CreateThread(NULL, 0, watchdog, path, 0, NULL)) goto fail;
    if (!GetTempPathW(MAX_PATH, dir) || !GetTempFileNameW(dir, L"pty", 0, path)) goto fail;
    report = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (report == INVALID_HANDLE_VALUE || !CreatePipe(&in,&send,NULL,0) || !CreatePipe(&recv,&out,NULL,0)) goto fail;
    HRESULT hr = CreatePseudoConsole((COORD){80,25}, in, out, 0, &pc);
    printf("答 CreatePseudoConsole\t%08lx\n", (DWORD)hr);
    if (FAILED(hr)) goto done;
    phase=1;
    reader=CreateThread(NULL,0,drain,recv,0,NULL);
    if (!reader) goto fail;
    si.StartupInfo.cb=sizeof si;
    InitializeProcThreadAttributeList(NULL,1,0,&len);
    si.lpAttributeList=HeapAlloc(GetProcessHeap(),0,len);
    if (!si.lpAttributeList || !InitializeProcThreadAttributeList(si.lpAttributeList,1,0,&len) ||
        !UpdateProcThreadAttribute(si.lpAttributeList,0,PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,pc,sizeof pc,NULL,NULL)) goto fail;
    GetModuleFileNameW(NULL,exe,MAX_PATH);
    swprintf(cmd,ARRAYSIZE(cmd),L"\"%ls\" \"%ls\"",exe,path);
    if (!CreateProcessW(exe,cmd,NULL,NULL,FALSE,EXTENDED_STARTUPINFO_PRESENT,NULL,NULL,&si.StartupInfo,&pi)) goto fail;
    child=pi.hProcess;
    CloseHandle(pi.hThread);
    CloseHandle(in); in=NULL;
    CloseHandle(out); out=NULL;
    DeleteProcThreadAttributeList(si.lpAttributeList);
    HeapFree(GetProcessHeap(),0,si.lpAttributeList);
    step=1;
    if (!until("就绪\t1",5000)) { puts("答 就绪\t超时"); goto done; }
    step=2;
    hr=ResizePseudoConsole(pc,(COORD){100,32});
    printf("答 ResizePseudoConsole\t%08lx\n",(DWORD)hr);
    if (!WriteFile(send,"abc\r",4,&n,NULL)) goto fail;
    if (!until("改后\t",3000)) puts("答 读行或改后\t超时");
    step=3;
    if (!WriteFile(send,"\x03",1,&n,NULL)) goto fail;
    if (!until("Ctrl-C\t",2500)) puts("答 Ctrl-C\t超时");
    goto done;
fail:
    printf("答 失败步骤%ld\t%lu\n",step,GetLastError());
done:
    step=4;
    if (in) CloseHandle(in);
    if (out) CloseHandle(out);
    if (pc) { phase=2; ClosePseudoConsole(pc); phase=3; }
    if (child) {
        DWORD wait=WaitForSingleObject(child,6000);
        if (GetExitCodeProcess(child,&exitcode)) printf("答 关闭后等待和退出码\t%lu %08lx\n",wait,exitcode);
        if (wait==WAIT_TIMEOUT) { TerminateProcess(child,98); WaitForSingleObject(child,1000); }
        until("",0); fputs(answers,stdout);
    }
    if (reader && WaitForSingleObject(reader,3000)==WAIT_OBJECT_0) {
        strip();
        printf("答 英文\t%d\n答 中文\t%d\n",!!strstr(plain,"hello console"),!!strstr(plain,"你好，终端"));
        printf("答 读断的错误\t%ld\n",error);
    } else if (reader) puts("答 读断\t超时");
    if (send) CloseHandle(send);
    if (recv) CloseHandle(recv);
    if (report) CloseHandle(report);
    if (*path) DeleteFileW(path);
    puts("END");
    return 0;
}
