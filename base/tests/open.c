// SPDX-License-Identifier: LGPL-2.1-or-later
// 微软 ShellExecuteExW、SHOpenFolderAndSelectItems、SHOpenWithDialog。只在底座无窗口替身里试。
#include <windows.h>
#include <shlobj.h>
#include <shlwapi.h>
#include <stdio.h>

static int failures;
static void check(const char *what, BOOL ok)
{
    if (!ok) { printf("FAIL %s\n", what); ++failures; }
}

static BOOL execute(const WCHAR *file, const WCHAR *verb, const WCHAR *dir)
{
    SHELLEXECUTEINFOW s = {sizeof(s)};
    s.fMask = SEE_MASK_FLAG_NO_UI | SEE_MASK_NOCLOSEPROCESS;
    s.lpVerb = verb;
    s.lpFile = file;
    s.lpDirectory = dir;
    BOOL ok = ShellExecuteExW(&s);
    printf("execute ok=%d inst=%d process=%d\n", ok, (int)(INT_PTR)s.hInstApp, !!s.hProcess);
    if (s.hProcess) CloseHandle(s.hProcess);
    check("ShellExecuteEx", !s.hProcess && (ok == ((INT_PTR)s.hInstApp > 32)));
    return ok;
}

// ADR 0349。程序自己也能发这条消息，不能只在 shell32 拦。
static DWORD request(const WCHAR *path, DWORD action)
{
    struct { DWORD count, reply; ULONGLONG addr; DWORD action, reserved; }
        r = {lstrlenW(path) + 1, 0, (ULONG_PTR)path, action, 0};
    PostMessageW(0, 0x4b4f504e, (WPARAM)&r, sizeof(r));
    return r.reply;
}

static void select_items(void)
{
    PIDLIST_ABSOLUTE dir = ILCreateFromPathW(L"C:\\cases");
    PIDLIST_ABSOLUTE pdf = ILCreateFromPathW(L"C:\\cases\\report.PDF");
    PIDLIST_ABSOLUTE pic = ILCreateFromPathW(L"C:\\cases\\a.png");
    if (!dir || !pdf || !pic) { check("pidl", FALSE); goto done; }
    SHELLEXECUTEINFOW open = {sizeof(open)};
    open.fMask = SEE_MASK_FLAG_NO_UI | SEE_MASK_IDLIST;
    open.lpIDList = pic;
    check("pidl open", ShellExecuteExW(&open));
    PCUITEMID_CHILD children[] = {ILFindLastID(pdf), ILFindLastID(pic)};
    HRESULT one = SHOpenFolderAndSelectItems(pdf, 0, NULL, 0);
    HRESULT two = SHOpenFolderAndSelectItems(dir, 2, children, 0);
    printf("select one=%08lx two=%08lx\n", one, two);
    check("select", one == S_OK && two == S_OK);
    children[1] = NULL;
    check("partial", FAILED(SHOpenFolderAndSelectItems(dir, 2, children, 0)));
done:
    ILFree(dir);
    ILFree(pdf);
    ILFree(pic);
}

// 微软 AssocQueryStringW、SHELLEXECUTEINFOW。故意登记一个缺失的程序，看失败有没有误交给 Mac。
static void registered(void)
{
    check("direct", !RegSetValueW(HKEY_CURRENT_USER, L"Software\\Classes\\.zip\\shell\\open\\command",
                                    REG_SZ, L"\"C:\\cases\\missing.exe\" \"%1\"", 0));
    check("direct broken", !execute(L"C:\\cases\\a.zip", L"open", NULL));
    WCHAR command[260];
    DWORD size = 260;
    check("class", !RegSetValueW(HKEY_CURRENT_USER, L"Software\\Classes\\.pdf", REG_SZ, L"Probe.Document", 0));
    check("command", !RegSetValueW(HKEY_CURRENT_USER, L"Software\\Classes\\Probe.Document\\shell\\open\\command",
                                    REG_SZ, L"\"C:\\cases\\missing.exe\" \"%1\"", 0));
    HRESULT hr = AssocQueryStringW(0, ASSOCSTR_COMMAND, L".pdf", L"open", command, &size);
    printf("assoc=%08lx\n", hr);
    check("assoc", hr == S_OK && wcsstr(command, L"missing.exe"));
    check("broken", !execute(L"C:\\cases\\report.PDF", L"open", NULL));

    // 真程序用探针自身顶，只认原样传过来的路径。
    check("handler", !RegSetValueW(HKEY_CURRENT_USER, L"Software\\Classes\\Probe.Document\\shell\\open\\command",
                                    REG_SZ, L"\"C:\\probe.exe\" marker \"%1\"", 0));
    SHELLEXECUTEINFOW s = {sizeof(s)};
    s.fMask = SEE_MASK_FLAG_NO_UI | SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NO_CONSOLE;
    s.lpFile = L"C:\\cases\\report.PDF";
    DWORD code = 0;
    check("registered", ShellExecuteExW(&s) && s.hProcess && WaitForSingleObject(s.hProcess, 15000) == WAIT_OBJECT_0 &&
                        GetExitCodeProcess(s.hProcess, &code) && code == 42);
    printf("handler=%lu\n", code);
    if (s.hProcess) CloseHandle(s.hProcess);
}

