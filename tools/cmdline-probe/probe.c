/* 命令行探针（MIT，Keainie）：检查 Keainie Wine 的补丁 0003 给 InProcessGpu 列表里的程序加 --in-process-gpu 时，
 * 插在程序路径后面，而不是命令行末尾（Chromium 把 " -- " 后面的都当成普通参数，放在末尾就不起作用）。
 *
 * 用法：在一个临时环境里运行 cmdline-probe-x86_64.exe（不带参数）。它把自己的文件名登记进
 * HKCU\Software\Keainie\InProcessGpu，复制一份到 C:\cmdlineprobe\（路径没有空格，测不带引号的写法），
 * 再用几种命令行启动自己；子进程把收到的命令行写进 exe 旁边的 child.txt，父进程逐条比对。
 * 每条打印 ok 或 FAIL，最后一行 RESULT ok 或 RESULT fail（输出只用 ASCII：控制台的代码页会吃掉中文）。
 * 后半段测按特征自动认（k6 起，ADR 0089）：在 C:\autoprobe\ 下建几个文件夹，放一份自己（换个名字、不登记）和
 * CEF、Electron 的特征文件（空文件就行，只看在不在），看哪些加了开关；登记成 0 的不加。
 * 会改环境的注册表，只在测试环境里用。 */
#include <windows.h>
#include <stdio.h>
#include <wchar.h>

static const WCHAR KEY[] = L"Software\\Keainie\\InProcessGpu";

static void out_path(const WCHAR *exe, WCHAR *buf, size_t n)
{
    WCHAR *slash;
    lstrcpynW(buf, exe, (int)n);
    slash = wcsrchr(buf, L'\\');
    lstrcpyW(slash ? slash + 1 : buf, L"child.txt");
}

static int child(void)
{
    WCHAR exe[MAX_PATH], path[MAX_PATH];
    const WCHAR *cmd = GetCommandLineW();
    HANDLE f;
    DWORD written;
    GetModuleFileNameW(NULL, exe, MAX_PATH);
    out_path(exe, path, MAX_PATH);
    f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return 1;
    WriteFile(f, cmd, (DWORD)(wcslen(cmd) * sizeof(WCHAR)), &written, NULL);
    CloseHandle(f);
    return 0;
}

