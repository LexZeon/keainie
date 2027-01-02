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
    WideCharToMultiByte(CP_UTF8, 0, all, -1, text, sizeof(text), NULL, NULL); fprintf(f, "%s", text); fclose(f);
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
    BOOL ok = CreateProcessW(app, line ? own : NULL, NULL, NULL, FALSE, 0, NULL, dir, &si, &pi);
    show(name, ok ? 1 : GetLastError(), pi.hProcess); if (pi.hProcess) { CloseHandle(pi.hProcess); CloseHandle(pi.hThread); }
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
        "start /wait prog.exe",
        "start /wait prog",
        "start \"\" /wait prog.exe a  b ",
        "start \"\" /wait \"prog.exe\"",
        "start \"\" /wait \"pro g.exe\" a",
        "start \"\" /wait \"%~dp0pro g.exe\"",
        "start \"\" /wait %~dp0prog.exe a",
        "start \"T t\" /wait prog.exe a",
        "start /b /wait prog.exe a",
        "start /min /wait prog.exe",
        "start /max /wait prog.exe",
        "start /d \"%~dp0\" /wait prog.exe",
        "start \"\" /wait .\\prog.exe",
        "start \"\" /wait one.lnk",
        "start \"\" /wait run2.bat",
        "start \"\" /wait run2.bat a b",
        "start \"\" /wait cmd /c prog.exe a" };
    WCHAR out[MAX_PATH], self[MAX_PATH], a[MAX_PATH], c[MAX_PATH], t[1000];
    GetSystemDirectoryW(sys, MAX_PATH); *wcsrchr(sys, '\\') = 0;
    if (GetEnvironmentVariableW(L"LINE_OUT", out, MAX_PATH)) { GetEnvironmentVariableW(L"LINE_DIR", dir, MAX_PATH); child(out); return 0; }
    setvbuf(stdout, NULL, _IONBF, 0); CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    WCHAR temp[MAX_PATH]; GetTempPathW(MAX_PATH, temp); GetLongPathNameW(temp, temp, MAX_PATH); _snwprintf(dir, MAX_PATH, L"%lsline%lu", temp, GetCurrentProcessId()); CreateDirectoryW(dir, NULL);
    _snwprintf(out, MAX_PATH, L"%ls\\out.txt", dir); SetEnvironmentVariableW(L"LINE_OUT", out); SetEnvironmentVariableW(L"LINE_DIR", dir); SetCurrentDirectoryW(dir);
    GetModuleFileNameW(NULL, self, MAX_PATH); _snwprintf(a, MAX_PATH, L"%ls\\prog.exe", dir); _snwprintf(c, MAX_PATH, L"%ls\\pro g.exe", dir); CopyFileW(self, a, FALSE); CopyFileW(self, c, FALSE);
    link(L"one.lnk", a, L"from link"); text(L"run2.bat", "@\"%~dp0prog.exe\" bat [%0] [%*] %cmdcmdline%\r\n@exit\r\n");
    const char *const *all = argc > 1 && !strcmp(argv[1], "start") ? starts : typed; int n = all == starts ? sizeof(starts) / sizeof(*starts) : sizeof(typed) / sizeof(*typed);
    for (int i = 0; i < n; i++) run(all[i], all[i]);
    if (all == typed) {
        static WCHAR old[30000], more[31000]; GetEnvironmentVariableW(L"PATH", old, 30000); _snwprintf(more, 31000, L"%ls;%ls", dir, old); SetEnvironmentVariableW(L"PATH", more);
        run("path: cd \\ & prog a", "cd \\ & prog a"); run("path: cd \\ & prog.exe", "cd \\ & prog.exe");
        _snwprintf(t, 1000, L"cmd.exe /c prog.exe a"); create("direct: cmd.exe /c prog.exe a", NULL, t); _snwprintf(t, 1000, L"cmd.exe /cprog.exe"); create("direct: cmd.exe /cprog.exe", NULL, t);
        _snwprintf(t, 1000, L"cmd.exe /c prog.exe %%cmdcmdline%%"); create("direct: cmd.exe /c prog.exe %cmdcmdline%", NULL, t); _snwprintf(t, 1000, L"cmd /c \"prog.exe\" \"%%cmdcmdline%%\""); create("direct: cmd /c quoted", NULL, t);
    }
    SetCurrentDirectoryW(temp); WIN32_FIND_DATAW d; _snwprintf(t, 1000, L"%ls\\*", dir); HANDLE h = FindFirstFileW(t, &d);
    do { _snwprintf(c, MAX_PATH, L"%ls\\%ls", dir, d.cFileName); DeleteFileW(c); } while (FindNextFileW(h, &d)); FindClose(h); RemoveDirectoryW(dir);
    return 0;
}
