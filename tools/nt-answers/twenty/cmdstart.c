/* SPDX-License-Identifier: MIT
 * cmd、start 开程序，程序那边看到的命令行、标题、显示方式（文档「cmd」「start」「STARTUPINFOW」）。路径写成 <d>。 */
#define _WIN32_WINNT 0x0A00
#define COBJMACROS
#include <windows.h>
#include <shellapi.h>
#include <shlobj.h>
#include <stdio.h>
#include <wchar.h>

static WCHAR dir[MAX_PATH], sys[MAX_PATH];
/* 把文件夹换成 <d>、系统文件夹换成 <s>，大小写不管 */
static void plain(const WCHAR *from, WCHAR *to, size_t room)
{
    size_t n = 0, dl = wcslen(dir), sl = wcslen(sys);
    while (*from && n + 4 < room) {
        const WCHAR *as = NULL; size_t skip = 0;
        if (!_wcsnicmp(from, dir, dl)) as = L"<d>", skip = dl; else if (!_wcsnicmp(from, sys, sl)) as = L"<s>", skip = sl;
        if (as) { wcscpy(to + n, as); n += 3; from += skip; } else to[n++] = *from++;
    }
    to[n] = 0;
}
static void child(const WCHAR *out)
{
    WCHAR line[2000], title[600], cwd[MAX_PATH], where[MAX_PATH]; STARTUPINFOW si = { sizeof(si) }; GetStartupInfoW(&si);
    plain(GetCommandLineW(), line, 2000); plain(si.lpTitle ? si.lpTitle : L"(null)", title, 600);
    GetCurrentDirectoryW(MAX_PATH, cwd); plain(cwd, where, MAX_PATH);
    FILE *f = _wfopen(out, L"ab"); char text[6000];
    WCHAR all[4000]; _snwprintf(all, 4000, L"[%ls] title=[%ls] flags=%lx show=%u cwd=%ls", line, title, si.dwFlags, si.wShowWindow, where);
    WideCharToMultiByte(CP_UTF8, 0, all, -1, text, sizeof(text), NULL, NULL); fprintf(f, "%s", text);
    if (GetEnvironmentVariableA("LINE_STD", NULL, 0)) {
        DWORD list[64], mode; HANDLE i = GetStdHandle(STD_INPUT_HANDLE), o = GetStdHandle(STD_OUTPUT_HANDLE), e = GetStdHandle(STD_ERROR_HANDLE);
        fprintf(f, " in=%lu,%d out=%lu,%d err=%lu,%d priority=%lx with=%lu", GetFileType(i), !!GetConsoleMode(i, &mode), GetFileType(o), !!GetConsoleMode(o, &mode),
                GetFileType(e), !!GetConsoleMode(e, &mode), GetPriorityClass(GetCurrentProcess()), GetConsoleProcessList(list, 64));
    }
    fclose(f); if (wcsstr(line, L"seven")) ExitProcess(7);
}
static void show(const char *name, DWORD result, HANDLE process)
{
    WCHAR out[MAX_PATH]; _snwprintf(out, MAX_PATH, L"%ls\\out.txt", dir); char text[6000] = "";
    for (int i = 0; i < 150; i++) {
        if (process && WaitForSingleObject(process, 0) == 0) process = NULL;
        FILE *f = process ? NULL : _wfopen(out, L"rb");
        if (f) { size_t n = fread(text, 1, sizeof(text) - 1, f); text[n] = 0; fclose(f); if (n) break; }
        Sleep(20);
    }
    for (int i = 0; i < 100 && !DeleteFileW(out) && GetLastError() != ERROR_FILE_NOT_FOUND; i++) Sleep(20);
    printf("LINE/%s %lu %s\n", name, result, text); fflush(stdout);
}
static void shell(const char *name, const WCHAR *verb, const WCHAR *file, const WCHAR *args, const WCHAR *in)
{
    SHELLEXECUTEINFOW e = { sizeof(e) }; e.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC;
    e.lpVerb = verb; e.lpFile = file; e.lpParameters = args; e.lpDirectory = in; e.nShow = SW_SHOWNORMAL;
    BOOL ok = ShellExecuteExW(&e); show(name, ok ? 1 : GetLastError(), e.hProcess); if (e.hProcess) CloseHandle(e.hProcess);
}
static void create(const char *name, const WCHAR *app, const WCHAR *line)
{
    WCHAR own[1000]; STARTUPINFOW si = { sizeof(si) }; PROCESS_INFORMATION pi = { 0 }; if (line) wcscpy(own, line);
    HANDLE job = CreateJobObjectW(NULL, NULL);
    BOOL ok = CreateProcessW(app, line ? own : NULL, NULL, NULL, FALSE, CREATE_SUSPENDED, NULL, dir, &si, &pi); DWORD error = GetLastError();
    if (ok) { AssignProcessToJobObject(job, pi.hProcess); ResumeThread(pi.hThread); }
    show(name, ok ? 1 : error, pi.hProcess); TerminateJobObject(job, 9); CloseHandle(job); if (pi.hProcess) { CloseHandle(pi.hProcess); CloseHandle(pi.hThread); }
}
static void text(const WCHAR *name, const char *what)
{
    WCHAR p[MAX_PATH]; _snwprintf(p, MAX_PATH, L"%ls\\%ls", dir, name); FILE *f = _wfopen(p, L"wb"); fputs(what, f); fclose(f);
}
static void link(const WCHAR *name, const WCHAR *to, const WCHAR *args)
{
    IShellLinkW *l; IPersistFile *f; WCHAR p[MAX_PATH]; _snwprintf(p, MAX_PATH, L"%ls\\%ls", dir, name);
    if (FAILED(CoCreateInstance(&CLSID_ShellLink, NULL, CLSCTX_INPROC_SERVER, &IID_IShellLinkW, (void **)&l))) return;
    IShellLinkW_SetPath(l, to); if (args) IShellLinkW_SetArguments(l, args);
    IShellLinkW_QueryInterface(l, &IID_IPersistFile, (void **)&f); IPersistFile_Save(f, p, TRUE); IPersistFile_Release(f); IShellLinkW_Release(l);
}
static void run(const char *name, const char *line)
{
    static char all[3000]; WCHAR bat[MAX_PATH]; snprintf(all, sizeof(all), "@%s\r\n", line); text(L"t.bat", all); _snwprintf(bat, MAX_PATH, L"cmd.exe /c %ls\\t.bat", dir);
    create(name, NULL, bat);
}
int main(int argc, char **argv)
{
    static const char *const typed[] = {
        "prog.exe",
        "prog",
        "PROG.exe",
        ".\\prog.exe",
        "\"prog.exe\"",
        "\"prog\"",
        "\"pro g.exe\"",
        "\"pro g.exe\" a b",
        "pro\" \"g.exe a",
        "prog.exe   a   b ",
        "prog.exe/x",
        "prog/x",
        "prog.exe,a",
        "prog.exe;a=b",
        "prog.exe a > nul",
        "prog.exe > nul a",
        "prog.exe 2>nul",
        "prog.exe \"a b",
        "pr^og.exe a^&b",
        "(prog.exe a)",
        "(prog.exe)",
        "prog.exe a & rem x",
        "prog.exe&rem",
        "call prog.exe a",
        "call prog.exe",
        "for %%i in (1) do @prog.exe %%i",
        "prog.exe a | findstr x",
        "echo x| prog.exe a",
        "if 1==1 prog.exe a",
        "%~dp0prog.exe a",
        "\"%~dp0pro g.exe\"",
        "  prog.exe  ",
        "prog.exe\ta",
        "cmd /c prog.exe a",
        "cmd /c \"prog.exe a\"",
        "cmd /c \"\"%~dp0pro g.exe\" a\"",
        "cmd /s /c \"prog.exe a\"",
        "cmd /d /c prog.exe %%cmdcmdline%%",
        "prog.exe %cmdcmdline%",
        "%comspec% /c prog.exe a" };
    static const char *const starts[] = {
        "start /d \"%~dp0\" /wait prog.exe a",
        "start /d \"%~dp0.\" /wait prog.exe",
        "start /d\"%~dp0\" /wait prog.exe",
        "start /D %~dp0 /wait prog.exe",
        "start \"t\" /d \"%~dp0sub\" /wait ..\\prog.exe",
        "start \"\" /d \"%~dp0sub dir\\\" /wait \"%~dp0pro g.exe\" /x \"y z\\\"",
        "start \"\" /wait/b prog.exe a",
        "start \"a\"/wait prog.exe",
        "start /wait \"\" prog.exe a",
        "start /wait \"prog.exe\" a",
        "start \"\" /wait prog.exe/x",
        "start \"\" /wait prog.exe \"a\\\" b",
        "start \"\" /wait /min \"pro g.exe\" \"a b\"",
        "start \"\" /wait /b /low prog.exe",
        "start \"\" /wait prog.exe a>nul",
        "start \"\" /wait prog.exe ^&x",
        "start \"\" /wait /d %~dp0 prog a",
        "start \"one two\" /wait /max \"%~dp0pro g\" 1 2",
        "start \"\" /i /wait prog.exe",
        "start \"\" /wait /belownormal prog.exe z",
        "start \"\" \"/wait\" prog.exe q",
        "start \"\" /wait /d \"\" prog.exe",
        "start \"\" /wait /d nosuchdir prog.exe",
        "start \"\" /wait %~dp0sub\\..\\prog.exe k" };
    static const char *const std[] = {
        "start /b /wait prog.exe a > std.txt", "start \"\" /wait prog.exe a > std.txt", "start /b /wait prog.exe", "start /wait prog.exe", "start /b prog.exe > std.txt", "start prog.exe > std.txt",
        "start /wait prog.exe 2> std.txt", "start /b /wait prog.exe < t.bat", "start /wait prog.exe < t.bat", "echo x| start /b /wait prog.exe", "start /b /wait prog.exe | findstr x", "prog.exe > std.txt",
        "start /low /wait prog.exe", "start /normal /wait prog.exe", "start /high /wait prog.exe", "start /abovenormal /wait prog.exe", "start /belownormal /wait prog.exe",
        "start /b /wait prog.exe seven\r\n@echo level %errorlevel%", "start /b prog.exe seven\r\n@echo level %errorlevel%", "cmd /c exit 3\r\n@start /b prog.exe\r\n@echo level %errorlevel%",
        "start /wait run3.bat\r\n@echo level %errorlevel%", "start /b /wait run3.bat\r\n@echo level %errorlevel%", "start /d nosuchdir prog.exe\r\n@echo level %errorlevel%", "start /d \"\" prog.exe\r\n@echo level %errorlevel%",
        "start /wait one.lnk seven\r\n@echo level %errorlevel%", "start /b /wait one.lnk", "start /b /wait /min prog.exe", "start /min /max /wait prog.exe", "start /w prog.exe", "start /wai prog.exe z", "start /B/WAIT prog.exe" };
    WCHAR out[MAX_PATH], self[MAX_PATH], a[MAX_PATH], c[MAX_PATH], t[1000];
    GetSystemDirectoryW(sys, MAX_PATH); *wcsrchr(sys, '\\') = 0;
    if (GetEnvironmentVariableW(L"LINE_OUT", out, MAX_PATH)) { GetEnvironmentVariableW(L"LINE_DIR", dir, MAX_PATH); child(out); return 0; }
    setvbuf(stdout, NULL, _IONBF, 0); CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    WCHAR temp[MAX_PATH]; GetTempPathW(MAX_PATH, temp); GetLongPathNameW(temp, temp, MAX_PATH); _snwprintf(dir, MAX_PATH, L"%lsline%lu", temp, GetCurrentProcessId()); CreateDirectoryW(dir, NULL);
    _snwprintf(out, MAX_PATH, L"%ls\\out.txt", dir); SetEnvironmentVariableW(L"LINE_OUT", out); SetEnvironmentVariableW(L"LINE_DIR", dir); SetCurrentDirectoryW(dir);
    GetModuleFileNameW(NULL, self, MAX_PATH); _snwprintf(a, MAX_PATH, L"%ls\\prog.exe", dir); _snwprintf(c, MAX_PATH, L"%ls\\pro g.exe", dir); CopyFileW(self, a, FALSE); CopyFileW(self, c, FALSE);
    link(L"one.lnk", a, L"from link"); text(L"run2.bat", "@\"%~dp0prog.exe\" bat [%0] [%*] %cmdcmdline%\r\n@exit\r\n");
    _snwprintf(t, 1000, L"%ls\\sub", dir); CreateDirectoryW(t, NULL); _snwprintf(t, 1000, L"%ls\\sub dir", dir); CreateDirectoryW(t, NULL);
    text(L"run3.bat", "@\"%~dp0prog.exe\" bat %cmdcmdline%\r\n@exit 5\r\n");
    if (argc > 1 && !strcmp(argv[1], "std")) { SetEnvironmentVariableA("LINE_STD", "1"); for (int i = 0; i < sizeof(std) / sizeof(*std); i++) { char name[200]; strcpy(name, std[i]); for (char *p = name; *p; p++) if (*p == '\r' || *p == '\n') *p = '~'; run(name, std[i]); } }
    else {
    const char *const *all = argc > 1 && !strcmp(argv[1], "start") ? starts : typed; int n = all == starts ? sizeof(starts) / sizeof(*starts) : sizeof(typed) / sizeof(*typed);
    for (int i = 0; i < n; i++) run(all[i], all[i]);
    if (all == typed) {
        static WCHAR old[30000], more[31000]; GetEnvironmentVariableW(L"PATH", old, 30000); _snwprintf(more, 31000, L"%ls;%ls", dir, old); SetEnvironmentVariableW(L"PATH", more);
        run("path: cd \\ & prog a", "cd \\ & prog a"); run("path: cd \\ & prog.exe", "cd \\ & prog.exe");
        _snwprintf(t, 1000, L"cmd.exe /c prog.exe a"); create("direct: cmd.exe /c prog.exe a", NULL, t); _snwprintf(t, 1000, L"cmd.exe /cprog.exe"); create("direct: cmd.exe /cprog.exe", NULL, t);
        _snwprintf(t, 1000, L"cmd.exe /c prog.exe %%cmdcmdline%%"); create("direct: cmd.exe /c prog.exe %cmdcmdline%", NULL, t); _snwprintf(t, 1000, L"cmd /c \"prog.exe\" \"%%cmdcmdline%%\""); create("direct: cmd /c quoted", NULL, t);
    }
    }
    SetCurrentDirectoryW(temp); WIN32_FIND_DATAW d; _snwprintf(t, 1000, L"%ls\\*", dir); HANDLE h = FindFirstFileW(t, &d);
    do { _snwprintf(c, MAX_PATH, L"%ls\\%ls", dir, d.cFileName); DeleteFileW(c); if (d.cFileName[0] != '.') RemoveDirectoryW(c); } while (FindNextFileW(h, &d)); FindClose(h); RemoveDirectoryW(dir);
    return 0;
}
