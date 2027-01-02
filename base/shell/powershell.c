/* SPDX-License-Identifier: MIT
 * B150。依据微软 about_PowerShell_exe、about_Pwsh，只转交命令，不解释脚本。
 * 查找次序和没装时的处置是 Keainie 的约定，见 docs/research/powershell.md。 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <wchar.h>
#include "powershell.h"

/* 文档 CreateProcessW：含末尾的零最多 32767 个宽字符。 */
enum { CAP = 32767 };
static WCHAR program[CAP], line[CAP], paths[CAP];

/* 文档 RCDATA、FindResourceExW、GetUserDefaultUILanguage、WriteConsole：不用窗口库。重定向时写 UTF-8。 */
static int error(WORD id)
{
    HANDLE err = GetStdHandle(STD_ERROR_HANDLE);
    /* 中性资源是英语。先点名要中文，免得中性资源先被选中。 */
    HRSRC res = NULL;
    if (PRIMARYLANGID(GetUserDefaultUILanguage()) == LANG_CHINESE && id != FALLBACK)
        res = FindResourceExW(NULL, RT_RCDATA, MAKEINTRESOURCEW(id), MAKELANGID(LANG_CHINESE, SUBLANG_CHINESE_SIMPLIFIED));
    if (!res) res = FindResourceW(NULL, MAKEINTRESOURCEW(id), RT_RCDATA);
    if (!res) return 1;
    const char *s = LockResource(LoadResource(NULL, res));
    DWORD len = SizeofResource(NULL, res), n;
    if (!s) return 1;
    WCHAR text[512];
    int count = MultiByteToWideChar(CP_UTF8, 0, s, len, text, ARRAYSIZE(text));
    if (!count || !WriteConsoleW(err, text, count, &n, NULL)) WriteFile(err, s, len, &n, NULL);
    return 1;
}

/* 文档 GetEnvironmentVariableW、GetFileAttributesW。别让空 PATH 变成在当前目录找。
 * 只用完整路径，避免把下载目录里碰巧同名的程序当成解释器。 */
static BOOL candidate(const WCHAR *dir, const WCHAR *suffix)
{
    size_t len = wcslen(dir);
    if (len >= 2 && dir[0] == '"' && dir[len-1] == '"') { dir++; len -= 2; }
    if (len < 3 || len + wcslen(suffix) >= CAP ||
        !(dir[1] == ':' && (dir[2] == '\\' || dir[2] == '/'))) return FALSE;
    wmemcpy(program, dir, len);
    wcscpy(program + len, suffix);
    if (wcschr(program, '"')) return FALSE;
    DWORD attr = GetFileAttributesW(program);
    return attr != INVALID_FILE_ATTRIBUTES && !(attr & FILE_ATTRIBUTE_DIRECTORY);
}

static BOOL env(const WCHAR *key, const WCHAR *suffix)
{
    DWORD n = GetEnvironmentVariableW(key, paths, CAP);
    return n && n < CAP && candidate(paths, suffix);
}

static BOOL installed(void)
{
    if (env(L"KEAINIE_PWSH", L"")) return TRUE;
    DWORD n = GetEnvironmentVariableW(L"PATH", paths, CAP);
    if (n && n < CAP) {
        WCHAR *next;
        for (WCHAR *p = paths; p; p = next) {
            next = wcschr(p, ';');
            if (next) *next++ = 0;
            if (candidate(p, L"\\pwsh.exe")) return TRUE;
        }
    }
    /* WOW64 下 ProgramFiles 指 32 位目录，附件是 64 位。 */
    return env(L"ProgramFiles", L"\\PowerShell\\7\\pwsh.exe") ||
           env(L"ProgramW6432", L"\\PowerShell\\7\\pwsh.exe");
}

/* 文档 Parsing C command-line arguments：首项是程序名，引号内可以有空格。
 * 后面连分隔的空白一起照抄，不能从 argv 拼回去。 */
static const WCHAR *tail(void)
{
    const WCHAR *p = GetCommandLineW();
    BOOL quoted = FALSE;
    while (*p && (quoted || (*p != ' ' && *p != '\t'))) {
        if (*p == '"') quoted = !quoted;
        p++;
    }
    return p;
}

