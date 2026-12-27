/* SPDX-License-Identifier: MIT
 * B150 离线自测。把题复制成假 pwsh.exe 和 ComSpec。只对自己编的转发器跑，绝不要对系统的 PowerShell 跑。
 * 编法和目录见 docs/research/powershell.md。文档 Creating a Pseudoconsole session、SetConsoleCtrlHandler：
 * 向私有伪控制台写 Ctrl-C，等到假程序收着，不能打到出题的终端。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

static const WCHAR args[] = L"  \t-NoProfile -Command \"a  b\" \"\" \"中文\\\"x\" \"c:\\a b\\\\\" -Version 2  ";
static HANDLE event;
static BOOL WINAPI control(DWORD type)
{
    return type == CTRL_C_EVENT && SetEvent(event);
}

static int fake(WCHAR kind)
{
    DWORD n, mode;
    HANDLE in = GetStdHandle(STD_INPUT_HANDLE), out = GetStdHandle(STD_OUTPUT_HANDLE);
    const WCHAR *s = GetCommandLineW();
    if (*s != '"' || !(s = wcschr(s + 1, '"'))) return 31;
    if (kind == 'S') return !s[1] && GetConsoleMode(in, &mode) ? 72 : 32;
    if (wcscmp(s + 1, args)) return 33;
    if (kind == 'C') {
        if (!GetConsoleMode(in, &mode) || !SetConsoleMode(in, mode | ENABLE_PROCESSED_INPUT)) return 34;
        event = CreateEventW(NULL, FALSE, FALSE, NULL);
        if (!event || !SetConsoleCtrlHandler(control, TRUE)) return 35;
        WriteFile(out, "READY", 5, &n, NULL);
        return WaitForSingleObject(event, 6000) == WAIT_OBJECT_0 ? 73 : 36;
    }
    char c;
    if (!ReadFile(in, &c, 1, &n, NULL) || n != 1 || c != 'I') return 37;
    WriteFile(out, "OUT", 3, &n, NULL);
    WriteFile(GetStdHandle(STD_ERROR_HANDLE), "ERR", 3, &n, NULL);
    return 74;
}

static WCHAR exe[MAX_PATH];
static int failures;
static char output[4096];
static HANDLE ready;
static DWORD WINAPI drain(void *pipe)
{
    DWORD n, used = 0;
    while (used < sizeof output - 1 && ReadFile(pipe, output + used, sizeof output - 1 - used, &n, NULL) && n) {
        used += n;
        output[used] = 0;
        if (strstr(output, "READY")) SetEvent(ready);
    }
    return 0;
}

/* 文档 CreatePipe、STARTUPINFOW。管道分开核对三端，伪控制台按 conpty.c 的办法边跑边读。 */
static void check(const char *name, const WCHAR *kind, const WCHAR *tail, BOOL console, DWORD want, const char *message)
{
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE in, send, out, recv, err = NULL, readerr = NULL, reader = NULL;
    STARTUPINFOEXW si = {0};
    PROCESS_INFORMATION pi;
    HPCON pc = NULL;
    SIZE_T size = 0;
    DWORD code = 999, n;
    char errors[1024] = "";
    WCHAR line[2 * MAX_PATH + 256];
    if (!SetEnvironmentVariableW(L"TEST_PWSH_CHILD", kind) ||
        !CreatePipe(&in, &send, console ? NULL : &sa, 0) ||
        !CreatePipe(&recv, &out, console ? NULL : &sa, 0)) goto fail;
    *output = 0;
    if (console) {
        if (FAILED(CreatePseudoConsole((COORD){120,25}, in, out, 0, &pc))) goto fail;
        ready = CreateEventW(NULL, FALSE, FALSE, NULL);
        reader = CreateThread(NULL, 0, drain, recv, 0, NULL);
        si.StartupInfo.cb = sizeof si;
        InitializeProcThreadAttributeList(NULL, 1, 0, &size);
        si.lpAttributeList = HeapAlloc(GetProcessHeap(), 0, size);
        if (!ready || !reader || !si.lpAttributeList ||
            !InitializeProcThreadAttributeList(si.lpAttributeList, 1, 0, &size) ||
            !UpdateProcThreadAttribute(si.lpAttributeList, 0, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
                                       pc, sizeof pc, NULL, NULL)) goto fail;
    } else {
        if (!CreatePipe(&readerr, &err, &sa, 0)) goto fail;
        si.StartupInfo.cb = sizeof si.StartupInfo;
        si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        si.StartupInfo.hStdInput = in;
        si.StartupInfo.hStdOutput = out;
        si.StartupInfo.hStdError = err;
        if (!WriteFile(send, "I", 1, &n, NULL)) goto fail;
    }
    swprintf(line, ARRAYSIZE(line), L"\"%ls\"%ls", exe, tail);
    if (!CreateProcessW(exe, line, NULL, NULL, !console, console ? EXTENDED_STARTUPINFO_PRESENT : 0,
                        NULL, NULL, &si.StartupInfo, &pi)) goto fail;
    CloseHandle(pi.hThread);
    CloseHandle(in);
    CloseHandle(out);
    if (err) CloseHandle(err);
    if (*kind == 'C' && WaitForSingleObject(ready, 4000) == WAIT_OBJECT_0)
        WriteFile(send, "\x03", 1, &n, NULL);
    if (*kind == 'D') WriteFile(send, "exit 75\r", 8, &n, NULL);
    if (WaitForSingleObject(pi.hProcess, 10000) != WAIT_OBJECT_0 || !GetExitCodeProcess(pi.hProcess, &code)) goto fail;
    CloseHandle(pi.hProcess);
    CloseHandle(send);
    if (pc) {
        ClosePseudoConsole(pc);
        DeleteProcThreadAttributeList(si.lpAttributeList);
        HeapFree(GetProcessHeap(), 0, si.lpAttributeList);
        if (WaitForSingleObject(reader, 4000) != WAIT_OBJECT_0) goto fail;
        CloseHandle(reader);
        CloseHandle(ready);
    } else {
        if (ReadFile(recv, output, sizeof output - 1, &n, NULL)) output[n] = 0;
        if (ReadFile(readerr, errors, sizeof errors - 1, &n, NULL)) errors[n] = 0;
        CloseHandle(readerr);
    }
    CloseHandle(recv);
    BOOL ok = code == want && strstr(console ? output : errors, message);
    if (!console) ok = ok && !strcmp(output, *kind == 'P' ? "OUT" : "");
    if (*kind == 'S') ok = ok && strstr(output, "没有安装") && strstr(output, "Switching");
    printf("答 %s\t%lu %s\n", name, code, ok ? "OK" : "FAIL");
    if (!ok) { failures++; printf("输出 [%s] 错误 [%s]\n", output, errors); }
    return;
fail:
    printf("答 %s\t调用失败 %lu\n", name, GetLastError());
    ExitProcess(2);
}

