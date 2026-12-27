/* SPDX-License-Identifier: MIT
 * 有窗口的程序（Subsystem 是 2）和命令行程序（3）刚开起来时，标准输入、输出、错误拿到的是什么（文档「GetStdHandle」「STARTUPINFO」
 * 「CreateProcess」没说没填 STARTF_USESTDHANDLES 时两种程序各怎样）。父进程的三个是文件、控制台、没有，各问一遍；
 * 双击一个程序就是「没有标准句柄的父进程 ShellExecuteEx」。mpv 这类两用的程序靠它认出自己是双击开的。 */
#include <stdio.h>
#include <windows.h>
#include <shellapi.h>
static char me[MAX_PATH], gui[MAX_PATH], cui[MAX_PATH], report[MAX_PATH];
static void say(const char *text) {
    HANDLE f = CreateFileA(report, FILE_APPEND_DATA, 7, 0, OPEN_ALWAYS, 0, 0); DWORD w;
    WriteFile(f, text, (DWORD)strlen(text), &w, 0); CloseHandle(f);
}
static void look(const char *who) {
    static const DWORD which[] = { STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE };
    char line[512]; int n = sprintf(line, "%s：", who);
    for (int i = 0; i < 3; i++) {
        HANDLE h = GetStdHandle(which[i]); DWORD mode;
        if (!h) n += sprintf(line + n, " 0");
        else if (h == INVALID_HANDLE_VALUE) n += sprintf(line + n, " -1");
        else if (GetConsoleMode(h, &mode)) n += sprintf(line + n, " 控制台");
        else { DWORD t = GetFileType(h); n += sprintf(line + n, t ? " 类型%lu" : " 坏的", t); }
    }
    STARTUPINFOA si; GetStartupInfoA(&si);
    n += sprintf(line + n, " | 说了标准句柄 %d\n", !!(si.dwFlags & STARTF_USESTDHANDLES));
    say(line);
}
/* 把自己抄一份，改 PE 头里的 Subsystem */
static void copy_as(const char *to, WORD subsystem) {
    CopyFileA(me, to, FALSE);
    HANDLE f = CreateFileA(to, GENERIC_READ | GENERIC_WRITE, 0, 0, OPEN_EXISTING, 0, 0); DWORD at, n;
    SetFilePointer(f, 0x3c, 0, FILE_BEGIN); ReadFile(f, &at, 4, &n, 0);
    SetFilePointer(f, at + 24 + 68, 0, FILE_BEGIN); WriteFile(f, &subsystem, 2, &n, 0); CloseHandle(f);
}
static int told; /* 填 STARTF_USESTDHANDLES，三个照自己的给 */
static void start(const char *exe, const char *who, const char *mode, DWORD flags, BOOL inherit) {
    char cmd[1200]; STARTUPINFOA si = { .cb = sizeof si }; PROCESS_INFORMATION pi;
    sprintf(cmd, "\"%s\" %s \"%s\" \"%s\"", exe, mode, report, who);
    if (told) { si.dwFlags = STARTF_USESTDHANDLES; si.hStdInput = GetStdHandle(STD_INPUT_HANDLE); si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE); si.hStdError = GetStdHandle(STD_ERROR_HANDLE); }
    if (!CreateProcessA(0, cmd, 0, 0, inherit, flags, 0, 0, &si, &pi)) { sprintf(cmd, "%s 开不了 %lu\n", who, GetLastError()); say(cmd); return; }
    WaitForSingleObject(pi.hProcess, 60000); CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
}
static void shell(const char *exe, const char *who, ULONG mask) {
    char args[1000]; sprintf(args, "look \"%s\" \"%s\"", report, who);
    SHELLEXECUTEINFOA info = { .cbSize = sizeof info, .fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI | mask, .lpVerb = "open", .lpFile = exe, .lpParameters = args, .nShow = SW_HIDE };
    if (!ShellExecuteExA(&info) || !info.hProcess) { sprintf(args, "%s 开不了 %lu\n", who, GetLastError()); say(args); return; }
    WaitForSingleObject(info.hProcess, 60000); CloseHandle(info.hProcess);
}
static void through_cmd(const char *who, const char *exe, const char *before, const char *after) {
    char cmd[1400]; STARTUPINFOA si = { .cb = sizeof si }; PROCESS_INFORMATION pi;
    sprintf(cmd, "cmd /s /c \"%s \"%s\" look \"%s\" \"%s\" %s\"", before, exe, report, who, after);
    if (!CreateProcessA(0, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi)) return;
    WaitForSingleObject(pi.hProcess, 60000); CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
}
static void all(const char *parent) {
    char who[200]; struct { const char *name, *exe; } kinds[] = { { "窗口程序", gui }, { "命令行程序", cui } };
    look(parent);
    for (int k = 0; k < 2; k++) {
#define WHO(how) (sprintf(who, "%s 开%s，%s", parent, kinds[k].name, how), who)
        start(kinds[k].exe, WHO("平常"), "look", 0, FALSE);
        start(kinds[k].exe, WHO("继承"), "look", 0, TRUE);
        start(kinds[k].exe, WHO("新控制台"), "look", CREATE_NEW_CONSOLE, FALSE);
        start(kinds[k].exe, WHO("看不见的控制台"), "look", CREATE_NO_WINDOW, FALSE);
        start(kinds[k].exe, WHO("不要控制台"), "look", DETACHED_PROCESS, FALSE);
        start(kinds[k].exe, WHO("新控制台又继承"), "look", CREATE_NEW_CONSOLE, TRUE);
        start(kinds[k].exe, WHO("看不见的控制台又继承"), "look", CREATE_NO_WINDOW, TRUE);
        start(kinds[k].exe, WHO("不要控制台又继承"), "look", DETACHED_PROCESS, TRUE);
        told = 1;
        start(kinds[k].exe, WHO("说了"), "look", 0, FALSE);
        start(kinds[k].exe, WHO("说了又继承"), "look", 0, TRUE);
        start(kinds[k].exe, WHO("说了，新控制台又继承"), "look", CREATE_NEW_CONSOLE, TRUE);
        start(kinds[k].exe, WHO("说了，看不见的控制台又继承"), "look", CREATE_NO_WINDOW, TRUE);
        start(kinds[k].exe, WHO("说了，不要控制台又继承"), "look", DETACHED_PROCESS, TRUE);
        told = 0;
        shell(kinds[k].exe, WHO("ShellExecuteEx"), 0);
        shell(kinds[k].exe, WHO("ShellExecuteEx 不要新控制台"), SEE_MASK_NO_CONSOLE);
        through_cmd(WHO("cmd 里敲"), kinds[k].exe, "", "");
        through_cmd(WHO("cmd 里敲，输出转到文件"), kinds[k].exe, "", "> stdgui.out");
        through_cmd(WHO("cmd 里 start"), kinds[k].exe, "start \"\" /wait", "");
    }
}
int main(int argc, char **argv) {
    GetModuleFileNameA(0, me, MAX_PATH);
    if (argc > 3) {
        strcpy(report, argv[2]);
        if (!strcmp(argv[1], "look")) { look(argv[3]); return 0; }
        GetCurrentDirectoryA(MAX_PATH, gui); strcpy(cui, gui); strcat(gui, "\\stdgui-w.exe"); strcat(cui, "\\stdgui-c.exe");
        all(argv[3]); return 0;
    }
    GetCurrentDirectoryA(MAX_PATH, gui); strcpy(cui, gui); strcpy(report, gui);
    strcat(gui, "\\stdgui-w.exe"); strcat(cui, "\\stdgui-c.exe"); strcat(report, "\\stdgui.txt"); DeleteFileA(report);
    copy_as(gui, 2); copy_as(cui, 3);
    SECURITY_ATTRIBUTES sa = { sizeof sa, 0, TRUE };
    HANDLE f = CreateFileA("stdgui.std", GENERIC_READ | GENERIC_WRITE, 7, &sa, CREATE_ALWAYS, 0, 0);
    HANDLE old[3] = { GetStdHandle(STD_INPUT_HANDLE), GetStdHandle(STD_OUTPUT_HANDLE), GetStdHandle(STD_ERROR_HANDLE) };
    SetStdHandle(STD_INPUT_HANDLE, f); SetStdHandle(STD_OUTPUT_HANDLE, f); SetStdHandle(STD_ERROR_HANDLE, f);
    all("文件"); start(gui, "拿着文件的窗口程序", "all", 0, TRUE);
    SetStdHandle(STD_INPUT_HANDLE, old[0]); SetStdHandle(STD_OUTPUT_HANDLE, old[1]); SetStdHandle(STD_ERROR_HANDLE, old[2]);
    /* 不能继承的，和少一个的 */
    HANDLE mine = CreateFileA("stdgui.std", GENERIC_READ | GENERIC_WRITE, 7, 0, OPEN_EXISTING, 0, 0);
    SetStdHandle(STD_INPUT_HANDLE, 0); SetStdHandle(STD_OUTPUT_HANDLE, mine); SetStdHandle(STD_ERROR_HANDLE, f);
    all("没有、不能继承的文件、文件");
    SetStdHandle(STD_INPUT_HANDLE, old[0]); SetStdHandle(STD_OUTPUT_HANDLE, old[1]); SetStdHandle(STD_ERROR_HANDLE, old[2]); CloseHandle(mine);
    start(cui, "自己的控制台", "all", CREATE_NEW_CONSOLE, FALSE);
    start(gui, "没有的窗口程序", "all", DETACHED_PROCESS, FALSE);
    CloseHandle(f);
    static char buf[131072]; DWORD n = 0; f = CreateFileA(report, GENERIC_READ, 7, 0, OPEN_EXISTING, 0, 0); ReadFile(f, buf, sizeof buf - 1, &n, 0); CloseHandle(f);
    buf[n] = 0; fwrite(buf, 1, n, stdout); fflush(stdout);
    DeleteFileA(report); DeleteFileA(gui); DeleteFileA(cui); DeleteFileA("stdgui.std"); DeleteFileA("stdgui.out"); return 0;
}