/* 用 cmd 启动 exe，返回子进程收到的命令行（放在 got 里）。 */
static BOOL spawn(const WCHAR *exe, const WCHAR *cmd, WCHAR *got, size_t n)
{
    WCHAR path[MAX_PATH], line[1024];
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    HANDLE f;
    DWORD read = 0;
    ZeroMemory(&si, sizeof(si));
    si.cb = sizeof(si);
    out_path(exe, path, MAX_PATH);
    DeleteFileW(path);
    lstrcpynW(line, cmd, 1024);
    if (!CreateProcessW(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) return FALSE;
    WaitForSingleObject(pi.hProcess, 30000);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    f = CreateFileW(path, GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return FALSE;
    ReadFile(f, got, (DWORD)((n - 1) * sizeof(WCHAR)), &read, NULL);
    CloseHandle(f);
    got[read / sizeof(WCHAR)] = 0;
    return TRUE;
}

static int check(const WCHAR *exe, const WCHAR *cmd, const WCHAR *want)
{
    WCHAR got[1024];
    if (!spawn(exe, cmd, got, 1024)) {
        wprintf(L"FAIL %ls: did not start or wrote nothing\n", cmd);
        return 0;
    }
    if (wcscmp(got, want)) {
        wprintf(L"FAIL %ls\n     got  %ls\n     want %ls\n", cmd, got, want);
        return 0;
    }
    wprintf(L"ok   %ls -> %ls\n", cmd, got);
    return 1;
}

/* 在 dir 里放一份自己，名字叫 exe，再建 markers 里的空文件（可以带一层子文件夹）。返回那份 exe 的完整路径。 */
static BOOL make_app(const WCHAR *self, const WCHAR *dir, const WCHAR *exe, const WCHAR *const *markers, WCHAR *out)
{
    WCHAR path[MAX_PATH], *slash;
    CreateDirectoryW(L"C:\\autoprobe", NULL);
    CreateDirectoryW(dir, NULL);
    swprintf(out, MAX_PATH, L"%ls\\%ls", dir, exe);
    if (!CopyFileW(self, out, FALSE)) return FALSE;
    for (; *markers; markers++) {
        HANDLE f;
        swprintf(path, MAX_PATH, L"%ls\\%ls", dir, *markers);
        slash = wcsrchr(path, L'\\');
        *slash = 0;
        CreateDirectoryW(path, NULL);
        *slash = L'\\';
        f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
        if (f == INVALID_HANDLE_VALUE) return FALSE;
        CloseHandle(f);
    }
    return TRUE;
}

/* 自动认：want_switch 为真时子进程应该收到 --in-process-gpu */
static int check_auto(const WCHAR *self, const WCHAR *dir, const WCHAR *exe, const WCHAR *const *markers, int want_switch)
{
    WCHAR app[MAX_PATH], cmd[1024], want[1024];
    if (!make_app(self, dir, exe, markers, app)) {
        wprintf(L"FAIL cannot set up %ls\\%ls\n", dir, exe);
        return 0;
    }
    swprintf(cmd, 1024, L"\"%ls\" child", app);
    if (want_switch)
        swprintf(want, 1024, L"\"%ls\" --in-process-gpu child", app);
    else
        lstrcpyW(want, cmd);
    return check(app, cmd, want);
}

int wmain(int argc, WCHAR **argv)
{
    WCHAR self[MAX_PATH], name[MAX_PATH], plain[MAX_PATH], cmd[1024], want[1024];
    const WCHAR *base;
    DWORD one = 1;
    int ok = 1;
    for (int i = 1; i < argc; i++)
        if (!wcscmp(argv[i], L"child")) return child();
    if (argc != 1) {
        wprintf(L"usage: cmdline-probe.exe (no arguments)\nRESULT fail\n");
        return 2;
    }
    GetModuleFileNameW(NULL, self, MAX_PATH);
    base = wcsrchr(self, L'\\') ? wcsrchr(self, L'\\') + 1 : self;
    lstrcpyW(name, base);
    if (RegSetKeyValueW(HKEY_CURRENT_USER, KEY, name, REG_DWORD, &one, sizeof(one))) {
        wprintf(L"cannot write the registry\nRESULT fail\n");
        return 1;
    }
    CreateDirectoryW(L"C:\\cmdlineprobe", NULL);
    swprintf(plain, MAX_PATH, L"C:\\cmdlineprobe\\%ls", name);
    if (!CopyFileW(self, plain, FALSE)) {
        wprintf(L"cannot copy itself to %ls\nRESULT fail\n", plain);
        return 1;
    }

    /* 1. 带引号的路径，后面有 " -- "：开关要在 " -- " 前面，紧跟着程序路径 */
    swprintf(cmd, 1024, L"\"%ls\" child -- --after", self);
    swprintf(want, 1024, L"\"%ls\" --in-process-gpu child -- --after", self);
    ok &= check(self, cmd, want);
    /* 2. 不带引号的路径 */
    swprintf(cmd, 1024, L"%ls child -- x", plain);
    swprintf(want, 1024, L"%ls --in-process-gpu child -- x", plain);
    ok &= check(plain, cmd, want);
    /* 3. Chromium 的子进程（有 --type=）不加 */
    swprintf(cmd, 1024, L"\"%ls\" child --type=renderer", self);
    ok &= check(self, cmd, cmd);
    /* 4. 已经有了的不重复加 */
    swprintf(cmd, 1024, L"\"%ls\" child --in-process-gpu", self);
    ok &= check(self, cmd, cmd);
    /* 5. 带引号的路径后面紧跟制表符（不带引号时 Wine 只按空格切程序名，启动不了，和补丁无关） */
    swprintf(cmd, 1024, L"\"%ls\"\tchild", self);
    swprintf(want, 1024, L"\"%ls\" --in-process-gpu\tchild", self);
    ok &= check(self, cmd, want);

    RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, name);

    /* 按特征自动认（k6 起）：这些程序没登记 */
    {
        static const WCHAR *const cef[] = { L"libcef.dll", NULL };
        static const WCHAR *const elf[] = { L"chrome_elf.dll", NULL };
        static const WCHAR *const asar[] = { L"resources\\app.asar", NULL };
        static const WCHAR *const pak[] = { L"resources.pak", L"icudtl.dat", NULL };
        static const WCHAR *const half[] = { L"icudtl.dat", NULL };
        static const WCHAR *const none[] = { NULL };
        DWORD zero = 0;
        wprintf(L"-- auto detection (Keainie Wine k6+)\n");
        /* 6～9：CEF、Chrome 的 chrome_elf、Electron 的 app.asar、resources.pak 加 icudtl.dat */
        ok &= check_auto(self, L"C:\\autoprobe\\cef", L"cefapp.exe", cef, 1);
        ok &= check_auto(self, L"C:\\autoprobe\\elf", L"elfapp.exe", elf, 1);
        ok &= check_auto(self, L"C:\\autoprobe\\asar", L"asarapp.exe", asar, 1);
        ok &= check_auto(self, L"C:\\autoprobe\\pak", L"pakapp.exe", pak, 1);
        /* 10、11：只有一半特征、什么都没有：不加 */
        ok &= check_auto(self, L"C:\\autoprobe\\half", L"halfapp.exe", half, 0);
        ok &= check_auto(self, L"C:\\autoprobe\\none", L"noneapp.exe", none, 0);
        /* 12：认出来了，但登记成 0（例外）：不加 */
        RegSetKeyValueW(HKEY_CURRENT_USER, KEY, L"cefapp.exe", REG_DWORD, &zero, sizeof(zero));
        ok &= check_auto(self, L"C:\\autoprobe\\cef", L"cefapp.exe", cef, 0);
        RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, L"cefapp.exe");
    }
    wprintf(L"RESULT %ls\n", ok ? L"ok" : L"fail");
    return ok ? 0 : 1;
}
