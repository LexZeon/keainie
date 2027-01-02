/* SPDX-License-Identifier: MIT
 * 开程序的各种办法，程序那边看到的命令行（文档「GetCommandLineW」「ShellExecuteExW」「CreateProcessW」「WinExec」「STARTUPINFOW」）：
 * 双击（ShellExecute 不带参数）的时候程序路径带不带引号、后面有没有空格。路径写成 <d>。 */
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
    for (int i = 0; i < 250; i++) {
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
int main(void)
{
    WCHAR out[MAX_PATH], self[MAX_PATH], a[MAX_PATH], b[MAX_PATH], c[MAX_PATH], t[1000];
    GetSystemDirectoryW(sys, MAX_PATH); *wcsrchr(sys, '\\') = 0;
    if (GetEnvironmentVariableW(L"LINE_OUT", out, MAX_PATH)) { GetEnvironmentVariableW(L"LINE_DIR", dir, MAX_PATH); child(out); return 0; }
    setvbuf(stdout, NULL, _IONBF, 0); CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    WCHAR temp[MAX_PATH]; GetTempPathW(MAX_PATH, temp); GetLongPathNameW(temp, temp, MAX_PATH); _snwprintf(dir, MAX_PATH, L"%lsline%lu", temp, GetCurrentProcessId()); CreateDirectoryW(dir, NULL);
    _snwprintf(out, MAX_PATH, L"%ls\\out.txt", dir); SetEnvironmentVariableW(L"LINE_OUT", out); SetEnvironmentVariableW(L"LINE_DIR", dir); SetCurrentDirectoryW(dir);
    GetModuleFileNameW(NULL, self, MAX_PATH); _snwprintf(a, MAX_PATH, L"%ls\\prog.exe", dir); _snwprintf(b, MAX_PATH, L"%ls\\pro g.exe", dir); CopyFileW(self, a, FALSE); CopyFileW(self, b, FALSE);
    shell("plain", NULL, a, NULL, NULL); shell("open", L"open", a, NULL, dir); shell("empty", NULL, a, L"", NULL); shell("args", NULL, a, L"one \"two three\"", NULL);
    shell("lead", NULL, a, L"  one ", NULL); shell("space", NULL, b, NULL, NULL); shell("space-args", NULL, b, L"one", NULL);
    shell("relative", NULL, L"prog.exe", NULL, dir); shell("relative-args", NULL, L"prog.exe", L"x", dir); shell("no-suffix", NULL, L"prog", NULL, dir);
    _snwprintf(t, 1000, L"\"%ls\"", b); shell("quoted", NULL, t, NULL, NULL); shell("slash", NULL, L".\\prog.exe", L"x", dir);
    text(L"run.bat", "@\"%~dp0prog.exe\" bat [%0] [%*]\r\n"); _snwprintf(c, MAX_PATH, L"%ls\\run.bat", dir); shell("bat", NULL, c, NULL, NULL); shell("bat-args", NULL, c, L"one two", NULL);
    text(L"cmdline.bat", "@\"%~dp0prog.exe\" %cmdcmdline%\r\n"); _snwprintf(c, MAX_PATH, L"%ls\\cmdline.bat", dir); shell("bat-line", NULL, c, NULL, NULL); shell("bat-line-args", NULL, c, L"one two", NULL);
    create("bat-created", c, NULL); _snwprintf(t, 1000, L"\"%ls\" one", c); create("bat-created-args", NULL, t);
    link(L"a.lnk", a, NULL); link(L"b.lnk", b, L"from link"); _snwprintf(c, MAX_PATH, L"%ls\\a.lnk", dir); shell("link", NULL, c, NULL, NULL);
    _snwprintf(c, MAX_PATH, L"%ls\\b.lnk", dir); shell("link-args", NULL, c, NULL, NULL); shell("link-more", NULL, c, L"more", NULL);
    create("created", a, NULL); create("created-space", b, NULL); _snwprintf(t, 1000, L"%ls one", a); create("created-line", NULL, t);
    _snwprintf(t, 1000, L"cmd.exe /c %ls one", a); create("cmd", NULL, t); _snwprintf(t, 1000, L"cmd.exe /c start \"\" /wait \"%ls\"", b); create("start", NULL, t);
    _snwprintf(t, 1000, L"cmd.exe /c start \"\" /wait %ls one", a); create("start-args", NULL, t); _snwprintf(t, 1000, L"cmd.exe /c start \"\" /wait prog.exe", a); create("start-name", NULL, t);
    char line[1000]; WideCharToMultiByte(CP_ACP, 0, a, -1, line, 1000, NULL, NULL); show("winexec", WinExec(line, SW_SHOWNORMAL), NULL);
    SetCurrentDirectoryW(temp); WIN32_FIND_DATAW d; _snwprintf(t, 1000, L"%ls\\*", dir); HANDLE h = FindFirstFileW(t, &d);
    do { _snwprintf(c, MAX_PATH, L"%ls\\%ls", dir, d.cFileName); DeleteFileW(c); } while (FindNextFileW(h, &d)); FindClose(h); RemoveDirectoryW(dir);
    return 0;
}