int wmain(int argc, WCHAR **argv)
{
    // 0389 的替身问答，防止误拿到真 Windows 上运行。
    struct { DWORD count, reply; ULONGLONG addr; } guard = {0};
    if (!PostMessageW(0, 0x4b545253, (WPARAM)&guard, sizeof(guard)) || guard.reply != 3) return 90;
    OPENASINFO info = {L"C:\\cases\\report.PDF", NULL, OAIF_EXEC};
    if (argc > 1)
    {
        if (!wcscmp(argv[1], L"marker")) return argc == 3 && !wcscmp(argv[2], info.pcszFile) ? 42 : 91;
        if (!wcscmp(argv[1], L"cancel")) return SHOpenWithDialog(NULL, &info) != HRESULT_FROM_WIN32(ERROR_CANCELLED);
        return request(info.pcszFile, 1) != 0;
    }
    CoInitialize(NULL);
    check("default", execute(info.pcszFile, NULL, NULL));
    check("relative", execute(L"a.png", L"open", L"C:\\cases"));
    check("folder", execute(L"C:\\cases", L"explore", NULL));
    check("A", (INT_PTR)ShellExecuteA(NULL, "open", "C:\\cases\\a.zip", NULL, NULL, SW_HIDE) > 32);
    check("W", (INT_PTR)ShellExecuteW(NULL, NULL, L"S:\\中文 空格.docx", NULL, NULL, SW_HIDE) > 32);
    check("video", execute(L"C:\\cases\\a.mp4", NULL, NULL));
    check("print", !execute(info.pcszFile, L"print", NULL));
    check("missing", !execute(L"C:\\cases\\missing.pdf", NULL, NULL));
    check("script", !execute(L"C:\\cases\\run.command", NULL, NULL));
    check("exec", !execute(L"C:\\cases\\exec.pdf", NULL, NULL));
    check("dir app", !execute(L"C:\\cases\\bad.app", NULL, NULL));
    select_items();
    check("choose", SHOpenWithDialog(NULL, &info) == S_OK);
    info.oaifInFlags = OAIF_FORCE_REGISTRATION | OAIF_EXEC;
    check("register", SHOpenWithDialog(NULL, &info) == E_NOTIMPL);
    HMODULE shell = GetModuleHandleW(L"shell32.dll");
    typedef void (WINAPI *OpenA)(HWND,HINSTANCE,LPCSTR,int);
    typedef void (WINAPI *OpenW)(HWND,HINSTANCE,LPCWSTR,int);
    OpenA a = (OpenA)(void *)GetProcAddress(shell,"OpenAs_RunDLLA");
    OpenW w = (OpenW)(void *)GetProcAddress(shell,"OpenAs_RunDLLW");
    check("OpenAs", a && w);
    if (a && w)
    {
        a(NULL,NULL,"C:\\cases\\a.png",0);
        w(NULL,NULL,L"\"S:\\中文 空格.docx\"",0);
    }
    const WCHAR *bad[] = {L"run.command", L"run.sh", L"run.dmg", L"run.pkg", L"run.terminal", L"run.webloc",
        L"bad.app", L"bad.app\\a.pdf", L"exec.pdf", L"alias.pdf", L"link.pdf", L"through\\report.PDF",
        L".secret.pdf", L"hidden.pdf", L"renamed.pdf", L"absent.pdf", L"run.scpt", L"run.url",
        L"pair.pdf", L"pe.pdf", L"mach.pdf", L"report.PDF:stream", L"..\\cases\\report.PDF"};
    for (unsigned i = 0; i < ARRAYSIZE(bad); ++i)
    {
        WCHAR path[260] = L"C:\\cases\\";
        lstrcatW(path, bad[i]);
        check("deny", !request(path, 1) && !request(path, 4) && !request(path, 2));
    }
    check("network", !request(L"\\\\server\\share\\x.pdf", 1));
    check("unknown", !request(L"Q:\\not-given.pdf", 1));
    check("invalid", !request(info.pcszFile, 5));
    check("select only", request(L"C:\\cases\\run.command", 3) == 1);
    registered();
    printf("deny=%d failures=%d\n", (int)ARRAYSIZE(bad), failures);
    CoUninitialize();
    return failures != 0;
}