/* 文档 SetConsoleCtrlHandler：用自己的处理函数。NULL, TRUE 会让子进程也忽略 Ctrl-C。 */
static BOOL WINAPI control(DWORD event)
{
    return event == CTRL_C_EVENT;
}

static int run(const WCHAR *args)
{
    WCHAR self[CAP];
    DWORD n = GetModuleFileNameW(NULL, self, CAP);
    if (!n || n >= CAP || !_wcsicmp(self, program)) return error(START_FAILED);
    size_t len = wcslen(program);
    if (len + 2 + wcslen(args) >= CAP) return error(START_FAILED);
    line[0] = '"';
    wmemcpy(line + 1, program, len);
    line[1 + len] = '"';
    wcscpy(line + 2 + len, args);

    /* 文档 CreateProcessW、STARTUPINFOW：同一控制台，保留重定向，不另建进程组。 */
    STARTUPINFOW si = {0};
    PROCESS_INFORMATION pi;
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
    si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    SetConsoleCtrlHandler(control, TRUE);
    if (!CreateProcessW(program, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi))
        return error(START_FAILED);
    CloseHandle(pi.hThread);
    DWORD code;
    BOOL ok = WaitForSingleObject(pi.hProcess, INFINITE) == WAIT_OBJECT_0 &&
              GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hProcess);
    if (!ok) return error(START_FAILED);
    ExitProcess(code);
}

/* 两份 about 的参数表。只认开头的宿主开关，命令、脚本名或不认识的项后面都是原文。
 * 没装时也只有明确要交互的才能落到 ComSpec，绝不把命令当成 cmd 的输入。 */
static BOOL one_of(const WCHAR *s, const WCHAR *const *list)
{
    while (*list) if (!_wcsicmp(s, *list++)) return TRUE;
    return FALSE;
}

int wmain(int argc, WCHAR **argv)
{
    static const WCHAR *const flags[] = {
        L"NoLogo", L"nol", L"NoProfile", L"nop", L"NoExit", L"noe", L"Sta", L"Mta",
        L"Interactive", L"i", NULL
    };
    static const WCHAR *const values[] = {
        L"ExecutionPolicy", L"ep", L"ex", L"InputFormat", L"inp", L"if", L"OutputFormat",
        L"o", L"of", L"WindowStyle", L"w", L"ConfigurationName", L"config", L"WorkingDirectory", L"wd", NULL
    };
    /* -NoExit（文档 about_PowerShell_exe）：做完那句就留在提示符上。electerm、VS Code 的终端都带着它和一句
       -Command 开，那句是 PowerShell 的话，做不了，提示符照给。 */
    BOOL found = installed(), prompt = TRUE, stay = FALSE, silent = FALSE;
    for (int i = 1; i < argc; i++) {
        const WCHAR *s = argv[i];
        if (*s != '-' && *s != '/') { prompt = FALSE; break; }
        s++;
        if (!_wcsicmp(s, L"NoExit") || !_wcsicmp(s, L"noe")) stay = TRUE;
        if (one_of(s, flags)) continue;
        if (one_of(s, values) && i + 1 < argc) { i++; continue; }
        if (!_wcsicmp(s, L"NonInteractive") || !_wcsicmp(s, L"noni")) { silent = TRUE; continue; }
        if (found) {
            if (!_wcsicmp(s, L"PSConsoleFile")) return error(CONSOLE_FILE);
            if (!_wcsicmp(s, L"EncodedArguments")) return error(ARGUMENTS);
            if ((!_wcsicmp(s, L"Version") || !_wcsicmp(s, L"v")) && i + 1 < argc)
                return error(VERSION_REQUEST);
        }
        prompt = FALSE;
        break;
    }
    if (found) return run(tail());
    DWORD mode;
    if (silent || !(prompt || stay) || !GetConsoleMode(GetStdHandle(STD_INPUT_HANDLE), &mode)) {
        error(MISSING);
        /* B150：还不能排除安装动作检查退出码，暂留原来的 0。 */
        return 0;
    }
    if (!env(L"ComSpec", L"")) return error(START_FAILED);
    error(FALLBACK);
    return run(L"");
}