/* 文档 GetFullPathNameW：放不下时返回需要的长度，不读半条路径。 */
static BOOL full(const WCHAR *name, WCHAR *path)
{
    DWORD n = GetFullPathNameW(name, MAX_PATH, path, NULL);
    return n && n < MAX_PATH;
}

int wmain(int argc, WCHAR **argv)
{
    WCHAR kind[2], dir[MAX_PATH], file[MAX_PATH];
    if (GetEnvironmentVariableW(L"TEST_PWSH_CHILD", kind, 2) == 1) return fake(*kind);
    setbuf(stdout, NULL);
    if (argc != 2 || !full(argv[1], exe) ||
        !full(L"Test Files", dir) ||
        !full(L"Test Files\\PowerShell\\7\\pwsh.exe", file) ||
        GetFileAttributesW(file) == INVALID_FILE_ATTRIBUTES) return 2;
    SetConsoleCtrlHandler(NULL, FALSE);
    for (DWORD i = 0; i < 3; i++) SetStdHandle(STD_INPUT_HANDLE - i, NULL);
    SetEnvironmentVariableW(L"ProgramW6432", NULL);
    SetEnvironmentVariableW(L"ProgramFiles", NULL);
    SetEnvironmentVariableW(L"PATH", L"C:\\absent");
    SetEnvironmentVariableW(L"KEAINIE_PWSH", file);
    check("原文和三条管道", L"P", args, FALSE, 74, "ERR");
    check("Ctrl-C", L"C", args, TRUE, 73, "READY");
    check("旧版本", L"X", L" -Version 2.0", FALSE, 1, "-Version");
    check("控制台文件", L"X", L" -PSConsoleFile x", FALSE, 1, "-PSConsoleFile");
    check("编码参数", L"X", L" -EncodedArguments AAAA", FALSE, 1, "-EncodedArguments");
    SetEnvironmentVariableW(L"KEAINIE_PWSH", NULL);
    /* WOW64 会按位数重设 ProgramFiles，同时指定它所取的两处。 */
    SetEnvironmentVariableW(L"ProgramFiles(x86)", dir);
    SetEnvironmentVariableW(L"ProgramW6432", dir);
    SetEnvironmentVariableW(L"ProgramFiles", dir);
    check("ProgramFiles", L"P", args, FALSE, 74, "ERR");
    SetEnvironmentVariableW(L"ProgramFiles", NULL);
    SetEnvironmentVariableW(L"ProgramFiles(x86)", NULL);
    SetEnvironmentVariableW(L"ProgramW6432", NULL);
    WCHAR *slash = wcsrchr(file, '\\');
    if (!slash) return 2;
    *slash = 0;
    SetEnvironmentVariableW(L"PATH", file);
    check("PATH", L"P", args, FALSE, 74, "ERR");
    SetEnvironmentVariableW(L"PATH", L"C:\\absent");
    SetEnvironmentVariableW(L"ComSpec", L"C:\\absent\\never.exe");
    check("没装，管道", L"X", L"", FALSE, 0, "PowerShell 7");
    check("没装，命令", L"X", L" -NoLogo -Command echo", TRUE, 0, "PowerShell 7");
    check("没装，文件", L"X", L" -File a.ps1", TRUE, 0, "PowerShell 7");
    check("没装，编码命令", L"X", L" -EncodedCommand AAAA", TRUE, 0, "PowerShell 7");
    DWORD len = GetModuleFileNameW(NULL, file, MAX_PATH);
    if (!len || len >= MAX_PATH) return 2;
    SetEnvironmentVariableW(L"ComSpec", file);
    check("没装，交互", L"S", L" -NoLogo", TRUE, 72, "PowerShell 7");
    SetEnvironmentVariableW(L"ComSpec", L"C:\\Windows\\system32\\cmd.exe");
    check("没装，命令提示符", L"D", L"", TRUE, 75, "Switching");
    puts("END");
    return failures != 0;
}
